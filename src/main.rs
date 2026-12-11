#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod buffer;
mod discord_rpc;
mod editor_view;
mod file_tree;
mod formatter;
mod git;
mod icons;
mod markdown;
mod settings;
mod settings_modal;
mod syntax;
mod theme;
mod treesitter;
mod workspace;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, px, size,
};
use std::borrow::Cow;
use std::path::PathBuf;
use workspace::FedWorkspace;

#[cfg(target_os = "windows")]
static ORIG_WNDPROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static FED_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn toggle_window_maximize() {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsZoomed, SW_MAXIMIZE, SW_RESTORE, ShowWindowAsync,
        };
        let raw = FED_HWND.load(std::sync::atomic::Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let cmd = if IsZoomed(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                let _ = ShowWindowAsync(hwnd, cmd);
            }
        }
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn fed_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, IsZoomed, MINMAXINFO, NCCALCSIZE_PARAMS, WM_GETMINMAXINFO,
        WM_NCCALCSIZE, WNDPROC,
    };

    if msg == WM_GETMINMAXINFO && lparam.0 != 0 {
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut mi) }.as_bool() {
            let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            // (above the taskbar) with zero non-client overhang.
            mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
            mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
            mmi.ptMaxSize.x = mi.rcWork.right - mi.rcWork.left;
            mmi.ptMaxSize.y = mi.rcWork.bottom - mi.rcWork.top;
            return LRESULT(0);
        }
    }

    if msg == WM_NCCALCSIZE && wparam.0 != 0 && unsafe { IsZoomed(hwnd) }.as_bool() {
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut mi) }.as_bool() {
            let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
            params.rgrc[0] = mi.rcWork;
            return LRESULT(0);
        }
    }

    let orig = ORIG_WNDPROC.load(std::sync::atomic::Ordering::Relaxed);
    if orig != 0 {
        let proc_fn: WNDPROC = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam) }
    } else {
        LRESULT(0)
    }
}

#[cfg(target_os = "windows")]
fn strip_native_caption_buttons(window: &mut Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GWLP_WNDPROC, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_SYSMENU,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
    FED_HWND.store(win32.hwnd.get(), std::sync::atomic::Ordering::Relaxed);

    unsafe {
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        let fed_ptr = fed_wndproc as *const () as isize;
        if cur_proc != fed_ptr {
            ORIG_WNDPROC.store(cur_proc, std::sync::atomic::Ordering::Relaxed);
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, fed_ptr);
        }

        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let stripped = (WS_SYSMENU.0 | WS_CAPTION.0) as isize;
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
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);

    gpui_platform::application().run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf")),
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")),
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.otf")),
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.otf")),
        ]);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.0), px(820.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Fed".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_background: WindowBackgroundAppearance::Blurred,
                focus: true,
                show: true,
                ..Default::default()
            },
            |window, cx| {
                #[cfg(target_os = "windows")]
                strip_native_caption_buttons(window);
                cx.new(|cx| FedWorkspace::new(initial_path, window, cx))
            },
        )
        .detach();
    });
}
