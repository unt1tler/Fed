use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Styled, Svg, div, px, svg};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Folder,
    FolderOpen,
    FolderPlus,
    File,
    FilePlus,
    Search,
    Eye,
    Command,
    Settings,
    Refresh,
    Plus,
    Close,
    Minimize,
    Maximize,
    Restore,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    ChevronsDownUp,
    Edit,
    Trash,
    ArrowUp,
    ArrowDown,
    Check,
    Copy,
    Columns2,
    GitBranch,
    GitCommit,
    GitCompare,
    SplitBranch,
    Play,
    Terminal,
    DiffAdded,
    DiffModified,
    DiffDeleted,
}

impl Icon {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Menu => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 5h16"/><path d="M4 12h16"/><path d="M4 19h16"/></svg>"#,
            Icon::Folder => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#,
            Icon::FolderOpen => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/></svg>"#,
            Icon::FolderPlus => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#,
            Icon::File => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"#,
            Icon::FilePlus => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M9 15h6"/><path d="M12 18v-6"/></svg>"#,
            Icon::Search => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#,
            Icon::Eye => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/></svg>"#,
            Icon::Command => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#,
            Icon::Settings => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#,
            Icon::Refresh => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>"#,
            Icon::Plus => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#,
            Icon::Close => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"><path d="M3.5 3.5l9 9"/><path d="M12.5 3.5l-9 9"/></svg>"#,
            Icon::Minimize => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"><path d="M3 8h10"/></svg>"#,
            Icon::Maximize => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"><rect x="2.5" y="2.5" width="11" height="11" rx="1.2"/></svg>"#,
            Icon::Restore => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="4.5" width="9" height="9" rx="1"/><path d="M5.5 4.5V3a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-1.5"/></svg>"#,
            Icon::ChevronLeft => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>"#,
            Icon::ChevronRight => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#,
            Icon::ChevronUp => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#,
            Icon::ChevronDown => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#,
            Icon::ChevronsDownUp => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#,
            Icon::Edit => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/></svg>"#,
            Icon::Trash => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>"#,
            Icon::ArrowUp => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#,
            Icon::ArrowDown => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#,
            Icon::Check => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#,
            Icon::Copy => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#,
            Icon::Columns2 => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/></svg>"#,
            Icon::GitBranch => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 6a9 9 0 0 0-9 9V3"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/></svg>"#,
            Icon::GitCommit => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>"#,
            Icon::GitCompare => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M11 18H8a2 2 0 0 1-2-2V9"/></svg>"#,
            Icon::SplitBranch => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 3h5v5"/><path d="M16 21h5v-5"/><path d="M2 12h8.3a4 4 0 0 0 2.872-1.172L21 3"/><path d="m15 15 6 6"/></svg>"#,
            Icon::Play => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 3 20 12 6 21 6 3"/></svg>"#,
            Icon::Terminal => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#,
            Icon::DiffAdded => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"><rect x="2.25" y="2.25" width="11.5" height="11.5" rx="3" fill="currentColor" fill-opacity="0.12"/><path d="M8 5.25v5.5"/><path d="M5.25 8h5.5"/></svg>"#,
            Icon::DiffModified => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35"><rect x="2.25" y="2.25" width="11.5" height="11.5" rx="3" fill="currentColor" fill-opacity="0.12"/><circle cx="8" cy="8" r="1.65" fill="currentColor" stroke="none"/></svg>"#,
            Icon::DiffDeleted => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"><rect x="2.25" y="2.25" width="11.5" height="11.5" rx="3" fill="currentColor" fill-opacity="0.12"/><path d="M5.25 8h5.5"/></svg>"#,
        }
    }
}

pub fn render_icon(icon: Icon, size_px: Pixels, color: Hsla) -> Svg {
    svg()
        .data(icon.bytes())
        .size(size_px)
        .flex_shrink_0()
        .text_color(color)
}

