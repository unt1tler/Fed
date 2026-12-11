#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, Context, Image, ImageFormat, InteractiveElement, IntoElement,
    MouseButton, ObjectFit, ParentElement, PathBuilder, Render, StatefulInteractiveElement, Styled,
    StyledImage, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowControlArea, WindowOptions, canvas, div, font, img, point, px, size,
};
use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};

static FED_EXE_BYTES: &[u8] = include_bytes!("../../../target/release/fed.exe");

fn fed_logo_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../../assets/fed-logo.png").to_vec(),
        ))
    })
    .clone()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Welcome,
    Options,
    Installing,
    Done,
}

#[derive(Clone)]
enum UninstallStage {
    Confirm,
    Removing,
    Done,
    Error(String),
}

struct FedUninstaller {
    stage: UninstallStage,
    install_dir: PathBuf,
}

impl FedUninstaller {
    fn new() -> Self {
        Self {
            stage: UninstallStage::Confirm,
            install_dir: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from))
                .unwrap_or_default(),
        }
    }

    fn uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&self.stage, UninstallStage::Confirm) {
            return;
        }
        self.stage = UninstallStage::Removing;
        cx.notify();

        let install_dir = self.install_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { remove_fed_installation(&install_dir) })
                .await;
            let _ = this.update(cx, |uninstaller, cx| {
                uninstaller.stage = match result {
                    Ok(()) => UninstallStage::Done,
                    Err(err) => UninstallStage::Error(err),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

fn remove_fed_installation(install_dir: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let app_data = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| install_dir.to_path_buf());
    let start_menu = app_data
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Fed.lnk");
    let desktop = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| install_dir.to_path_buf())
        .join("Desktop")
        .join("Fed.lnk");
    let _ = fs::remove_file(start_menu);
    let _ = fs::remove_file(desktop);

    let run_reg = |args: &[&str]| {
        let _ = Command::new("reg.exe")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .status();
    };

    let dir = install_dir.display().to_string();
    if let Ok(output) = Command::new("reg.exe")
        .args(["query", r"HKCU\Environment", "/v", "Path"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(line) = text.lines().find(|line| line.contains("REG_") && line.contains("Path"))
            && let Some((_, value)) = line.split_once("REG_EXPAND_SZ").or_else(|| line.split_once("REG_SZ"))
        {
            let remaining = value
                .trim()
                .split(';')
                .filter(|entry| !entry.trim().trim_matches('"').eq_ignore_ascii_case(&dir))
                .collect::<Vec<_>>()
                .join(";");
            run_reg(&[
                "add",
                r"HKCU\Environment",
                "/v",
                "Path",
                "/t",
                "REG_EXPAND_SZ",
                "/d",
                &remaining,
                "/f",
            ]);
        }
    }

    for key in [
        r"HKCU\Software\Classes\*\shell\Fed",
        r"HKCU\Software\Classes\Directory\shell\Fed",
        r"HKCU\Software\Classes\Directory\Background\shell\Fed",
        r"HKCU\Software\Classes\Applications\fed.exe",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Fed",
    ] {
        run_reg(&["delete", key, "/f"]);
    }

    let quoted_dir = format!("\"{}\"", dir);
    let cleanup = format!("timeout /t 2 /nobreak >nul & rmdir /s /q {quoted_dir}");
    Command::new("cmd.exe")
        .args(["/D", "/C", &cleanup])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|err| format!("Fed’s settings and shortcuts were removed, but its files could not be scheduled for removal: {err}"))?;

    Ok(())
}

impl Render for FedUninstaller {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, message, button_label) = match &self.stage {
            UninstallStage::Confirm => ("Uninstall Fed?", "Fed and its shortcuts will be removed from this device.", "Uninstall"),
            UninstallStage::Removing => ("Removing Fed…", "Removing Fed and its Windows settings.", "Removing…"),
            UninstallStage::Done => ("Fed was uninstalled", "Fed has been removed from this device.", "Close"),
            UninstallStage::Error(error) => ("Could not finish uninstalling", error.as_str(), "Close"),
        };
        let is_confirm = matches!(&self.stage, UninstallStage::Confirm);
        let is_done = matches!(&self.stage, UninstallStage::Done | UninstallStage::Error(_));

        div()
            .size_full()
            .bg(gpui::rgb(0x0e0e10))
            .border_1()
            .border_color(gpui::rgb(0x1c1c20))
            .font(font("Inter"))
            .text_color(gpui::rgb(0xe4e4e7))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        div()
                            .id("uninstall-close")
                            .w(px(36.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(17.0))
                            .text_color(gpui::rgb(0xa1a1aa))
                            .hover(|s| s.bg(gpui::rgb(0xe81123)).text_color(gpui::white()))
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window())
                            .child("×"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .px(px(24.0))
                    .pb(px(22.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(17.0))
                                    .text_color(gpui::rgb(0xf4f4f5))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .max_w(px(280.0))
                                    .text_size(px(12.0))
                                    .text_color(gpui::rgb(0xa1a1aa))
                                    .text_center()
                                    .child(message.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(10.0))
                            .when(is_confirm, |d| {
                                d.child(
                                    div()
                                        .id("keep-fed")
                                        .h(px(30.0))
                                        .px(px(12.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(gpui::rgb(0x3f3f46))
                                        .hover(|s| s.bg(gpui::rgb(0x232327)))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .cursor_pointer()
                                        .on_click(|_, window, _| window.remove_window())
                                        .child("Keep Fed"),
                                )
                            })
                            .child(
                                div()
                                    .id("uninstall-action")
                                    .h(px(30.0))
                                    .px(px(14.0))
                                    .rounded(px(6.0))
                                    .bg(if is_confirm { gpui::rgb(0xf4f4f5) } else { gpui::rgb(0x232327) })
                                    .hover(|s| if is_confirm { s.bg(gpui::white()) } else { s })
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::NORMAL)
                                    .text_color(if is_confirm { gpui::rgb(0x09090b) } else { gpui::rgb(0xe4e4e7) })
                                    .cursor_pointer()
                                    .when(is_confirm, |d| d.on_click(cx.listener(|this, _, window, cx| this.uninstall(window, cx))) )
                                    .when(is_done, |d| d.on_click(|_, window, _| window.remove_window()))
                                    .child(button_label),
                            ),
                    ),
            )
    }
}

