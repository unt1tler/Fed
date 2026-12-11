use crate::icons::{Icon, render_icon};
use crate::settings::{
    CursorStyle, DEFAULT_KEYBINDINGS, FedSettings, GitGraphButtonPosition, GitGraphPosition,
    PathDisplayStyle,
};
use crate::theme::{ThemePalette, list_available_themes};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px,
};
use std::sync::{Arc, OnceLock};

fn fed_logo_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../assets/fed-logo.png").to_vec(),
        ))
    })
    .clone()
}

pub const FONT_PRESETS: &[&str] = &[
    "Consolas",
    "Cascadia Code",
    "Cascadia Mono",
    "JetBrains Mono",
    "Fira Code",
    "Source Code Pro",
];

pub const UI_FONT_PRESETS: &[&str] = &[
    "Segoe UI",
    "Segoe UI Variable",
    "Inter",
    ".SystemUIFont",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Keybindings,
    Editor,
    Window,
    Vcs,
    Discord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsScope {
    User,
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsFocusField {
    None,
    Search,
    EditorFont,
    DiscordClientId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsDropdown {
    None,
    Theme,
    EditorFont,
    UiFont,
    TabSize,
    CursorStyle,
    PathStyle,
    GitGraphPosition,
    GitGraphButton,
}

pub enum SettingsAction {
    Close,
    SetScope(SettingsScope),
    SetTab(SettingsTab),
    OpenSettingsJson,
    SetTheme(String),
    ToggleDropdown(SettingsDropdown),
    ImportTheme,
    ExportTheme,
    SetEditorFont(String),
    SetUiFont(String),
    DeltaEditorFontSize(f32),
    DeltaUiFontSize(f32),
    DeltaLineHeight(f32),
    SetTabSize(usize),
    ToggleInsertSpaces,
    SetCursorStyle(CursorStyle),
    ToggleLineNumbers,
    ToggleActiveLine,
    ToggleIndentGuides,
    ToggleAutoCloseBrackets,
    ToggleTrimTrailingOnSave,
    ToggleFormatOnSave,
    ToggleRespectGitignore,
    ToggleTranslucentSidebar,
    ToggleIndependentHeaderResize,
    SetPathDisplayStyle(PathDisplayStyle),
    ToggleGitGraph,
    SetGitGraphPosition(GitGraphPosition),
    SetGitGraphButtonPosition(GitGraphButtonPosition),
    ToggleStatusBar,
    ToggleDiscordRpc,
    ToggleDiscordRpcIdle,
    ToggleDiscordRpcFile,
    ToggleDiscordRpcWorkspace,
    ToggleDiscordRpcElapsed,
    ToggleDiscordRpcFedIcon,
    FocusField(SettingsFocusField),
    StartRecordKeybind(String),
    ResetKeybind(String),
}

const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Files & Workspace",
        &[
            ("New Untitled File", "Ctrl+N"),
            ("Open File", "Ctrl+O"),
            ("Open Folder", "Ctrl+Shift+O"),
            ("Quick Open File", "Ctrl+P"),
            ("Save File", "Ctrl+S"),
            ("Save As", "Ctrl+Shift+S"),
            ("Close Tab", "Ctrl+W"),
            ("Rename Active File", "F2"),
        ],
    ),
    (
        "Editing",
        &[
            ("Undo", "Ctrl+Z"),
            ("Redo", "Ctrl+Shift+Z / Ctrl+Y"),
            ("Select All", "Ctrl+A"),
            ("Find in File", "Ctrl+F"),
            ("Find & Replace", "Ctrl+H"),
            ("Toggle Line Comment", "Ctrl+/"),
            ("Select Word / Token", "Ctrl+D"),
            ("Move Line Up / Down", "Alt+Up / Alt+Down"),
            ("Expand Selection (AST)", "Alt+Shift+Up"),
            ("Shrink Selection (AST)", "Alt+Shift+Down"),
            ("Format Document", "Alt+Shift+F"),
        ],
    ),
    (
        "Navigation & View",
        &[
            ("Command Palette", "Ctrl+Shift+P / F1"),
            ("Search Sidebar Files", "Ctrl+K"),
            ("Toggle Explorer Sidebar", "Ctrl+B"),
            ("Toggle Split Pane", "Ctrl+\\"),
            ("Cycle Tabs", "Ctrl+Tab"),
            ("Zoom In / Out / Reset", "Ctrl+= / Ctrl+- / Ctrl+0"),
            ("Toggle Output Drawer", "Ctrl+`"),
            ("Open Settings", "Ctrl+,"),
        ],
    ),
    (
        "Git & Markdown",
        &[
            ("Toggle Git Drawer", "Ctrl+G"),
            ("Fetch / Pull / Push", "Ctrl+G Ctrl+G / Down / Up"),
            ("Commit Tracked Changes", "Ctrl+Enter"),
            ("Amend Last Commit", "Ctrl+Shift+Enter"),
            ("Preview Markdown in Split", "Alt+Click Preview"),
        ],
    ),
];

fn matches_search(query: &str, haystack: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let ql = q.to_lowercase();
    haystack.to_lowercase().contains(&ql)
}

pub fn render_settings_modal<V: 'static>(
    settings: &FedSettings,
    theme: &ThemePalette,
    active_scope: SettingsScope,
    has_workspace: bool,
    active_tab: SettingsTab,
    focused_field: SettingsFocusField,
    open_dropdown: SettingsDropdown,
    recording_keybind: Option<&str>,
    search_query: &str,
    workspace_name: &str,
    _editor_font_draft: &str,
    _ui_font_draft: &str,
    cx: &Context<V>,
    on_action: impl Fn(&mut V, SettingsAction, &mut Window, &mut Context<V>) + Copy + 'static,
) -> impl IntoElement {
    let is_searching = !search_query.trim().is_empty();
    let ws_label = if workspace_name.trim().is_empty() {
        "Workspace"
    } else {
        workspace_name
    };
    let section_title = if is_searching {
        "Search Results"
    } else {
        match active_tab {
            SettingsTab::General => "General",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Keybindings => "Keymap",
            SettingsTab::Editor => "Editor",
            SettingsTab::Window => "Window & Layout",
            SettingsTab::Vcs => "Version Control",
            SettingsTab::Discord => "Discord Rich Presence",
        }
    };

    let show_group = |tab: SettingsTab| -> bool { is_searching || active_tab == tab };

    div()
        .id("settings-backdrop")
        .occlude()
        .absolute()
        .inset_0()
        .bg(gpui::rgba(0x000000a6))
        .flex()
        .justify_center()
        .items_center()
        .p(px(24.0))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, window, cx| {
            on_action(this, SettingsAction::Close, window, cx);
        }))
        .child(
            div()
                .id("settings-card")
                .occlude()
                .relative()
                .w_full()
                .max_w(px(900.0))
                .h_full()
                .max_h(px(560.0))
                .bg(gpui::rgb(0x111112))
                .border_1()
                .border_color(gpui::rgba(0xffffff14))
                .rounded(px(12.0))
                .shadow_lg()
                .flex()
                .flex_row()
                .overflow_hidden()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        on_action(
                            this,
                            SettingsAction::ToggleDropdown(SettingsDropdown::None),
                            window,
                            cx,
                        );
                    }),
                )
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .w(px(220.0))
                        .h_full()
                        .bg(gpui::rgb(0x111112))
                        .border_r_1()
                        .border_color(gpui::rgba(0xffffff0e))
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .flex_shrink_0()
                        .child(
                            div()
                                .id("settings-search-input")
                                .h(px(32.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .bg(gpui::rgb(0x151517))
                                .border_1()
                                .border_color(if focused_field == SettingsFocusField::Search {
                                    gpui::rgb(0x34343a)
                                } else {
                                    gpui::rgb(0x222225)
                                })
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .cursor_text()
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        on_action(
                                            this,
                                            SettingsAction::FocusField(SettingsFocusField::Search),
                                            window,
                                            cx,
                                        );
                                    }),
                                )
                                .child(render_icon(
                                    Icon::Search,
                                    px(13.0),
                                    gpui::rgb(0x6b6b73).into(),
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .text_size(px(12.5))
                                        .text_color(if search_query.is_empty() {
                                            gpui::rgb(0x6b6b73)
                                        } else {
                                            gpui::rgb(0xe4e4e7)
                                        })
                                        .child(if search_query.is_empty() {
                                            "Search settings...".to_string()
                                        } else if focused_field == SettingsFocusField::Search {
                                            format!("{}|", search_query)
                                        } else {
                                            search_query.to_string()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(nav_item(
                                    "set-nav-general",
                                    "General",
                                    !is_searching && active_tab == SettingsTab::General,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::General),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-appearance",
                                    "Appearance",
                                    !is_searching && active_tab == SettingsTab::Appearance,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Appearance),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-keymap",
                                    "Keymap",
                                    !is_searching && active_tab == SettingsTab::Keybindings,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Keybindings),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-editor",
                                    "Editor",
                                    !is_searching && active_tab == SettingsTab::Editor,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Editor),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-window",
                                    "Window & Layout",
                                    !is_searching && active_tab == SettingsTab::Window,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Window),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-vcs",
                                    "Version Control",
                                    !is_searching && active_tab == SettingsTab::Vcs,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Vcs),
                                            window,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(nav_item(
                                    "set-nav-discord",
                                    "Discord RPC",
                                    !is_searching && active_tab == SettingsTab::Discord,
                                    cx.listener(move |this, _, window, cx| {
                                        on_action(
                                            this,
                                            SettingsAction::SetTab(SettingsTab::Discord),
                                            window,
                                            cx,
                                        );
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .pt(px(8.0))
                                .px(px(6.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .opacity(0.75)
                                .child(
                                    img(fed_logo_image())
                                        .w(px(18.0))
                                        .h(px(18.0))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(gpui::rgb(0x8e8e93))
                                        .child("Fed"),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("settings-main")
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(gpui::rgb(0x111112))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .id("close-settings-btn")
                                .absolute()
                                .top(px(10.0))
                                .right(px(12.0))
                                .w(px(28.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(gpui::rgba(0xffffff14)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_action(this, SettingsAction::Close, window, cx);
                                }))
                                .child(render_icon(
                                    Icon::Close,
                                    px(13.0),
                                    gpui::rgb(0x6b6b73).into(),
                                )),
                        )
                        .child(
                            div()
                                .max_w(px(660.0))
                                .px(px(40.0))
                                .pt(px(36.0))
                                .pb(px(28.0))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .mb(px(22.0))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .id("scope-user-btn")
                                                        .px(px(2.0))
                                                        .py(px(4.0))
                                                        .border_b_2()
                                                        .border_color(if active_scope == SettingsScope::User {
                                                            gpui::rgb(0xf4f4f5)
                                                        } else {
                                                            gpui::rgba(0x00000000)
                                                        })
                                                        .text_size(px(12.5))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(if active_scope == SettingsScope::User {
                                                            gpui::rgb(0xf4f4f5)
                                                        } else {
                                                            gpui::rgb(0x7c7c85)
                                                        })
                                                        .hover(|s| s.text_color(gpui::rgb(0xe4e4e7)))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::SetScope(SettingsScope::User),
                                                                window,
                                                                cx,
                                                            );
                                                        }))
                                                        .child("User"),
                                                )
                                                .when(has_workspace, |d| {
                                                    let is_ws = active_scope == SettingsScope::Workspace;
                                                    d.child(
                                                        div()
                                                            .id("scope-workspace-btn")
                                                            .ml(px(10.0))
                                                            .px(px(2.0))
                                                            .py(px(4.0))
                                                            .border_b_2()
                                                            .border_color(if is_ws {
                                                                gpui::rgb(0xf4f4f5)
                                                            } else {
                                                                gpui::rgba(0x00000000)
                                                            })
                                                            .text_size(px(12.5))
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(if is_ws {
                                                                gpui::rgb(0xf4f4f5)
                                                            } else {
                                                                gpui::rgb(0x7c7c85)
                                                            })
                                                            .hover(|s| s.text_color(gpui::rgb(0xe4e4e7)))
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::SetScope(
                                                                        SettingsScope::Workspace,
                                                                    ),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }))
                                                            .child(ws_label.to_string()),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("open-settings-json")
                                                .text_size(px(12.5))
                                                .text_color(gpui::rgb(0xa1a1aa))
                                                .hover(|s| s.text_color(gpui::white()))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    on_action(
                                                        this,
                                                        SettingsAction::OpenSettingsJson,
                                                        window,
                                                        cx,
                                                    );
                                                }))
                                                .child(if active_scope == SettingsScope::Workspace {
                                                    "Edit in .fed/settings.json"
                                                } else {
                                                    "Edit in settings.json"
                                                }),
                                        ),
                                )
                                // Section Heading
                                .child(
                                    div()
                                        .mb(px(26.0))
                                        .text_size(px(17.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(gpui::rgb(0xf4f4f5))
                                        .child(section_title),
                                )
                                // Divider-free setting rows
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(22.0))
                                        // GENERAL
                                        .when(show_group(SettingsTab::General), |d| {
                                            d.when(
                                                matches_search(
                                                    search_query,
                                                    "respect gitignore search quick open exclude",
                                                ),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-gitignore",
                                                        "Respect .gitignore in Search",
                                                        "Exclude ignored build artifacts and dependencies from Quick Open and sidebar search.",
                                                        settings.respect_gitignore,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleRespectGitignore,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "independent top header width resize file tree",
                                                ),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-independent-header",
                                                        "Independent Top Header Width",
                                                        "Resize the top project bar separately from the file tree sidebar.",
                                                        settings.independent_header_resize,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleIndependentHeaderResize,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "trim trailing whitespace on save",
                                                ),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-trim-save",
                                                        "Trim Trailing Whitespace on Save",
                                                        "Remove trailing spaces at the end of lines when saving files.",
                                                        settings.trim_trailing_whitespace_on_save,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleTrimTrailingOnSave,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "format on save formatter rustfmt prettier biome",
                                                ),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-format-on-save",
                                                        "Format on Save",
                                                        "Run the language formatter (rustfmt, biome, prettier, ruff, gofmt) when saving.",
                                                        settings.format_on_save,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleFormatOnSave,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                        })
                                        // APPEARANCE
                                        .when(show_group(SettingsTab::Appearance), |d| {
                                            let themes = list_available_themes();
                                            let active_theme_label = themes
                                                .iter()
                                                .find(|(id, _)| id.eq_ignore_ascii_case(&settings.theme))
                                                .map(|(_, l)| l.clone())
                                                .unwrap_or_else(|| settings.theme.clone());
                                            let theme_opts: Vec<(String, String)> = themes;
                                            let efont_opts: Vec<(String, String)> = FONT_PRESETS
                                                .iter()
                                                .map(|f| ((*f).to_string(), (*f).to_string()))
                                                .collect();
                                            let uifont_opts: Vec<(String, String)> = UI_FONT_PRESETS
                                                .iter()
                                                .map(|f| ((*f).to_string(), (*f).to_string()))
                                                .collect();
                                            d.when(
                                                matches_search(
                                                    search_query,
                                                    "theme mode color palette minimal dark carbon noir custom",
                                                ),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Theme",
                                                        "Select a built-in palette or a custom CSS / JSON theme.",
                                                        zed_dropdown(
                                                            "theme-dd",
                                                            active_theme_label,
                                                            settings.theme.clone(),
                                                            open_dropdown == SettingsDropdown::Theme,
                                                            theme_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::Theme),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |id| {
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetTheme(id.clone()),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "custom theme import export css json",
                                                ),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Custom Theme",
                                                        "Import a .css or .json theme file, or export the current palette as CSS.",
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(8.0))
                                                            .child(zed_chip(
                                                                "import-theme-btn",
                                                                "Import...",
                                                                false,
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::ImportTheme,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                }),
                                                            ))
                                                            .child(zed_chip(
                                                                "export-theme-btn",
                                                                "Export CSS",
                                                                false,
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::ExportTheme,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                }),
                                                            )),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "frosted glass translucent surfaces sidebar",
                                                ),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-translucent",
                                                        "Frosted Glass Surfaces",
                                                        "Apply subtle translucent layering to sidebar and floating menus.",
                                                        settings.translucent_sidebar,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleTranslucentSidebar,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "editor font family monospace",
                                                ),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Editor Font Family",
                                                        "Monospace typeface used in code buffers and diff views.",
                                                        zed_dropdown(
                                                            "efont-dd",
                                                            settings.editor_font_family.clone(),
                                                            settings.editor_font_family.clone(),
                                                            open_dropdown == SettingsDropdown::EditorFont,
                                                            efont_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::EditorFont),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |font_name| {
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetEditorFont(font_name.clone()),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "buffer editor font size"),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Buffer Font Size",
                                                        "Font size in pixels for code buffers.",
                                                        stepper(
                                                            "efont-size",
                                                            format!("{:.0} px", settings.editor_font_size),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaEditorFontSize(-1.0),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaEditorFontSize(1.0),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "ui font family interface"),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "UI Font Family",
                                                        "Typeface used for sidebar, tabs, and menus.",
                                                        zed_dropdown(
                                                            "uifont-dd",
                                                            settings.ui_font_family.clone(),
                                                            settings.ui_font_family.clone(),
                                                            open_dropdown == SettingsDropdown::UiFont,
                                                            uifont_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::UiFont),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |font_name| {
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetUiFont(font_name.clone()),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "ui font size"),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "UI Font Size",
                                                        "Base font size in pixels for panels, tabs, and menus.",
                                                        stepper(
                                                            "uifont-size",
                                                            format!("{:.1} px", settings.ui_font_size),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaUiFontSize(-0.5),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaUiFontSize(0.5),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                        ),
                                                    ))
                                                },
                                            )
                                        })
                                        // EDITOR
                                        .when(show_group(SettingsTab::Editor), |d| {
                                            let tab_opts = vec![
                                                ("2".to_string(), "2 spaces".to_string()),
                                                ("4".to_string(), "4 spaces".to_string()),
                                                ("8".to_string(), "8 spaces".to_string()),
                                            ];
                                            let cursor_opts = vec![
                                                ("bar".to_string(), "Bar".to_string()),
                                                ("block".to_string(), "Block".to_string()),
                                                ("underline".to_string(), "Underline".to_string()),
                                            ];
                                            d.when(
                                                matches_search(search_query, "tab size spaces indent"),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Tab Size",
                                                        "Number of spaces per indentation level.",
                                                        zed_dropdown(
                                                            "tab-size-dd",
                                                            format!("{} spaces", settings.tab_size),
                                                            format!("{}", settings.tab_size),
                                                            open_dropdown == SettingsDropdown::TabSize,
                                                            tab_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::TabSize),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |val| {
                                                                let n = val.parse::<usize>().unwrap_or(2);
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetTabSize(n),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "editor line height"),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Line Height",
                                                        "Vertical line spacing multiplier in code buffers.",
                                                        stepper(
                                                            "line-height",
                                                            format!("{:.2}x", settings.line_height),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaLineHeight(-0.05),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            cx.listener(move |this, _, window, cx| {
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::DeltaLineHeight(0.05),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "cursor style bar block underline"),
                                                |dd| {
                                                    let cur_id = match settings.cursor_style {
                                                        CursorStyle::Bar => "bar",
                                                        CursorStyle::Block => "block",
                                                        CursorStyle::Underline => "underline",
                                                    };
                                                    dd.child(zed_control_row(
                                                        "Cursor Style",
                                                        "Caret shape rendered in the active editor buffer.",
                                                        zed_dropdown(
                                                            "cursor-style-dd",
                                                            settings.cursor_style.label().to_string(),
                                                            cur_id.to_string(),
                                                            open_dropdown == SettingsDropdown::CursorStyle,
                                                            cursor_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::CursorStyle),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |val| {
                                                                let style = match val.as_str() {
                                                                    "block" => CursorStyle::Block,
                                                                    "underline" => CursorStyle::Underline,
                                                                    _ => CursorStyle::Bar,
                                                                };
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetCursorStyle(style),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "insert spaces soft tabs"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-insert-spaces",
                                                        "Insert Spaces",
                                                        "Insert spaces instead of a literal tab character.",
                                                        settings.insert_spaces,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleInsertSpaces,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "show line numbers gutter"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-line-numbers",
                                                        "Show Line Numbers",
                                                        "Render line numbers in the left editor gutter.",
                                                        settings.show_line_numbers,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleLineNumbers,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "highlight active line"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-active-line",
                                                        "Highlight Active Line",
                                                        "Subtly tint the line containing the caret.",
                                                        settings.highlight_active_line,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleActiveLine,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "active indent guides scope"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-indent-guides",
                                                        "Active Indent Guides",
                                                        "Draw vertical indentation rails and highlight active scope.",
                                                        settings.show_indent_guides,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleIndentGuides,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "auto close brackets pairs quotes"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-auto-brackets",
                                                        "Auto-Close Brackets",
                                                        "Automatically insert matching (), [], {}, and quotes.",
                                                        settings.auto_close_brackets,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleAutoCloseBrackets,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                        })
                                        // WINDOW & LAYOUT
                                        .when(show_group(SettingsTab::Window), |d| {
                                            d.when(
                                                matches_search(
                                                    search_query,
                                                    "header path style breadcrumbs",
                                                ),
                                                |dd| {
                                                    let path_opts = vec![
                                                        ("path".to_string(), "File Path".to_string()),
                                                        ("breadcrumbs".to_string(), "Breadcrumbs".to_string()),
                                                    ];
                                                    let cur_path_id = if settings.path_display_style == PathDisplayStyle::Path {
                                                        "path"
                                                    } else {
                                                        "breadcrumbs"
                                                    };
                                                    let cur_path_label = if settings.path_display_style == PathDisplayStyle::Path {
                                                        "File Path"
                                                    } else {
                                                        "Breadcrumbs"
                                                    };
                                                    dd.child(zed_control_row(
                                                        "Header Path Style",
                                                        "Display a compact path from the root folder or segmented breadcrumbs above editors.",
                                                        zed_dropdown(
                                                            "path-style-dd",
                                                            cur_path_label.to_string(),
                                                            cur_path_id.to_string(),
                                                            open_dropdown == SettingsDropdown::PathStyle,
                                                            path_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::PathStyle),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |val| {
                                                                let st = if val == "breadcrumbs" {
                                                                    PathDisplayStyle::Breadcrumbs
                                                                } else {
                                                                    PathDisplayStyle::Path
                                                                };
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetPathDisplayStyle(st),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "show status bar bottom"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-status-bar",
                                                        "Show Status Bar",
                                                        "Display active Git branch, cursor position, and language at bottom.",
                                                        settings.show_status_bar,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleStatusBar,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                        })
                                        // VERSION CONTROL
                                        .when(show_group(SettingsTab::Vcs), |d| {
                                            let gg_pos_opts = vec![
                                                ("page".to_string(), "Full Page".to_string()),
                                                ("bottom".to_string(), "Bottom Drawer".to_string()),
                                                ("top".to_string(), "Top Drawer".to_string()),
                                            ];
                                            let gg_pos_id = match settings.git_graph_position {
                                                GitGraphPosition::Page => "page",
                                                GitGraphPosition::Bottom => "bottom",
                                                GitGraphPosition::Top => "top",
                                            };
                                            let gg_pos_label = match settings.git_graph_position {
                                                GitGraphPosition::Page => "Full Page",
                                                GitGraphPosition::Bottom => "Bottom Drawer",
                                                GitGraphPosition::Top => "Top Drawer",
                                            };
                                            let gg_btn_opts = vec![
                                                ("bottom".to_string(), "Bottom Status Bar".to_string()),
                                                ("top".to_string(), "Top Bar".to_string()),
                                            ];
                                            let gg_btn_id = if settings.git_graph_button_position == GitGraphButtonPosition::Bottom {
                                                "bottom"
                                            } else {
                                                "top"
                                            };
                                            let gg_btn_label = if settings.git_graph_button_position == GitGraphButtonPosition::Bottom {
                                                "Bottom Status Bar"
                                            } else {
                                                "Top Bar"
                                            };
                                            d.when(
                                                matches_search(
                                                    search_query,
                                                    "git graph view full page bottom top",
                                                ),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Git Graph View",
                                                        "Open Git Graph as a full page tab or docked at bottom/top.",
                                                        zed_dropdown(
                                                            "gg-pos-dd",
                                                            gg_pos_label.to_string(),
                                                            gg_pos_id.to_string(),
                                                            open_dropdown == SettingsDropdown::GitGraphPosition,
                                                            gg_pos_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::GitGraphPosition),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |val| {
                                                                let pos = match val.as_str() {
                                                                    "bottom" => GitGraphPosition::Bottom,
                                                                    "top" => GitGraphPosition::Top,
                                                                    _ => GitGraphPosition::Page,
                                                                };
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetGitGraphPosition(pos),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(
                                                    search_query,
                                                    "git graph button bottom bar top bar",
                                                ),
                                                |dd| {
                                                    dd.child(zed_control_row(
                                                        "Git Graph Button",
                                                        "Place the Git Graph button on the bottom status bar or top bar.",
                                                        zed_dropdown(
                                                            "gg-btn-dd",
                                                            gg_btn_label.to_string(),
                                                            gg_btn_id.to_string(),
                                                            open_dropdown == SettingsDropdown::GitGraphButton,
                                                            gg_btn_opts,
                                                            cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                on_action(
                                                                    this,
                                                                    SettingsAction::ToggleDropdown(SettingsDropdown::GitGraphButton),
                                                                    window,
                                                                    cx,
                                                                );
                                                            }),
                                                            move |val| {
                                                                let pos = if val == "top" {
                                                                    GitGraphButtonPosition::Top
                                                                } else {
                                                                    GitGraphButtonPosition::Bottom
                                                                };
                                                                cx.listener(move |this, _, window, cx| {
                                                                    on_action(
                                                                        this,
                                                                        SettingsAction::SetGitGraphButtonPosition(pos),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                })
                                                            },
                                                        ),
                                                    ))
                                                },
                                            )
                                            .when(
                                                matches_search(search_query, "show git graph panel"),
                                                |dd| {
                                                    dd.child(zed_toggle_row(
                                                        "toggle-git-graph",
                                                        "Show Git Graph",
                                                        "Open or close the Zed-style Git Graph view.",
                                                        settings.show_git_graph,
                                                        cx.listener(move |this, _, window, cx| {
                                                            on_action(
                                                                this,
                                                                SettingsAction::ToggleGitGraph,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                    ))
                                                },
                                            )
                                        })
                                        // KEYMAP
                                        .when(show_group(SettingsTab::Discord), |d| {
                                            d.child(zed_control_row(
                                                "Application ID",
                                                "Discord application used for this Rich Presence activity.",
                                                div()
                                                    .id("discord-client-id")
                                                    .w(px(210.0))
                                                    .h(px(30.0))
                                                    .px(px(10.0))
                                                    .rounded(px(6.0))
                                                    .bg(gpui::rgb(0x18181b))
                                                    .border_1()
                                                    .border_color(if focused_field == SettingsFocusField::DiscordClientId {
                                                        gpui::rgb(0x52525b)
                                                    } else {
                                                        gpui::rgba(0xffffff14)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .text_size(px(12.0))
                                                    .font(gpui::font("JetBrains Mono"))
                                                    .text_color(gpui::rgb(0xe4e4e7))
                                                    .cursor_text()
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        on_action(
                                                            this,
                                                            SettingsAction::FocusField(SettingsFocusField::DiscordClientId),
                                                            window,
                                                            cx,
                                                        );
                                                    }))
                                                    .child(settings.discord_rpc_client_id.clone()),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-enabled",
                                                "Enable Discord Rich Presence",
                                                "Show what you’re working on in your Discord status.",
                                                settings.discord_rpc_enabled,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpc, window, cx);
                                                }),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-idle",
                                                "Show Getting Started while idle",
                                                "Use the Fed artwork and Getting Started activity when no file is open.",
                                                settings.discord_rpc_show_while_idle,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpcIdle, window, cx);
                                                }),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-file",
                                                "Show current file and language",
                                                "Share the active file name and its language logo.",
                                                settings.discord_rpc_show_file,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpcFile, window, cx);
                                                }),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-workspace",
                                                "Show workspace name",
                                                "Include the open project name in your activity.",
                                                settings.discord_rpc_show_workspace,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpcWorkspace, window, cx);
                                                }),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-elapsed",
                                                "Show elapsed time",
                                                "Display how long you’ve been on the current file or Getting Started screen.",
                                                settings.discord_rpc_show_elapsed,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpcElapsed, window, cx);
                                                }),
                                            ))
                                            .child(zed_toggle_row(
                                                "discord-rpc-fed-icon",
                                                "Show Fed icon while working",
                                                "Show Fed as a small icon beside the language logo.",
                                                settings.discord_rpc_show_fed_icon,
                                                cx.listener(move |this, _, window, cx| {
                                                    on_action(this, SettingsAction::ToggleDiscordRpcFedIcon, window, cx);
                                                }),
                                            ))
                                        })
                                        // KEYMAP
                                        .when(show_group(SettingsTab::Keybindings), |d| {
                                            let mono = gpui::font(settings.editor_font_family.clone());
                                            let categories = [
                                                "Files & Workspace",
                                                "Editing",
                                                "Navigation & View",
                                                "Git & Run",
                                            ];
                                            d.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(gpui::rgb(0x7c7c85))
                                                    .child("Click any shortcut to rebind it, then press your desired key combination (Esc to cancel)."),
                                            )
                                            .children(categories.into_iter().filter(|cat| {
                                                matches_search(search_query, cat)
                                                    || DEFAULT_KEYBINDINGS.iter().any(|(id, c, l, _)| {
                                                        *c == *cat
                                                            && matches_search(
                                                                search_query,
                                                                &format!("{} {}", l, settings.shortcut_for(id)),
                                                            )
                                                    })
                                            }).map(|cat| {
                                                let mono_c = mono.clone();
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                            .text_color(gpui::rgb(0x7c7c85))
                                                            .child(cat),
                                                    )
                                                    .children(DEFAULT_KEYBINDINGS.iter().filter(|(id, c, l, _)| {
                                                        *c == cat
                                                            && (matches_search(search_query, cat)
                                                                || matches_search(
                                                                    search_query,
                                                                    &format!("{} {}", l, settings.shortcut_for(id)),
                                                                ))
                                                    }).map(|(id, _, label, _)| {
                                                        let id_rec = (*id).to_string();
                                                        let id_rst = (*id).to_string();
                                                        let is_rec = recording_keybind == Some(*id);
                                                        let is_custom = settings.keymap.contains_key(*id);
                                                        let cur_keys = settings.shortcut_for(id);
                                                        div()
                                                            .py(px(5.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .child(
                                                                div()
                                                                    .text_size(px(13.0))
                                                                    .text_color(gpui::rgb(0xececee))
                                                                    .child(*label),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(6.0))
                                                                    .when(is_custom && !is_rec, |row| {
                                                                        row.child(
                                                                            div()
                                                                                .id(gpui::SharedString::from(format!("kb-reset-{}", id)))
                                                                                .px(px(6.0))
                                                                                .py(px(2.5))
                                                                                .rounded(px(4.0))
                                                                                .text_size(px(11.0))
                                                                                .text_color(gpui::rgb(0x7c7c85))
                                                                                .hover(|s| s.text_color(gpui::white()))
                                                                                .cursor_pointer()
                                                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                                                    on_action(
                                                                                        this,
                                                                                        SettingsAction::ResetKeybind(id_rst.clone()),
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                }))
                                                                                .child("Reset"),
                                                                        )
                                                                    })
                                                                    .child(
                                                                        div()
                                                                            .id(gpui::SharedString::from(format!("kb-btn-{}", id)))
                                                                            .px(px(9.0))
                                                                            .py(px(3.0))
                                                                            .rounded(px(5.0))
                                                                            .bg(if is_rec {
                                                                                gpui::rgba(0xffffff1a)
                                                                            } else {
                                                                                gpui::rgb(0x18181b)
                                                                            })
                                                                            .border_1()
                                                                            .border_color(if is_rec {
                                                                                gpui::rgba(0xffffff55)
                                                                            } else if is_custom {
                                                                                gpui::rgba(0x4ade8066)
                                                                            } else {
                                                                                gpui::rgba(0xffffff14)
                                                                            })
                                                                            .hover(|s| s.bg(gpui::rgb(0x222227)))
                                                                            .font(mono_c.clone())
                                                                            .text_size(px(11.5))
                                                                            .text_color(if is_rec {
                                                                                gpui::white().into()
                                                                            } else {
                                                                                theme.text_secondary
                                                                            })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                                cx.stop_propagation();
                                                                                on_action(
                                                                                    this,
                                                                                    SettingsAction::StartRecordKeybind(id_rec.clone()),
                                                                                    window,
                                                                                    cx,
                                                                                );
                                                                            }))
                                                                            .child(if is_rec {
                                                                                "Press keys...".to_string()
                                                                            } else {
                                                                                cur_keys
                                                                            }),
                                                                    ),
                                                            )
                                                    }))
                                            }))
                                            .child(
                                                div()
                                                    .pt(px(8.0))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.0))
                                                    .children(SHORTCUTS.iter().filter(|(cat, _)| *cat == "Git & Markdown").map(|(cat, items)| {
                                                        let mono_c = mono.clone();
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(6.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(11.0))
                                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                    .text_color(gpui::rgb(0x7c7c85))
                                                                    .child(*cat),
                                                            )
                                                            .children(items.iter().map(|(label, keys)| {
                                                                div()
                                                                    .py(px(4.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(13.0))
                                                                            .text_color(gpui::rgb(0xa1a1aa))
                                                                            .child(*label),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .px(px(8.0))
                                                                            .py(px(2.5))
                                                                            .rounded(px(5.0))
                                                                            .bg(gpui::rgb(0x18181b))
                                                                            .border_1()
                                                                            .border_color(gpui::rgba(0xffffff10))
                                                                            .font(mono_c.clone())
                                                                            .text_size(px(11.5))
                                                                            .text_color(gpui::rgb(0x7c7c85))
                                                                            .child(*keys),
                                                                    )
                                                            }))
                                                    })),
                                            )
                                        }),
                                ),
                        ),
                ),
        )
}