pub fn render_file_icon(name: &str) -> AnyElement {
    let lower = name.to_ascii_lowercase();

    if lower.starts_with("commit:") || lower.ends_with(".diff") || lower.ends_with(".patch") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>"#,
            gpui::rgb(0xa1a1aa).into(),
        );
    }
    if lower.starts_with("tailwind.config.") || lower.starts_with("tailwind.") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 6c-2.67 0-4.33 1.33-5 4 1-1.33 2.17-1.83 3.5-1.5.76.19 1.31.74 1.91 1.35.98 1 2.12 2.15 4.59 2.15 2.67 0 4.33-1.33 5-4-1 1.33-2.17 1.83-3.5 1.5-.76-.19-1.31-.74-1.91-1.35C15.61 7.15 14.47 6 12 6zm-5 6c-2.67 0-4.33 1.33-5 4 1-1.33 2.17-1.83 3.5-1.5.76.19 1.31.74 1.91 1.35.98 1 2.12 2.15 4.59 2.15 2.67 0 4.33-1.33 5-4-1 1.33-2.17 1.83-3.5 1.5-.76-.19-1.31-.74-1.91-1.35C10.61 13.15 9.47 12 7 12z"/></svg>"#,
            gpui::rgb(0x38bdf8).into(),
        );
    }
    if lower.starts_with("vite.config.") {
        return div()
            .relative()
            .size(px(14.0))
            .flex_shrink_0()
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M22.2 4.3 12.6 21.4a.7.7 0 0 1-1.2 0L1.8 4.3a.7.7 0 0 1 .76-1.03l9.44 1.69a.7.7 0 0 0 .25 0l9.2-1.69a.7.7 0 0 1 .75 1.03z"/></svg>"#)
                    .size(px(14.0))
                    .text_color(gpui::rgb(0x646cff)),
            )
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M22.2 4.3 12.6 21.4a.7.7 0 0 1-.6.35V5.02a.7.7 0 0 0 .25-.06l9.2-1.69a.7.7 0 0 1 .75 1.03z"/></svg>"#)
                    .size(px(14.0))
                    .absolute()
                    .inset_0()
                    .text_color(gpui::rgb(0x41d1ff)),
            )
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M16.2 2.1 9.5 3.4a.4.4 0 0 0-.32.37l-.4 6.9a.4.4 0 0 0 .48.4l1.86-.42a.4.4 0 0 1 .48.46l-.54 2.7a.4.4 0 0 0 .48.45l1.15-.35a.4.4 0 0 1 .49.45l-.88 4.25c-.06.27.3.42.45.19l.1-.15 5.38-10.75a.4.4 0 0 0-.42-.56l-1.92.37a.4.4 0 0 1-.46-.49l1.25-4.32a.4.4 0 0 0-.48-.5z"/></svg>"#)
                    .size(px(14.0))
                    .absolute()
                    .inset_0()
                    .text_color(gpui::rgb(0xffd62e)),
            )
            .into_any_element();
    }
    if lower.starts_with("postcss.config.") || lower.starts_with(".postcssrc") {
        return div()
            .relative()
            .size(px(14.0))
            .flex_shrink_0()
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10.5" fill="currentColor"/></svg>"#)
                    .size(px(14.0))
                    .text_color(gpui::rgb(0xdd3a0a)),
            )
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linejoin="round"><circle cx="12" cy="12" r="7.2" stroke-width="1.35"/><polygon points="12,4.8 18.2,15.5 5.8,15.5" stroke-width="1.35"/><polygon points="12,18.4 15.3,12.7 8.7,12.7" stroke-width="1.2"/></svg>"#)
                    .size(px(14.0))
                    .absolute()
                    .inset_0()
                    .text_color(gpui::white()),
            )
            .into_any_element();
    }
    if lower.starts_with("eslint") || lower.starts_with(".eslint") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><polygon points="12 2 20.5 7 20.5 17 12 22 3.5 17 3.5 7"/><polygon points="12 7 16.5 9.6 16.5 14.4 12 17 7.5 14.4 7.5 9.6"/></svg>"#,
            gpui::rgb(0x818cf8).into(),
        );
    }
    if lower.starts_with(".prettier") || lower.starts_with("prettier.config.") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"><line x1="4" y1="6" x2="18" y2="6"/><line x1="4" y1="10" x2="14" y2="10"/><line x1="4" y1="14" x2="19" y2="14"/><line x1="4" y1="18" x2="11" y2="18"/></svg>"#,
            gpui::rgb(0xf472b6).into(),
        );
    }
    if lower == "dockerfile" || lower.starts_with("dockerfile.") || lower.starts_with("docker-compose") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M13 7h2v2h-2V7zm-3 0h2v2h-2V7zm-3 0h2v2H7V7zm3 3h2v2h-2v-2zm3 0h2v2h-2v-2zm3 0h2v2h-2v-2zm-9 0h2v2H7v-2zm-3 0h2v2H4v-2zm16.6 2.1c-.4-.3-1.3-.4-1.9-.3-.2-.9-.9-1.6-1.5-2l-.4-.3-.3.4c-.4.6-.5 1.6-.2 2.3.1.2.3.5.6.7H2.2c-.2 1.8.3 3.7 1.5 5 1.3 1.4 3.2 2.1 5.6 2.1 5.3 0 9.1-2.5 10.9-7 .7 0 2.1 0 2.8-1.4l.2-.4-.6-.1z"/></svg>"#,
            gpui::rgb(0x38bdf8).into(),
        );
    }
    if lower == ".env" || lower.starts_with(".env.") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="7.5" cy="15.5" r="4.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/></svg>"#,
            gpui::rgb(0xfacc15).into(),
        );
    }
    if lower == "package-lock.json"
        || lower == "pnpm-lock.yaml"
        || lower == "yarn.lock"
        || lower == "bun.lockb"
        || lower.ends_with(".lock")
    {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="16" height="10" x="4" y="11" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>"#,
            gpui::rgb(0x71717a).into(),
        );
    }
    if lower.ends_with(".vue") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><polygon points="2 4 12 20 22 4 17.5 4 12 13 6.5 4"/></svg>"#,
            gpui::rgb(0x4ade80).into(),
        );
    }
    if lower.ends_with(".svelte") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17.5 7.5c-.8-1.8-2.9-2.7-4.8-2L8 7.3a3.6 3.6 0 0 0-1.6 5l.8 1.5"/><path d="M6.5 16.5c.8 1.8 2.9 2.7 4.8 2l4.7-1.8a3.6 3.6 0 0 0 1.6-5l-.8-1.5"/></svg>"#,
            gpui::rgb(0xfb923c).into(),
        );
    }
    if lower.ends_with(".sql") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.66 3.58 3 8 3s8-1.34 8-3V5"/><path d="M4 12c0 1.66 3.58 3 8 3s8-1.34 8-3"/></svg>"#,
            gpui::rgb(0x38bdf8).into(),
        );
    }
    if lower.ends_with(".tsx") || lower.ends_with(".jsx") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="2.2" fill="currentColor"/><ellipse cx="12" cy="12" rx="10" ry="4.2" stroke="currentColor" stroke-width="1.6"/><ellipse cx="12" cy="12" rx="10" ry="4.2" transform="rotate(60 12 12)" stroke="currentColor" stroke-width="1.6"/><ellipse cx="12" cy="12" rx="10" ry="4.2" transform="rotate(120 12 12)" stroke="currentColor" stroke-width="1.6"/></svg>"#,
            gpui::rgb(0x38bdf8).into(),
        );
    }
    if lower.ends_with(".ts") || lower.ends_with(".mts") || lower.ends_with(".cts") {
        return div()
            .w(px(14.0))
            .h(px(14.0))
            .flex_shrink_0()
            .rounded(px(2.8))
            .bg(gpui::rgb(0x3178c6))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M13.5 11.5h-3v1.6h1.9v6h1.9v-6h1.9v-1.6h-2.7zm4.6-.1c-1.5 0-2.5.8-2.5 2 0 1.2.8 1.8 2.2 2.2.9.2 1.2.5 1.2.9s-.4.7-1.1.7c-.8 0-1.5-.3-2.1-.8l-.7 1.4c.7.5 1.6.9 2.7.9 1.7 0 2.8-.8 2.8-2.1 0-1.2-.8-1.8-2.2-2.2-.8-.2-1.2-.4-1.2-.8 0-.4.4-.6.9-.6.7 0 1.2.2 1.8.6l.6-1.3c-.6-.5-1.4-.9-2.4-.9z"/></svg>"#)
                    .size(px(14.0))
                    .text_color(gpui::white()),
            )
            .into_any_element();
    }
    if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs") {
        return div()
            .w(px(14.0))
            .h(px(14.0))
            .flex_shrink_0()
            .rounded(px(2.8))
            .bg(gpui::rgb(0xf7df1e))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .data(br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M12.6 16.5c0 1.3-.7 2.1-2.1 2.1-.9 0-1.7-.4-2.1-1.1l1.2-.8c.2.4.5.6.9.6.5 0 .7-.2.7-.9v-4.9h1.4v5zm6.1-5.1c-1.4 0-2.3.7-2.3 1.9 0 1.1.7 1.7 2 2.1.8.2 1.1.4 1.1.8 0 .4-.4.7-1 .7-.8 0-1.4-.3-1.9-.9l-1 1.1c.7.7 1.7 1.2 2.9 1.2 1.7 0 2.7-.8 2.7-2.1 0-1.2-.7-1.8-2-2.2-.8-.2-1.1-.4-1.1-.8 0-.4.3-.6.8-.6.6 0 1.1.2 1.6.6l.8-1.1c-.6-.4-1.4-.7-2.6-.7z"/></svg>"#)
                    .size(px(14.0))
                    .text_color(gpui::rgb(0x18181b)),
            )
            .into_any_element();
    }
    if lower.ends_with(".rs") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 32 32" fill="currentColor" fill-rule="evenodd"><path d="m30 12l-4-2V6h-4l-2-4l-4 2l-4-2l-2 4H6v4l-4 2l2 4l-2 4l4 2v4h4l2 4l4-2l4 2l2-4h4v-4l4-2l-2-4ZM6 16a9.9 9.9 0 0 1 .842-4H10v8H6.842A9.9 9.9 0 0 1 6 16m10 10a9.98 9.98 0 0 1-7.978-4H16v-2h-2v-2h4c.819.819.297 2.308 1.179 3.37a1.89 1.89 0 0 0 1.46.63h3.34A9.98 9.98 0 0 1 16 26m-2-12v-2h4a1 1 0 0 1 0 2Zm11.158 6H24a2.006 2.006 0 0 1-2-2a2 2 0 0 0-2-2a3 3 0 0 0 3-3q0-.08-.004-.161A3.115 3.115 0 0 0 19.83 10H8.022a9.986 9.986 0 0 1 17.136 10"/></svg>"#,
            gpui::rgb(0xfb923c).into(),
        );
    }
    if lower.ends_with(".toml") || lower == "cargo.toml" {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M7 4H4v16h3"/><path d="M17 4h3v16h-3"/><path d="M8.5 8h7"/><path d="M12 8v9"/></svg>"#,
            gpui::rgb(0xfb923c).into(),
        );
    }
    if lower.ends_with(".lock") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="16" height="10" x="4" y="11" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>"#,
            gpui::rgb(0x71717a).into(),
        );
    }
    if lower.ends_with(".json") || lower.ends_with(".jsonc") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1"/><path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1"/></svg>"#,
            gpui::rgb(0xfacc15).into(),
        );
    }
    if lower.ends_with(".css") || lower.ends_with(".scss") || lower.ends_with(".sass") {
        let color = if lower.ends_with(".css") {
            gpui::rgb(0x38bdf8).into()
        } else {
            gpui::rgb(0xf472b6).into()
        };
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 3h15l-1.4 14.8L12 20.5l-6.1-2.7L4.5 3z"/><path d="M8.5 7.5h7l-.5 4H9.5m5.5 0-.3 3.5-2.7.9-2.7-.9-.2-1.5"/></svg>"#,
            color,
        );
    }
    if lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xml") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>"#,
            gpui::rgb(0xfb923c).into(),
        );
    }
    if lower.ends_with(".md") || lower.ends_with(".mdx") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="20" height="16" rx="2.5"/><path d="M6 15V9l3 3 3-3v6"/><path d="M17 9v6m0 0-2-2m2 2 2-2"/></svg>"#,
            gpui::rgb(0x94a3b8).into(),
        );
    }
    if lower.ends_with(".py") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24"><path fill="currentColor" d="M11.9 2C8.6 2 8.8 3.4 8.8 3.4v1.5h3.2v.5H6.5S4 5.1 4 8.7s2.2 3.4 2.2 3.4h1.3v-1.7s-.1-2.2 2.2-2.2h3.8s2.1 0 2.1-2V4.1S15.9 2 11.9 2zm-1.7 1.2a.65.65 0 1 1 0 1.3.65.65 0 0 1 0-1.3zM12.1 22c3.3 0 3.1-1.4 3.1-1.4v-1.5H12v-.5h5.5s2.5.3 2.5-3.3-2.2-3.4-2.2-3.4h-1.3v1.7s.1 2.2-2.2 2.2h-3.8s-2.1 0-2.1 2v2.1S8.1 22 12.1 22zm1.7-1.2a.65.65 0 1 1 0-1.3.65.65 0 0 1 0 1.3z"/></svg>"#,
            gpui::rgb(0x38bdf8).into(),
        );
    }
    if lower.ends_with(".go") {
        return rounded_badge("GO", gpui::rgb(0x00add8).into(), gpui::rgb(0x09090b).into());
    }
    if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/></svg>"#,
            gpui::rgb(0xe879f9).into(),
        );
    }
    if lower.ends_with(".sh") || lower.ends_with(".bash") || lower.ends_with(".ps1") || lower.ends_with(".bat") || lower.ends_with(".cmd") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#,
            gpui::rgb(0x4ade80).into(),
        );
    }
    if lower == ".gitignore"
        || lower == ".gitattributes"
        || lower == ".gitmodules"
        || lower == ".gitkeep"
        || lower.starts_with(".git")
    {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M21.62 11.11 12.89 2.38a1.3 1.3 0 0 0-1.84 0L9.22 4.21l2.31 2.31a1.54 1.54 0 0 1 1.95 1.97l2.22 2.22a1.54 1.54 0 1 1-.92.9l-2.07-2.07v5.45a1.54 1.54 0 1 1-1.26-.04V9.4a1.54 1.54 0 0 1-.84-2.02L8.32 5.09 2.38 11.03a1.3 1.3 0 0 0 0 1.84l8.73 8.73a1.3 1.3 0 0 0 1.84 0l8.67-8.67a1.3 1.3 0 0 0 0-1.82z"/></svg>"#,
            gpui::rgb(0xf05032).into(),
        );
    }
    if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".svg") || lower.ends_with(".webp") {
        return svg_file_icon(
            br#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/></svg>"#,
            gpui::rgb(0xc084fc).into(),
        );
    }

    svg_file_icon(Icon::File.bytes(), gpui::rgb(0x71717a).into())
}

fn svg_file_icon(data: &'static [u8], color: Hsla) -> AnyElement {
    svg()
        .data(data)
        .size(px(14.0))
        .flex_shrink_0()
        .text_color(color)
        .into_any_element()
}

fn rounded_badge(text: &'static str, bg: Hsla, fg: Hsla) -> AnyElement {
    div()
        .w(px(14.0))
        .h(px(14.0))
        .flex_shrink_0()
        .rounded(px(3.5))
        .bg(bg)
        .text_color(fg)
        .text_size(px(8.0))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(text)
        .into_any_element()
}