struct FedInstaller {
    stage: Stage,
    install_dir: PathBuf,
    add_to_path: bool,
    create_desktop: bool,
    register_context_menu: bool,
    launch_after: bool,
    progress: f32,
    status_text: String,
    current_file: String,
    error_msg: Option<String>,
}

impl FedInstaller {
    fn new() -> Self {
        let local_app = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            stage: Stage::Welcome,
            install_dir: local_app.join("Programs").join("Fed"),
            add_to_path: true,
            create_desktop: false,
            register_context_menu: true,
            launch_after: true,
            progress: 0.0,
            status_text: "Installing Fed...".to_string(),
            current_file: "Preparing files...".to_string(),
            error_msg: None,
        }
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.install_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut d = rfd::FileDialog::new();
                    if start.exists() {
                        d = d.set_directory(start);
                    }
                    d.pick_folder()
                })
                .await;
            if let Some(p) = picked {
                let target = if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Fed")) {
                    p
                } else {
                    p.join("Fed")
                };
                let _ = this.update(cx, |inst, cx| {
                    inst.install_dir = target;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn start_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = Stage::Installing;
        self.progress = 0.22;
        self.status_text = "Extracting files...".to_string();
        self.current_file = "bin/fed.exe".to_string();
        self.error_msg = None;
        cx.notify();

        let install_dir = self.install_dir.clone();
        let install_dir2 = self.install_dir.clone();
        let add_to_path = self.add_to_path;
        let create_desktop = self.create_desktop;
        let register_ctx = self.register_context_menu;

        cx.spawn_in(window, async move |this, cx| {
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    fs::create_dir_all(&install_dir).map_err(|e| e.to_string())?;
                    let exe_path = install_dir.join("fed.exe");
                    fs::write(&exe_path, FED_EXE_BYTES).map_err(|e| e.to_string())?;
                    let uninstaller_path = install_dir.join("fed-uninstaller.exe");
                    let this_exe = std::env::current_exe().map_err(|e| e.to_string())?;
                    fs::copy(this_exe, &uninstaller_path).map_err(|e| e.to_string())?;
                    Ok(())
                })
                .await;

            if let Err(err) = res {
                let _ = this.update(cx, |inst, cx| {
                    inst.error_msg = Some(err);
                    inst.stage = Stage::Options;
                    cx.notify();
                });
                return;
            }

            let _ = this.update(cx, |inst, cx| {
                inst.progress = 0.68;
                inst.status_text = "Updating environment...".to_string();
                inst.current_file = "Shortcuts, PATH & Context Menu".to_string();
                cx.notify();
            });

            cx.background_executor()
                .spawn(async move {
                    let exe_path = install_dir2.join("fed.exe");
                    let exe_s = exe_path.display().to_string();
                    let dir_s = install_dir2.display().to_string();

                    #[cfg(target_os = "windows")]
                    let run_hidden = |prog: &str, args: &[&str]| {
                        use std::os::windows::process::CommandExt;
                        let mut cmd = Command::new(prog);
                        cmd.args(args)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .creation_flags(0x08000000);
                        if let Ok(mut child) = cmd.spawn() {
                            let start = std::time::Instant::now();
                            loop {
                                match child.try_wait() {
                                    Ok(Some(_)) => break,
                                    Ok(None) if start.elapsed().as_secs() >= 4 => {
                                        let _ = child.kill();
                                        let _ = child.wait();
                                        break;
                                    }
                                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(40)),
                                    Err(_) => break,
                                }
                            }
                        }
                    };

                    #[cfg(target_os = "windows")]
                    let reg_set = |key: &str, name: Option<&str>, ty: &str, val: &str| {
                        match name {
                            Some(n) => run_hidden("reg.exe", &["add", key, "/v", n, "/t", ty, "/d", val, "/f"]),
                            None => run_hidden("reg.exe", &["add", key, "/ve", "/t", ty, "/d", val, "/f"]),
                        }
                    };

                    let start_dir = std::env::var_os("APPDATA")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| install_dir2.clone())
                        .join("Microsoft")
                        .join("Windows")
                        .join("Start Menu")
                        .join("Programs");
                    let _ = fs::create_dir_all(&start_dir);
                    let start_lnk = start_dir.join("Fed.lnk");
                    let desk_lnk = std::env::var_os("USERPROFILE")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| install_dir2.clone())
                        .join("Desktop")
                        .join("Fed.lnk");

                    #[cfg(target_os = "windows")]
                    {
                        if add_to_path {
                            use std::os::windows::process::CommandExt;
                            let out = Command::new("reg.exe")
                                .args(["query", r"HKCU\Environment", "/v", "Path"])
                                .stdin(Stdio::null())
                                .stderr(Stdio::null())
                                .creation_flags(0x08000000)
                                .output();
                            let existing = out
                                .ok()
                                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                                .and_then(|txt| {
                                    txt.lines()
                                        .find(|l| l.contains("Path") && l.contains("REG_"))
                                        .and_then(|l| l.split("REG_EXPAND_SZ").nth(1).or_else(|| l.split("REG_SZ").nth(1)))
                                        .map(|v| v.trim().to_string())
                                })
                                .unwrap_or_default();
                            let already = existing
                                .split(';')
                                .any(|p| p.trim().eq_ignore_ascii_case(&dir_s));
                            if !already {
                                let new_path = if existing.trim().is_empty() {
                                    dir_s.clone()
                                } else {
                                    format!("{};{}", existing.trim_end_matches(';'), dir_s)
                                };
                                reg_set(r"HKCU\Environment", Some("Path"), "REG_EXPAND_SZ", &new_path);
                            }
                        }

                        if register_ctx {
                            let cmd_file = format!("\"{}\" \"%1\"", exe_s);
                            let cmd_dir = format!("\"{}\" \"%V\"", exe_s);
                            for (key, label, cmd) in [
                                (r"HKCU\Software\Classes\*\shell\Fed", "Open with Fed", cmd_file.as_str()),
                                (r"HKCU\Software\Classes\Directory\shell\Fed", "Open Folder with Fed", cmd_dir.as_str()),
                                (r"HKCU\Software\Classes\Directory\Background\shell\Fed", "Open Folder with Fed", cmd_dir.as_str()),
                            ] {
                                reg_set(key, None, "REG_SZ", label);
                                reg_set(key, Some("Icon"), "REG_SZ", &exe_s);
                                reg_set(&format!("{key}\\command"), None, "REG_SZ", cmd);
                            }
                            reg_set(r"HKCU\Software\Classes\Applications\fed.exe", Some("FriendlyAppName"), "REG_SZ", "Fed");
                            reg_set(r"HKCU\Software\Classes\Applications\fed.exe\shell\open\command", None, "REG_SZ", &cmd_file);
                        }

                        let uninstaller_path = install_dir2.join("fed-uninstaller.exe");
                        let un_cmd = format!("\"{}\" --uninstall", uninstaller_path.display());
                        let rk = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Fed";
                        reg_set(rk, Some("DisplayName"), "REG_SZ", "Fed");
                        reg_set(rk, Some("DisplayVersion"), "REG_SZ", "0.1.1");
                        reg_set(rk, Some("Publisher"), "REG_SZ", "unt1tler");
                        reg_set(rk, Some("InstallLocation"), "REG_SZ", &dir_s);
                        reg_set(rk, Some("DisplayIcon"), "REG_SZ", &exe_s);
                        reg_set(rk, Some("UninstallString"), "REG_SZ", &un_cmd);

                        let ps_shortcuts = format!(
                            "$wsh = New-Object -ComObject WScript.Shell; \
                             $s = $wsh.CreateShortcut('{start}'); $s.TargetPath = '{exe}'; $s.WorkingDirectory = '{dir}'; $s.Description = 'Fed Code Editor'; $s.Save(); \
                             if ({desktop}) {{ $d = $wsh.CreateShortcut('{desk}'); $d.TargetPath = '{exe}'; $d.WorkingDirectory = '{dir}'; $d.Description = 'Fed Code Editor'; $d.Save() }}",
                            start = start_lnk.display().to_string().replace('\'', "''"),
                            desk = desk_lnk.display().to_string().replace('\'', "''"),
                            exe = exe_s.replace('\'', "''"),
                            dir = dir_s.replace('\'', "''"),
                            desktop = if create_desktop { "$true" } else { "$false" },
                        );
                        run_hidden(
                            "powershell.exe",
                            &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &ps_shortcuts],
                        );
                    }
                })
                .await;

            let _ = this.update(cx, |inst, cx| {
                inst.progress = 1.0;
                inst.status_text = "Finalizing...".to_string();
                inst.current_file = "Done".to_string();
                inst.stage = Stage::Done;
                cx.notify();
            });
        })
        .detach();
    }
}