fn nav_item(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(if active {
            gpui::rgba(0xffffff12)
        } else {
            gpui::rgba(0x00000000)
        })
        .hover(|s| {
            if active {
                s
            } else {
                s.bg(gpui::rgba(0xffffff0a))
            }
        })
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .font_weight(if active {
            gpui::FontWeight::MEDIUM
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(if active {
            gpui::rgb(0xf4f4f5)
        } else {
            gpui::rgb(0x9ca3af)
        })
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}

fn zed_control_row(
    title: &'static str,
    subtitle: &'static str,
    control: impl IntoElement,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .max_w(px(460.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(gpui::rgb(0xececee))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(gpui::rgb(0x7c7c85))
                        .child(subtitle),
                ),
        )
        .child(div().pt(px(2.0)).flex_shrink_0().child(control))
        .into_any_element()
}

fn zed_toggle_row(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    zed_control_row(
        title,
        subtitle,
        div()
            .id(id)
            .w(px(36.0))
            .h(px(20.0))
            .rounded_full()
            .p(px(2.0))
            .bg(if enabled {
                gpui::rgb(0x15803d)
            } else {
                gpui::rgb(0x242427)
            })
            .flex()
            .items_center()
            .justify_end()
            .when(!enabled, |d| d.justify_start())
            .cursor_pointer()
            .on_click(on_click)
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded_full()
                    .bg(if enabled {
                        gpui::rgb(0xf4f4f5)
                    } else {
                        gpui::rgb(0xd4d4d8)
                    }),
            ),
    )
}

fn zed_dropdown<F, R>(
    id: &'static str,
    label: String,
    active_id: String,
    is_open: bool,
    options: Vec<(String, String)>,
    on_toggle: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_select: F,
) -> AnyElement
where
    F: Fn(String) -> R,
    R: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    div()
        .relative()
        .child(
            div()
                .id(id)
                .w(px(200.0))
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(gpui::rgb(0x18181b))
                .hover(|s| s.bg(gpui::rgb(0x202024)))
                .border_1()
                .border_color(gpui::rgba(0xffffff14))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .text_size(px(12.5))
                .text_color(gpui::rgb(0xe4e4e7))
                .cursor_pointer()
                .on_click(on_toggle)
                .child(div().truncate().child(label))
                .child(render_icon(
                    Icon::ChevronDown,
                    px(12.0),
                    gpui::rgb(0x71717a).into(),
                )),
        )
        .when(is_open, |pop| {
            pop.child(
                gpui::deferred(
                    div()
                        .id((id, 999usize))
                        .occlude()
                        .absolute()
                        .top(px(34.0))
                        .right_0()
                        .w(px(210.0))
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(gpui::rgb(0x161619))
                        .border_1()
                        .border_color(gpui::rgba(0xffffff1f))
                        .shadow_lg()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .children(options.into_iter().enumerate().map(|(oi, (opt_id, opt_label))| {
                            let is_act = active_id.eq_ignore_ascii_case(&opt_id);
                            let handler = on_select(opt_id);
                            div()
                                .id((id, oi))
                                .px(px(10.0))
                                .py(px(6.0))
                                .bg(if is_act {
                                    gpui::rgb(0x232329)
                                } else {
                                    gpui::rgb(0x161619)
                                })
                                .hover(|s| s.bg(gpui::rgb(0x27272e)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(12.5))
                                .text_color(if is_act {
                                    gpui::white().into()
                                } else {
                                    gpui::rgb(0xd4d4d8)
                                })
                                .cursor_pointer()
                                .on_click(move |ev, win, cx| handler(ev, win, cx))
                                .child(div().truncate().child(opt_label))
                                .when(is_act, |d| {
                                    d.child(render_icon(
                                        Icon::Check,
                                        px(12.0),
                                        gpui::rgb(0x4ade80).into(),
                                    ))
                                })
                        })),
                )
                .with_priority(35),
            )
        })
        .into_any_element()
}

fn zed_chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.5))
        .rounded(px(6.0))
        .bg(if active {
            gpui::rgba(0xffffff18)
        } else {
            gpui::rgb(0x1c1c1f)
        })
        .border_1()
        .border_color(if active {
            gpui::rgb(0x3f3f46)
        } else {
            gpui::rgb(0x2a2a2f)
        })
        .text_size(px(12.0))
        .text_color(if active {
            gpui::rgb(0xf4f4f5)
        } else {
            gpui::rgb(0xa1a1aa)
        })
        .hover(|s| s.bg(gpui::rgb(0x232327)).text_color(gpui::rgb(0xf4f4f5)))
        .cursor_pointer()
        .on_click(on_click)
        .child(label.into())
}

fn stepper(
    id: &'static str,
    value_label: String,
    on_dec: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_inc: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .rounded(px(6.0))
        .bg(gpui::rgb(0x1c1c1f))
        .border_1()
        .border_color(gpui::rgb(0x2a2a2f))
        .overflow_hidden()
        .child(
            div()
                .id((id, 0usize))
                .w(px(26.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(gpui::rgb(0xa1a1aa))
                .hover(|s| s.bg(gpui::rgb(0x232327)).text_color(gpui::white()))
                .cursor_pointer()
                .on_click(on_dec)
                .child("-"),
        )
        .child(
            div()
                .px(px(10.0))
                .text_size(px(12.0))
                .text_color(gpui::rgb(0xe4e4e7))
                .child(value_label),
        )
        .child(
            div()
                .id((id, 1usize))
                .w(px(26.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(gpui::rgb(0xa1a1aa))
                .hover(|s| s.bg(gpui::rgb(0x232327)).text_color(gpui::white()))
                .cursor_pointer()
                .on_click(on_inc)
                .child("+"),
        )
}