fn emerald_switch(
    id: &'static str,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(20.0))
        .rounded_full()
        .p(px(2.0))
        .bg(if enabled {
            gpui::rgb(0x22c55e)
        } else {
            gpui::rgb(0x232327)
        })
        .flex()
        .items_center()
        .justify_end()
        .when(!enabled, |d| d.justify_start())
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(if enabled {
                    gpui::white()
                } else {
                    gpui::Hsla::from(gpui::rgb(0xd4d4d8))
                }),
        )
}

impl Render for FedInstaller {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_font = font("Inter");
        let mono_font = font("JetBrains Mono");
        let path_str = self.install_dir.display().to_string();
        let pct_label = format!("{}%", (self.progress * 100.0).round() as usize);

        div()
            .size_full()
            .bg(gpui::rgb(0x0e0e10))
            .border_1()
            .border_color(gpui::rgb(0x1c1c20))
            .font(ui_font)
            .text_color(gpui::rgb(0xe4e4e7))
            .relative()
            .flex()
            .flex_col()
            // Top Drag Strip + Flush Top-Right Window Controls
            .child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        div()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .id("setup-min")
                                    .w(px(36.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(gpui::rgb(0x71717a))
                                    .hover(|s| s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::rgb(0xe4e4e7)))
                                    .cursor_pointer()
                                    .on_click(|_, window, _| window.minimize_window())
                                    .child(
                                        canvas(
                                            |_, _, _| {},
                                            |bounds, _, window, _| {
                                                let mut pb = PathBuilder::stroke(px(1.3));
                                                let y = bounds.origin.y + bounds.size.height * 0.5;
                                                pb.move_to(point(bounds.origin.x + px(1.5), y));
                                                pb.line_to(point(bounds.origin.x + bounds.size.width - px(1.5), y));
                                                if let Ok(path) = pb.build() {
                                                    window.paint_path(path, gpui::rgb(0xa1a1aa));
                                                }
                                            },
                                        )
                                        .w(px(11.0))
                                        .h(px(11.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("setup-close")
                                    .w(px(36.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(gpui::rgb(0x71717a))
                                    .hover(|s| s.bg(gpui::rgb(0xe81123)).text_color(gpui::white()))
                                    .cursor_pointer()
                                    .on_click(|_, window, _| window.remove_window())
                                    .child(
                                        canvas(
                                            |_, _, _| {},
                                            |bounds, _, window, _| {
                                                let x0 = bounds.origin.x + px(2.0);
                                                let y0 = bounds.origin.y + px(2.0);
                                                let x1 = bounds.origin.x + bounds.size.width - px(2.0);
                                                let y1 = bounds.origin.y + bounds.size.height - px(2.0);
                                                let mut pb1 = PathBuilder::stroke(px(1.3));
                                                pb1.move_to(point(x0, y0));
                                                pb1.line_to(point(x1, y1));
                                                if let Ok(p1) = pb1.build() {
                                                    window.paint_path(p1, gpui::rgb(0xa1a1aa));
                                                }
                                                let mut pb2 = PathBuilder::stroke(px(1.3));
                                                pb2.move_to(point(x1, y0));
                                                pb2.line_to(point(x0, y1));
                                                if let Ok(p2) = pb2.build() {
                                                    window.paint_path(p2, gpui::rgb(0xa1a1aa));
                                                }
                                            },
                                        )
                                        .w(px(11.0))
                                        .h(px(11.0)),
                                    ),
                            ),
                    ),
            )
            // STAGE 1: Logo + Title + Install Button
            .when(self.stage == Stage::Welcome, |d| {
                d.child(
                    div()
                        .flex_1()
                        .px(px(24.0))
                        .pb(px(26.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(20.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    img(fed_logo_image())
                                        .w(px(46.0))
                                        .h(px(46.0))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .child(
                                    div()
                                        .text_size(px(34.0))
                                        .line_height(px(36.0))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(gpui::rgb(0xf4f4f5))
                                        .child("Fed"),
                                ),
                        )
                        .child(
                            div()
                                .id("go-options-btn")
                                .h(px(28.0))
                                .px(px(22.0))
                                .rounded(px(6.0))
                                .bg(gpui::rgb(0xf4f4f5))
                                .hover(|s| s.bg(gpui::white()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::NORMAL)
                                .text_color(gpui::rgb(0x09090b))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stage = Stage::Options;
                                    cx.notify();
                                }))
                                .child("Install"),
                        ),
                )
            })
            // STAGE 2: Destination Folder & System Options
            .when(self.stage == Stage::Options, |d| {
                d.child(
                    div()
                        .flex_1()
                        .px(px(20.0))
                        .pt(px(2.0))
                        .pb(px(18.0))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::NORMAL)
                                                .text_color(gpui::rgb(0xa1a1aa))
                                                .child("Destination Folder"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .h(px(28.0))
                                                        .px(px(10.0))
                                                        .rounded(px(6.0))
                                                        .bg(gpui::rgb(0x09090b))
                                                        .border_1()
                                                        .border_color(gpui::rgb(0x1f1f24))
                                                        .flex()
                                                        .items_center()
                                                        .font(mono_font.clone())
                                                        .text_size(px(11.0))
                                                        .text_color(gpui::rgb(0xd4d4d8))
                                                        .truncate()
                                                        .child(path_str.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .id("browse-btn")
                                                        .h(px(28.0))
                                                        .px(px(10.0))
                                                        .rounded(px(6.0))
                                                        .bg(gpui::rgb(0x161619))
                                                        .hover(|s| s.bg(gpui::rgb(0x1e1e22)))
                                                        .border_1()
                                                        .border_color(gpui::rgb(0x232328))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.0))
                                                        .font_weight(gpui::FontWeight::NORMAL)
                                                        .text_color(gpui::rgb(0xe4e4e7))
                                                        .flex_shrink_0()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.pick_folder(window, cx);
                                                        }))
                                                        .child("Browse"),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .font_weight(gpui::FontWeight::NORMAL)
                                                                .text_color(gpui::rgb(0xececee))
                                                                .child("Add to System PATH"),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .text_color(gpui::rgb(0x71717a))
                                                                .truncate()
                                                                .child("Run fed from terminal."),
                                                        ),
                                                )
                                                .child(emerald_switch(
                                                    "sw-path",
                                                    self.add_to_path,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.add_to_path = !this.add_to_path;
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .font_weight(gpui::FontWeight::NORMAL)
                                                                .text_color(gpui::rgb(0xececee))
                                                                .child("Create Desktop Shortcut"),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .text_color(gpui::rgb(0x71717a))
                                                                .truncate()
                                                                .child("Quick-launch icon on desktop."),
                                                        ),
                                                )
                                                .child(emerald_switch(
                                                    "sw-desk",
                                                    self.create_desktop,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.create_desktop = !this.create_desktop;
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .font_weight(gpui::FontWeight::NORMAL)
                                                                .text_color(gpui::rgb(0xececee))
                                                                .child("Register Context Menu"),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .text_color(gpui::rgb(0x71717a))
                                                                .truncate()
                                                                .child("Add \"Open with Fed\" option."),
                                                        ),
                                                )
                                                .child(emerald_switch(
                                                    "sw-ctx",
                                                    self.register_context_menu,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.register_context_menu = !this.register_context_menu;
                                                        cx.notify();
                                                    }),
                                                )),
                                        ),
                                )
                                .when_some(self.error_msg.clone(), |col, err| {
                                    col.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(gpui::rgb(0xf87171))
                                            .truncate()
                                            .child(err),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .id("back-welcome-btn")
                                        .h(px(26.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .text_color(gpui::rgb(0x71717a))
                                        .hover(|s| s.text_color(gpui::rgb(0xe4e4e7)))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.stage = Stage::Welcome;
                                            cx.notify();
                                        }))
                                        .child("Back"),
                                )
                                .child(
                                    div()
                                        .id("start-install-btn")
                                        .h(px(26.0))
                                        .px(px(14.0))
                                        .rounded(px(6.0))
                                        .bg(gpui::rgb(0xf4f4f5))
                                        .hover(|s| s.bg(gpui::white()))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(gpui::rgb(0x09090b))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.start_install(window, cx);
                                        }))
                                        .child("Install"),
                                ),
                        ),
                )
            })
            // STAGE 3: Installing Progress Bar
            .when(self.stage == Stage::Installing, |d| {
                d.child(
                    div()
                        .flex_1()
                        .px(px(20.0))
                        .pb(px(16.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(gpui::rgb(0xececee))
                                        .child(self.status_text.clone()),
                                )
                                .child(
                                    div()
                                        .font(mono_font.clone())
                                        .text_size(px(11.0))
                                        .text_color(gpui::rgb(0x8e8e98))
                                        .child(pct_label),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(gpui::rgb(0x1a1a1e))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(self.progress))
                                        .rounded_full()
                                        .bg(gpui::rgb(0x22c55e)),
                                ),
                        )
                        .child(
                            div()
                                .font(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(gpui::rgb(0x6b6b73))
                                .truncate()
                                .child(self.current_file.clone()),
                        ),
                )
            })
            // STAGE 4: Successfully Installed
            .when(self.stage == Stage::Done, |d| {
                d.child(
                    div()
                        .flex_1()
                        .px(px(20.0))
                        .pt(px(52.0))
                        .pb(px(18.0))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .w(px(58.0))
                                                .h(px(58.0))
                                                .rounded_full()
                                                .bg(gpui::rgba(0x22c55e26))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(canvas(
                                                    |_, _, _| {},
                                                    |bounds, _, window, _| {
                                                        let mut pb = PathBuilder::stroke(px(4.5));
                                                        let w = bounds.size.width;
                                                        let h = bounds.size.height;
                                                        pb.move_to(point(bounds.origin.x + w * 0.16, bounds.origin.y + h * 0.53));
                                                        pb.line_to(point(bounds.origin.x + w * 0.41, bounds.origin.y + h * 0.77));
                                                        pb.line_to(point(bounds.origin.x + w * 0.85, bounds.origin.y + h * 0.25));
                                                        if let Ok(path) = pb.build() {
                                                            window.paint_path(path, gpui::rgb(0x22c55e));
                                                        }
                                                    },
                                                ).w(px(34.0)).h(px(34.0))),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(gpui::FontWeight::NORMAL)
                                                .text_color(gpui::rgb(0xf4f4f5))
                                                .child("Fed has been installed successfully"),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .font(mono_font)
                                                .text_size(px(10.5))
                                                .text_color(gpui::rgb(0x6b6b73))
                                                .text_center()
                                                .truncate()
                                                .child(path_str),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .id("launch-fed-check")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.launch_after = !this.launch_after;
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .w(px(16.0))
                                                .h(px(16.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(if self.launch_after { gpui::rgb(0x22c55e) } else { gpui::rgb(0x52525b) })
                                                .bg(if self.launch_after { gpui::rgb(0x22c55e) } else { gpui::rgb(0x232327) })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(self.launch_after, |d| d.child(canvas(
                                                    |_, _, _| {},
                                                    |bounds, _, window, _| {
                                                        let mut pb = PathBuilder::stroke(px(1.8));
                                                        let w = bounds.size.width;
                                                        let h = bounds.size.height;
                                                        pb.move_to(point(bounds.origin.x + w * 0.16, bounds.origin.y + h * 0.53));
                                                        pb.line_to(point(bounds.origin.x + w * 0.41, bounds.origin.y + h * 0.77));
                                                        pb.line_to(point(bounds.origin.x + w * 0.85, bounds.origin.y + h * 0.25));
                                                        if let Ok(path) = pb.build() {
                                                            window.paint_path(path, gpui::white());
                                                        }
                                                    },
                                                ).w(px(11.0)).h(px(11.0)))),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::NORMAL)
                                                .text_color(gpui::rgb(0xececee))
                                                .child("Launch Fed now"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .id("finish-btn")
                                        .h(px(26.0))
                                        .px(px(14.0))
                                        .rounded(px(6.0))
                                        .bg(gpui::rgb(0xf4f4f5))
                                        .hover(|s| s.bg(gpui::white()))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(gpui::rgb(0x09090b))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, _| {
                                            if this.launch_after {
                                                let _ = Command::new(this.install_dir.join("fed.exe")).spawn();
                                            }
                                            window.remove_window();
                                        }))
                                        .child("Finish"),
                                ),
                        ),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
    }
}

#[cfg(target_os = "windows")]
fn strip_native_caption_buttons(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_SYSMENU,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let stripped = (WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) as isize;
        let new_style = style & !stripped;
        if new_style != style {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn main() {
    let uninstall_mode = std::env::args().any(|arg| arg == "--uninstall");
    gpui_platform::application().run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Regular.otf")),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf")),
        ]);
        let bounds = Bounds::centered(
            None,
            if uninstall_mode {
                size(px(360.0), px(220.0))
            } else {
                size(px(330.0), px(295.0))
            },
            cx,
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(if uninstall_mode { "Uninstall Fed" } else { "Fed Setup" }.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            is_resizable: false,
            focus: true,
            show: true,
            ..Default::default()
        };
        if uninstall_mode {
            cx.open_window(options, |window, cx| {
                #[cfg(target_os = "windows")]
                strip_native_caption_buttons(window);
                cx.new(|_| FedUninstaller::new())
            })
            .detach();
        } else {
            cx.open_window(options, |window, cx| {
                #[cfg(target_os = "windows")]
                strip_native_caption_buttons(window);
                cx.new(|_| FedInstaller::new())
            })
            .detach();
        }
        cx.activate(true);
    });
}
