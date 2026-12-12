use crate::buffer::{SearchMatch, TextBuffer};
use crate::editor_view::{
    EditorLayoutMetrics, editor_scrollbar_rects, ensure_cursor_visible, hit_test_point,
    paint_editor, prepare_editor_paint,
};
use crate::file_tree::FileTree;
use crate::git::{self, CommitDetails, DiffLineKind, GitCommit, GitRepoSnapshot, LineBlame};
use crate::icons::{Icon, render_file_icon, render_icon};
use crate::markdown::render_markdown_preview;
use crate::settings::{
    FedSession, FedSettings, GitGraphButtonPosition, GitGraphPosition, OpenFileState,
    PathDisplayStyle, WorkspaceSession,
};
use crate::settings_modal::{
    SettingsAction, SettingsDropdown, SettingsFocusField, SettingsScope, SettingsTab,
    render_settings_modal,
};
use crate::syntax::{SyntaxHighlighter, TokenKind, floor_char_boundary};
use crate::theme::ThemePalette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Bounds, ClipboardItem, Context, FocusHandle, FontWeight, HighlightStyle, Hsla,
    Image, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, PathBuilder, Pixels, Render,
    ScrollEvent, StatefulInteractiveElement, Styled, StyledImage, StyledText,
    UniformListScrollHandle, Window, WindowControlArea, canvas, deferred, div, font, img, point,
    px, uniform_list,
};
use notify::{EventKind, RecursiveMode, Watcher};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteMode {
    None,
    QuickOpen,
    CommandPalette,
    ThemeSelector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindFocusField {
    Query,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GitTab {
    Changes,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SplitLayout {
    Right,
    Left,
    Down,
    Up,
}

impl SplitLayout {
    fn as_str(self) -> &'static str {
        match self {
            SplitLayout::Right => "right",
            SplitLayout::Left => "left",
            SplitLayout::Down => "down",
            SplitLayout::Up => "up",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "left" => SplitLayout::Left,
            "down" => SplitLayout::Down,
            "up" => SplitLayout::Up,
            _ => SplitLayout::Right,
        }
    }
}

fn is_markdown_buffer(buf: &TextBuffer) -> bool {
    let lower = buf
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or(&buf.title)
        .to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

fn unix_timestamp_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn truncate_presence_text(value: &str) -> String {
    value.chars().take(128).collect()
}

fn discord_devicon_asset(icon: &str, label: &str) -> (String, String) {
    (
        format!(
            "https://wsrv.nl/?url=cdn.jsdelivr.net/gh/devicons/devicon@latest/icons/{icon}/{icon}-original.svg&output=png&w=512&h=512&fit=contain"
        ),
        label.to_string(),
    )
}

fn discord_language_asset(path: Option<&Path>, language: &str) -> (String, String) {
    let file_name = path
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let extension = path
        .and_then(Path::extension)
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if file_name.starts_with("vite.") || file_name.starts_with("vite-") {
        return discord_devicon_asset("vite", "Vite");
    }
    if extension == "jsx" || extension == "tsx" {
        return discord_devicon_asset("react", "React");
    }
    if extension == "cjs" {
        return discord_devicon_asset("nodejs", "Node.js CommonJS");
    }

    let (icon, label) = match language.to_ascii_lowercase().as_str() {
        "javascript" => ("javascript", "JavaScript"),
        "typescript" => ("typescript", "TypeScript"),
        "rust" => ("rust", "Rust"),
        "python" => ("python", "Python"),
        "go" => ("go", "Go"),
        "c" => ("c", "C"),
        "c++" => ("cplusplus", "C++"),
        "html" => ("html5", "HTML5"),
        "css" | "scss" | "sass" => ("css3", "CSS"),
        "json" | "json with comments" => ("json", "JSON"),
        "markdown" | "mdx" => ("markdown", "Markdown"),
        _ => {
            return (
                "https://raw.githubusercontent.com/unt1tler/Fed/main/assets/fed-logo.png"
                    .to_string(),
                "Fed".to_string(),
            )
        }
    };
    discord_devicon_asset(icon, label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneFocus {
    Left,
    Right,
}

#[derive(Debug, Clone)]
enum TreePrompt {
    None,
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
}

#[derive(Clone)]
struct TreeContextMenu {
    path: PathBuf,
    is_dir: bool,
    position: gpui::Point<Pixels>,
}

#[derive(Clone)]
struct EditorContextMenu {
    pane: PaneFocus,
    position: gpui::Point<Pixels>,
}

#[derive(Clone)]
struct PreHighlightedLine {
    expanded: String,
    spans: Vec<(std::ops::Range<usize>, TokenKind)>,
}

#[derive(Clone)]
enum CommitInspectorRow {
    FileHeader(usize),
    HunkHeader {
        file_idx: usize,
        line_idx: usize,
    },
    DiffLine {
        file_idx: usize,
        line_idx: usize,
        is_first: bool,
        is_last: bool,
    },
}

#[derive(Clone)]
struct DraggedTreeEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
}

impl Render for DraggedTreeEntry {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(self.text)
            .child(if self.is_dir {
                render_icon(Icon::Folder, px(13.0), gpui::rgb(0x8e8e93).into()).into_any_element()
            } else {
                render_file_icon(&self.name).into_any_element()
            })
            .child(self.name.clone())
    }
}

#[derive(Clone, Default)]
struct InputField {
    text: String,
    cursor: usize,
    anchor: usize,
    undo_stack: Vec<(String, usize, usize)>,
    redo_stack: Vec<(String, usize, usize)>,
}

impl InputField {
    fn new(text: impl Into<String>) -> Self {
        let s = text.into();
        let len = s.chars().count();
        Self {
            text: s,
            cursor: len,
            anchor: len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 100 {
            self.undo_stack.remove(0);
        }
        self.undo_stack
            .push((self.text.clone(), self.cursor, self.anchor));
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> bool {
        let Some((prev, c, a)) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack
            .push((self.text.clone(), self.cursor, self.anchor));
        self.text = prev;
        let len = self.text.chars().count();
        self.cursor = c.min(len);
        self.anchor = a.min(len);
        true
    }

    fn redo(&mut self) -> bool {
        let Some((next, c, a)) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack
            .push((self.text.clone(), self.cursor, self.anchor));
        self.text = next;
        let len = self.text.chars().count();
        self.cursor = c.min(len);
        self.anchor = a.min(len);
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn trim(&self) -> &str {
        self.text.trim()
    }

    fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        let len = self.text.chars().count();
        self.cursor = len;
        self.anchor = len;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn set_selected(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.anchor = 0;
        self.cursor = self.text.chars().count();
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn set_stem_selected(&mut self, text: impl Into<String>, is_dir: bool) {
        let s = text.into();
        let chars_len = s.chars().count();
        let stem_end = if !is_dir {
            if let Some(dot_byte) = s.rfind('.').filter(|&i| i > 0) {
                s[..dot_byte].chars().count()
            } else {
                chars_len
            }
        } else {
            chars_len
        };
        self.text = s;
        self.anchor = 0;
        self.cursor = stem_end;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn sel_range(&self) -> (usize, usize) {
        let len = self.text.chars().count();
        let a = self.anchor.min(len);
        let c = self.cursor.min(len);
        if a <= c { (a, c) } else { (c, a) }
    }

    fn has_selection(&self) -> bool {
        let (a, b) = self.sel_range();
        a != b
    }

    fn byte_at(s: &str, ch_idx: usize) -> usize {
        s.char_indices()
            .nth(ch_idx)
            .map(|(b, _)| b)
            .unwrap_or(s.len())
    }

    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.sel_range();
        if a == b {
            return false;
        }
        let sb = Self::byte_at(&self.text, a);
        let eb = Self::byte_at(&self.text, b);
        self.text.replace_range(sb..eb, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn handle_key(&mut self, ks: &gpui::Keystroke, cx: &gpui::App) -> (bool, bool) {
        let key = ks.key.as_str();
        let sec = ks.modifiers.secondary(cx);
        let shift = ks.modifiers.shift;
        let len = self.text.chars().count();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.min(len);

        if sec {
            match key {
                "a" => {
                    self.anchor = 0;
                    self.cursor = len;
                    return (false, true);
                }
                "c" => {
                    let (a, b) = self.sel_range();
                    let slice = if a != b {
                        &self.text[Self::byte_at(&self.text, a)..Self::byte_at(&self.text, b)]
                    } else {
                        &self.text
                    };
                    if !slice.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(slice.to_string()));
                    }
                    return (false, true);
                }
                "x" => {
                    let (a, b) = self.sel_range();
                    let slice = if a != b {
                        self.text[Self::byte_at(&self.text, a)..Self::byte_at(&self.text, b)]
                            .to_string()
                    } else {
                        String::new()
                    };
                    if !slice.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(slice));
                        self.push_undo();
                        self.delete_selection();
                        return (true, true);
                    }
                    return (false, true);
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(raw) = item.text()
                    {
                        let clean = raw.replace(['\r', '\n'], "");
                        self.push_undo();
                        self.delete_selection();
                        let b = Self::byte_at(&self.text, self.cursor);
                        self.text.insert_str(b, &clean);
                        self.cursor += clean.chars().count();
                        self.anchor = self.cursor;
                        return (true, true);
                    }
                    return (false, true);
                }
                "z" | "Z" if !shift => {
                    let changed = self.undo();
                    return (changed, true);
                }
                "z" | "Z" if shift => {
                    let changed = self.redo();
                    return (changed, true);
                }
                "y" | "Y" => {
                    let changed = self.redo();
                    return (changed, true);
                }
                "backspace" => {
                    if self.has_selection() {
                        self.push_undo();
                        self.delete_selection();
                        return (true, true);
                    }
                    if self.cursor > 0 {
                        self.push_undo();
                        let end_b = Self::byte_at(&self.text, self.cursor);
                        let prefix: Vec<char> = self.text[..end_b].chars().collect();
                        let mut cut = prefix.len();
                        while cut > 0 && prefix[cut - 1].is_whitespace() {
                            cut -= 1;
                        }
                        while cut > 0 && !prefix[cut - 1].is_whitespace() {
                            cut -= 1;
                        }
                        let start_b = Self::byte_at(&self.text, cut);
                        self.text.replace_range(start_b..end_b, "");
                        self.cursor = cut;
                        self.anchor = cut;
                        return (true, true);
                    }
                    return (false, true);
                }
                "delete" => {
                    if self.has_selection() {
                        self.push_undo();
                        self.delete_selection();
                        return (true, true);
                    }
                    if self.cursor < len {
                        self.push_undo();
                        let start_b = Self::byte_at(&self.text, self.cursor);
                        let chars: Vec<char> = self.text.chars().collect();
                        let mut end_c = self.cursor;
                        while end_c < chars.len() && chars[end_c].is_whitespace() {
                            end_c += 1;
                        }
                        while end_c < chars.len() && !chars[end_c].is_whitespace() {
                            end_c += 1;
                        }
                        let end_b = Self::byte_at(&self.text, end_c);
                        self.text.replace_range(start_b..end_b, "");
                        return (true, true);
                    }
                    return (false, true);
                }
                _ => return (false, false),
            }
        }

        match key {
            "left" => {
                if !shift && self.has_selection() {
                    let (a, _) = self.sel_range();
                    self.cursor = a;
                    self.anchor = a;
                } else {
                    self.cursor = self.cursor.saturating_sub(1);
                    if !shift {
                        self.anchor = self.cursor;
                    }
                }
                (false, true)
            }
            "right" => {
                if !shift && self.has_selection() {
                    let (_, b) = self.sel_range();
                    self.cursor = b;
                    self.anchor = b;
                } else {
                    self.cursor = (self.cursor + 1).min(len);
                    if !shift {
                        self.anchor = self.cursor;
                    }
                }
                (false, true)
            }
            "home" => {
                self.cursor = 0;
                if !shift {
                    self.anchor = 0;
                }
                (false, true)
            }
            "end" => {
                self.cursor = len;
                if !shift {
                    self.anchor = len;
                }
                (false, true)
            }
            "backspace" => {
                if self.has_selection() {
                    self.push_undo();
                    self.delete_selection();
                    return (true, true);
                }
                if self.cursor > 0 {
                    self.push_undo();
                    let end_b = Self::byte_at(&self.text, self.cursor);
                    let start_b = Self::byte_at(&self.text, self.cursor - 1);
                    self.text.replace_range(start_b..end_b, "");
                    self.cursor -= 1;
                    self.anchor = self.cursor;
                    return (true, true);
                }
                (false, false)
            }
            "delete" => {
                if self.has_selection() {
                    self.push_undo();
                    self.delete_selection();
                    return (true, true);
                }
                if self.cursor < len {
                    self.push_undo();
                    let start_b = Self::byte_at(&self.text, self.cursor);
                    let end_b = Self::byte_at(&self.text, self.cursor + 1);
                    self.text.replace_range(start_b..end_b, "");
                    return (true, true);
                }
                (false, false)
            }
            _ => {
                if let Some(ch) = typed_text_from_keystroke(ks) {
                    self.push_undo();
                    self.delete_selection();
                    let b = Self::byte_at(&self.text, self.cursor);
                    self.text.insert_str(b, &ch);
                    self.cursor += ch.chars().count();
                    self.anchor = self.cursor;
                    return (true, true);
                }
                (false, false)
            }
        }
    }
}

struct FindState {
    open: bool,
    show_replace: bool,
    query: InputField,
    replacement: InputField,
    case_sensitive: bool,
    focused_field: FindFocusField,
    matches: Vec<SearchMatch>,
    active_match: Option<usize>,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            open: false,
            show_replace: false,
            query: InputField::default(),
            replacement: InputField::default(),
            case_sensitive: false,
            focused_field: FindFocusField::Query,
            matches: Vec::new(),
            active_match: None,
        }
    }
}

#[derive(Clone)]
struct CommandItem {
    id: &'static str,
    title: &'static str,
    shortcut: &'static str,
}

const COMMANDS: &[CommandItem] = &[
    CommandItem { id: "new_file", title: "File: New Untitled File", shortcut: "Ctrl+N" },
    CommandItem { id: "open_file", title: "File: Open File...", shortcut: "Ctrl+O" },
    CommandItem { id: "open_folder", title: "File: Open Folder...", shortcut: "Ctrl+Shift+O" },
    CommandItem { id: "save_file", title: "File: Save", shortcut: "Ctrl+S" },
    CommandItem { id: "save_as", title: "File: Save As...", shortcut: "Ctrl+Shift+S" },
    CommandItem { id: "close_tab", title: "File: Close Active Tab", shortcut: "Ctrl+W" },
    CommandItem { id: "toggle_sidebar", title: "View: Toggle Explorer Sidebar", shortcut: "Ctrl+B" },
    CommandItem { id: "toggle_split", title: "View: Toggle Split Editor", shortcut: "Ctrl+\\" },
    CommandItem { id: "toggle_git", title: "Git: Toggle Changes & History Drawer", shortcut: "Ctrl+G" },
    CommandItem { id: "toggle_terminal", title: "View: Toggle Output Drawer", shortcut: "Ctrl+`" },
    CommandItem { id: "run_active_file", title: "Run: Execute Active File", shortcut: "F5" },
    CommandItem { id: "toggle_status_bar", title: "View: Toggle Status Bar", shortcut: "" },
    CommandItem { id: "quick_open", title: "Go: Quick Open File...", shortcut: "Ctrl+P" },
    CommandItem { id: "find", title: "Edit: Find in File", shortcut: "Ctrl+F" },
    CommandItem { id: "replace", title: "Edit: Find and Replace", shortcut: "Ctrl+H" },
    CommandItem { id: "toggle_comment", title: "Edit: Toggle Line Comment", shortcut: "Ctrl+/" },
    CommandItem { id: "format_document", title: "Edit: Format Document", shortcut: "Alt+Shift+F" },
    CommandItem { id: "expand_selection", title: "Selection: Expand Selection (AST)", shortcut: "Alt+Shift+Up" },
    CommandItem { id: "shrink_selection", title: "Selection: Shrink Selection (AST)", shortcut: "Alt+Shift+Down" },
    CommandItem { id: "open_settings", title: "Preferences: Open Settings", shortcut: "Ctrl+," },
    CommandItem { id: "open_settings_json", title: "Preferences: Edit settings.json", shortcut: "" },
    CommandItem { id: "zoom_in", title: "View: Increase Editor Font Size", shortcut: "Ctrl+=" },
    CommandItem { id: "zoom_out", title: "View: Decrease Editor Font Size", shortcut: "Ctrl+-" },
    CommandItem { id: "theme_minimal", title: "Theme: Minimal Dark (Default)", shortcut: "" },
    CommandItem { id: "theme_carbon", title: "Theme: Carbon", shortcut: "" },
    CommandItem { id: "theme_noir", title: "Theme: Pitch Noir", shortcut: "" },
    CommandItem { id: "theme_gruvbox", title: "Theme: Gruvbox Dark", shortcut: "" },
];

#[derive(Clone, Copy, Debug)]
pub enum WorkspaceEvent {
    CloseEmbedded,
    SessionChanged,
    DismissParentMenus,
}

impl gpui::EventEmitter<WorkspaceEvent> for FedWorkspace {}

pub struct FedWorkspace {
    settings: FedSettings,
    theme: ThemePalette,
    buffers: Vec<TextBuffer>,
    active_tab: Option<usize>,
    split_open: bool,
    split_layout: SplitLayout,
    split_menu: Option<gpui::Point<Pixels>>,
    split_workspace_menu: Option<gpui::Point<Pixels>>,
    embedded: bool,
    workspace_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    secondary_workspace: Option<gpui::Entity<FedWorkspace>>,
    _secondary_subscription: Option<gpui::Subscription>,
    secondary_workspace_layout: SplitLayout,
    workspace_split_ratio: f32,
    resizing_workspace_split: bool,
    hovering_workspace_split_resizer: bool,
    workspace_split_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    left_preview: bool,
    right_preview: bool,
    preview_hover_pane: Option<PaneFocus>,
    right_tab: Option<usize>,
    focused_pane: PaneFocus,
    next_buffer_id: usize,
    file_tree: FileTree,
    focus_handle: FocusHandle,
    did_initial_focus: bool,
    editor_focused: bool,
    editor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    right_editor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging_selection: bool,
    dragging_tab: Option<(PaneFocus, usize, gpui::Point<Pixels>, bool)>,
    drag_tab_cursor_pos: gpui::Point<Pixels>,
    drag_tab_hover_index: Option<usize>,
    dragging_scrollbar: Option<PaneFocus>,
    hovered_scrollbar: Option<PaneFocus>,
    scrollbar_drag_grab_offset: f32,
    resizing_sidebar: bool,
    resizing_header: bool,
    hovering_sidebar_resizer: bool,
    hovering_header_resizer: bool,
    resizing_git_graph: bool,
    git_graph_resize_start_y: f32,
    git_graph_resize_start_h: f32,
    git_graph_search: InputField,
    git_graph_search_focused: bool,
    git_graph_case_sensitive: bool,
    git_graph_active: bool,
    git_graph_selected_hash: Option<String>,
    git_graph_selected_details: Option<CommitDetails>,
    tree_scroll_handle: UniformListScrollHandle,
    tree_hovered: bool,
    tree_hover_seq: u64,
    tree_scrollbar_visible: bool,
    dragging_tree_scrollbar: bool,
    tree_scrollbar_grab_offset: f32,
    sidebar_search: InputField,
    sidebar_search_focused: bool,
    sidebar_menu_open: bool,
    palette_mode: PaletteMode,
    palette_query: InputField,
    palette_selected_idx: usize,
    theme_selector_original: Option<String>,
    cursor_blink_on: bool,
    find: FindState,
    settings_open: bool,
    settings_scope: SettingsScope,
    settings_tab: SettingsTab,
    settings_focus: SettingsFocusField,
    theme_dropdown_open: SettingsDropdown,
    recording_keybind: Option<String>,
    settings_search: InputField,
    editor_font_draft: InputField,
    ui_font_draft: InputField,
    discord_client_id_draft: InputField,
    discord_presence_key: String,
    discord_presence_started_at: u64,
    tree_prompt: TreePrompt,
    tree_prompt_text: InputField,
    tree_context_menu: Option<TreeContextMenu>,
    editor_context_menu: Option<EditorContextMenu>,
    git_drawer_open: bool,
    git_tab: GitTab,
    git_snapshot: GitRepoSnapshot,
    git_commit_msg: String,
    git_commit_cursor: usize,
    git_commit_sel_all: bool,
    git_commit_focused: bool,
    git_commit_amend: bool,
    git_commit_signoff: bool,
    git_commit_skip_hooks: bool,
    git_commit_menu_open: bool,
    git_fetch_menu_open: bool,
    git_branch_menu_open: bool,
    pending_git_chord: bool,
    terminal_open: bool,
    terminal_running: bool,
    terminal_lines: Vec<(String, bool)>,
    inline_blame_cache: HashMap<(PathBuf, usize), Option<LineBlame>>,
    last_blame_key: Option<(PathBuf, usize)>,
    blame_hit_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    blame_popover_open: bool,
    blame_hover_hit: bool,
    hovering_blame_popover: bool,
    hide_blame_while_typing: bool,
    inspected_commit: Option<CommitDetails>,
    commit_raw_view: bool,
    collapsed_commit_files: HashSet<usize>,
    cached_commit_files: Vec<Vec<PreHighlightedLine>>,
    commit_rows: Vec<CommitInspectorRow>,
    commit_scroll_handle: UniformListScrollHandle,
    avatar_cache: HashMap<String, Option<Arc<Image>>>,
    status_message: Option<String>,
    toast_seq: u64,
    _settings_watcher: Option<notify::RecommendedWatcher>,
}

impl FedWorkspace {
    pub fn new(initial_path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut settings = FedSettings::load_or_create();
        settings.show_git_graph = false;
        let theme = ThemePalette::from_settings(&settings);
        let focus_handle = cx.focus_handle();

        let editor_font_draft = InputField::new(settings.editor_font_family.clone());
        let ui_font_draft = InputField::new(settings.ui_font_family.clone());
        let discord_client_id_draft = InputField::new(settings.discord_rpc_client_id.clone());
        let respect_gitignore = settings.respect_gitignore;

        let mut workspace = Self {
            settings,
            theme,
            buffers: Vec::new(),
            active_tab: None,
            split_open: false,
            split_layout: SplitLayout::Right,
            split_menu: None,
            split_workspace_menu: None,
            embedded: false,
            workspace_bounds: Rc::new(Cell::new(None)),
            secondary_workspace: None,
            _secondary_subscription: None,
            secondary_workspace_layout: SplitLayout::Right,
            workspace_split_ratio: 0.5,
            resizing_workspace_split: false,
            hovering_workspace_split_resizer: false,
            workspace_split_bounds: Rc::new(Cell::new(None)),
            left_preview: false,
            right_preview: false,
            preview_hover_pane: None,
            right_tab: None,
            focused_pane: PaneFocus::Left,
            next_buffer_id: 1,
            file_tree: FileTree::new(respect_gitignore),
            focus_handle,
            did_initial_focus: false,
            editor_focused: true,
            editor_bounds: Rc::new(Cell::new(None)),
            right_editor_bounds: Rc::new(Cell::new(None)),
            dragging_selection: false,
            dragging_tab: None,
            drag_tab_cursor_pos: gpui::Point::default(),
            drag_tab_hover_index: None,
            dragging_scrollbar: None,
            hovered_scrollbar: None,
            scrollbar_drag_grab_offset: 0.0,
            resizing_sidebar: false,
            resizing_header: false,
            hovering_sidebar_resizer: false,
            hovering_header_resizer: false,
            resizing_git_graph: false,
            git_graph_resize_start_y: 0.0,
            git_graph_resize_start_h: 210.0,
            git_graph_search: InputField::default(),
            git_graph_search_focused: false,
            git_graph_case_sensitive: false,
            git_graph_active: false,
            git_graph_selected_hash: None,
            git_graph_selected_details: None,
            tree_scroll_handle: UniformListScrollHandle::new(),
            tree_hovered: false,
            tree_hover_seq: 0,
            tree_scrollbar_visible: false,
            dragging_tree_scrollbar: false,
            tree_scrollbar_grab_offset: 0.0,
            sidebar_search: InputField::default(),
            sidebar_search_focused: false,
            sidebar_menu_open: false,
            palette_mode: PaletteMode::None,
            palette_query: InputField::default(),
            palette_selected_idx: 0,
            theme_selector_original: None,
            cursor_blink_on: true,
            find: FindState::default(),
            settings_open: false,
            settings_scope: SettingsScope::User,
            settings_tab: SettingsTab::General,
            settings_focus: SettingsFocusField::None,
            theme_dropdown_open: SettingsDropdown::None,
            recording_keybind: None,
            settings_search: InputField::default(),
            editor_font_draft,
            ui_font_draft,
            discord_client_id_draft,
            discord_presence_key: String::new(),
            discord_presence_started_at: unix_timestamp_now(),
            tree_prompt: TreePrompt::None,
            tree_prompt_text: InputField::default(),
            tree_context_menu: None,
            editor_context_menu: None,
            git_drawer_open: false,
            git_tab: GitTab::Changes,
            git_snapshot: GitRepoSnapshot::default(),
            git_commit_msg: String::new(),
            git_commit_cursor: 0,
            git_commit_sel_all: false,
            git_commit_focused: false,
            git_commit_amend: false,
            git_commit_signoff: false,
            git_commit_skip_hooks: false,
            git_commit_menu_open: false,
            git_fetch_menu_open: false,
            git_branch_menu_open: false,
            pending_git_chord: false,
            terminal_open: false,
            terminal_running: false,
            terminal_lines: Vec::new(),
            inline_blame_cache: HashMap::new(),
            last_blame_key: None,
            blame_hit_bounds: Rc::new(Cell::new(None)),
            blame_popover_open: false,
            blame_hover_hit: false,
            hovering_blame_popover: false,
            hide_blame_while_typing: false,
            inspected_commit: None,
            commit_raw_view: false,
            collapsed_commit_files: HashSet::new(),
            cached_commit_files: Vec::new(),
            commit_rows: Vec::new(),
            commit_scroll_handle: UniformListScrollHandle::new(),
            avatar_cache: HashMap::new(),
            status_message: None,
            toast_seq: 0,
            _settings_watcher: None,
        };

        workspace.start_settings_watcher(cx);
        workspace.start_cursor_blink(cx);
        workspace.start_discord_presence_updates(cx);

        if let Some(p) = initial_path {
            if p.is_dir() {
                workspace.open_folder_path(p, window, cx);
            } else if p.is_file() {
                if let Some(parent) = p.parent() {
                    workspace.open_folder_path(parent.to_path_buf(), window, cx);
                }
                workspace.open_file_path(p, window, cx);
                if let Some(b) = workspace.active_buffer_mut() {
                    b.is_preview = false;
                }
            }
        } else if let Some(session) = FedSession::load() {
            workspace.restore_workspace_session(session.primary, window, cx);
            workspace.secondary_workspace_layout = SplitLayout::from_str(&session.secondary_layout);
            workspace.workspace_split_ratio = session.workspace_split_ratio.clamp(0.2, 0.8);
            if let Some(sec) = session.secondary
                && (sec
                    .root
                    .as_deref()
                    .is_some_and(|r| std::path::Path::new(r).is_dir())
                    || !sec.open_files.is_empty())
            {
                let sec_ws = cx.new(|cx| FedWorkspace::new_from_session(sec, window, cx));
                let sub = cx.subscribe(&sec_ws, |this, _, ev: &WorkspaceEvent, cx| match ev {
                    WorkspaceEvent::CloseEmbedded => {
                        this.secondary_workspace = None;
                        this._secondary_subscription = None;
                        this.save_session(cx);
                        cx.notify();
                    }
                    WorkspaceEvent::SessionChanged => {
                        this.save_session(cx);
                    }
                    WorkspaceEvent::DismissParentMenus => {
                        this.close_all_menus();
                        cx.notify();
                    }
                });
                workspace.secondary_workspace = Some(sec_ws);
                workspace._secondary_subscription = Some(sub);
            }
        } else if let Some(last) = workspace.settings.last_workspace.clone() {
            let path = PathBuf::from(last);
            if path.is_dir() {
                workspace.open_folder_path(path, window, cx);
            }
        }

        workspace
    }

    pub fn new_embedded(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut ws = Self::new(Some(path), window, cx);
        ws.embedded = true;
        ws.did_initial_focus = true;
        ws.editor_focused = false;
        ws
    }

    pub fn new_from_session(
        session: WorkspaceSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut ws = Self::new(
            Some(PathBuf::from(
                session.root.as_deref().unwrap_or("."),
            )),
            window,
            cx,
        );
        ws.embedded = true;
        ws.did_initial_focus = true;
        ws.editor_focused = false;
        ws.restore_workspace_session(session, window, cx);
        ws
    }

    fn capture_workspace_session(&self) -> WorkspaceSession {
        let open_files: Vec<String> = self
            .buffers
            .iter()
            .filter_map(|b| b.path.as_ref().map(|p| p.display().to_string()))
            .collect();
        let file_states: Vec<OpenFileState> = self
            .buffers
            .iter()
            .filter_map(|b| {
                b.path.as_ref().map(|p| OpenFileState {
                    path: p.display().to_string(),
                    cursor: b.cursor.head,
                    scroll_top_line: b.scroll_top_line,
                })
            })
            .collect();
        let active_file = self
            .active_tab
            .and_then(|i| self.buffers.get(i))
            .and_then(|b| b.path.as_ref())
            .map(|p| p.display().to_string());
        let right_file = self
            .right_tab
            .and_then(|i| self.buffers.get(i))
            .and_then(|b| b.path.as_ref())
            .map(|p| p.display().to_string());
        WorkspaceSession {
            root: self.file_tree.root.as_ref().map(|p| p.display().to_string()),
            open_files,
            active_file,
            split_open: self.split_open,
            split_layout: self.split_layout.as_str().to_string(),
            right_file,
            expanded_dirs: self.file_tree.expanded_paths(),
            show_sidebar: Some(self.settings.show_sidebar),
            sidebar_width: Some(self.settings.sidebar_width),
            file_states,
        }
    }

    fn restore_workspace_session(
        &mut self,
        session: WorkspaceSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(root_str) = session.root {
            let root = PathBuf::from(root_str);
            if root.is_dir() {
                self.open_folder_path(root, window, cx);
                if !session.expanded_dirs.is_empty() {
                    self.file_tree.restore_expanded(&session.expanded_dirs);
                }
            }
        }
        if let Some(show_sb) = session.show_sidebar {
            self.settings.show_sidebar = show_sb;
        }
        if let Some(sb_w) = session.sidebar_width {
            self.settings.sidebar_width = sb_w.clamp(160.0, 520.0);
        }
        for file_str in session.open_files {
            let p = PathBuf::from(file_str);
            if p.is_file() {
                self.open_file_path(p, window, cx);
                if let Some(idx) = self.active_tab
                    && let Some(b) = self.buffers.get_mut(idx)
                {
                    b.is_preview = false;
                }
            }
        }
        for st in session.file_states {
            let st_p = fs::canonicalize(&st.path).unwrap_or_else(|_| PathBuf::from(&st.path));
            if let Some(buf) = self.buffers.iter_mut().find(|b| b.path.as_ref() == Some(&st_p)) {
                let max_c = buf.len_chars();
                buf.cursor = crate::buffer::Cursor::at(st.cursor.min(max_c));
                buf.scroll_top_line = st.scroll_top_line.max(0.0);
            }
        }
        if let Some(active_str) = session.active_file {
            let active_p = fs::canonicalize(&active_str).unwrap_or_else(|_| PathBuf::from(active_str));
            if let Some(idx) = self.buffers.iter().position(|b| b.path.as_ref() == Some(&active_p)) {
                self.active_tab = Some(idx);
            }
        }
        self.split_open = session.split_open;
        self.split_layout = SplitLayout::from_str(&session.split_layout);
        if let Some(right_str) = session.right_file {
            let right_p = fs::canonicalize(&right_str).unwrap_or_else(|_| PathBuf::from(right_str));
            if let Some(idx) = self.buffers.iter().position(|b| b.path.as_ref() == Some(&right_p)) {
                self.right_tab = Some(idx);
            }
        }
        self.sync_window_title(window);
    }

    fn save_session(&self, cx: &mut Context<Self>) {
        if self.embedded {
            cx.emit(WorkspaceEvent::SessionChanged);
            return;
        }
        let session = FedSession {
            primary: self.capture_workspace_session(),
            secondary: self
                .secondary_workspace
                .as_ref()
                .map(|e| e.read(cx).capture_workspace_session()),
            secondary_layout: self.secondary_workspace_layout.as_str().to_string(),
            workspace_split_ratio: self.workspace_split_ratio,
        };
        let _ = session.save();
    }

    fn start_cursor_blink(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(530))
                    .await;
                let alive = this.update(cx, |ws, cx| {
                    if ws.sidebar_search_focused
                        || ws.palette_mode != PaletteMode::None
                        || ws.git_commit_focused
                        || ws.settings_focus != SettingsFocusField::None
                    {
                        ws.cursor_blink_on = !ws.cursor_blink_on;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_discord_presence_updates(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(5))
                    .await;
                if this
                    .update(cx, |ws, _| ws.publish_discord_presence())
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn publish_discord_presence(&mut self) {
        if self.embedded {
            return;
        }
        let client_id = self.settings.discord_rpc_client_id.trim().to_string();
        if !self.settings.discord_rpc_enabled || client_id.is_empty() {
            crate::discord_rpc::set_activity(None);
            return;
        }

        let get_started = self.buffers.is_empty()
            && self.inspected_commit.is_none()
            && !self.git_graph_active;
        if get_started && !self.settings.discord_rpc_show_while_idle {
            crate::discord_rpc::set_activity(None);
            return;
        }

        let active = self.active_buffer().map(|buffer| {
            (
                buffer.title.clone(),
                buffer.path.as_ref().map(|p| p.display().to_string()),
                buffer.highlighter.language_name().to_string(),
                buffer.path.clone(),
            )
        });
        let workspace = if self.file_tree.root.is_some() {
            self.file_tree.root_name.clone()
        } else {
            "Fed".to_string()
        };
        let activity_key = if get_started {
            format!("getting-started:{workspace}")
        } else if let Some((title, path, _, _)) = &active {
            path.clone().unwrap_or_else(|| format!("untitled:{title}"))
        } else {
            format!("fed:{workspace}")
        };
        if self.discord_presence_key != activity_key {
            self.discord_presence_key = activity_key;
            self.discord_presence_started_at = unix_timestamp_now();
        }

        let details = if get_started {
            "Getting Started".to_string()
        } else if self.settings.discord_rpc_show_file {
            active
                .as_ref()
                .map(|(title, _, _, _)| format!("Editing {title}"))
                .unwrap_or_else(|| "Using Fed".to_string())
        } else {
            "Coding in Fed".to_string()
        };
        let state = if self.settings.discord_rpc_show_workspace {
            workspace
        } else if let Some((_, _, language, _)) = &active {
            language.clone()
        } else {
            "Fed code editor".to_string()
        };
        let (large_image, large_text) = if get_started {
            (
                "https://raw.githubusercontent.com/unt1tler/Fed/main/assets/fed-logo.png".to_string(),
                "Fed".to_string(),
            )
        } else if self.settings.discord_rpc_show_file {
            active
                .as_ref()
                .map(|(_, _, language, path)| discord_language_asset(path.as_deref(), language))
                .unwrap_or_else(|| ("fed".to_string(), "Fed".to_string()))
        } else {
            (
                "https://raw.githubusercontent.com/unt1tler/Fed/main/assets/fed-logo.png".to_string(),
                "Fed".to_string(),
            )
        };

        let fed_logo = "https://raw.githubusercontent.com/unt1tler/Fed/main/assets/fed-logo.png";
        crate::discord_rpc::set_activity(Some(crate::discord_rpc::Activity {
            client_id,
            details: truncate_presence_text(&details),
            state: truncate_presence_text(&state),
            large_image,
            large_text,
            small_image: (!get_started && self.settings.discord_rpc_show_fed_icon)
                .then(|| fed_logo.to_string()),
            small_text: (!get_started && self.settings.discord_rpc_show_fed_icon)
                .then(|| "Fed".to_string()),
            start_timestamp: self
                .settings
                .discord_rpc_show_elapsed
                .then_some(self.discord_presence_started_at),
        }));
    }

    fn start_settings_watcher(&mut self, cx: &mut Context<Self>) {
        let config_path = FedSettings::config_path();
        let Some(watch_dir) = config_path.parent().map(|p| p.to_path_buf()) else {
            return;
        };
        let _ = fs::create_dir_all(&watch_dir);

        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let target_name = config_path.file_name().map(|n| n.to_os_string());

        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res
                && matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
            {
                let matches_settings = event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == target_name.as_deref());
                if matches_settings {
                    let _ = tx.send(());
                }
            }
        });

        if let Ok(mut w) = watcher
            && w.watch(&watch_dir, RecursiveMode::NonRecursive).is_ok()
        {
            self._settings_watcher = Some(w);
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(250))
                        .await;
                    let mut changed = false;
                    while rx.try_recv().is_ok() {
                        changed = true;
                    }
                    if changed {
                        let res = this.update(cx, |ws, cx| {
                            if let Ok(raw) = fs::read_to_string(FedSettings::config_path())
                                && let Ok(parsed) = FedSettings::from_json_str(&raw)
                                && parsed != ws.settings
                            {
                                ws.apply_loaded_settings(parsed, cx);
                            }
                        });
                        if res.is_err() {
                            break;
                        }
                    }
                }
            })
            .detach();
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.status_message = Some(msg.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2200))
                .await;
            let _ = this.update(cx, |ws, cx| {
                if ws.toast_seq == seq {
                    ws.status_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn ensure_avatars_loaded(&mut self, authors: Vec<(String, String)>, cx: &mut Context<Self>) {
        let mut to_fetch = Vec::new();
        let mut seen = HashSet::new();
        for (email, author) in authors {
            let clean_email = email.trim_matches(|c| c == '<' || c == '>').to_string();
            let key = git::avatar_cache_key(&clean_email, &author);
            if !self.avatar_cache.contains_key(&key) && seen.insert(key.clone()) {
                self.avatar_cache.insert(key.clone(), None);
                to_fetch.push((key, clean_email, author));
            }
        }
        if to_fetch.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    to_fetch
                        .into_iter()
                        .filter_map(|(key, email, author)| {
                            git::fetch_author_avatar(&email, &author).map(|img| (key, img))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            if results.is_empty() {
                return;
            }
            let _ = this.update(cx, |ws, cx| {
                for (key, img) in results {
                    ws.avatar_cache.insert(key, Some(img));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_git_async(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.file_tree.root.clone() else {
            self.git_snapshot = GitRepoSnapshot::default();
            return;
        };
        self.inline_blame_cache.clear();
        self.last_blame_key = None;
        cx.spawn(async move |this, cx| {
            let snap = cx
                .background_executor()
                .spawn(async move { git::load_snapshot(&root) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                let authors: Vec<(String, String)> = snap
                    .history
                    .iter()
                    .map(|c| (c.email.clone(), c.author.clone()))
                    .collect();
                ws.git_snapshot = snap;
                ws.ensure_avatars_loaded(authors, cx);
                ws.request_inline_blame(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn checkout_git_branch(&mut self, branch: String, cx: &mut Context<Self>) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        if self.git_snapshot.branch == branch {
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { git::checkout_branch(&root, &branch) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(()) => {
                        ws.file_tree.refresh();
                        ws.refresh_git_async(cx);
                    }
                    Err(e) => {
                        ws.show_toast(format!("Checkout failed: {}", e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn fetch_git_async(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { git::fetch_origin(&root) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(msg) => {
                        ws.show_toast(msg, cx);
                        ws.refresh_git_async(cx);
                    }
                    Err(e) => {
                        ws.show_toast(format!("Fetch failed: {}", e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn request_inline_blame(&mut self, cx: &mut Context<Self>) {
        if !self.git_snapshot.is_repo {
            return;
        }
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        let Some(buf) = self.active_buffer() else {
            return;
        };
        let Some(path) = buf.path.clone() else {
            return;
        };
        let (line_0, _) = buf.cursor_line_col();
        let key = (path.clone(), line_0);
        if self.last_blame_key.as_ref() == Some(&key) || self.inline_blame_cache.contains_key(&key) {
            return;
        }
        self.last_blame_key = Some(key.clone());
        cx.spawn(async move |this, cx| {
            let blame = cx
                .background_executor()
                .spawn(async move { git::blame_line(&root, &path, line_0 + 1) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                if let Some(ref b) = blame {
                    ws.ensure_avatars_loaded(vec![(b.email.clone(), b.author.clone())], cx);
                }
                ws.inline_blame_cache.insert(key, blame);
                cx.notify();
            });
        })
        .detach();
    }

    fn active_inline_blame(&self) -> Option<&LineBlame> {
        if self.hide_blame_while_typing {
            return None;
        }
        let idx = self.current_tab_index()?;
        let buf = self.buffers.get(idx)?;
        let path = buf.path.as_ref()?;
        let (line_0, _) = buf.cursor_line_col();
        self.inline_blame_cache.get(&(path.clone(), line_0))?.as_ref()
    }

    fn inline_blame_text_for(&self, tab_idx: usize) -> Option<String> {
        if self.hide_blame_while_typing {
            return None;
        }
        let buf = self.buffers.get(tab_idx)?;
        let path = buf.path.as_ref()?;
        let (line_0, _) = buf.cursor_line_col();
        let entry = self.inline_blame_cache.get(&(path.clone(), line_0))?;
        let blame = entry.as_ref()?;
        if blame.relative.is_empty() {
            Some(blame.author.clone())
        } else {
            Some(format!("{}, {}", blame.author, blame.relative))
        }
    }

    fn run_active_file(&mut self, cx: &mut Context<Self>) {
        self.terminal_open = true;
        if self.terminal_running {
            return;
        }
        let Some(buf) = self.active_buffer() else {
            self.terminal_lines.push(("No active file to execute.".to_string(), true));
            cx.notify();
            return;
        };
        let file_title = buf.title.clone();
        let file_path = buf.path.clone();
        let work_dir = file_path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .or_else(|| self.file_tree.root.clone())
            .unwrap_or_else(|| PathBuf::from("."));
        let root_dir = self.file_tree.root.clone().unwrap_or_else(|| work_dir.clone());

        let (prog, args, cmd_label, run_dir): (String, Vec<String>, String, PathBuf) =
            if let Some(ref p) = file_path {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let p_str = p.display().to_string();
                match ext.as_str() {
                    "rs" => (
                        "cargo".to_string(),
                        vec!["check".to_string(), "--message-format=short".to_string()],
                        "cargo check --message-format=short".to_string(),
                        root_dir,
                    ),
                    "py" => (
                        "python".to_string(),
                        vec![p_str.clone()],
                        format!("python {}", file_title),
                        work_dir,
                    ),
                    "js" | "mjs" => (
                        "node".to_string(),
                        vec![p_str.clone()],
                        format!("node {}", file_title),
                        work_dir,
                    ),
                    "ts" | "tsx" => (
                        "cmd".to_string(),
                        vec!["/C".to_string(), "npx".to_string(), "tsx".to_string(), p_str],
                        format!("npx tsx {}", file_title),
                        root_dir,
                    ),
                    "go" => (
                        "go".to_string(),
                        vec!["run".to_string(), p_str],
                        format!("go run {}", file_title),
                        work_dir,
                    ),
                    "ps1" => (
                        "powershell".to_string(),
                        vec!["-ExecutionPolicy".to_string(), "Bypass".to_string(), "-File".to_string(), p_str],
                        format!("powershell {}", file_title),
                        work_dir,
                    ),
                    _ => {
                        let line_cnt = buf.line_count();
                        let lang = buf.highlighter.language_name().to_string();
                        self.terminal_lines.push((
                            format!("[fed] {} ({}, {} lines)", file_title, lang, line_cnt),
                            false,
                        ));
                        cx.notify();
                        return;
                    }
                }
            } else {
                self.terminal_lines.push((
                    format!("[fed] Save '{}' to disk before running.", file_title),
                    true,
                ));
                cx.notify();
                return;
            };

        self.terminal_running = true;
        self.terminal_lines.push((format!("$ {}", cmd_label), false));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let output_lines = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = Command::new(&prog);
                    cmd.current_dir(&run_dir).args(&args);
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        const CREATE_NO_WINDOW: u32 = 0x08000000;
                        cmd.creation_flags(CREATE_NO_WINDOW);
                    }
                    let mut lines = Vec::new();
                    match cmd.output() {
                        Ok(out) => {
                            for l in String::from_utf8_lossy(&out.stdout).lines() {
                                lines.push((l.to_string(), false));
                            }
                            for l in String::from_utf8_lossy(&out.stderr).lines() {
                                lines.push((l.to_string(), !out.status.success()));
                            }
                            if out.status.success() {
                                lines.push((format!("[exited cleanly: {}]", out.status), false));
                            } else {
                                lines.push((format!("[failed: {}]", out.status), true));
                            }
                        }
                        Err(e) => {
                            lines.push((format!("Failed to launch {}: {}", prog, e), true));
                        }
                    }
                    lines
                })
                .await;

            let _ = this.update(cx, |ws, cx| {
                ws.terminal_running = false;
                ws.terminal_lines.extend(output_lines);
                if ws.terminal_lines.len() > 250 {
                    let excess = ws.terminal_lines.len() - 250;
                    ws.terminal_lines.drain(0..excess);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_loaded_settings(&mut self, new_settings: FedSettings, cx: &mut Context<Self>) {
        let gitignore_changed = self.settings.respect_gitignore != new_settings.respect_gitignore;
        self.settings = new_settings;
        self.theme = ThemePalette::from_settings(&self.settings);
        self.editor_font_draft
            .set_text(self.settings.editor_font_family.clone());
        self.ui_font_draft
            .set_text(self.settings.ui_font_family.clone());
        self.discord_client_id_draft
            .set_text(self.settings.discord_rpc_client_id.clone());
        if gitignore_changed {
            self.file_tree.respect_gitignore = self.settings.respect_gitignore;
            self.file_tree.refresh();
        }
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings.sanitize();
        self.theme = ThemePalette::from_settings(&self.settings);
        let save_res = if self.settings_scope == SettingsScope::Workspace
            && let Some(root) = self.file_tree.root.as_ref()
        {
            self.settings.save_workspace(root)
        } else {
            self.settings.save()
        };
        if let Err(err) = save_res {
            self.show_toast(format!("Failed to save settings: {}", err), cx);
        }
        cx.notify();
    }

    fn has_right_pane(&self) -> bool {
        self.split_open
    }

    fn current_tab_index(&self) -> Option<usize> {
        match (self.has_right_pane(), self.focused_pane) {
            (true, PaneFocus::Right) => self.right_tab.or(self.active_tab),
            _ => self.active_tab,
        }
    }

    fn active_buffer(&self) -> Option<&TextBuffer> {
        self.current_tab_index().and_then(|idx| self.buffers.get(idx))
    }

    fn active_buffer_mut(&mut self) -> Option<&mut TextBuffer> {
        self.current_tab_index()
            .and_then(|idx| self.buffers.get_mut(idx))
    }

    fn sync_window_title(&self, window: &mut Window) {
        if self.embedded {
            return;
        }
        let title = match (self.active_buffer(), self.file_tree.root.as_ref()) {
            (Some(buf), Some(_)) => format!("{} - {} - Fed", buf.title, self.file_tree.root_name),
            (Some(buf), None) => format!("{} - Fed", buf.title),
            (None, Some(_)) => format!("{} - Fed", self.file_tree.root_name),
            (None, None) => "Fed".to_string(),
        };
        window.set_window_title(&title);
    }

    fn new_untitled_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inspected_commit = None;
        self.git_graph_active = false;
        self.editor_focused = true;
        let id = self.next_buffer_id;
        self.next_buffer_id += 1;
        self.buffers.push(TextBuffer::new_untitled(id));
        let idx = self.buffers.len() - 1;
        if self.has_right_pane() && self.focused_pane == PaneFocus::Right {
            self.right_tab = Some(idx);
        } else {
            self.active_tab = Some(idx);
        }
        self.sync_window_title(window);
        self.refresh_find_matches();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn open_file_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.inspected_commit = None;
        self.git_graph_active = false;
        self.editor_focused = true;
        self.hide_blame_while_typing = false;
        let canonical = fs::canonicalize(&path).unwrap_or(path);
        if let Some(existing_idx) = self.buffers.iter().position(|b| {
            b.path
                .as_ref()
                .is_some_and(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == canonical)
        }) {
            if self.has_right_pane() && self.focused_pane == PaneFocus::Right {
                self.right_tab = Some(existing_idx);
            } else {
                self.active_tab = Some(existing_idx);
            }
            self.sync_window_title(window);
            self.refresh_find_matches();
            self.save_session(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }

        let id = self.next_buffer_id;
        self.next_buffer_id += 1;
        match TextBuffer::from_file(id, canonical.clone()) {
            Ok(buf) => {
                let idx = if let Some(prev_idx) =
                    self.buffers.iter().position(|b| b.is_preview && !b.dirty)
                {
                    self.buffers[prev_idx] = buf;
                    prev_idx
                } else {
                    self.buffers.push(buf);
                    self.buffers.len() - 1
                };
                if self.has_right_pane() && self.focused_pane == PaneFocus::Right {
                    self.right_tab = Some(idx);
                } else {
                    self.active_tab = Some(idx);
                }
                self.sync_window_title(window);
                self.refresh_find_matches();
                self.request_inline_blame(cx);
                self.save_session(cx);
            }
            Err(err) => {
                self.show_toast(format!("Could not open file: {}", err), cx);
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn open_folder_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let canonical = fs::canonicalize(&path).unwrap_or(path);
        if let Some(ws_settings) = FedSettings::load_workspace(&canonical) {
            self.settings = ws_settings;
            self.theme = ThemePalette::from_settings(&self.settings);
            self.editor_font_draft
                .set_text(self.settings.editor_font_family.clone());
            self.ui_font_draft
                .set_text(self.settings.ui_font_family.clone());
        }
        self.file_tree
            .set_root(canonical.clone(), self.settings.respect_gitignore);
        self.settings.show_sidebar = true;
        if !self.embedded {
            self.settings.last_workspace = Some(canonical.display().to_string());
            let _ = self.settings.save();
        }
        self.sync_window_title(window);
        self.refresh_git_async(cx);
        self.save_session(cx);
        cx.notify();
    }

    fn open_commit_diff_tab(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_commit_diff_at_file(hash, None, window, cx);
    }

    fn open_commit_diff_at_file(
        &mut self,
        hash: String,
        target_file: Option<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        let short = hash.clone();
        let tab_size = self.settings.tab_size.max(1);
        cx.spawn(async move |this, cx| {
            let (details, cached_files) = cx
                .background_executor()
                .spawn(async move {
                    let details = git::load_commit_details(&root, &short);
                    let cached = precompute_commit_highlights(&details, tab_size);
                    (details, cached)
                })
                .await;
            let _ = this.update(cx, |ws, cx| {
                ws.ensure_avatars_loaded(
                    vec![(details.email.clone(), details.author.clone())],
                    cx,
                );
                ws.commit_raw_view = false;
                ws.collapsed_commit_files.clear();
                ws.cached_commit_files = cached_files;
                ws.inspected_commit = Some(details);
                ws.rebuild_commit_rows();
                let mut scroll_row = 0usize;
                if let (Some(tf), Some(commit)) = (target_file.as_ref(), ws.inspected_commit.as_ref()) {
                    let norm_tf = tf.replace('\\', "/");
                    if let Some(row_idx) = ws.commit_rows.iter().position(|r| {
                        matches!(r, CommitInspectorRow::FileHeader(fi) if commit.files.get(*fi).is_some_and(|f| f.path.replace('\\', "/") == norm_tf))
                    }) {
                        scroll_row = row_idx;
                    }
                }
                ws.commit_scroll_handle
                    .scroll_to_item(scroll_row, gpui::ScrollStrategy::Top);
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_commit_rows(&mut self) {
        self.commit_rows.clear();
        let Some(commit) = &self.inspected_commit else {
            return;
        };
        for (fi, f) in commit.files.iter().enumerate() {
            self.commit_rows.push(CommitInspectorRow::FileHeader(fi));
            if self.collapsed_commit_files.contains(&fi) {
                continue;
            }
            let total = f.lines.len();
            for li in 0..total {
                if f.lines[li].kind == DiffLineKind::HunkHeader {
                    self.commit_rows.push(CommitInspectorRow::HunkHeader {
                        file_idx: fi,
                        line_idx: li,
                    });
                } else {
                    let prev_kind = if li > 0 { Some(f.lines[li - 1].kind) } else { None };
                    let next_kind = if li + 1 < total { Some(f.lines[li + 1].kind) } else { None };
                    let kind = f.lines[li].kind;
                    self.commit_rows.push(CommitInspectorRow::DiffLine {
                        file_idx: fi,
                        line_idx: li,
                        is_first: prev_kind != Some(kind),
                        is_last: next_kind != Some(kind),
                    });
                }
            }
        }
    }

    fn pick_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self.file_tree.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(dir) = start_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_file()
                })
                .await;
            if let Some(path) = picked {
                let _ = this.update_in(cx, |ws, window, cx| {
                    ws.open_file_path(path, window, cx);
                });
            }
        })
        .detach();
    }

    fn pick_open_split_workspace(
        &mut self,
        layout: SplitLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start_dir = self.file_tree.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(dir) = start_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_folder()
                })
                .await;
            if let Some(path) = picked {
                let _ = this.update_in(cx, |ws, window, cx| {
                    let canonical = fs::canonicalize(&path).unwrap_or(path);
                    let sec_ws = cx.new(|cx| FedWorkspace::new_embedded(canonical, window, cx));
                    let sub = cx.subscribe(&sec_ws, |this, _, ev: &WorkspaceEvent, cx| match ev {
                        WorkspaceEvent::CloseEmbedded => {
                            this.secondary_workspace = None;
                            this._secondary_subscription = None;
                            this.save_session(cx);
                            cx.notify();
                        }
                        WorkspaceEvent::SessionChanged => {
                            this.save_session(cx);
                        }
                        WorkspaceEvent::DismissParentMenus => {
                            this.close_all_menus();
                            cx.notify();
                        }
                    });
                    ws.secondary_workspace = Some(sec_ws);
                    ws._secondary_subscription = Some(sub);
                    ws.secondary_workspace_layout = layout;
                    ws.save_session(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn pick_open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self.file_tree.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(dir) = start_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_folder()
                })
                .await;
            if let Some(path) = picked {
                let _ = this.update_in(cx, |ws, window, cx| {
                    ws.open_folder_path(path, window, cx);
                });
            }
        })
        .detach();
    }

    fn save_active_file(&mut self, save_as: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.current_tab_index() else {
            return;
        };
        let needs_path = save_as || self.buffers[idx].path.is_none();
        if needs_path {
            let buffer_id = self.buffers[idx].id;
            let start_dir = self.file_tree.root.clone();
            cx.spawn_in(window, async move |this, cx| {
                let picked = cx
                    .background_executor()
                    .spawn(async move {
                        let mut dialog = rfd::FileDialog::new();
                        if let Some(dir) = start_dir {
                            dialog = dialog.set_directory(dir);
                        }
                        dialog.save_file()
                    })
                    .await;
                if let Some(chosen) = picked {
                    let _ = this.update_in(cx, |ws, window, cx| {
                        if let Some(pos) = ws.buffers.iter().position(|b| b.id == buffer_id) {
                            ws.buffers[pos].set_path(chosen);
                            ws.finish_save_buffer(pos, window, cx);
                        }
                    });
                }
            })
            .detach();
            return;
        }
        self.finish_save_buffer(idx, window, cx);
    }

    fn format_buffer_by_index(&mut self, idx: usize, show_feedback: bool, cx: &mut Context<Self>) {
        let Some(buf) = self.buffers.get(idx) else {
            return;
        };
        let path = buf.path.clone();
        let current = buf.rope.to_string();
        match crate::formatter::format_document(path.as_deref(), &current, self.settings.tab_size) {
            Ok(Some(formatted)) => {
                if formatted != current {
                    self.buffers[idx].replace_entire_text_formatted(formatted);
                }
                if show_feedback {
                    self.show_toast("Formatted document", cx);
                }
            }
            Ok(None) => {
                if show_feedback {
                    self.show_toast("No formatter available for this file", cx);
                }
            }
            Err(err) => {
                self.show_toast(format!("Format failed: {}", err), cx);
            }
        }
    }

    fn format_active_buffer(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.current_tab_index() {
            self.format_buffer_by_index(idx, true, cx);
        }
    }

    fn finish_save_buffer(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.format_on_save {
            self.format_buffer_by_index(idx, false, cx);
        }
        let trim = self.settings.trim_trailing_whitespace_on_save;
        match self.buffers[idx].save(trim) {
            Ok(()) => {
                let saved_path = self.buffers[idx].path.clone();
                if saved_path.as_ref() == Some(&FedSettings::config_path())
                    && let Ok(parsed) =
                        FedSettings::from_json_str(&self.buffers[idx].rope.to_string())
                {
                    self.apply_loaded_settings(parsed, cx);
                    self.show_toast("Reloaded settings.json", cx);
                }
                self.file_tree.refresh();
                self.refresh_git_async(cx);
                self.sync_window_title(window);
            }
            Err(err) => {
                self.show_toast(format!("Save failed: {}", err), cx);
            }
        }
        cx.notify();
    }

    fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.buffers.len() {
            return;
        }
        self.buffers.remove(idx);
        if self.buffers.is_empty() {
            self.active_tab = None;
            self.right_tab = None;
            self.split_open = false;
        } else {
            if let Some(active) = self.active_tab {
                if active >= self.buffers.len() {
                    self.active_tab = Some(self.buffers.len() - 1);
                } else if idx < active {
                    self.active_tab = Some(active - 1);
                }
            }
            if let Some(right) = self.right_tab {
                if right >= self.buffers.len() {
                    self.right_tab = Some(self.buffers.len() - 1);
                } else if idx < right {
                    self.right_tab = Some(right - 1);
                }
            }
        }
        self.sync_window_title(window);
        self.refresh_find_matches();
        self.save_session(cx);
        cx.notify();
    }

    fn reorder_tab(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if from >= self.buffers.len() || to >= self.buffers.len() || from == to {
            return;
        }
        let active_id = self.active_tab.and_then(|i| self.buffers.get(i).map(|b| b.id));
        let right_id = self.right_tab.and_then(|i| self.buffers.get(i).map(|b| b.id));
        let item = self.buffers.remove(from);
        self.buffers.insert(to, item);
        if let Some(id) = active_id {
            self.active_tab = self.buffers.iter().position(|b| b.id == id);
        }
        if let Some(id) = right_id {
            self.right_tab = self.buffers.iter().position(|b| b.id == id);
        }
        self.sync_window_title(window);
        cx.notify();
    }

    fn cycle_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffers.is_empty() {
            return;
        }
        let len = self.buffers.len();
        let cur = self.active_tab.unwrap_or(0);
        let next = if forward {
            (cur + 1) % len
        } else {
            (cur + len - 1) % len
        };
        self.active_tab = Some(next);
        self.sync_window_title(window);
        self.refresh_find_matches();
        cx.notify();
    }

    fn move_tree_entry(
        &mut self,
        src: &Path,
        dst_dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if src == dst_dir || dst_dir.starts_with(src) || src.parent() == Some(dst_dir) {
            return;
        }
        let Some(name) = src.file_name() else {
            return;
        };
        let target = dst_dir.join(name);
        if target.exists() {
            self.show_toast("Move failed: item already exists in target folder", cx);
            return;
        }
        if let Err(err) = fs::rename(src, &target) {
            self.show_toast(format!("Move failed: {}", err), cx);
            return;
        }
        for buf in &mut self.buffers {
            if let Some(bp) = buf.path.clone() {
                if bp == src {
                    buf.set_path(target.clone());
                } else if let Ok(rel) = bp.strip_prefix(src) {
                    buf.set_path(target.join(rel));
                }
            }
        }
        self.file_tree.expand_dir(dst_dir);
        self.file_tree.refresh();
        self.refresh_git_async(cx);
        self.sync_window_title(window);
        cx.notify();
    }

    fn duplicate_tree_path(&mut self, path: &Path, is_dir: bool, cx: &mut Context<Self>) {
        let Some(parent) = path.parent() else {
            return;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("copy")
            .to_string();
        let ext = if !is_dir {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{}", e))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut candidate = parent.join(format!("{} copy{}", stem, ext));
        let mut n = 2usize;
        while candidate.exists() {
            candidate = parent.join(format!("{} copy {}{}", stem, n, ext));
            n += 1;
        }
        let res = if is_dir {
            copy_dir_recursive(path, &candidate)
        } else {
            fs::copy(path, &candidate).map(|_| ())
        };
        match res {
            Ok(()) => {
                self.file_tree.refresh();
                cx.notify();
            }
            Err(err) => {
                self.show_toast(format!("Duplicate failed: {}", err), cx);
            }
        }
    }

    fn delete_tree_path(
        &mut self,
        path: &Path,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let res = if is_dir {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match res {
            Ok(()) => {
                let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                let to_close: Vec<usize> = self
                    .buffers
                    .iter()
                    .enumerate()
                    .filter_map(|(i, b)| {
                        b.path.as_ref().and_then(|p| {
                            if p == path || p == &canonical || p.starts_with(path) {
                                Some(i)
                            } else {
                                None
                            }
                        })
                    })
                    .collect();
                for i in to_close.into_iter().rev() {
                    self.close_tab(i, window, cx);
                }
                self.file_tree.refresh();
                self.refresh_git_async(cx);
                self.show_toast(
                    format!(
                        "Deleted {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(format!("Delete failed: {}", err), cx);
            }
        }
        cx.notify();
    }

    fn ensure_cursor_in_view(&mut self, window: &Window) {
        let bounds_opt = match (self.has_right_pane(), self.focused_pane) {
            (true, PaneFocus::Right) => self.right_editor_bounds.get(),
            _ => self.editor_bounds.get(),
        };
        let Some(bounds) = bounds_opt else {
            return;
        };
        let settings = self.settings.clone();
        if let Some(buf) = self.active_buffer_mut() {
            ensure_cursor_visible(buf, bounds, &settings, window);
        }
    }

    fn refresh_find_matches(&mut self) {
        if !self.find.open || self.find.query.is_empty() {
            self.find.matches.clear();
            self.find.active_match = None;
            return;
        }
        let Some(buf) = self.active_buffer() else {
            self.find.matches.clear();
            self.find.active_match = None;
            return;
        };
        let matches = buf.find_matches(self.find.query.as_str(), self.find.case_sensitive);
        let cursor_pos = buf.cursor.head;
        let active = if matches.is_empty() {
            None
        } else {
            Some(matches.iter().position(|m| m.start >= cursor_pos).unwrap_or(0))
        };
        self.find.matches = matches;
        self.find.active_match = active;
    }

    fn jump_to_find_match(&mut self, forward: bool, window: &Window) {
        if self.find.matches.is_empty() {
            return;
        }
        let len = self.find.matches.len();
        let next_idx = match self.find.active_match {
            Some(i) if forward => (i + 1) % len,
            Some(i) => (i + len - 1) % len,
            None => 0,
        };
        self.find.active_match = Some(next_idx);
        let Some(m) = self.find.matches.get(next_idx).copied() else {
            return;
        };
        if let Some(buf) = self.active_buffer_mut() {
            buf.cursor = crate::buffer::Cursor {
                anchor: m.start,
                head: m.end,
                preferred_col: None,
            };
        }
        self.ensure_cursor_in_view(window);
    }

    fn replace_current_match(&mut self, window: &Window) {
        let Some(idx) = self.find.active_match else {
            return;
        };
        let Some(m) = self.find.matches.get(idx).copied() else {
            return;
        };
        let replacement = self.find.replacement.as_str().to_string();
        if let Some(buf) = self.active_buffer_mut() {
            buf.replace_range(m.start, m.end, &replacement);
        }
        self.refresh_find_matches();
        self.ensure_cursor_in_view(window);
    }

    fn replace_all_matches(&mut self, cx: &mut Context<Self>) {
        let query = self.find.query.as_str().to_string();
        let replacement = self.find.replacement.as_str().to_string();
        let cs = self.find.case_sensitive;
        if let Some(buf) = self.active_buffer_mut() {
            let count = buf.replace_all(&query, &replacement, cs);
            self.show_toast(format!("Replaced {} occurrence(s)", count), cx);
        }
        self.refresh_find_matches();
    }

    fn open_settings_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = if self.settings_scope == SettingsScope::Workspace
            && let Some(root) = self.file_tree.root.as_ref()
        {
            let _ = self.settings.save_workspace(root);
            FedSettings::workspace_config_path(root)
        } else {
            let _ = self.settings.save();
            FedSettings::config_path()
        };
        self.settings_open = false;
        self.settings_focus = SettingsFocusField::None;
        self.open_file_path(path, window, cx);
    }

    fn toggle_split(&mut self, cx: &mut Context<Self>) {
        self.split_menu = None;
        self.split_open = !self.split_open;
        if self.split_open {
            if self.right_tab.is_none() {
                self.right_tab = self.active_tab;
            }
            self.focused_pane = PaneFocus::Right;
        } else {
            self.focused_pane = PaneFocus::Left;
        }
        self.save_session(cx);
        cx.notify();
    }

    fn open_split_with(&mut self, layout: SplitLayout, cx: &mut Context<Self>) {
        self.split_menu = None;
        self.split_open = true;
        self.split_layout = layout;
        if self.right_tab.is_none() {
            self.right_tab = self.active_tab;
        }
        self.focused_pane = PaneFocus::Right;
        self.save_session(cx);
        cx.notify();
    }

    fn run_keymap_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "command_palette" => {
                self.settings_open = false;
                self.palette_mode = if self.palette_mode == PaletteMode::CommandPalette {
                    PaletteMode::None
                } else {
                    PaletteMode::CommandPalette
                };
                self.palette_query.clear();
                self.palette_selected_idx = 0;
                cx.notify();
            }
            "search_sidebar" => {
                self.settings.show_sidebar = true;
                self.sidebar_search_focused = true;
                self.cursor_blink_on = true;
                self.editor_focused = false;
                cx.notify();
            }
            "open_settings" => {
                self.settings_open = !self.settings_open;
                self.settings_focus = SettingsFocusField::None;
                self.recording_keybind = None;
                self.palette_mode = PaletteMode::None;
                cx.notify();
            }
            _ => self.execute_command(id, window, cx),
        }
    }

    fn execute_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_mode = PaletteMode::None;
        match id {
            "new_file" => self.new_untitled_tab(window, cx),
            "open_file" => self.pick_open_file(window, cx),
            "open_folder" => self.pick_open_folder(window, cx),
            "save_file" => self.save_active_file(false, window, cx),
            "save_as" => self.save_active_file(true, window, cx),
            "close_tab" => {
                if let Some(i) = self.current_tab_index() {
                    self.close_tab(i, window, cx);
                }
            }
            "toggle_sidebar" => {
                self.settings.show_sidebar = !self.settings.show_sidebar;
                self.save_settings(cx);
            }
            "toggle_split" => self.toggle_split(cx),
            "toggle_git" => {
                self.git_drawer_open = !self.git_drawer_open;
                if self.git_drawer_open {
                    self.refresh_git_async(cx);
                }
            }
            "toggle_terminal" => {
                self.terminal_open = !self.terminal_open;
            }
            "run_active_file" => {
                self.run_active_file(cx);
            }
            "toggle_status_bar" => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.save_settings(cx);
            }
            "quick_open" => {
                self.palette_mode = PaletteMode::QuickOpen;
                self.palette_query.clear();
                self.palette_selected_idx = 0;
            }
            "find" => self.open_find(false),
            "replace" => self.open_find(true),
            "toggle_comment" => {
                if let Some(buf) = self.active_buffer_mut() {
                    buf.toggle_line_comment();
                }
            }
            "format_document" => {
                self.format_active_buffer(cx);
                self.ensure_cursor_in_view(window);
            }
            "expand_selection" => {
                if let Some(buf) = self.active_buffer_mut()
                    && buf.expand_selection()
                {
                    self.ensure_cursor_in_view(window);
                }
            }
            "shrink_selection" => {
                if let Some(buf) = self.active_buffer_mut()
                    && buf.shrink_selection()
                {
                    self.ensure_cursor_in_view(window);
                }
            }
            "open_settings" => {
                self.settings_open = true;
                self.settings_focus = SettingsFocusField::None;
            }
            "open_settings_json" => self.open_settings_json(window, cx),
            "zoom_in" => {
                self.settings.editor_font_size += 1.0;
                self.save_settings(cx);
            }
            "zoom_out" => {
                self.settings.editor_font_size -= 1.0;
                self.save_settings(cx);
            }
            "theme_minimal" => {
                self.settings.theme = "minimal-dark".to_string();
                self.save_settings(cx);
            }
            "theme_carbon" => {
                self.settings.theme = "carbon".to_string();
                self.save_settings(cx);
            }
            "theme_noir" => {
                self.settings.theme = "noir".to_string();
                self.save_settings(cx);
            }
            "theme_gruvbox" => {
                self.settings.theme = "gruvbox".to_string();
                self.save_settings(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn open_find(&mut self, with_replace: bool) {
        self.find.open = true;
        self.find.show_replace = with_replace;
        self.find.focused_field = FindFocusField::Query;
        self.editor_focused = false;
        if let Some(sel) = self.active_buffer().and_then(|b| b.selected_text())
            && !sel.contains('\n')
            && !sel.is_empty()
        {
            self.find.query.set_selected(sel);
        } else {
            let cur = self.find.query.as_str().to_string();
            if !cur.is_empty() {
                self.find.query.set_selected(cur);
            }
        }
        self.refresh_find_matches();
    }

    fn filtered_commands(&self) -> Vec<&'static CommandItem> {
        let q = self.palette_query.trim().to_lowercase();
        if q.is_empty() {
            return COMMANDS.iter().collect();
        }
        COMMANDS
            .iter()
            .filter(|c| c.title.to_lowercase().contains(&q))
            .collect()
    }

    fn filtered_themes(&self) -> Vec<(String, String)> {
        let q = self.palette_query.trim().to_lowercase();
        let all = crate::theme::list_available_themes();
        if q.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|(id, label)| {
                label.to_lowercase().contains(&q) || id.to_lowercase().contains(&q)
            })
            .collect()
    }

    fn preview_theme_id(&mut self, id: &str) {
        self.settings.theme = id.to_string();
        self.theme = ThemePalette::from_settings(&self.settings);
    }

    fn open_theme_selector(&mut self, cx: &mut Context<Self>) {
        self.close_all_menus();
        self.theme_selector_original = Some(self.settings.theme.clone());
        self.palette_mode = PaletteMode::ThemeSelector;
        self.palette_query.clear();
        self.cursor_blink_on = true;
        let themes = self.filtered_themes();
        self.palette_selected_idx = themes
            .iter()
            .position(|(id, _)| id.eq_ignore_ascii_case(&self.settings.theme))
            .unwrap_or(0);
        cx.notify();
    }

    fn cancel_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_mode == PaletteMode::ThemeSelector
            && let Some(orig) = self.theme_selector_original.take()
        {
            self.preview_theme_id(&orig);
        }
        self.palette_mode = PaletteMode::None;
        self.editor_focused = true;
        cx.notify();
    }

    fn handle_settings_action(
        &mut self,
        action: SettingsAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            SettingsAction::Close => {
                self.settings_open = false;
                self.settings_focus = SettingsFocusField::None;
                self.theme_dropdown_open = SettingsDropdown::None;
                self.recording_keybind = None;
                self.settings_search.clear();
                window.focus(&self.focus_handle, cx);
            }
            SettingsAction::SetScope(scope) => {
                self.settings_scope = scope;
                self.settings_focus = SettingsFocusField::None;
                match scope {
                    SettingsScope::User => {
                        self.settings = FedSettings::load_or_create();
                    }
                    SettingsScope::Workspace => {
                        if let Some(root) = self.file_tree.root.as_ref()
                            && let Some(ws_loaded) = FedSettings::load_workspace(root)
                        {
                            self.settings = ws_loaded;
                        }
                    }
                }
                self.settings.sanitize();
                self.theme = ThemePalette::from_settings(&self.settings);
                self.editor_font_draft
                    .set_text(self.settings.editor_font_family.clone());
                self.ui_font_draft
                    .set_text(self.settings.ui_font_family.clone());
                self.discord_client_id_draft
                    .set_text(self.settings.discord_rpc_client_id.clone());
                cx.notify();
                return;
            }
            SettingsAction::SetTab(tab) => {
                self.settings_tab = tab;
                self.settings_focus = SettingsFocusField::None;
                self.theme_dropdown_open = SettingsDropdown::None;
                self.recording_keybind = None;
                self.settings_search.clear();
                cx.notify();
                return;
            }
            SettingsAction::OpenSettingsJson => {
                self.open_settings_json(window, cx);
                return;
            }
            SettingsAction::ToggleDropdown(dd) => {
                self.theme_dropdown_open = if self.theme_dropdown_open == dd {
                    SettingsDropdown::None
                } else {
                    dd
                };
                cx.notify();
                return;
            }
            SettingsAction::ImportTheme => {
                self.theme_dropdown_open = SettingsDropdown::None;
                cx.spawn_in(window, async move |this, cx| {
                    let picked = cx
                        .background_executor()
                        .spawn(async move {
                            rfd::FileDialog::new()
                                .add_filter("Theme (CSS / JSON)", &["css", "json"])
                                .pick_file()
                        })
                        .await;
                    if let Some(src_path) = picked {
                        let themes_dir = crate::theme::custom_themes_dir();
                        let _ = fs::create_dir_all(&themes_dir);
                        if let Some(fname) = src_path.file_name() {
                            let dest = themes_dir.join(fname);
                            if fs::copy(&src_path, &dest).is_ok() {
                                let id = format!("custom:{}", fname.to_string_lossy());
                                let _ = this.update_in(cx, |ws, _w, cx| {
                                    ws.settings.theme = id;
                                    ws.save_settings(cx);
                                    ws.show_toast(
                                        format!("Imported theme {}", fname.to_string_lossy()),
                                        cx,
                                    );
                                });
                            }
                        }
                    }
                })
                .detach();
                return;
            }
            SettingsAction::ExportTheme => {
                self.theme_dropdown_open = SettingsDropdown::None;
                let css = crate::theme::export_theme_css(&self.theme, &self.settings.theme);
                cx.spawn_in(window, async move |this, cx| {
                    let picked = cx
                        .background_executor()
                        .spawn(async move {
                            rfd::FileDialog::new()
                                .set_file_name("fed-theme.css")
                                .add_filter("CSS Theme", &["css"])
                                .save_file()
                        })
                        .await;
                    if let Some(dest) = picked
                        && fs::write(&dest, css).is_ok()
                    {
                        let _ = this.update_in(cx, |ws, _w, cx| {
                            ws.show_toast("Exported theme CSS", cx);
                        });
                    }
                })
                .detach();
                return;
            }
            SettingsAction::SetTheme(t) => {
                self.settings.theme = t;
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::SetEditorFont(f) => {
                self.settings.editor_font_family = f.clone();
                self.editor_font_draft.set_text(f);
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::SetUiFont(f) => {
                self.settings.ui_font_family = f.clone();
                self.ui_font_draft.set_text(f);
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::DeltaEditorFontSize(d) => self.settings.editor_font_size += d,
            SettingsAction::DeltaUiFontSize(d) => self.settings.ui_font_size += d,
            SettingsAction::DeltaLineHeight(d) => {
                self.settings.line_height =
                    ((self.settings.line_height + d) * 100.0).round() / 100.0;
            }
            SettingsAction::SetTabSize(n) => {
                self.settings.tab_size = n;
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::ToggleInsertSpaces => {
                self.settings.insert_spaces = !self.settings.insert_spaces;
            }
            SettingsAction::SetCursorStyle(style) => {
                self.settings.cursor_style = style;
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::ToggleLineNumbers => {
                self.settings.show_line_numbers = !self.settings.show_line_numbers;
            }
            SettingsAction::ToggleActiveLine => {
                self.settings.highlight_active_line = !self.settings.highlight_active_line;
            }
            SettingsAction::ToggleIndentGuides => {
                self.settings.show_indent_guides = !self.settings.show_indent_guides;
            }
            SettingsAction::ToggleAutoCloseBrackets => {
                self.settings.auto_close_brackets = !self.settings.auto_close_brackets;
            }
            SettingsAction::ToggleTrimTrailingOnSave => {
                self.settings.trim_trailing_whitespace_on_save =
                    !self.settings.trim_trailing_whitespace_on_save;
            }
            SettingsAction::ToggleFormatOnSave => {
                self.settings.format_on_save = !self.settings.format_on_save;
            }
            SettingsAction::ToggleRespectGitignore => {
                self.settings.respect_gitignore = !self.settings.respect_gitignore;
                self.file_tree.respect_gitignore = self.settings.respect_gitignore;
                self.file_tree.refresh();
            }
            SettingsAction::ToggleTranslucentSidebar => {
                self.settings.translucent_sidebar = !self.settings.translucent_sidebar;
            }
            SettingsAction::ToggleIndependentHeaderResize => {
                self.settings.independent_header_resize = !self.settings.independent_header_resize;
                if !self.settings.independent_header_resize {
                    self.settings.header_width = self.settings.sidebar_width;
                }
            }
            SettingsAction::SetPathDisplayStyle(style) => {
                self.settings.path_display_style = style;
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::ToggleGitGraph => {
                self.settings.show_git_graph = !self.settings.show_git_graph;
                self.git_graph_active = self.settings.show_git_graph;
                if self.settings.show_git_graph {
                    self.inspected_commit = None;
                    self.refresh_git_async(cx);
                    if self.git_graph_selected_hash.is_none()
                        && let Some(first_hash) =
                            self.git_snapshot.history.first().map(|c| c.hash.clone())
                    {
                        self.select_git_graph_commit(first_hash, cx);
                    }
                }
            }
            SettingsAction::SetGitGraphPosition(pos) => {
                self.settings.git_graph_position = pos;
                self.theme_dropdown_open = SettingsDropdown::None;
                if pos == GitGraphPosition::Page && self.settings.show_git_graph {
                    self.git_graph_active = true;
                }
            }
            SettingsAction::SetGitGraphButtonPosition(pos) => {
                self.settings.git_graph_button_position = pos;
                self.theme_dropdown_open = SettingsDropdown::None;
            }
            SettingsAction::ToggleStatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
            }
            SettingsAction::ToggleDiscordRpc => {
                self.settings.discord_rpc_enabled = !self.settings.discord_rpc_enabled;
            }
            SettingsAction::ToggleDiscordRpcIdle => {
                self.settings.discord_rpc_show_while_idle = !self.settings.discord_rpc_show_while_idle;
            }
            SettingsAction::ToggleDiscordRpcFile => {
                self.settings.discord_rpc_show_file = !self.settings.discord_rpc_show_file;
            }
            SettingsAction::ToggleDiscordRpcWorkspace => {
                self.settings.discord_rpc_show_workspace = !self.settings.discord_rpc_show_workspace;
            }
            SettingsAction::ToggleDiscordRpcElapsed => {
                self.settings.discord_rpc_show_elapsed = !self.settings.discord_rpc_show_elapsed;
            }
            SettingsAction::ToggleDiscordRpcFedIcon => {
                self.settings.discord_rpc_show_fed_icon = !self.settings.discord_rpc_show_fed_icon;
            }
            SettingsAction::FocusField(f) => {
                self.settings_focus = f;
                if f == SettingsFocusField::DiscordClientId {
                    self.discord_client_id_draft
                        .set_text(self.settings.discord_rpc_client_id.clone());
                }
                self.recording_keybind = None;
                cx.notify();
                return;
            }
            SettingsAction::StartRecordKeybind(id) => {
                self.settings_focus = SettingsFocusField::None;
                self.theme_dropdown_open = SettingsDropdown::None;
                self.recording_keybind = Some(id);
                cx.notify();
                return;
            }
            SettingsAction::ResetKeybind(id) => {
                self.settings.keymap.remove(&id);
                self.recording_keybind = None;
            }
        }
        self.save_settings(cx);
    }

    fn handle_tree_prompt_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.tree_prompt_text.trim().to_string();
        let prompt = std::mem::replace(&mut self.tree_prompt, TreePrompt::None);
        self.tree_prompt_text.clear();
        if name.is_empty() {
            cx.notify();
            return;
        }
        match prompt {
            TreePrompt::NewFile(dir) => {
                let target = dir.join(&name);
                if let Some(parent) = target.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if !target.exists() {
                    if let Err(err) = fs::write(&target, "") {
                        self.show_toast(format!("Create file failed: {}", err), cx);
                    } else {
                        self.file_tree.expand_dir(&dir);
                        self.file_tree.refresh();
                        self.open_file_path(target, window, cx);
                    }
                }
            }
            TreePrompt::NewFolder(dir) => {
                let target = dir.join(&name);
                if let Err(err) = fs::create_dir_all(&target) {
                    self.show_toast(format!("Create folder failed: {}", err), cx);
                } else {
                    self.file_tree.expand_dir(&dir);
                    self.file_tree.refresh();
                }
            }
            TreePrompt::Rename(old_path) => {
                if let Some(parent) = old_path.parent() {
                    let new_path = parent.join(&name);
                    if let Err(err) = fs::rename(&old_path, &new_path) {
                        self.show_toast(format!("Rename failed: {}", err), cx);
                    } else {
                        for buf in &mut self.buffers {
                            if buf.path.as_ref() == Some(&old_path) {
                                buf.set_path(new_path.clone());
                            }
                        }
                        self.file_tree.refresh();
                        self.sync_window_title(window);
                    }
                }
            }
            TreePrompt::None => {}
        }
        cx.notify();
    }

    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let sec = ks.modifiers.secondary(cx);
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let key = ks.key.as_str();

        if self.settings_open
            && let Some(action_id) = self.recording_keybind.take()
        {
            if key == "escape" {
                cx.notify();
                return;
            }
            if let Some(combo) = format_keystroke(ks) {
                self.settings.keymap.insert(action_id, combo);
                self.save_settings(cx);
            } else {
                self.recording_keybind = Some(action_id);
            }
            return;
        }

        if !self.settings_open
            && !self.git_commit_focused
            && self.palette_mode == PaletteMode::None
            && !self.sidebar_search_focused
            && !self.git_graph_search_focused
            && matches!(self.tree_prompt, TreePrompt::None)
            && !self.find.open
            && let Some(pressed) = format_keystroke(ks)
        {
            for (action_id, _, _, _) in crate::settings::DEFAULT_KEYBINDINGS {
                if self
                    .settings
                    .shortcut_for(action_id)
                    .eq_ignore_ascii_case(&pressed)
                {
                    self.run_keymap_action(action_id, window, cx);
                    return;
                }
            }
            if crate::settings::DEFAULT_KEYBINDINGS
                .iter()
                .any(|(id, _, _, def)| {
                    self.settings.keymap.contains_key(*id) && def.eq_ignore_ascii_case(&pressed)
                })
            {
                return;
            }
        }

        if self.pending_git_chord {
            self.pending_git_chord = false;
            if self.git_snapshot.is_repo {
                if sec && key == "g" {
                    self.fetch_git_async(cx);
                    return;
                }
                if key == "down" {
                    self.pull_git_async(shift, cx);
                    return;
                }
                if key == "up" {
                    self.push_git_async(shift, None, cx);
                    return;
                }
            }
        }

        if sec && !alt {
            match key {
                "o" if !shift => {
                    self.pick_open_file(window, cx);
                    return;
                }
                "O" | "o" if shift => {
                    self.pick_open_folder(window, cx);
                    return;
                }
                "k" => {
                    self.sidebar_search_focused = true;
                    self.editor_focused = false;
                    self.git_commit_focused = false;
                    self.settings.show_sidebar = true;
                    cx.notify();
                    return;
                }
                "n" => {
                    self.new_untitled_tab(window, cx);
                    return;
                }
                "s" if shift => {
                    self.save_active_file(true, window, cx);
                    return;
                }
                "s" => {
                    self.save_active_file(false, window, cx);
                    return;
                }
                "w" => {
                    if let Some(idx) = self.current_tab_index() {
                        self.close_tab(idx, window, cx);
                    }
                    return;
                }
                "b" => {
                    self.settings.show_sidebar = !self.settings.show_sidebar;
                    self.save_settings(cx);
                    return;
                }
                "\\" => {
                    self.toggle_split(cx);
                    return;
                }
                "g" => {
                    if self.git_drawer_open && self.git_snapshot.is_repo && !self.git_commit_focused {
                        self.pending_git_chord = true;
                        self.show_toast("Ctrl-G: Ctrl-G Fetch Â· Down Pull Â· Up Push", cx);
                    } else {
                        self.git_drawer_open = !self.git_drawer_open;
                        if self.git_drawer_open {
                            self.refresh_git_async(cx);
                        }
                        cx.notify();
                    }
                    return;
                }
                "`" => {
                    self.terminal_open = !self.terminal_open;
                    cx.notify();
                    return;
                }
                "," => {
                    self.settings_open = !self.settings_open;
                    self.settings_focus = SettingsFocusField::None;
                    self.palette_mode = PaletteMode::None;
                    cx.notify();
                    return;
                }
                "p" if shift => {
                    self.settings_open = false;
                    self.palette_mode = if self.palette_mode == PaletteMode::CommandPalette {
                        PaletteMode::None
                    } else {
                        PaletteMode::CommandPalette
                    };
                    self.palette_query.clear();
                    self.palette_selected_idx = 0;
                    cx.notify();
                    return;
                }
                "p" => {
                    self.settings_open = false;
                    self.palette_mode = if self.palette_mode == PaletteMode::QuickOpen {
                        PaletteMode::None
                    } else {
                        PaletteMode::QuickOpen
                    };
                    self.palette_query.clear();
                    self.palette_selected_idx = 0;
                    cx.notify();
                    return;
                }
                "f" => {
                    self.open_find(false);
                    cx.notify();
                    return;
                }
                "h" => {
                    self.open_find(true);
                    cx.notify();
                    return;
                }
                "=" | "+" => {
                    self.settings.editor_font_size += 1.0;
                    self.save_settings(cx);
                    return;
                }
                "-" => {
                    self.settings.editor_font_size -= 1.0;
                    self.save_settings(cx);
                    return;
                }
                "0" => {
                    self.settings.editor_font_size = 13.0;
                    self.save_settings(cx);
                    return;
                }
                "tab" | "pagedown" => {
                    self.cycle_tab(!shift, window, cx);
                    return;
                }
                "pageup" => {
                    self.cycle_tab(false, window, cx);
                    return;
                }
                _ => {}
            }
        }

        if key == "f1" {
            self.palette_mode = PaletteMode::CommandPalette;
            self.palette_query.clear();
            self.palette_selected_idx = 0;
            cx.notify();
            return;
        }

        if key == "f2" {
            if let Some(active_path) = self.active_buffer().and_then(|b| b.path.clone()) {
                let is_dir = active_path.is_dir();
                let current_name = active_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                self.tree_prompt = TreePrompt::Rename(active_path);
                self.tree_prompt_text.set_stem_selected(current_name, is_dir);
                self.editor_focused = false;
                self.settings.show_sidebar = true;
                cx.notify();
            }
            return;
        }

        if key == "escape" {
            if cx.stop_active_drag(window) {
                cx.notify();
                return;
            }
            if self.settings_open {
                self.settings_open = false;
                self.settings_focus = SettingsFocusField::None;
                cx.notify();
                return;
            }
            if self.palette_mode != PaletteMode::None {
                self.cancel_palette(cx);
                return;
            }
            if self.git_graph_search_focused {
                self.git_graph_search_focused = false;
                cx.notify();
                return;
            }
            if self.sidebar_search_focused {
                self.sidebar_search_focused = false;
                cx.notify();
                return;
            }
            if self.git_commit_focused {
                self.git_commit_focused = false;
                self.git_commit_menu_open = false;
                cx.notify();
                return;
            }
            if self.git_commit_menu_open || self.git_fetch_menu_open || self.git_branch_menu_open {
                self.git_commit_menu_open = false;
                self.git_fetch_menu_open = false;
                self.git_branch_menu_open = false;
                cx.notify();
                return;
            }
            if self.split_menu.is_some() || self.split_workspace_menu.is_some() {
                self.split_menu = None;
                self.split_workspace_menu = None;
                cx.notify();
                return;
            }
            if self.tree_context_menu.is_some() {
                self.tree_context_menu = None;
                cx.notify();
                return;
            }
            if !matches!(self.tree_prompt, TreePrompt::None) {
                self.tree_prompt = TreePrompt::None;
                self.tree_prompt_text.clear();
                cx.notify();
                return;
            }
            if self.blame_popover_open {
                self.blame_popover_open = false;
                self.editor_focused = true;
                cx.notify();
                return;
            }
            if self.inspected_commit.is_some() {
                self.inspected_commit = None;
                self.editor_focused = true;
                cx.notify();
                return;
            }
            if self.find.open {
                self.find.open = false;
                self.find.matches.clear();
                self.find.active_match = None;
                self.editor_focused = true;
                cx.notify();
                return;
            }
        }

        if self.settings_open {
            if self.settings_focus == SettingsFocusField::Search {
                let (_, redraw) = self.settings_search.handle_key(ks, cx);
                if redraw {
                    cx.notify();
                }
            } else if self.settings_focus != SettingsFocusField::None {
                let target_is_editor = self.settings_focus == SettingsFocusField::EditorFont;
                let target_is_discord_id = self.settings_focus == SettingsFocusField::DiscordClientId;
                let draft = if target_is_editor {
                    &mut self.editor_font_draft
                } else if target_is_discord_id {
                    &mut self.discord_client_id_draft
                } else {
                    &mut self.ui_font_draft
                };
                if key == "enter" {
                    let val = draft.trim().to_string();
                    if target_is_discord_id {
                        if val.len() <= 20 && val.bytes().all(|b| b.is_ascii_digit()) {
                            self.settings.discord_rpc_client_id = val;
                            self.save_settings(cx);
                        }
                    } else if !val.is_empty() {
                        if target_is_editor {
                            self.settings.editor_font_family = val;
                        } else {
                            self.settings.ui_font_family = val;
                        }
                        self.save_settings(cx);
                    }
                    self.settings_focus = SettingsFocusField::None;
                    cx.notify();
                } else {
                    let (changed, redraw) = draft.handle_key(ks, cx);
                    if changed {
                        if target_is_discord_id {
                            let val = draft
                                .as_str()
                                .chars()
                                .filter(char::is_ascii_digit)
                                .take(20)
                                .collect::<String>();
                            draft.set_text(val.clone());
                            self.settings.discord_rpc_client_id = val;
                            self.save_settings(cx);
                        } else {
                            let val = draft.trim().to_string();
                            if !val.is_empty() {
                                if target_is_editor {
                                    self.settings.editor_font_family = val;
                                } else {
                                    self.settings.ui_font_family = val;
                                }
                                self.save_settings(cx);
                            }
                        }
                    }
                    if redraw {
                        cx.notify();
                    }
                }
            }
            return;
        }

        if self.palette_mode != PaletteMode::None {
            self.cursor_blink_on = true;
            match key {
                "up" => {
                    self.palette_selected_idx = self.palette_selected_idx.saturating_sub(1);
                    if self.palette_mode == PaletteMode::ThemeSelector
                        && let Some((id, _)) = self
                            .filtered_themes()
                            .get(self.palette_selected_idx)
                            .cloned()
                    {
                        self.preview_theme_id(&id);
                    }
                    cx.notify();
                    return;
                }
                "down" => {
                    let count = match self.palette_mode {
                        PaletteMode::QuickOpen => self
                            .file_tree
                            .search_files(self.palette_query.as_str(), 14)
                            .len(),
                        PaletteMode::CommandPalette => self.filtered_commands().len(),
                        PaletteMode::ThemeSelector => self.filtered_themes().len(),
                        PaletteMode::None => 0,
                    };
                    if count > 0 {
                        self.palette_selected_idx = (self.palette_selected_idx + 1).min(count - 1);
                    }
                    if self.palette_mode == PaletteMode::ThemeSelector
                        && let Some((id, _)) = self
                            .filtered_themes()
                            .get(self.palette_selected_idx)
                            .cloned()
                    {
                        self.preview_theme_id(&id);
                    }
                    cx.notify();
                    return;
                }
                "enter" => {
                    match self.palette_mode {
                        PaletteMode::QuickOpen => {
                            let target = self
                                .file_tree
                                .search_files(self.palette_query.as_str(), 14)
                                .get(self.palette_selected_idx)
                                .map(|f| f.path.clone());
                            if let Some(p) = target {
                                self.palette_mode = PaletteMode::None;
                                self.open_file_path(p, window, cx);
                            }
                        }
                        PaletteMode::CommandPalette => {
                            let cmd_id = self
                                .filtered_commands()
                                .get(self.palette_selected_idx)
                                .map(|c| c.id);
                            if let Some(id) = cmd_id {
                                self.execute_command(id, window, cx);
                            }
                        }
                        PaletteMode::ThemeSelector => {
                            if let Some((id, _)) = self
                                .filtered_themes()
                                .get(self.palette_selected_idx)
                                .cloned()
                            {
                                self.preview_theme_id(&id);
                            }
                            self.theme_selector_original = None;
                            self.palette_mode = PaletteMode::None;
                            self.save_settings(cx);
                        }
                        PaletteMode::None => {}
                    }
                    return;
                }
                _ => {
                    let (changed, redraw) = self.palette_query.handle_key(ks, cx);
                    if changed {
                        self.palette_selected_idx = 0;
                        if self.palette_mode == PaletteMode::ThemeSelector
                            && let Some((id, _)) = self.filtered_themes().first().cloned()
                        {
                            self.preview_theme_id(&id);
                        }
                    }
                    if redraw {
                        cx.notify();
                    }
                    return;
                }
            }
        }

        if self.git_graph_search_focused {
            let (_, redraw) = self.git_graph_search.handle_key(ks, cx);
            if redraw {
                cx.notify();
            }
            return;
        }

        if self.sidebar_search_focused {
            self.cursor_blink_on = true;
            if key == "enter" {
                let first = self
                    .file_tree
                    .search_files(self.sidebar_search.as_str(), 1)
                    .first()
                    .map(|f| f.path.clone());
                if let Some(p) = first {
                    self.sidebar_search_focused = false;
                    self.open_file_path(p, window, cx);
                }
            } else {
                let (_, redraw) = self.sidebar_search.handle_key(ks, cx);
                if redraw {
                    cx.notify();
                }
            }
            return;
        }

        if self.git_commit_focused {
            if sec && shift && key == "enter" {
                self.git_commit_amend = true;
                self.submit_git_commit(cx);
                return;
            }
            if sec && key == "enter" {
                self.submit_git_commit(cx);
                return;
            }
            if self.handle_commit_input_key(ks, cx) {
                cx.notify();
            }
            return;
        }

        if !matches!(self.tree_prompt, TreePrompt::None) {
            if key == "enter" {
                self.handle_tree_prompt_confirm(window, cx);
            } else {
                let (_, redraw) = self.tree_prompt_text.handle_key(ks, cx);
                if redraw {
                    cx.notify();
                }
            }
            return;
        }

        if self.find.open && !self.editor_focused {
            match key {
                "enter" => {
                    if self.find.focused_field == FindFocusField::Replace {
                        self.replace_current_match(window);
                    } else {
                        self.jump_to_find_match(!shift, window);
                    }
                    cx.notify();
                    return;
                }
                "tab" if self.find.show_replace => {
                    self.find.focused_field = match self.find.focused_field {
                        FindFocusField::Query => FindFocusField::Replace,
                        FindFocusField::Replace => FindFocusField::Query,
                    };
                    cx.notify();
                    return;
                }
                _ => {
                    let target = match self.find.focused_field {
                        FindFocusField::Query => &mut self.find.query,
                        FindFocusField::Replace => &mut self.find.replacement,
                    };
                    let (changed, redraw) = target.handle_key(ks, cx);
                    if changed && self.find.focused_field == FindFocusField::Query {
                        self.refresh_find_matches();
                    }
                    if redraw {
                        cx.notify();
                    }
                    return;
                }
            }
        }

        if !self.editor_focused {
            return;
        }

        if alt && shift && !sec && key == "f" {
            self.format_active_buffer(cx);
            self.ensure_cursor_in_view(window);
            cx.notify();
            return;
        }

        let auto_close = self.settings.auto_close_brackets;
        let tab_size = self.settings.tab_size;
        let insert_spaces = self.settings.insert_spaces;

        let mut handled_edit = false;
        let mut cursor_moved = false;

        if let Some(buf) = self.active_buffer_mut() {
            if sec && !alt {
                match key {
                    "a" => {
                        buf.select_all();
                        cursor_moved = true;
                    }
                    "c" => {
                        if let Some(sel) = buf.selected_text() {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                        }
                    }
                    "x" => {
                        if let Some(sel) = buf.selected_text() {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                            buf.backspace(false, false);
                            handled_edit = true;
                            cursor_moved = true;
                        }
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                        {
                            buf.insert_text(&text, false);
                            handled_edit = true;
                            cursor_moved = true;
                        }
                    }
                    "z" | "Z" if shift => {
                        handled_edit = buf.redo();
                        cursor_moved = handled_edit;
                    }
                    "z" | "Z" if !shift => {
                        handled_edit = buf.undo();
                        cursor_moved = handled_edit;
                    }
                    "y" | "Y" => {
                        handled_edit = buf.redo();
                        cursor_moved = handled_edit;
                    }
                    "/" => {
                        buf.toggle_line_comment();
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "d" => {
                        let head = buf.cursor.head;
                        buf.select_word_at(head);
                        cursor_moved = true;
                    }
                    "left" => {
                        buf.move_left(shift, true);
                        cursor_moved = true;
                    }
                    "right" => {
                        buf.move_right(shift, true);
                        cursor_moved = true;
                    }
                    "home" => {
                        buf.move_home(shift, true);
                        cursor_moved = true;
                    }
                    "end" => {
                        buf.move_end(shift, true);
                        cursor_moved = true;
                    }
                    "backspace" => {
                        buf.backspace(true, false);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "delete" => {
                        buf.delete(true);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    _ => {}
                }
            } else if alt && !sec {
                match key {
                    "up" if shift => {
                        cursor_moved = buf.expand_selection();
                    }
                    "down" if shift => {
                        cursor_moved = buf.shrink_selection();
                    }
                    "up" => {
                        buf.move_lines(false);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "down" => {
                        buf.move_lines(true);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    _ => {}
                }
            } else if !sec && !alt {
                match key {
                    "left" => {
                        buf.move_left(shift, false);
                        cursor_moved = true;
                    }
                    "right" => {
                        buf.move_right(shift, false);
                        cursor_moved = true;
                    }
                    "up" => {
                        buf.move_vertical(-1, shift);
                        cursor_moved = true;
                    }
                    "down" => {
                        buf.move_vertical(1, shift);
                        cursor_moved = true;
                    }
                    "pageup" => {
                        buf.move_vertical(-25, shift);
                        cursor_moved = true;
                    }
                    "pagedown" => {
                        buf.move_vertical(25, shift);
                        cursor_moved = true;
                    }
                    "home" => {
                        buf.move_home(shift, false);
                        cursor_moved = true;
                    }
                    "end" => {
                        buf.move_end(shift, false);
                        cursor_moved = true;
                    }
                    "enter" => {
                        buf.insert_newline(tab_size, insert_spaces);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "tab" => {
                        buf.indent_or_insert_tab(tab_size, insert_spaces, shift);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "backspace" => {
                        buf.backspace(false, auto_close);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    "delete" => {
                        buf.delete(false);
                        handled_edit = true;
                        cursor_moved = true;
                    }
                    _ => {
                        if let Some(ch) = typed_text_from_keystroke(ks) {
                            buf.insert_text(&ch, auto_close);
                            handled_edit = true;
                            cursor_moved = true;
                        }
                    }
                }
            } else if let Some(ch) = typed_text_from_keystroke(ks) {
                buf.insert_text(&ch, auto_close);
                handled_edit = true;
                cursor_moved = true;
            }
        }

        if handled_edit {
            self.hide_blame_while_typing = true;
            self.blame_popover_open = false;
            self.blame_hover_hit = false;
            self.hovering_blame_popover = false;
            self.blame_hit_bounds.set(None);
            self.refresh_find_matches();
        }
        if cursor_moved {
            self.ensure_cursor_in_view(window);
            if !handled_edit {
                self.hide_blame_while_typing = false;
                self.request_inline_blame(cx);
            }
        }
        if handled_edit || cursor_moved {
            cx.notify();
        }
    }

    fn close_all_menus(&mut self) {
        self.sidebar_menu_open = false;
        self.split_workspace_menu = None;
        self.split_menu = None;
        self.tree_context_menu = None;
        self.editor_context_menu = None;
        self.git_commit_menu_open = false;
        self.git_fetch_menu_open = false;
        self.git_branch_menu_open = false;
    }

    fn notify_dismiss_sibling_menus(&self, cx: &mut Context<Self>) {
        if self.embedded {
            cx.emit(WorkspaceEvent::DismissParentMenus);
        } else if let Some(sec) = self.secondary_workspace.as_ref() {
            sec.update(cx, |s, cx| {
                s.close_all_menus();
                cx.notify();
            });
        }
    }

    fn on_pane_mouse_down(
        &mut self,
        pane: PaneFocus,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.focused_pane = pane;
        self.editor_focused = true;
        self.sidebar_search_focused = false;
        self.git_commit_focused = false;
        self.close_all_menus();
        self.notify_dismiss_sibling_menus(cx);
        window.focus(&self.focus_handle, cx);

        if let Some(bb) = self.blame_hit_bounds.get()
            && bb.contains(&event.position)
        {
            self.blame_popover_open = !self.blame_popover_open;
            cx.notify();
            return;
        }
        self.blame_popover_open = false;
        self.blame_hover_hit = false;
        self.hovering_blame_popover = false;
        self.hide_blame_while_typing = false;

        let bounds_opt = match pane {
            PaneFocus::Left => self.editor_bounds.get(),
            PaneFocus::Right => self.right_editor_bounds.get(),
        };
        let Some(bounds) = bounds_opt else {
            return;
        };
        let settings = self.settings.clone();
        let tab_idx = match pane {
            PaneFocus::Left => self.active_tab,
            PaneFocus::Right => self.right_tab.or(self.active_tab),
        };
        let Some(buf) = tab_idx.and_then(|i| self.buffers.get_mut(i)) else {
            return;
        };
        let metrics = EditorLayoutMetrics::compute(bounds, buf, &settings, window);
        if let Some((track_hit, thumb, max_top)) = editor_scrollbar_rects(
            bounds,
            buf.line_count(),
            buf.scroll_top_line,
            metrics.line_height,
            true,
        ) && track_hit.contains(&event.position)
        {
            let click_y = f32::from(event.position.y);
            let thumb_y = f32::from(thumb.origin.y);
            let thumb_h = f32::from(thumb.size.height);
            let grab = if thumb.contains(&event.position) {
                click_y - thumb_y
            } else {
                let track_h = f32::from(bounds.size.height);
                let avail = (track_h - thumb_h).max(1.0);
                let new_thumb_y =
                    (click_y - f32::from(bounds.origin.y) - thumb_h * 0.5).clamp(0.0, avail);
                buf.scroll_top_line = ((new_thumb_y / avail) * max_top).clamp(0.0, max_top);
                thumb_h * 0.5
            };
            self.dragging_scrollbar = Some(pane);
            self.hovered_scrollbar = Some(pane);
            self.scrollbar_drag_grab_offset = grab;
            cx.notify();
            return;
        }
        let char_pos = hit_test_point(event.position, bounds, buf, &settings, window);
        match event.click_count {
            2 => buf.select_word_at(char_pos),
            3 => {
                let line = buf.rope.char_to_line(char_pos.min(buf.len_chars()));
                buf.select_line_at(line);
            }
            _ => {
                buf.set_cursor_head(char_pos, event.modifiers.shift, None);
                self.dragging_selection = true;
            }
        }
        self.request_inline_blame(cx);
        cx.notify();
    }

    fn on_editor_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((pane, idx, start_pos, active)) = self.dragging_tab {
            if event.pressed_button != Some(MouseButton::Left) {
                self.dragging_tab = None;
                self.drag_tab_hover_index = None;
                cx.notify();
                return;
            }
            let dist = (f32::from(event.position.x) - f32::from(start_pos.x)).abs();
            let now_active = active || dist > 8.0;
            self.dragging_tab = Some((pane, idx, start_pos, now_active));
            self.drag_tab_cursor_pos = event.position;
            if now_active {
                cx.notify();
            }
            return;
        }
        if self.resizing_header {
            let origin_x = self
                .workspace_bounds
                .get()
                .map(|b| f32::from(b.origin.x))
                .unwrap_or(0.0);
            let new_w = (f32::from(event.position.x) - origin_x)
                .round()
                .clamp(180.0, 520.0);
            self.settings.header_width = new_w;
            if !self.settings.independent_header_resize {
                self.settings.sidebar_width = new_w;
            }
            cx.notify();
            return;
        }
        if let Some((_, from_idx, _, true)) = self.dragging_tab.take() {
            if let Some(to_idx) = self.drag_tab_hover_index.take()
                && from_idx != to_idx
            {
                self.reorder_tab(from_idx, to_idx, window, cx);
            }
            cx.notify();
        }
        self.dragging_tab = None;
        self.drag_tab_hover_index = None;
        if self.resizing_sidebar {
            let origin_x = self
                .workspace_bounds
                .get()
                .map(|b| f32::from(b.origin.x))
                .unwrap_or(0.0);
            let raw_w = f32::from(event.position.x) - origin_x;
            if raw_w < 110.0 {
                self.settings.show_sidebar = false;
            } else {
                self.settings.show_sidebar = true;
                let new_w = raw_w.round().clamp(180.0, 520.0);
                self.settings.sidebar_width = new_w;
                if !self.settings.independent_header_resize {
                    self.settings.header_width = new_w;
                }
            }
            cx.notify();
            return;
        }
        if self.resizing_workspace_split {
            if let Some(bounds) = self.workspace_split_bounds.get() {
                let w = f32::from(bounds.size.width).max(1.0);
                let h = f32::from(bounds.size.height).max(1.0);
                let px_x = f32::from(event.position.x) - f32::from(bounds.origin.x);
                let px_y = f32::from(event.position.y) - f32::from(bounds.origin.y);
                let ratio = match self.secondary_workspace_layout {
                    SplitLayout::Right => px_x / w,
                    SplitLayout::Left => 1.0 - (px_x / w),
                    SplitLayout::Down => px_y / h,
                    SplitLayout::Up => 1.0 - (px_y / h),
                };
                self.workspace_split_ratio = ratio.clamp(0.2, 0.8);
                cx.notify();
            }
            return;
        }
        if self.resizing_git_graph {
            let dy = f32::from(event.position.y) - self.git_graph_resize_start_y;
            let raw_h = match self.settings.git_graph_position {
                GitGraphPosition::Top => self.git_graph_resize_start_h + dy,
                GitGraphPosition::Bottom => self.git_graph_resize_start_h - dy,
                GitGraphPosition::Page => self.git_graph_resize_start_h,
            };
            self.settings.git_graph_height = raw_h.round().clamp(120.0, 460.0);
            cx.notify();
            return;
        }
        if self.dragging_tree_scrollbar {
            if event.pressed_button == Some(MouseButton::Left) {
                let base = self.tree_scroll_handle.0.borrow().base_handle.clone();
                let bounds = base.bounds();
                let viewport_h = f32::from(bounds.size.height).max(1.0);
                let total_h = self.file_tree.visible_entries.len() as f32 * 25.0 + 8.0;
                if total_h > viewport_h + 1.0 {
                    let max_scroll = (total_h - viewport_h).max(1.0);
                    let track_h = (viewport_h - 8.0).max(1.0);
                    let thumb_h = ((viewport_h / total_h) * track_h).clamp(24.0, track_h);
                    let avail = (track_h - thumb_h).max(1.0);
                    let new_thumb_top = (f32::from(event.position.y)
                        - f32::from(bounds.origin.y)
                        - 4.0
                        - self.tree_scrollbar_grab_offset)
                        .clamp(0.0, avail);
                    let new_scroll = ((new_thumb_top / avail) * max_scroll).clamp(0.0, max_scroll);
                    base.set_offset(point(base.offset().x, px(-new_scroll)));
                    cx.notify();
                }
            }
            return;
        }
        if let Some(sb_pane) = self.dragging_scrollbar {
            if event.pressed_button == Some(MouseButton::Left) {
                let bounds_opt = match sb_pane {
                    PaneFocus::Left => self.editor_bounds.get(),
                    PaneFocus::Right => self.right_editor_bounds.get(),
                };
                let tab_idx = match sb_pane {
                    PaneFocus::Left => self.active_tab,
                    PaneFocus::Right => self.right_tab.or(self.active_tab),
                };
                let settings = self.settings.clone();
                if let (Some(bounds), Some(buf)) =
                    (bounds_opt, tab_idx.and_then(|i| self.buffers.get_mut(i)))
                {
                    let metrics = EditorLayoutMetrics::compute(bounds, buf, &settings, window);
                    if let Some((_, thumb, max_top)) = editor_scrollbar_rects(
                        bounds,
                        buf.line_count(),
                        buf.scroll_top_line,
                        metrics.line_height,
                        true,
                    ) {
                        let track_h = f32::from(bounds.size.height);
                        let thumb_h = f32::from(thumb.size.height);
                        let avail = (track_h - thumb_h).max(1.0);
                        let new_thumb_y = (f32::from(event.position.y)
                            - f32::from(bounds.origin.y)
                            - self.scrollbar_drag_grab_offset)
                            .clamp(0.0, avail);
                        buf.scroll_top_line =
                            ((new_thumb_y / avail) * max_top).clamp(0.0, max_top);
                        cx.notify();
                    }
                }
            }
            return;
        }
        if !self.dragging_selection {
            let mut next_sb_hover: Option<PaneFocus> = None;
            for (p, b_opt, tab_opt) in [
                (PaneFocus::Left, self.editor_bounds.get(), self.active_tab),
                (
                    PaneFocus::Right,
                    if self.split_open {
                        self.right_editor_bounds.get()
                    } else {
                        None
                    },
                    self.right_tab.or(self.active_tab),
                ),
            ] {
                if let (Some(b), Some(ti)) = (b_opt, tab_opt)
                    && let Some(buf) = self.buffers.get(ti)
                    && b.contains(&event.position)
                {
                    let metrics = EditorLayoutMetrics::compute(b, buf, &self.settings, window);
                    if let Some((track_hit, _, _)) = editor_scrollbar_rects(
                        b,
                        buf.line_count(),
                        buf.scroll_top_line,
                        metrics.line_height,
                        true,
                    ) && track_hit.contains(&event.position)
                    {
                        next_sb_hover = Some(p);
                        break;
                    }
                }
            }
            if next_sb_hover != self.hovered_scrollbar {
                self.hovered_scrollbar = next_sb_hover;
                cx.notify();
            }
            if self.inspected_commit.is_none()
                && !self.settings_open
                && self.palette_mode == PaletteMode::None
                && !self.sidebar_menu_open
                && let Some(bb) = self.blame_hit_bounds.get()
            {
                let over_trigger = bb.contains(&event.position);
                let vp = window.viewport_size();
                let vp_w: f32 = vp.width.into();
                let vp_h: f32 = vp.height.into();
                let pop_w = 360.0_f32.min((vp_w - 24.0).max(180.0));
                let pop_left = (f32::from(bb.origin.x) - 12.0)
                    .clamp(12.0, (vp_w - pop_w - 12.0).max(12.0));
                let below_top = f32::from(bb.origin.y) + f32::from(bb.size.height) + 4.0;
                let flipped_above = below_top + 140.0 > vp_h - 8.0;
                let safe_corridor = if flipped_above {
                    Bounds::new(
                        gpui::point(px(pop_left), (bb.origin.y - px(14.0)).max(px(0.0))),
                        gpui::size(px(pop_w), bb.size.height + px(14.0)),
                    )
                } else {
                    Bounds::new(
                        gpui::point(px(pop_left), bb.origin.y),
                        gpui::size(px(pop_w), bb.size.height + px(14.0)),
                    )
                };
                let over_bridge =
                    self.blame_popover_open && safe_corridor.contains(&event.position);

                if over_trigger {
                    if !self.blame_hover_hit || !self.blame_popover_open {
                        self.blame_hover_hit = true;
                        self.blame_popover_open = true;
                        cx.notify();
                    }
                } else if self.blame_popover_open && !self.hovering_blame_popover && !over_bridge {
                    self.blame_hover_hit = false;
                    self.blame_popover_open = false;
                    cx.notify();
                } else if !over_trigger && self.blame_hover_hit {
                    self.blame_hover_hit = false;
                    cx.notify();
                }
            }
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let bounds_opt = match (self.has_right_pane(), self.focused_pane) {
            (true, PaneFocus::Right) => self.right_editor_bounds.get(),
            _ => self.editor_bounds.get(),
        };
        let Some(bounds) = bounds_opt else {
            return;
        };
        let settings = self.settings.clone();
        let Some(buf) = self.active_buffer_mut() else {
            return;
        };
        let char_pos = hit_test_point(event.position, bounds, buf, &settings, window);
        buf.set_cursor_head(char_pos, true, None);
        cx.notify();
    }

    fn on_editor_mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, from_idx, _, true)) = self.dragging_tab.take() {
            if let Some(to_idx) = self.drag_tab_hover_index.take()
                && from_idx != to_idx
            {
                self.reorder_tab(from_idx, to_idx, window, cx);
            }
            cx.notify();
        }
        self.dragging_tab = None;
        self.drag_tab_hover_index = None;
        if self.resizing_sidebar
            || self.resizing_header
            || self.resizing_git_graph
            || self.resizing_workspace_split
        {
            let save_settings =
                self.resizing_sidebar || self.resizing_header || self.resizing_git_graph;
            self.resizing_sidebar = false;
            self.resizing_header = false;
            self.resizing_git_graph = false;
            self.resizing_workspace_split = false;
            if save_settings {
                self.save_settings(cx);
            } else {
                self.save_session(cx);
                cx.notify();
            }
        }
        self.dragging_selection = false;
        if self.dragging_tree_scrollbar {
            self.dragging_tree_scrollbar = false;
            if !self.tree_hovered {
                self.tree_scrollbar_visible = false;
            }
            cx.notify();
        }
        if self.dragging_scrollbar.take().is_some() {
            cx.notify();
        }
    }

    fn on_pane_scroll(
        &mut self,
        pane: PaneFocus,
        event: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_open
            || self.inspected_commit.is_some()
            || self.palette_mode != PaletteMode::None
        {
            return;
        }
        let line_h = self.settings.line_height_px().max(1.0);
        let tab_idx = match pane {
            PaneFocus::Left => self.active_tab,
            PaneFocus::Right => self.right_tab.or(self.active_tab),
        };
        let Some(buf) = tab_idx.and_then(|i| self.buffers.get_mut(i)) else {
            return;
        };
        let (dx, dy) = match event.delta {
            gpui::ScrollDelta::Lines(pt) => (-pt.x * 36.0, -pt.y * 3.0),
            gpui::ScrollDelta::Pixels(pt) => (-f32::from(pt.x), -f32::from(pt.y) / line_h),
        };
        let max_line = buf.line_count().saturating_sub(1) as f32;
        if event.modifiers.shift && dx.abs() < 0.01 {
            buf.scroll_left_px = (buf.scroll_left_px + dy * 36.0).max(0.0);
        } else {
            buf.scroll_top_line = (buf.scroll_top_line + dy).clamp(0.0, max_line);
            buf.scroll_left_px = (buf.scroll_left_px + dx).max(0.0);
        }
        cx.notify();
    }

    fn submit_git_commit(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        let msg = self.git_commit_msg.trim().to_string();
        if msg.is_empty() && !self.git_commit_amend {
            self.show_toast("Enter a commit message", cx);
            return;
        }
        let has_staged = self.git_snapshot.changes.iter().any(|c| c.staged);
        let opts = git::CommitOptions {
            all_tracked: !has_staged,
            amend: self.git_commit_amend,
            signoff: self.git_commit_signoff,
            skip_hooks: self.git_commit_skip_hooks,
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { git::commit_with_options(&root, &msg, opts) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(_) => {
                        ws.git_commit_msg.clear();
                        ws.git_commit_cursor = 0;
                        ws.git_commit_sel_all = false;
                        ws.git_commit_focused = false;
                        ws.git_commit_menu_open = false;
                        ws.git_commit_amend = false;
                        let toast_msg = if opts.amend {
                            "Amended commit"
                        } else if opts.all_tracked {
                            "Committed tracked changes"
                        } else {
                            "Committed staged changes"
                        };
                        ws.show_toast(toast_msg, cx);
                        ws.refresh_git_async(cx);
                    }
                    Err(e) => {
                        ws.show_toast(format!("Commit failed: {}", e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pull_git_async(&mut self, rebase: bool, cx: &mut Context<Self>) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { git::pull_origin(&root, rebase) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(msg) => {
                        ws.show_toast(msg, cx);
                        ws.file_tree.refresh();
                        ws.refresh_git_async(cx);
                    }
                    Err(e) => {
                        ws.show_toast(format!("Pull failed: {}", e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn push_git_async(
        &mut self,
        force_lease: bool,
        branch_upstream: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    git::push_origin(&root, force_lease, branch_upstream.as_deref())
                })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(msg) => {
                        ws.show_toast(msg, cx);
                        ws.refresh_git_async(cx);
                    }
                    Err(e) => {
                        ws.show_toast(format!("Push failed: {}", e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_commit_input_key(&mut self, ks: &gpui::Keystroke, cx: &gpui::App) -> bool {
        let key = ks.key.as_str();
        let sec = ks.modifiers.secondary(cx);
        let len_chars = self.git_commit_msg.chars().count();
        self.git_commit_cursor = self.git_commit_cursor.min(len_chars);

        let byte_at = |s: &str, ch_idx: usize| -> usize {
            s.char_indices()
                .nth(ch_idx)
                .map(|(b, _)| b)
                .unwrap_or(s.len())
        };

        if sec {
            match key {
                "a" => {
                    self.git_commit_sel_all = !self.git_commit_msg.is_empty();
                    self.git_commit_cursor = len_chars;
                    return true;
                }
                "c" => {
                    if !self.git_commit_msg.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.git_commit_msg.clone(),
                        ));
                    }
                    return false;
                }
                "x" => {
                    if !self.git_commit_msg.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.git_commit_msg.clone(),
                        ));
                        self.git_commit_msg.clear();
                        self.git_commit_cursor = 0;
                        self.git_commit_sel_all = false;
                        return true;
                    }
                    return false;
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                        if self.git_commit_sel_all {
                            self.git_commit_msg = normalized;
                            self.git_commit_cursor = self.git_commit_msg.chars().count();
                            self.git_commit_sel_all = false;
                        } else {
                            let b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                            self.git_commit_msg.insert_str(b, &normalized);
                            self.git_commit_cursor += normalized.chars().count();
                        }
                        return true;
                    }
                    return false;
                }
                "backspace" => {
                    if self.git_commit_sel_all {
                        self.git_commit_msg.clear();
                        self.git_commit_cursor = 0;
                        self.git_commit_sel_all = false;
                        return true;
                    }
                    if self.git_commit_cursor > 0 {
                        let end_b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                        let prefix: Vec<char> = self.git_commit_msg[..end_b].chars().collect();
                        let mut cut = prefix.len();
                        while cut > 0 && prefix[cut - 1].is_whitespace() {
                            cut -= 1;
                        }
                        while cut > 0 && !prefix[cut - 1].is_whitespace() {
                            cut -= 1;
                        }
                        let start_b = byte_at(&self.git_commit_msg, cut);
                        self.git_commit_msg.replace_range(start_b..end_b, "");
                        self.git_commit_cursor = cut;
                        return true;
                    }
                    return false;
                }
                _ => return false,
            }
        }

        match key {
            "left" => {
                self.git_commit_sel_all = false;
                self.git_commit_cursor = self.git_commit_cursor.saturating_sub(1);
                true
            }
            "right" => {
                self.git_commit_sel_all = false;
                self.git_commit_cursor = (self.git_commit_cursor + 1).min(len_chars);
                true
            }
            "home" => {
                self.git_commit_sel_all = false;
                self.git_commit_cursor = 0;
                true
            }
            "end" => {
                self.git_commit_sel_all = false;
                self.git_commit_cursor = len_chars;
                true
            }
            "backspace" => {
                if self.git_commit_sel_all {
                    self.git_commit_msg.clear();
                    self.git_commit_cursor = 0;
                    self.git_commit_sel_all = false;
                    return true;
                }
                if self.git_commit_cursor > 0 {
                    let end_b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                    let start_b = byte_at(&self.git_commit_msg, self.git_commit_cursor - 1);
                    self.git_commit_msg.replace_range(start_b..end_b, "");
                    self.git_commit_cursor -= 1;
                    return true;
                }
                false
            }
            "delete" => {
                if self.git_commit_sel_all {
                    self.git_commit_msg.clear();
                    self.git_commit_cursor = 0;
                    self.git_commit_sel_all = false;
                    return true;
                }
                if self.git_commit_cursor < len_chars {
                    let start_b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                    let end_b = byte_at(&self.git_commit_msg, self.git_commit_cursor + 1);
                    self.git_commit_msg.replace_range(start_b..end_b, "");
                    return true;
                }
                false
            }
            "enter" => {
                if self.git_commit_sel_all {
                    self.git_commit_msg = "\n".to_string();
                    self.git_commit_cursor = 1;
                    self.git_commit_sel_all = false;
                } else {
                    let b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                    self.git_commit_msg.insert(b, '\n');
                    self.git_commit_cursor += 1;
                }
                true
            }
            _ => {
                if let Some(ch) = typed_text_from_keystroke(ks) {
                    if self.git_commit_sel_all {
                        self.git_commit_msg = ch.clone();
                        self.git_commit_cursor = ch.chars().count();
                        self.git_commit_sel_all = false;
                    } else {
                        let b = byte_at(&self.git_commit_msg, self.git_commit_cursor);
                        self.git_commit_msg.insert_str(b, &ch);
                        self.git_commit_cursor += ch.chars().count();
                    }
                    return true;
                }
                false
            }
        }
    }
}

impl Render for FedWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.did_initial_focus {
            self.did_initial_focus = true;
            if !self.embedded {
                window.focus(&self.focus_handle, cx);
            }
        }

        if let Some(sec_ws) = self.secondary_workspace.clone() {
            self.render_workspace_split_view(sec_ws, window, cx)
        } else {
            self.render_single_workspace_root(window, cx)
        }
    }
}

impl FedWorkspace {
    fn render_single_workspace_root(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme.clone();
        let ui_font = font(self.settings.ui_font_family.clone());
        let ui_size = px(self.settings.ui_font_size);
        let ws_bounds_ref = self.workspace_bounds.clone();

        div()
            .id(if self.embedded {
                "fed-root-embedded"
            } else {
                "fed-root"
            })
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                canvas(
                    move |bounds, _, _| {
                        ws_bounds_ref.set(Some(bounds));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.editor_focused = false;
                    this.sidebar_search_focused = false;
                    this.git_graph_search_focused = false;
                    this.close_all_menus();
                    this.notify_dismiss_sibling_menus(cx);
                    if !matches!(this.tree_prompt, TreePrompt::None) {
                        this.tree_prompt = TreePrompt::None;
                        this.tree_prompt_text.clear();
                    }
                    this.blame_popover_open = false;
                    this.git_commit_focused = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.close_all_menus();
                    this.notify_dismiss_sibling_menus(cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme.text_primary)
            .font(ui_font)
            .text_size(ui_size)
            .relative()
            .child(self.render_top_bar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .relative()
                    .when(
                        self.settings.show_sidebar && self.file_tree.root.is_some(),
                        |d| d.child(self.render_sidebar(cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .when(
                                self.settings.show_git_graph
                                    && self.settings.git_graph_position == GitGraphPosition::Top,
                                |d| d.child(self.render_git_graph_panel(false, cx)),
                            )
                            .child(self.render_primary_workspace_panes(window, cx))
                            .when(
                                self.settings.show_git_graph
                                    && self.settings.git_graph_position == GitGraphPosition::Bottom,
                                |d| d.child(self.render_git_graph_panel(false, cx)),
                            )
                            .when(self.terminal_open, |d| {
                                d.child(self.render_terminal_drawer(cx))
                            })
                            .when(self.settings.show_status_bar, |d| {
                                d.child(self.render_status_bar(cx))
                            }),
                    )
                    .when(self.git_drawer_open, |d| {
                        d.child(self.render_git_drawer(window, cx))
                    })
                    .when(
                        self.settings.show_sidebar && self.file_tree.root.is_some(),
                        |d| {
                            let sw = self.responsive_panel_width(self.settings.sidebar_width);
                        let linked = !self.settings.independent_header_resize;
                        let seam_active =
                            self.resizing_sidebar || (linked && self.resizing_header);
                        let seam_hover = self.hovering_sidebar_resizer
                            || (linked && self.hovering_header_resizer);
                        d.child(
                            div()
                                .id("sidebar-resizer")
                                .group("sidebar-resize-grp")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(sw - 6.0))
                                .w(px(12.0))
                                .flex()
                                .justify_center()
                                .cursor_col_resize()
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    this.hovering_sidebar_resizer = *hovered;
                                    cx.notify();
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.resizing_sidebar = true;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .w(px(2.0))
                                        .h_full()
                                        .bg(if seam_active {
                                            gpui::rgba(0xffffff55)
                                        } else if seam_hover {
                                            gpui::rgba(0xffffff30)
                                        } else {
                                            gpui::rgba(0x00000000)
                                        }),
                                ),
                        )
                    })
                    .when(
                        !self.settings.show_sidebar && self.file_tree.root.is_some(),
                        |d| {
                        let seam_active = self.resizing_sidebar;
                        let seam_hover = self.hovering_sidebar_resizer;
                        d.child(
                            div()
                                .id("sidebar-reopen-resizer")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(0.0))
                                .w(px(8.0))
                                .flex()
                                .justify_start()
                                .cursor_col_resize()
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    this.hovering_sidebar_resizer = *hovered;
                                    cx.notify();
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.resizing_sidebar = true;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .w(px(2.0))
                                        .h_full()
                                        .bg(if seam_active {
                                            gpui::rgba(0xffffff55)
                                        } else if seam_hover {
                                            gpui::rgba(0xffffff30)
                                        } else {
                                            gpui::rgba(0x00000000)
                                        }),
                                ),
                        )
                    }),
            )
            .when(self.sidebar_menu_open, |d| {
                d.child(self.render_sidebar_menu(window, cx))
            })
            .when(self.split_workspace_menu.is_some(), |d| {
                d.child(self.render_split_workspace_menu(window, cx))
            })
            .when(self.tree_context_menu.is_some(), |d| {
                d.child(self.render_tree_context_menu(window, cx))
            })
            .when(self.split_menu.is_some(), |d| {
                d.child(self.render_split_menu(window, cx))
            })
            .when(self.editor_context_menu.is_some(), |d| {
                d.child(self.render_editor_context_menu(window, cx))
            })
            .when_some(
                self.dragging_tab.and_then(|(p, idx, _, active)| {
                    if active {
                        self.buffers.get(idx).map(|b| (p, idx, b.title.clone()))
                    } else {
                        None
                    }
                }),
                |d, (_p, _idx, title)| {
                    let (left, top, _, _) = self.menu_coords_in_workspace(
                        self.drag_tab_cursor_pos,
                        180.0,
                        120.0,
                        40.0,
                        false,
                        window,
                    );
                    d.child(
                        deferred(
                            div()
                                .id("dragged-tab-preview")
                                .absolute()
                                .top(px((top - 16.0).max(0.0)))
                                .left(px((left - 40.0).max(0.0)))
                                .h(px(40.0))
                                .px(px(14.0))
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border)
                                .opacity(0.68)
                                .shadow_lg()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(render_file_icon(&title))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_primary)
                                        .child(title),
                                )
                                .child(render_icon(Icon::Close, px(11.0), theme.text_muted)),
                        )
                        .with_priority(40),
                    )
                },
            )
            .when(self.blame_popover_open && self.inspected_commit.is_none(), |d| {
                d.when_some(self.render_blame_popover(window, cx), |dd, pop| dd.child(pop))
            })
            .when_some(self.status_message.clone(), |d, msg| {
                d.child(
                    div()
                        .id("toast-pill")
                        .absolute()
                        .bottom(px(36.0))
                        .right(px(20.0))
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(gpui::rgba(0x1c1c1ef2))
                        .border_1()
                        .border_color(gpui::rgb(0x2c2c2c))
                        .shadow_lg()
                        .text_size(px(12.0))
                        .text_color(gpui::white())
                        .child(msg),
                )
            })
            .when(self.palette_mode != PaletteMode::None, |d| {
                d.child(self.render_palette_overlay(cx))
            })
            // Settings Modal
            .when(self.settings_open, |d| {
                let settings = &self.settings;
                let draft_e = self.editor_font_draft.as_str();
                let draft_u = self.ui_font_draft.as_str();
                let s_query = self.settings_search.as_str();
                let ws_name = self.file_tree.root_name.as_str();
                d.child(render_settings_modal(
                    settings,
                    &theme,
                    self.settings_scope,
                    self.file_tree.root.is_some(),
                    self.settings_tab,
                    self.settings_focus,
                    self.theme_dropdown_open,
                    self.recording_keybind.as_deref(),
                    s_query,
                    ws_name,
                    draft_e,
                    draft_u,
                    cx,
                    Self::handle_settings_action,
                ))
            })
            .into_any_element()
    }
}

impl FedWorkspace {
    fn responsive_panel_width(&self, raw: f32) -> f32 {
        let max_w = self
            .workspace_bounds
            .get()
            .map(|b| (f32::from(b.size.width) * 0.45).max(160.0))
            .unwrap_or(520.0);
        raw.min(max_w).round()
    }

    fn render_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let header_w_f = self.responsive_panel_width(if self.settings.independent_header_resize {
            self.settings.header_width
        } else {
            self.settings.sidebar_width
        });
        let header_width = px(header_w_f);
        let project_name = if self.file_tree.root.is_some() {
            self.file_tree.root_name.clone()
        } else {
            "fed".to_string()
        };
        let secondary_branch = self
            .git_snapshot
            .branches
            .iter()
            .find(|b| *b != &self.git_snapshot.branch)
            .cloned();

        div()
            .id("fed-top-bar")
            .relative()
            .h(px(40.0))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(
                div()
                    .w(header_width)
                    .h_full()
                    .px(px(12.0))
                    .bg(theme.bg_sidebar_top)
                    .border_b_1()
                    .border_r_1()
                    .border_color(gpui::rgb(0x24262b))
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .overflow_hidden()
                            .child(icon_btn(
                                "sidebar-menu-btn",
                                Icon::Menu,
                                if self.sidebar_menu_open {
                                    gpui::white().into()
                                } else {
                                    theme.text_secondary
                                },
                                theme,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    let next = !this.sidebar_menu_open;
                                    this.close_all_menus();
                                    this.sidebar_menu_open = next;
                                    this.notify_dismiss_sibling_menus(cx);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .id("sidebar-proj-title")
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(gpui::white())
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pick_open_folder(window, cx);
                                    }))
                                    .child(project_name),
                            )
                            .when(self.git_snapshot.is_repo, |d| {
                                let cur_b = self.git_snapshot.branch.clone();
                                d.child(
                                    div()
                                        .id("sidebar-branch-pill")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(gpui::rgba(0xffffff14))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(11.5))
                                        .text_color(gpui::white())
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.git_drawer_open = !this.git_drawer_open;
                                            if this.git_drawer_open {
                                                this.refresh_git_async(cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child(render_icon(
                                            Icon::SplitBranch,
                                            px(12.0),
                                            gpui::white().into(),
                                        ))
                                        .child(cur_b),
                                )
                                .when_some(secondary_branch, |dd, alt_b| {
                                    let target_b = alt_b.clone();
                                    dd.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(gpui::rgb(0x52525b))
                                            .child("/"),
                                    )
                                    .child(
                                        div()
                                            .id("sidebar-alt-branch-pill")
                                            .px(px(4.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .hover(|s| {
                                                s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::white())
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .text_size(px(11.5))
                                            .text_color(theme.text_muted)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.checkout_git_branch(target_b.clone(), cx);
                                            }))
                                            .child(render_icon(
                                                Icon::GitBranch,
                                                px(11.5),
                                                theme.text_muted,
                                            ))
                                            .child(alt_b),
                                    )
                                })
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w(px(8.0))
                            .when(!self.embedded, |d| {
                                d.window_control_area(WindowControlArea::Drag)
                            }),
                    )
                    .child(icon_btn(
                        "collapse-all-btn",
                        Icon::ChevronsDownUp,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.file_tree.collapse_subfolders();
                            this.save_session(cx);
                            cx.notify();
                        }),
                    )),
            )
            .child({
                let horiz_split = self.split_open
                    && matches!(self.split_layout, SplitLayout::Right | SplitLayout::Left);
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_row()
                    .when(!horiz_split, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_pane_tab_bar(
                                    PaneFocus::Left,
                                    self.active_tab,
                                    true,
                                    window,
                                    cx,
                                )),
                        )
                    })
                    .when(horiz_split && self.split_layout == SplitLayout::Right, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_pane_tab_bar(
                                    PaneFocus::Left,
                                    self.active_tab,
                                    false,
                                    window,
                                    cx,
                                )),
                        )
                        .child(div().w(px(1.0)).h_full().bg(theme.border_subtle))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_pane_tab_bar(
                                    PaneFocus::Right,
                                    self.right_tab.or(self.active_tab),
                                    true,
                                    window,
                                    cx,
                                )),
                        )
                    })
                    .when(horiz_split && self.split_layout == SplitLayout::Left, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_pane_tab_bar(
                                    PaneFocus::Right,
                                    self.right_tab.or(self.active_tab),
                                    false,
                                    window,
                                    cx,
                                )),
                        )
                        .child(div().w(px(1.0)).h_full().bg(theme.border_subtle))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.render_pane_tab_bar(
                                    PaneFocus::Left,
                                    self.active_tab,
                                    true,
                                    window,
                                    cx,
                                )),
                        )
                    })
            })
            .child({
                let linked = !self.settings.independent_header_resize;
                let seam_active = self.resizing_header || (linked && self.resizing_sidebar);
                let seam_hover =
                    self.hovering_header_resizer || (linked && self.hovering_sidebar_resizer);
                div()
                    .id("header-resizer")
                    .group("header-resize-grp")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(header_w_f - 6.0))
                    .w(px(12.0))
                    .flex()
                    .justify_center()
                    .cursor_col_resize()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.hovering_header_resizer = *hovered;
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.resizing_header = true;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(2.0))
                            .h_full()
                            .bg(if seam_active {
                                gpui::rgba(0xffffff55)
                            } else if seam_hover {
                                gpui::rgba(0xffffff30)
                            } else {
                                gpui::rgba(0x00000000)
                            }),
                    )
            })
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let width = px(self.responsive_panel_width(self.settings.sidebar_width));
        let active_path = self.active_buffer().and_then(|b| b.path.clone());

        let search_q = self.sidebar_search.trim().to_lowercase();
        let filtered_files = if !search_q.is_empty() {
            Some(self.file_tree.search_files(&search_q, 60))
        } else {
            None
        };

        div()
            .w(width)
            .h_full()
            .relative()
            .border_r_1()
            .border_color(gpui::rgb(0x24262b))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .child(
                        div().flex_1().bg(gpui::linear_gradient(
                            180.0,
                            gpui::linear_color_stop(theme.bg_sidebar_top, 0.0),
                            gpui::linear_color_stop(theme.bg_sidebar_mid, 1.0),
                        )),
                    )
                    .child(
                        div().flex_1().bg(gpui::linear_gradient(
                            180.0,
                            gpui::linear_color_stop(theme.bg_sidebar_mid, 0.0),
                            gpui::linear_color_stop(theme.bg_sidebar_bottom, 1.0),
                        )),
                    ),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(gpui::rgba(0xffffff0f))
                    .child(
                        div()
                            .id("file-search-input")
                            .h(px(28.0))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .px(px(9.0))
                            .rounded(px(6.0))
                            .bg(gpui::rgba(0x00000040))
                            .border_1()
                            .border_color(if self.sidebar_search_focused {
                                gpui::rgba(0xffffff33)
                            } else {
                                gpui::rgba(0xffffff14)
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.editor_focused = false;
                                    this.sidebar_search_focused = true;
                                    this.cursor_blink_on = true;
                                    this.git_commit_focused = false;
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .min_w_0()
                                    .flex_1()
                                    .child(render_icon(
                                        Icon::Search,
                                        px(13.0),
                                        theme.text_muted,
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h(px(16.0))
                                            .overflow_hidden()
                                            .flex()
                                            .items_center()
                                            .whitespace_nowrap()
                                            .line_height(px(16.0))
                                            .text_size(px(12.0))
                                            .child(render_input_field(
                                                &self.sidebar_search,
                                                "Search files...",
                                                self.sidebar_search_focused && self.cursor_blink_on,
                                                gpui::white().into(),
                                                theme.text_muted,
                                                gpui::white().into(),
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .px(px(4.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(gpui::rgba(0xffffff0f))
                                    .text_size(px(10.0))
                                    .text_color(theme.text_muted)
                                    .child("Ctrl+K"),
                            ),
                    ),
            )
            .when(
                matches!(self.tree_prompt, TreePrompt::NewFile(_) | TreePrompt::NewFolder(_)),
                |d| {
                    let label = match &self.tree_prompt {
                        TreePrompt::NewFile(_) => "New file name",
                        TreePrompt::NewFolder(_) => "New folder name",
                        _ => "",
                    };
                    d.child(
                        div()
                            .mx(px(10.0))
                            .mt(px(8.0))
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(gpui::rgba(0x00000044))
                            .border_1()
                            .border_color(gpui::rgba(0xffffff1a))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(theme.bg_editor)
                                    .border_1()
                                    .border_color(gpui::rgba(0xffffff33))
                                    .text_size(px(12.0))
                                    .child(render_input_field(
                                        &self.tree_prompt_text,
                                        "",
                                        true,
                                        theme.text_primary,
                                        theme.text_dim,
                                        gpui::white().into(),
                                    )),
                            ),
                    )
                },
            )
            // Tree or Search Results
            .child(if self.file_tree.root.is_none() {
                div()
                    .flex_1()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_muted)
                            .child("No folder opened."),
                    )
                    .child(
                        div()
                            .id("sidebar-open-folder")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(gpui::rgba(0xffffff12))
                            .border_1()
                            .border_color(gpui::rgba(0xffffff14))
                            .hover(|s| s.bg(gpui::rgba(0xffffff1c)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .text_size(px(12.0))
                            .text_color(gpui::white())
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_open_folder(window, cx);
                            }))
                            .child(render_icon(
                                Icon::FolderOpen,
                                px(14.0),
                                theme.text_secondary,
                            ))
                            .child("Open Folder"),
                    )
                    .into_any_element()
            } else if let Some(matches) = filtered_files {
                div()
                    .id("sidebar-search-results")
                    .flex_1()
                    .overflow_y_scroll()
                    .py(px(6.0))
                    .children(matches.into_iter().enumerate().map(|(i, wf)| {
                        let p = wf.path.clone();
                        let is_active = active_path.as_ref() == Some(&p);
                        let icon_name = wf.file_name.clone();
                        div()
                            .id(("search-file", i))
                            .h(px(26.0))
                            .px(px(12.0))
                            .bg(if is_active {
                                theme.bg_active_row
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| s.bg(theme.bg_hover))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.sidebar_search.clear();
                                this.sidebar_search_focused = false;
                                this.open_file_path(p.clone(), window, cx);
                            }))
                            .child(render_file_icon(&icon_name))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(if is_active {
                                        gpui::white().into()
                                    } else {
                                        theme.text_secondary
                                    })
                                    .child(wf.rel_path.clone()),
                            )
                    }))
                    .into_any_element()
            } else {
                let theme_cloned = theme.clone();
                let entry_count = self.file_tree.visible_entries.len();
                let root_drop = self.file_tree.root.clone();
                let tree_sb_metrics = {
                    let base = self.tree_scroll_handle.0.borrow().base_handle.clone();
                    let bounds = base.bounds();
                    let viewport_h = f32::from(bounds.size.height);
                    let total_h = entry_count as f32 * 25.0 + 8.0;
                    if (self.tree_scrollbar_visible || self.dragging_tree_scrollbar)
                        && viewport_h > 1.0
                        && total_h > viewport_h + 1.0
                    {
                        let max_scroll = (total_h - viewport_h).max(1.0);
                        let scroll_y = (-f32::from(base.offset().y)).clamp(0.0, max_scroll);
                        let track_h = (viewport_h - 8.0).max(1.0);
                        let thumb_h = ((viewport_h / total_h) * track_h).clamp(24.0, track_h);
                        let avail = (track_h - thumb_h).max(1.0);
                        let thumb_y = 4.0 + (scroll_y / max_scroll) * avail;
                        Some((bounds, max_scroll, thumb_y, thumb_h, avail))
                    } else {
                        None
                    }
                };
                div()
                    .id("file-tree-drop-area")
                    .relative()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if *hovered {
                            if !this.tree_hovered {
                                this.tree_hovered = true;
                                this.tree_hover_seq = this.tree_hover_seq.wrapping_add(1);
                                let seq = this.tree_hover_seq;
                                cx.spawn(async move |ws, cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(1000))
                                        .await;
                                    let _ = ws.update(cx, |this, cx| {
                                        if this.tree_hovered && this.tree_hover_seq == seq {
                                            this.tree_scrollbar_visible = true;
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                            }
                        } else {
                            this.tree_hovered = false;
                            this.tree_hover_seq = this.tree_hover_seq.wrapping_add(1);
                            if !this.dragging_tree_scrollbar && this.tree_scrollbar_visible {
                                this.tree_scrollbar_visible = false;
                                cx.notify();
                            }
                        }
                    }))
                    .on_drop(cx.listener(move |this, drag: &DraggedTreeEntry, window, cx| {
                        if let Some(root) = root_drop.as_ref() {
                            this.move_tree_entry(&drag.path, root, window, cx);
                        }
                    }))
                    .child(
                        uniform_list(
                            "file-tree-list",
                            entry_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                                let rename_target = match &this.tree_prompt {
                                    TreePrompt::Rename(p) => Some(p.clone()),
                                    _ => None,
                                };
                                let rename_field = this.tree_prompt_text.clone();
                                let mut items = Vec::with_capacity(range.len());
                                for idx in range {
                                    let Some(entry) =
                                        this.file_tree.visible_entries.get(idx).cloned()
                                    else {
                                        continue;
                                    };
                                    let is_active = active_path.as_ref() == Some(&entry.path);
                                    let is_renaming = rename_target.as_ref() == Some(&entry.path);
                                    let is_root = entry.depth == 0;
                                    let is_ignored = matches!(
                                        entry.name.as_str(),
                                        "node_modules" | "dist" | "target" | ".next" | ".git"
                                    );
                                    let path_click = entry.path.clone();
                                    let path_ctx = entry.path.clone();
                                    let path_new = entry.path.clone();
                                    let path_rename = entry.path.clone();
                                    let name_rename = entry.name.clone();
                                    let drop_dir = if entry.is_dir {
                                        entry.path.clone()
                                    } else {
                                        entry
                                            .path
                                            .parent()
                                            .unwrap_or(&entry.path)
                                            .to_path_buf()
                                    };
                                    let drag_entry = DraggedTreeEntry {
                                        path: entry.path.clone(),
                                        name: entry.name.clone(),
                                        is_dir: entry.is_dir,
                                        bg: theme_cloned.bg_surface,
                                        border: theme_cloned.border,
                                        text: theme_cloned.text_primary,
                                    };
                                    let is_dir = entry.is_dir;
                                    let entry_name = entry.name.clone();

                                    items.push(
                                        div()
                                            .id(("tree-row", idx))
                                            .group("tree-row-group")
                                            .relative()
                                            .h(px(25.0))
                                            .w_full()
                                            .pl(if is_root {
                                                px(12.0)
                                            } else {
                                                px(19.0)
                                            })
                                            .pr(px(8.0))
                                            .flex()
                                            .items_center()
                                            .bg(if is_active {
                                                theme_cloned.bg_active_row
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .hover(|s| s.bg(theme_cloned.bg_hover))
                                            .drag_over::<DraggedTreeEntry>(|s, _, _, _| {
                                                s.bg(gpui::rgba(0xffffff1a))
                                            })
                                            .on_drop(cx.listener(
                                                move |this, drag: &DraggedTreeEntry, window, cx| {
                                                    cx.stop_propagation();
                                                    this.move_tree_entry(
                                                        &drag.path,
                                                        &drop_dir,
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .when(!is_root && !is_renaming, |row| {
                                                row.on_drag(drag_entry, |d, _, _, cx| {
                                                    cx.new(|_| d.clone())
                                                })
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.tree_context_menu = None;
                                                if is_dir {
                                                    this.file_tree.toggle_dir(&path_click);
                                                    this.save_session(cx);
                                                    cx.notify();
                                                } else {
                                                    this.open_file_path(
                                                        path_click.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .on_mouse_down(
                                                MouseButton::Right,
                                                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.editor_focused = false;
                                                    this.close_all_menus();
                                                    this.tree_context_menu = Some(TreeContextMenu {
                                                        path: path_ctx.clone(),
                                                        is_dir,
                                                        position: e.position,
                                                    });
                                                    this.notify_dismiss_sibling_menus(cx);
                                                    cx.notify();
                                                }),
                                            )
                                    .when(entry.depth > 0, |row| {
                                        let parent_guides = entry.depth.saturating_sub(1);
                                        row.children((0..parent_guides).map(|_| {
                                            div()
                                                .w(px(19.0))
                                                .h_full()
                                                .border_l_1()
                                                .border_color(gpui::rgba(0xffffff12))
                                                .flex_shrink_0()
                                        }))
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h_full()
                                                .border_l_1()
                                                .border_color(gpui::rgba(0xffffff12))
                                                .flex_shrink_0(),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.0))
                                            .child(if is_dir {
                                                render_icon(
                                                    if entry.is_expanded {
                                                        Icon::FolderOpen
                                                    } else {
                                                        Icon::Folder
                                                    },
                                                    px(14.0),
                                                    if is_ignored {
                                                        gpui::rgb(0x52525b).into()
                                                    } else {
                                                        gpui::rgb(0x8e8e93).into()
                                                    },
                                                )
                                                .into_any_element()
                                            } else {
                                                render_file_icon(&entry_name)
                                                    .into_any_element()
                                            })
                                            .child(if is_renaming {
                                                div()
                                                    .id(("rename-inline", idx))
                                                    .flex_1()
                                                    .min_w_0()
                                                    .px(px(4.0))
                                                    .py(px(1.0))
                                                    .rounded(px(3.5))
                                                    .bg(gpui::rgba(0xffffff0e))
                                                    .border_1()
                                                    .border_color(gpui::rgba(0xffffff2c))
                                                    .text_size(px(12.5))
                                                    .cursor_text()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, _, cx| cx.stop_propagation(),
                                                    )
                                                    .child(render_input_field(
                                                        &rename_field,
                                                        "",
                                                        true,
                                                        gpui::white().into(),
                                                        theme_cloned.text_dim,
                                                        gpui::white().into(),
                                                    ))
                                                    .into_any_element()
                                            } else {
                                                div()
                                                    .flex_1()
                                                    .truncate()
                                                    .text_size(px(12.5))
                                                    .text_color(if is_active {
                                                        gpui::white().into()
                                                    } else if is_ignored {
                                                        gpui::rgb(0x52525b).into()
                                                    } else if is_dir {
                                                        theme_cloned.text_primary
                                                    } else {
                                                        theme_cloned.text_secondary
                                                    })
                                                    .child(entry.name)
                                                    .into_any_element()
                                            }),
                                    )
                                    .when(!is_renaming, |row| {
                                        row.child(
                                            div()
                                                .absolute()
                                                .right(px(6.0))
                                                .flex()
                                                .items_center()
                                                .gap(px(2.0))
                                                .opacity(0.0)
                                                .group_hover("tree-row-group", |s| s.opacity(1.0))
                                                .when(is_dir, |d| {
                                                    d.child(row_micro_btn(
                                                        ("row-add", idx),
                                                        Icon::Plus,
                                                        &theme_cloned,
                                                        cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.editor_focused = false;
                                                            this.tree_context_menu = None;
                                                            this.tree_prompt = TreePrompt::NewFile(
                                                                path_new.clone(),
                                                            );
                                                            this.tree_prompt_text.clear();
                                                            cx.notify();
                                                        }),
                                                    ))
                                                })
                                                .child(row_micro_btn(
                                                    ("row-ren", idx),
                                                    Icon::Edit,
                                                    &theme_cloned,
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.editor_focused = false;
                                                        this.tree_context_menu = None;
                                                        this.tree_prompt = TreePrompt::Rename(
                                                            path_rename.clone(),
                                                        );
                                                        this.tree_prompt_text.set_stem_selected(
                                                            name_rename.clone(),
                                                            is_dir,
                                                        );
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                    }),
                            );
                        }
                        items
                    }),
                        )
                        .track_scroll(&self.tree_scroll_handle)
                        .flex_1()
                        .h_full()
                        .py(px(4.0)),
                    )
                    .when_some(tree_sb_metrics, |d, (bounds, max_scroll, thumb_y, thumb_h, avail)| {
                        let base = self.tree_scroll_handle.0.borrow().base_handle.clone();
                        let is_dragging = self.dragging_tree_scrollbar;
                        d.child(
                            div()
                                .id("tree-scrollbar-track")
                                .group("tree-sb-grp")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(px(2.0))
                                .w(px(8.0))
                                .cursor_default()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let local_y =
                                            f32::from(e.position.y) - f32::from(bounds.origin.y);
                                        if local_y >= thumb_y && local_y <= thumb_y + thumb_h {
                                            this.tree_scrollbar_grab_offset = local_y - thumb_y;
                                        } else {
                                            this.tree_scrollbar_grab_offset = thumb_h * 0.5;
                                            let new_top = (local_y - 4.0 - thumb_h * 0.5)
                                                .clamp(0.0, avail);
                                            let new_scroll =
                                                ((new_top / avail) * max_scroll).clamp(0.0, max_scroll);
                                            base.set_offset(point(base.offset().x, px(-new_scroll)));
                                        }
                                        this.dragging_tree_scrollbar = true;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(1.0))
                                        .top(px(thumb_y))
                                        .h(px(thumb_h))
                                        .w(px(if is_dragging { 5.5 } else { 4.0 }))
                                        .rounded_full()
                                        .bg(if is_dragging {
                                            gpui::rgba(0xffffff52)
                                        } else {
                                            gpui::rgba(0xffffff2c)
                                        })
                                        .group_hover("tree-sb-grp", |s| {
                                            s.w(px(5.5)).bg(gpui::rgba(0xffffff4c))
                                        }),
                                ),
                        )
                    })
                    .into_any_element()
            })
    }

    fn render_primary_workspace_panes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let border_col = self.theme.border_subtle;
        if let Some(ref commit) = self.inspected_commit {
            self.render_commit_inspector(commit, cx).into_any_element()
        } else if self.settings.show_git_graph
            && self.settings.git_graph_position == GitGraphPosition::Page
            && self.git_graph_active
        {
            self.render_git_graph_panel(true, cx).into_any_element()
        } else if !self.split_open {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .child(self.render_pane(PaneFocus::Left, window, cx))
                .into_any_element()
        } else {
            match self.split_layout {
                SplitLayout::Right => div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.render_pane(PaneFocus::Left, window, cx))
                    .child(div().w(px(1.0)).h_full().bg(border_col))
                    .child(self.render_pane(PaneFocus::Right, window, cx))
                    .into_any_element(),
                SplitLayout::Left => div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.render_pane(PaneFocus::Right, window, cx))
                    .child(div().w(px(1.0)).h_full().bg(border_col))
                    .child(self.render_pane(PaneFocus::Left, window, cx))
                    .into_any_element(),
                SplitLayout::Down => div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_pane(PaneFocus::Left, window, cx))
                    .child(div().h(px(1.0)).w_full().bg(border_col))
                    .child(self.render_pane(PaneFocus::Right, window, cx))
                    .into_any_element(),
                SplitLayout::Up => div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_pane(PaneFocus::Right, window, cx))
                    .child(div().h(px(1.0)).w_full().bg(border_col))
                    .child(self.render_pane(PaneFocus::Left, window, cx))
                    .into_any_element(),
            }
        }
    }

    fn render_workspace_split_view(
        &mut self,
        sec_ws: gpui::Entity<FedWorkspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let horizontal = matches!(
            self.secondary_workspace_layout,
            SplitLayout::Right | SplitLayout::Left
        );
        let primary_first = matches!(
            self.secondary_workspace_layout,
            SplitLayout::Right | SplitLayout::Down
        );
        let primary_frac = self.workspace_split_ratio.clamp(0.2, 0.8);
        let secondary_frac = (1.0 - primary_frac).clamp(0.2, 0.8);
        let bounds_ref = self.workspace_split_bounds.clone();
        let seam_col = if self.resizing_workspace_split {
            gpui::rgba(0xffffff55)
        } else if self.hovering_workspace_split_resizer {
            gpui::rgba(0xffffff30)
        } else {
            gpui::rgba(0x00000000)
        };
        let border_col = self.theme.border_subtle;
        let seam_frac = if primary_first {
            primary_frac
        } else {
            secondary_frac
        };

        let primary_el = {
            let base = div()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(self.render_single_workspace_root(window, cx));
            if horizontal {
                base.h_full().w(gpui::relative(primary_frac))
            } else {
                base.w_full().h(gpui::relative(primary_frac))
            }
        };

        let secondary_el = {
            let base = div()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(sec_ws);
            if horizontal {
                base.h_full().w(gpui::relative(secondary_frac))
            } else {
                base.w_full().h(gpui::relative(secondary_frac))
            }
        };

        let divider = if horizontal {
            div().w(px(1.0)).h_full().flex_shrink_0().bg(border_col)
        } else {
            div().h(px(1.0)).w_full().flex_shrink_0().bg(border_col)
        };

        let resizer_hit = {
            let r = div()
                .id("workspace-split-resizer")
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.hovering_workspace_split_resizer = *hovered;
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.resizing_workspace_split = true;
                        cx.notify();
                    }),
                );
            if horizontal {
                r.top_0()
                    .bottom_0()
                    .left(gpui::relative(seam_frac))
                    .ml(px(-5.0))
                    .w(px(10.0))
                    .cursor_col_resize()
                    .child(div().w(px(2.0)).h_full().bg(seam_col))
            } else {
                r.left_0()
                    .right_0()
                    .top(gpui::relative(seam_frac))
                    .mt(px(-5.0))
                    .h(px(10.0))
                    .cursor_row_resize()
                    .child(div().h(px(2.0)).w_full().bg(seam_col))
            }
        };

        let mut container = div()
            .id("fed-workspace-split-root")
            .size_full()
            .relative()
            .flex()
            .overflow_hidden()
            .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_ref.set(Some(bounds));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        if horizontal {
            container = container.flex_row();
        } else {
            container = container.flex_col();
        }
        let container = if primary_first {
            container.child(primary_el).child(divider).child(secondary_el)
        } else {
            container.child(secondary_el).child(divider).child(primary_el)
        };
        container.child(resizer_hit).into_any_element()
    }

    fn render_pane(
        &mut self,
        pane: PaneFocus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let tab_idx = match pane {
            PaneFocus::Left => self.active_tab,
            PaneFocus::Right => self.right_tab.or(self.active_tab),
        };
        let is_pane_focused = self.focused_pane == pane;
        let has_tab = tab_idx.is_some();
        let is_vert_secondary = self.split_open
            && pane == PaneFocus::Right
            && matches!(self.split_layout, SplitLayout::Down | SplitLayout::Up);
        let is_preview = tab_idx
            .and_then(|i| self.buffers.get(i))
            .is_some_and(is_markdown_buffer)
            && match pane {
                PaneFocus::Left => self.left_preview,
                PaneFocus::Right => self.right_preview,
            };

        div()
            .id(match pane {
                PaneFocus::Left => "pane-left",
                PaneFocus::Right => "pane-right",
            })
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(theme.bg_editor)
            .flex()
            .flex_col()
            .overflow_hidden()
            .relative()
            .when(is_vert_secondary, |d| {
                d.child(self.render_pane_tab_bar(pane, tab_idx, false, window, cx))
            })
            .when(has_tab, |d| {
                d.child(self.render_pane_breadcrumb(tab_idx, is_preview))
            })
            .child(if let Some(t_idx) = tab_idx {
                if is_preview {
                    let md_src = self
                        .buffers
                        .get(t_idx)
                        .map(|b| b.rope.to_string())
                        .unwrap_or_default();
                    let base_dir = self
                        .buffers
                        .get(t_idx)
                        .and_then(|b| b.path.as_ref())
                        .and_then(|p| p.parent())
                        .map(|p| p.to_path_buf())
                        .or_else(|| self.file_tree.root.clone());
                    return div()
                        .id(match pane {
                            PaneFocus::Left => "pane-left",
                            PaneFocus::Right => "pane-right",
                        })
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .bg(theme.bg_editor)
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .relative()
                        .when(is_vert_secondary, |d| {
                            d.child(self.render_pane_tab_bar(pane, tab_idx, false, window, cx))
                        })
                        .when(has_tab, |d| {
                            d.child(self.render_pane_breadcrumb(tab_idx, true))
                        })
                        .child(render_markdown_preview(
                            &md_src,
                            base_dir.as_deref(),
                            &self.settings.ui_font_family,
                            &self.settings.editor_font_family,
                            &theme,
                        ));
                }
                let entity = cx.entity().clone();
                let bounds_cell = match pane {
                    PaneFocus::Left => self.editor_bounds.clone(),
                    PaneFocus::Right => self.right_editor_bounds.clone(),
                };
                let theme_paint = theme.clone();

                let inline_blame_for_pane = if is_pane_focused {
                    self.inline_blame_text_for(t_idx)
                } else {
                    None
                };
                let blame_cell = if is_pane_focused {
                    Some(self.blame_hit_bounds.clone())
                } else {
                    None
                };

                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id(match pane {
                                PaneFocus::Left => "editor-canvas-left",
                                PaneFocus::Right => "editor-canvas-right",
                            })
                            .size_full()
                            .cursor_text()
                            .when(
                                self.hovered_scrollbar == Some(pane)
                                    || self.dragging_scrollbar == Some(pane),
                                |d| d.cursor_default(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, e, window, cx| {
                                    this.on_pane_mouse_down(pane, e, window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.focused_pane = pane;
                                    this.editor_focused = true;
                                    this.close_all_menus();
                                    this.editor_context_menu = Some(EditorContextMenu {
                                        pane,
                                        position: e.position,
                                    });
                                    this.notify_dismiss_sibling_menus(cx);
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }),
                            )
                            .on_scroll(cx.listener(move |this, e, window, cx| {
                                this.on_pane_scroll(pane, e, window, cx);
                            }))
                            .child(
                                canvas(
                                    move |bounds, window, cx| {
                                        bounds_cell.set(Some(bounds));
                                        entity.update(cx, |this, _cx| {
                                            let settings = this.settings.clone();
                                            let matches = this.find.matches.clone();
                                            let active_m = this.find.active_match;
                                            let blame_ref = inline_blame_for_pane.as_deref();
                                            let blame_hovered = this.blame_hover_hit;
                                            this.buffers.get_mut(t_idx).map(|buf| {
                                                prepare_editor_paint(
                                                    bounds,
                                                    buf,
                                                    &settings,
                                                    &theme_paint,
                                                    &matches,
                                                    active_m,
                                                    blame_ref,
                                                    blame_hovered,
                                                    window,
                                                )
                                            })
                                        })
                                    },
                                    {
                                        let entity_paint = cx.entity().clone();
                                        move |_bounds, prepared, window, cx| {
                                            if let Some(prep) = prepared {
                                                let (settings, theme, is_focused, sb_hot) =
                                                    entity_paint.read_with(cx, |ws, _cx| {
                                                        (
                                                            ws.settings.clone(),
                                                            ws.theme.clone(),
                                                            is_pane_focused
                                                                && ws.editor_focused
                                                                && ws.focus_handle.is_focused(window)
                                                                && !ws.settings_open
                                                                && !ws.sidebar_search_focused
                                                                && !ws.git_commit_focused
                                                                && ws.palette_mode
                                                                    == PaletteMode::None
                                                                && ws.inspected_commit.is_none(),
                                                            ws.hovered_scrollbar == Some(pane)
                                                                || ws.dragging_scrollbar
                                                                    == Some(pane),
                                                        )
                                                    });
                                                paint_editor(
                                                    prep,
                                                    &settings,
                                                    &theme,
                                                    is_focused,
                                                    sb_hot,
                                                    blame_cell.as_ref(),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }
                                    },
                                )
                                .size_full(),
                            ),
                    )
                    .when(self.find.open && is_pane_focused, |d| {
                        d.child(self.render_find_bar(cx))
                    })
                    .into_any_element()
            } else {
                self.render_home_cards(cx).into_any_element()
            })
    }

    fn render_pane_tab_bar(
        &self,
        pane: PaneFocus,
        pane_active_tab: Option<usize>,
        show_win_controls: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let is_max = window.is_maximized();

        div()
            .id(("tab-bar", pane as usize))
            .h(px(40.0))
            .w_full()
            .bg(theme.bg_chrome)
            .border_b_1()
            .border_color(theme.border_subtle)
            .flex()
            .items_center()
            .justify_between()
            .overflow_hidden()
            // Tabs + draggable tail
            .child({
                let has_graph_tab = self.settings.show_git_graph
                    && self.settings.git_graph_position == GitGraphPosition::Page;
                let is_graph_page = has_graph_tab && self.git_graph_active;
                let show_get_started_tab = pane == PaneFocus::Left
                    && self.buffers.is_empty()
                    && !has_graph_tab
                    && self.inspected_commit.is_none();
                div()
                    .id(("tab-strip", pane as usize))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_x_scroll()
                    .when(show_get_started_tab, |d| {
                        d.child(
                            div()
                                .id("tab-get-started")
                                .h_full()
                                .px(px(14.0))
                                .border_r_1()
                                .border_color(theme.border_subtle)
                                .bg(theme.bg_active_tab)
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(render_icon(Icon::File, px(13.0), theme.text_secondary))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(gpui::white())
                                        .child("Get Started"),
                                ),
                        )
                    })
                    .children(self.buffers.iter().enumerate().map(|(idx, buf)| {
                        let active = pane_active_tab == Some(idx)
                            && !(pane == PaneFocus::Left && is_graph_page);
                        let dirty = buf.dirty;
                        let title = buf.title.clone();
                        let is_dragging_this = self
                            .dragging_tab
                            .is_some_and(|(p, d_idx, _, act)| act && p == pane && d_idx == idx);
                        let is_drop_target = self
                            .dragging_tab
                            .is_some_and(|(p, d_idx, _, act)| act && p == pane && d_idx != idx)
                            && self.drag_tab_hover_index == Some(idx);

                        div()
                            .id((if pane == PaneFocus::Left { "ltab" } else { "rtab" }, buf.id))
                            .h_full()
                            .px(px(14.0))
                            .border_r_1()
                            .border_color(theme.border_subtle)
                            .when(is_drop_target, |d| {
                                d.border_l_2().border_color(gpui::rgba(0xffffff88))
                            })
                            .when(is_dragging_this, |d| d.opacity(0.42))
                            .bg(if active {
                                theme.bg_active_tab
                            } else {
                                theme.bg_chrome
                            })
                            .hover(|s| {
                                if active {
                                    s
                                } else {
                                    s.bg(gpui::rgba(0xffffff08))
                                }
                            })
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, e: &MouseDownEvent, _, _| {
                                    if f32::from(e.position.y) >= 8.0 {
                                        this.dragging_tab = Some((pane, idx, e.position, false));
                                        this.drag_tab_cursor_pos = e.position;
                                    }
                                }),
                            )
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered
                                    && this
                                        .dragging_tab
                                        .is_some_and(|(p, _, _, act)| act && p == pane)
                                {
                                    this.drag_tab_hover_index = Some(idx);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |this, _, window, cx| {
                                    this.close_tab(idx, window, cx);
                                }),
                            )
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                                this.inspected_commit = None;
                                this.git_graph_active = false;
                                this.editor_focused = true;
                                if e.click_count() >= 2
                                    && let Some(b) = this.buffers.get_mut(idx)
                                {
                                    b.is_preview = false;
                                }
                                this.focused_pane = pane;
                                if pane == PaneFocus::Left {
                                    this.active_tab = Some(idx);
                                } else {
                                    this.right_tab = Some(idx);
                                }
                                this.sync_window_title(window);
                                this.refresh_find_matches();
                                this.request_inline_blame(cx);
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }))
                            .child(render_file_icon(&title))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .text_color(if active {
                                        gpui::white().into()
                                    } else {
                                        theme.text_muted
                                    })
                                    .child(title),
                            )
                            .when(dirty, |d| {
                                d.child(
                                    div()
                                        .w(px(5.0))
                                        .h(px(5.0))
                                        .rounded(px(3.0))
                                        .bg(theme.modified),
                                )
                            })
                            .child(
                                div()
                                    .id((
                                        if pane == PaneFocus::Left {
                                            "ltab-x"
                                        } else {
                                            "rtab-x"
                                        },
                                        buf.id,
                                    ))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(gpui::rgba(0xffffff12)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_tab(idx, window, cx);
                                    }))
                                    .child(render_icon(Icon::Close, px(11.0), theme.text_muted)),
                            )
                    }))
                    .when(pane == PaneFocus::Left && has_graph_tab, |d| {
                        d.child(
                            div()
                                .id("tab-git-graph")
                                .h_full()
                                .px(px(14.0))
                                .border_r_1()
                                .border_color(theme.border_subtle)
                                .bg(if is_graph_page {
                                    theme.bg_active_tab
                                } else {
                                    theme.bg_chrome
                                })
                                .hover(|s| {
                                    if is_graph_page {
                                        s
                                    } else {
                                        s.bg(gpui::rgba(0xffffff08))
                                    }
                                })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspected_commit = None;
                                    this.git_graph_active = true;
                                    this.editor_focused = false;
                                    this.refresh_git_async(cx);
                                    if this.git_graph_selected_hash.is_none()
                                        && let Some(first_hash) =
                                            this.git_snapshot.history.first().map(|c| c.hash.clone())
                                    {
                                        this.select_git_graph_commit(first_hash, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(render_icon(
                                    Icon::GitCommit,
                                    px(13.0),
                                    if is_graph_page {
                                        theme.text_secondary
                                    } else {
                                        theme.text_muted
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if is_graph_page {
                                            gpui::white().into()
                                        } else {
                                            theme.text_muted
                                        })
                                        .child("Git Graph"),
                                )
                                .child(
                                    div()
                                        .id("tab-close-git-graph")
                                        .w(px(18.0))
                                        .h(px(18.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(gpui::rgba(0xffffff12)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.settings.show_git_graph = false;
                                            this.git_graph_active = false;
                                            this.editor_focused = true;
                                            this.save_settings(cx);
                                            cx.notify();
                                        }))
                                        .child(render_icon(
                                            Icon::Close,
                                            px(11.0),
                                            theme.text_muted,
                                        )),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w(px(40.0))
                            .when(!self.embedded, |d| {
                                d.window_control_area(WindowControlArea::Drag)
                            }),
                    )
            })
            .child(
                div()
                    .h_full()
                    .pl(px(8.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .when(!show_win_controls, |d| d.pr(px(10.0)))
                            .when(show_win_controls, |d| d.pr(px(6.0)))
                            .when(pane == PaneFocus::Left, |d| {
                                let pane_is_md = pane_active_tab
                                    .and_then(|i| self.buffers.get(i))
                                    .is_some_and(is_markdown_buffer);
                                let pane_previewing = self.left_preview && pane_is_md;
                                d.when(pane_is_md, |dd| {
                                    dd.child(
                                        div()
                                            .id("preview-md-btn-left")
                                            .relative()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(6.0))
                                            .bg(if pane_previewing {
                                                gpui::rgba(0xffffff16)
                                            } else {
                                                gpui::rgba(0x00000000)
                                            })
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                                this.preview_hover_pane = if *hovered {
                                                    Some(PaneFocus::Left)
                                                } else if this.preview_hover_pane == Some(PaneFocus::Left) {
                                                    None
                                                } else {
                                                    this.preview_hover_pane
                                                };
                                                cx.notify();
                                            }))
                                            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                                                if e.modifiers().alt {
                                                    this.split_open = true;
                                                    this.split_layout = SplitLayout::Right;
                                                    this.right_tab = this.active_tab;
                                                    this.right_preview = true;
                                                    this.focused_pane = PaneFocus::Right;
                                                } else {
                                                    this.left_preview = !this.left_preview;
                                                }
                                                cx.notify();
                                            }))
                                            .child(render_icon(
                                                Icon::Eye,
                                                px(14.0),
                                                if pane_previewing {
                                                    gpui::white().into()
                                                } else {
                                                    theme.text_muted
                                                },
                                            ))
                                            .when(self.preview_hover_pane == Some(PaneFocus::Left), |b| {
                                                b.child(render_preview_tooltip())
                                            }),
                                    )
                                })
                                .when(
                                    show_win_controls
                                        && self.settings.git_graph_button_position
                                            == GitGraphButtonPosition::Top,
                                    |d| d.child(self.render_git_graph_button("top-git-graph-btn", cx)),
                                )
                                .child(icon_btn(
                                    "copy-code-btn",
                                    Icon::Copy,
                                    theme.text_muted,
                                    theme,
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(buf) = this.active_buffer() {
                                            let text = buf.rope.to_string();
                                            let title = buf.title.clone();
                                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                                            this.show_toast(format!("Copied {}", title), cx);
                                        }
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("split-toggle-btn")
                                        .group("split-btn-grp")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_split(cx);
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.tree_context_menu = None;
                                                this.split_menu = Some(e.position);
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            render_icon(
                                                Icon::Columns2,
                                                px(14.0),
                                                if self.split_open {
                                                    gpui::white().into()
                                                } else {
                                                    theme.text_muted
                                                },
                                            )
                                            .group_hover("split-btn-grp", |s| {
                                                s.text_color(gpui::white())
                                            }),
                                        ),
                                )
                                .child(icon_btn(
                                    "run-code-btn",
                                    Icon::Play,
                                    if self.terminal_open {
                                        gpui::white().into()
                                    } else {
                                        theme.text_muted
                                    },
                                    theme,
                                    cx.listener(|this, _, _, cx| {
                                        this.run_active_file(cx);
                                    }),
                                ))
                            })
                            .when(pane == PaneFocus::Right, |d| {
                                let pane_is_md = pane_active_tab
                                    .and_then(|i| self.buffers.get(i))
                                    .is_some_and(is_markdown_buffer);
                                let pane_previewing = self.right_preview && pane_is_md;
                                d.when(pane_is_md, |dd| {
                                    dd.child(
                                        div()
                                            .id("preview-md-btn-right")
                                            .relative()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(6.0))
                                            .bg(if pane_previewing {
                                                gpui::rgba(0xffffff16)
                                            } else {
                                                gpui::rgba(0x00000000)
                                            })
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                                this.preview_hover_pane = if *hovered {
                                                    Some(PaneFocus::Right)
                                                } else if this.preview_hover_pane
                                                    == Some(PaneFocus::Right)
                                                {
                                                    None
                                                } else {
                                                    this.preview_hover_pane
                                                };
                                                cx.notify();
                                            }))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.right_preview = !this.right_preview;
                                                cx.notify();
                                            }))
                                            .child(render_icon(
                                                Icon::Eye,
                                                px(14.0),
                                                if pane_previewing {
                                                    gpui::white().into()
                                                } else {
                                                    theme.text_muted
                                                },
                                            ))
                                            .when(
                                                self.preview_hover_pane == Some(PaneFocus::Right),
                                                |b| b.child(render_preview_tooltip()),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .id("close-right-pane-btn")
                                        .group("split-r-grp")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_split(cx);
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.tree_context_menu = None;
                                                this.split_menu = Some(e.position);
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            render_icon(
                                                Icon::Columns2,
                                                px(14.0),
                                                gpui::white().into(),
                                            ),
                                        ),
                                )
                            }),
                    )
                    .when(show_win_controls && !self.embedded, |d| {
                        d.child(
                            div()
                                .w(px(1.0))
                                .h(px(16.0))
                                .bg(gpui::rgba(0xffffff18)),
                        )
                        .child(
                            div()
                                .h_full()
                                .flex()
                                .items_center()
                                .child(win_ctrl_btn(
                                    "win-min",
                                    Icon::Minimize,
                                    false,
                                    theme,
                                    |_, window, _| window.minimize_window(),
                                ))
                                .child(win_ctrl_btn(
                                    "win-max",
                                    if is_max {
                                        Icon::Restore
                                    } else {
                                        Icon::Maximize
                                    },
                                    false,
                                    theme,
                                    cx.listener(|_, _, _, cx| {
                                        crate::toggle_window_maximize();
                                        cx.notify();
                                    }),
                                ))
                                .child(win_ctrl_btn(
                                    "win-close",
                                    Icon::Close,
                                    true,
                                    theme,
                                    cx.listener(|this, _, window, cx| {
                                        this.save_session(cx);
                                        window.remove_window();
                                    }),
                                )),
                        )
                    })
                    .when(show_win_controls && self.embedded, |d| {
                        d.child(
                            div()
                                .w(px(1.0))
                                .h(px(16.0))
                                .bg(gpui::rgba(0xffffff18)),
                        )
                        .child(win_ctrl_btn(
                            "close-embedded-ws",
                            Icon::Close,
                            true,
                            theme,
                            cx.listener(|_, _, _, cx| {
                                cx.emit(WorkspaceEvent::CloseEmbedded);
                            }),
                        ))
                    }),
            )
    }

    fn render_pane_breadcrumb(
        &self,
        tab_idx: Option<usize>,
        is_preview: bool,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let segments: Vec<String> = tab_idx
            .and_then(|i| self.buffers.get(i))
            .map(|b| {
                if let Some(p) = &b.path {
                    if let Some(root) = &self.file_tree.root
                        && let Ok(rel) = p.strip_prefix(root)
                    {
                        return rel
                            .components()
                            .map(|c| c.as_os_str().to_string_lossy().to_string())
                            .collect();
                    }
                    return vec![b.title.clone()];
                }
                vec![b.title.clone()]
            })
            .unwrap_or_default();

        let last_idx = segments.len().saturating_sub(1);
        let final_name = segments.last().cloned().unwrap_or_default();
        let origin_name = self
            .file_tree
            .root
            .as_ref()
            .and_then(|r| r.file_name())
            .map(|n| n.to_string_lossy().to_string());

        let bar = div()
            .h(px(28.0))
            .w_full()
            .px(px(16.0))
            .bg(if self.settings.translucent_sidebar {
                gpui::rgba(0x0b0c0f66)
            } else {
                gpui::rgba(0x111111e6)
            })
            .border_b_1()
            .border_color(theme.border_subtle)
            .flex()
            .items_center()
            .gap(px(6.0))
            .overflow_hidden()
            .text_size(px(11.5))
            .text_color(theme.text_muted);

        if self.settings.path_display_style == PathDisplayStyle::Path {
            let mut prefix_parts: Vec<String> = Vec::new();
            let has_rel_path = tab_idx
                .and_then(|i| self.buffers.get(i))
                .and_then(|b| b.path.as_ref())
                .is_some_and(|p| {
                    self.file_tree
                        .root
                        .as_ref()
                        .is_some_and(|r| p.strip_prefix(r).is_ok())
                });
            if has_rel_path && let Some(root_label) = origin_name {
                prefix_parts.push(root_label);
            }
            if segments.len() > 1 {
                prefix_parts.extend(segments[..last_idx].iter().cloned());
            }
            let prefix_str = if prefix_parts.is_empty() {
                String::new()
            } else {
                format!("{}/", prefix_parts.join("/"))
            };
            let leaf_label = if is_preview {
                format!("Preview {}", final_name)
            } else {
                final_name.clone()
            };
            return bar
                .when(!final_name.is_empty(), |d| d.child(render_file_icon(&final_name)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .truncate()
                        .when(!prefix_str.is_empty(), |d| {
                            d.child(div().text_color(theme.text_muted).child(prefix_str))
                        })
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(leaf_label),
                        ),
                );
        }

        bar.children(segments.into_iter().enumerate().map(|(i, seg)| {
            let is_last = i == last_idx;
            if is_last {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_file_icon(&final_name))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.text_secondary)
                            .child(if is_preview {
                                format!("Preview {}", seg)
                            } else {
                                seg
                            }),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().child(seg))
                    .child(render_icon(
                        Icon::ChevronRight,
                        px(12.0),
                        gpui::rgb(0x52525b).into(),
                    ))
                    .into_any_element()
            }
        }))
    }

    fn render_home_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let subtitle = if let Some(root) = &self.file_tree.root {
            let raw = root.display().to_string();
            raw.strip_prefix("\\\\?\\").unwrap_or(&raw).to_string()
        } else {
            "Clean no bullshit code editor".to_string()
        };

        div()
            .id("home-dashboard")
            .flex_1()
            .overflow_y_scroll()
            .px(px(48.0))
            .py(px(44.0))
            .flex()
            .flex_col()
            .gap(px(26.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(if self.file_tree.root.is_some() {
                                self.file_tree.root_name.clone()
                            } else {
                                "Fed".to_string()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_muted)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .w(px(340.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .pb(px(6.0))
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text_dim)
                            .child("GET STARTED"),
                    )
                    .child(home_action_row(
                        "card-open-folder",
                        Icon::FolderOpen,
                        "Open Folder...",
                        "Ctrl+Shift+O",
                        theme,
                        cx.listener(|this, _, window, cx| this.pick_open_folder(window, cx)),
                    ))
                    .child(home_action_row(
                        "card-open-file",
                        Icon::File,
                        "Open File...",
                        "Ctrl+O",
                        theme,
                        cx.listener(|this, _, window, cx| this.pick_open_file(window, cx)),
                    ))
                    .child(home_action_row(
                        "card-new-file",
                        Icon::FilePlus,
                        "New File",
                        "Ctrl+N",
                        theme,
                        cx.listener(|this, _, window, cx| this.new_untitled_tab(window, cx)),
                    ))
                    .child(home_action_row(
                        "card-settings",
                        Icon::Settings,
                        "Settings",
                        "Ctrl+,",
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.settings_open = true;
                            this.settings_focus = SettingsFocusField::None;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn render_git_drawer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let is_changes = self.git_tab == GitTab::Changes;
        let branch_label = if self.git_snapshot.is_repo {
            self.git_snapshot.branch.clone()
        } else {
            "no git".to_string()
        };
        let latest_title = self
            .git_snapshot
            .history
            .first()
            .map(|c| c.title.clone())
            .unwrap_or_else(|| "No commits yet".to_string());

        div()
            .id("git-drawer")
            .w(px(330.0))
            .h_full()
            .bg(theme.bg_git_drawer)
            .border_l_1()
            .border_color(theme.border_subtle)
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.editor_focused = false;
                    this.sidebar_search_focused = false;
                    this.git_graph_search_focused = false;
                    this.close_all_menus();
                    this.notify_dismiss_sibling_menus(cx);
                    if !matches!(this.tree_prompt, TreePrompt::None) {
                        this.tree_prompt = TreePrompt::None;
                        this.tree_prompt_text.clear();
                    }
                    this.blame_popover_open = false;
                    this.git_commit_focused = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.close_all_menus();
                    this.notify_dismiss_sibling_menus(cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .h(px(40.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .child(
                        div()
                            .id("git-tab-changes")
                            .flex_1()
                            .h_full()
                            .border_r_1()
                            .border_color(theme.border_subtle)
                            .bg(if is_changes {
                                gpui::rgb(0x141416).into()
                            } else {
                                gpui::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if is_changes {
                                gpui::white().into()
                            } else {
                                theme.text_muted
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor_focused = false;
                                this.git_tab = GitTab::Changes;
                                cx.notify();
                            }))
                            .child("Changes"),
                    )
                    .child(
                        div()
                            .id("git-tab-history")
                            .flex_1()
                            .h_full()
                            .bg(if !is_changes {
                                gpui::rgb(0x141416).into()
                            } else {
                                gpui::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if !is_changes {
                                gpui::white().into()
                            } else {
                                theme.text_muted
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor_focused = false;
                                this.git_tab = GitTab::History;
                                cx.notify();
                            }))
                            .child("History"),
                    ),
            )
            // Changes View
            .when(is_changes, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        // Subheader
                        .child(
                            div()
                                .h(px(36.0))
                                .px(px(12.0))
                                .border_b_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.5))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_color(theme.text_primary)
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child("Uncommitted"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(icon_btn(
                                            "git-refresh-btn",
                                            Icon::Refresh,
                                            theme.text_muted,
                                            theme,
                                            cx.listener(|this, _, _, cx| {
                                                this.refresh_git_async(cx);
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .id("git-stage-all-btn")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .bg(theme.bg_surface)
                                                .border_1()
                                                .border_color(gpui::rgba(0xffffff14))
                                                .hover(|s| s.bg(gpui::rgb(0x222226)))
                                                .text_size(px(11.0))
                                                .text_color(theme.text_secondary)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(root) = this.file_tree.root.clone() {
                                                        let all_staged = this
                                                            .git_snapshot
                                                            .changes
                                                            .iter()
                                                            .all(|c| c.staged);
                                                        cx.spawn(async move |this, cx| {
                                                            cx.background_executor()
                                                                .spawn(async move {
                                                                    git::stage_all(&root, !all_staged);
                                                                })
                                                                .await;
                                                            let _ = this.update(cx, |ws, cx| {
                                                                ws.refresh_git_async(cx);
                                                            });
                                                        })
                                                        .detach();
                                                    }
                                                }))
                                                .child("Stage All"),
                                        ),
                                ),
                        )
                        .child(if !self.git_snapshot.is_repo {
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.5))
                                .text_color(theme.text_muted)
                                .child("Not a git repository")
                                .into_any_element()
                        } else if self.git_snapshot.changes.is_empty() {
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(theme.text_muted)
                                        .child("No changes to commit"),
                                )
                                .child(
                                    div()
                                        .id("git-empty-history-btn")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(gpui::rgb(0x1c1c1f))
                                        .border_1()
                                        .border_color(gpui::rgba(0xffffff14))
                                        .hover(|s| s.bg(gpui::rgb(0x252529)))
                                        .text_size(px(11.5))
                                        .text_color(theme.text_secondary)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.git_tab = GitTab::History;
                                            cx.notify();
                                        }))
                                        .child("View Branch History"),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .id("git-changes-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .px(px(10.0))
                                .py(px(6.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .children(self.git_snapshot.changes.iter().enumerate().map(
                                    |(i, ch)| {
                                        let rel = ch.path.clone();
                                        let rel_stage = ch.path.clone();
                                        let staged = ch.staged;
                                        let status = ch.status.clone();
                                        div()
                                            .id(("git-chg", i))
                                            .px(px(8.0))
                                            .py(px(5.0))
                                            .rounded(px(5.0))
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if let Some(root) = &this.file_tree.root {
                                                    let p = root.join(&rel);
                                                    if p.is_file() {
                                                        this.open_file_path(p, window, cx);
                                                    }
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .id(("git-stg-box", i))
                                                            .w(px(14.0))
                                                            .h(px(14.0))
                                                            .rounded(px(3.0))
                                                            .border_1()
                                                            .border_color(if staged {
                                                                theme.added
                                                            } else {
                                                                gpui::rgba(0xffffff33).into()
                                                            })
                                                            .bg(if staged {
                                                                gpui::rgba(0x4ade8030)
                                                            } else {
                                                                gpui::transparent_black().into()
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    if let Some(root) =
                                                                        this.file_tree.root.clone()
                                                                    {
                                                                        let p = rel_stage.clone();
                                                                        cx.spawn(async move |this, cx| {
                                                                            cx.background_executor()
                                                                                .spawn(async move {
                                                                                    git::stage_file(&root, &p, !staged);
                                                                                })
                                                                                .await;
                                                                            let _ = this.update(cx, |ws, cx| {
                                                                                ws.refresh_git_async(cx);
                                                                            });
                                                                        })
                                                                        .detach();
                                                                    }
                                                                },
                                                            ))
                                                            .when(staged, |box_d| {
                                                                box_d.child(render_icon(
                                                                    Icon::Check,
                                                                    px(10.0),
                                                                    theme.added,
                                                                ))
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(12.0))
                                                            .text_color(theme.text_primary)
                                                            .child(ch.path.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(if staged {
                                                        theme.added
                                                    } else {
                                                        theme.modified
                                                    })
                                                    .child(status),
                                            )
                                    },
                                ))
                                .into_any_element()
                        })
                        // Branch + Split Fetch Bar
                        .child(
                            div()
                                .relative()
                                .h(px(34.0))
                                .px(px(12.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(12.0))
                                .child(
                                    div()
                                        .id("git-branch-selector-btn")
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .px(px(6.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .text_color(gpui::rgb(0xe4e4e7))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.git_branch_menu_open = !this.git_branch_menu_open;
                                            this.git_fetch_menu_open = false;
                                            this.git_commit_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(
                                            Icon::GitBranch,
                                            px(12.5),
                                            theme.text_muted,
                                        ))
                                        .child(branch_label.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .id("git-fetch-btn")
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .hover(|s| {
                                                    s.bg(gpui::rgba(0xffffff0f))
                                                        .text_color(gpui::white())
                                                })
                                                .text_size(px(12.0))
                                                .text_color(gpui::rgb(0xd4d4d8))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.git_fetch_menu_open = false;
                                                    this.fetch_git_async(cx);
                                                }))
                                                .child(render_icon(
                                                    Icon::Refresh,
                                                    px(11.5),
                                                    gpui::rgb(0xd4d4d8).into(),
                                                ))
                                                .child("Fetch"),
                                        )
                                        .child(
                                            div()
                                                .id("git-fetch-menu-btn")
                                                .w(px(20.0))
                                                .h(px(22.0))
                                                .rounded(px(4.0))
                                                .hover(|s| s.bg(gpui::rgba(0xffffff0f)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    |_, _, cx| cx.stop_propagation(),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.git_fetch_menu_open =
                                                        !this.git_fetch_menu_open;
                                                    this.git_branch_menu_open = false;
                                                    this.git_commit_menu_open = false;
                                                    cx.notify();
                                                }))
                                                .child(render_icon(
                                                    if self.git_fetch_menu_open {
                                                        Icon::ChevronUp
                                                    } else {
                                                        Icon::ArrowDown
                                                    },
                                                    px(11.5),
                                                    theme.text_muted,
                                                )),
                                        ),
                                )
                                .when(self.git_fetch_menu_open, |bar| {
                                    let active_b = if self.git_snapshot.is_repo
                                        && !self.git_snapshot.branch.is_empty()
                                    {
                                        Some(self.git_snapshot.branch.clone())
                                    } else {
                                        None
                                    };
                                    bar.child(
                                        deferred(
                                            div()
                                                .id("git-fetch-dropdown")
                                                .occlude()
                                                .absolute()
                                                .bottom(px(36.0))
                                                .right(px(8.0))
                                                .w(px(212.0))
                                                .max_h(px((f32::from(window.viewport_size().height) - 110.0).max(120.0)))
                                                .overflow_y_scroll()
                                                .py(px(4.0))
                                                .rounded(px(8.0))
                                                .bg(menu_glass_bg())
                                                .border_1()
                                                .border_color(gpui::rgba(0xffffff1a))
                                                .shadow_lg()
                                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .child(git_menu_opt(
                                                    "fetch-opt-fetch",
                                                    "Fetch",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "Ctrl-G Ctrl-G",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.fetch_git_async(cx);
                                                    }),
                                                ))
                                                .child(git_menu_opt(
                                                    "fetch-opt-fetch-from",
                                                    "Fetch From",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.fetch_git_async(cx);
                                                    }),
                                                ))
                                                .child(git_menu_opt(
                                                    "fetch-opt-pull",
                                                    "Pull",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "Ctrl-G Down",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.pull_git_async(false, cx);
                                                    }),
                                                ))
                                                .child(git_menu_opt(
                                                    "fetch-opt-pull-rebase",
                                                    "Pull (Rebase)",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "Ctrl-G Shift-Down",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.pull_git_async(true, cx);
                                                    }),
                                                ))
                                                .child(
                                                    div()
                                                        .h(px(1.0))
                                                        .my(px(4.0))
                                                        .bg(gpui::rgba(0xffffff12)),
                                                )
                                                .child(git_menu_opt(
                                                    "fetch-opt-push",
                                                    "Push",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "Ctrl-G Up",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.push_git_async(false, None, cx);
                                                    }),
                                                ))
                                                .child(git_menu_opt(
                                                    "fetch-opt-push-to",
                                                    "Push To",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "",
                                                    theme,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.push_git_async(
                                                            false,
                                                            active_b.clone(),
                                                            cx,
                                                        );
                                                    }),
                                                ))
                                                .child(git_menu_opt(
                                                    "fetch-opt-force-push",
                                                    "Force Push",
                                                    false,
                                                    false,
                                                    gpui::rgb(0x4ade80).into(),
                                                    "Ctrl-G Shift-Up",
                                                    theme,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.git_fetch_menu_open = false;
                                                        this.push_git_async(true, None, cx);
                                                    }),
                                                )),
                                        )
                                        .with_priority(20),
                                    )
                                })
                                .when(self.git_branch_menu_open && !self.git_snapshot.branches.is_empty(), |bar| {
                                    bar.child(
                                        deferred(
                                            div()
                                                .id("git-branch-dropdown")
                                                .occlude()
                                                .absolute()
                                                .bottom(px(36.0))
                                                .left(px(10.0))
                                                .w(px(190.0))
                                                .max_h(px(180.0_f32.min((f32::from(window.viewport_size().height) - 110.0).max(80.0))))
                                                .overflow_y_scroll()
                                                .py(px(4.0))
                                                .rounded(px(8.0))
                                                .bg(menu_glass_bg())
                                                .border_1()
                                                .border_color(gpui::rgba(0xffffff1a))
                                                .shadow_lg()
                                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .children(self.git_snapshot.branches.iter().enumerate().map(|(bi, bname)| {
                                                    let active_b = *bname == self.git_snapshot.branch;
                                                    let target_b = bname.clone();
                                                    div()
                                                        .id(("git-bopt", bi))
                                                        .px(px(10.0))
                                                        .py(px(6.0))
                                                        .hover(|s| s.bg(theme.bg_hover))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .text_size(px(12.0))
                                                        .text_color(theme.text_primary)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.git_branch_menu_open = false;
                                                            if let Some(root) = this.file_tree.root.clone() {
                                                                let b = target_b.clone();
                                                                cx.spawn(async move |this, cx| {
                                                                    let res = cx
                                                                        .background_executor()
                                                                        .spawn(async move {
                                                                            git::checkout_branch(&root, &b)
                                                                        })
                                                                        .await;
                                                                    let _ = this.update(cx, |ws, cx| {
                                                                        match res {
                                                                            Ok(()) => {
                                                                                ws.file_tree.refresh();
                                                                                ws.refresh_git_async(cx);
                                                                            }
                                                                            Err(e) => {
                                                                                ws.show_toast(
                                                                                    format!("Checkout failed: {}", e),
                                                                                    cx,
                                                                                );
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    });
                                                                })
                                                                .detach();
                                                            }
                                                        }))
                                                        .child(bname.clone())
                                                        .when(active_b, |dd| {
                                                            dd.child(render_icon(Icon::Check, px(12.0), theme.added))
                                                        })
                                                })),
                                        )
                                        .with_priority(20),
                                    )
                                }),
                        )
                        .child({
                            let has_staged = self.git_snapshot.changes.iter().any(|c| c.staged);
                            let commit_btn_label = match (self.git_commit_amend, has_staged) {
                                (true, true) => "Amend Staged",
                                (true, false) => "Amend Tracked",
                                (false, true) => "Commit Staged",
                                (false, false) => "Commit Tracked",
                            };
                            let mut active_flags = Vec::new();
                            if self.git_commit_amend {
                                active_flags.push("Amend");
                            }
                            if self.git_commit_signoff {
                                active_flags.push("Signoff");
                            }
                            if self.git_commit_skip_hooks {
                                active_flags.push("Skip Hooks");
                            }
                            let flags_summary = active_flags.join(" Â· ");

                            div()
                                .relative()
                                .p(px(10.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child({
                                    let len_chars = self.git_commit_msg.chars().count();
                                    let cur = self.git_commit_cursor.min(len_chars);
                                    let byte_split = self
                                        .git_commit_msg
                                        .char_indices()
                                        .nth(cur)
                                        .map(|(b, _)| b)
                                        .unwrap_or(self.git_commit_msg.len());
                                    let rendered_msg = if self.git_commit_msg.is_empty() {
                                        if self.git_commit_focused {
                                            "|".to_string()
                                        } else {
                                            "Enter commit message".to_string()
                                        }
                                    } else if self.git_commit_focused && !self.git_commit_sel_all {
                                        format!(
                                            "{}|{}",
                                            &self.git_commit_msg[..byte_split],
                                            &self.git_commit_msg[byte_split..]
                                        )
                                    } else {
                                        self.git_commit_msg.clone()
                                    };

                                    div()
                                        .id("git-commit-input")
                                        .relative()
                                        .min_h(px(72.0))
                                        .px(px(2.0))
                                        .py(px(2.0))
                                        .font(font(self.settings.editor_font_family.clone()))
                                        .text_size(px(12.0))
                                        .text_color(if self.git_commit_msg.is_empty() {
                                            Hsla::from(gpui::rgb(0x71717a))
                                        } else {
                                            gpui::white()
                                        })
                                        .cursor_text()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.editor_focused = false;
                                                this.git_commit_focused = true;
                                                this.git_commit_cursor =
                                                    this.git_commit_msg.chars().count();
                                                this.git_commit_sel_all = false;
                                                this.sidebar_search_focused = false;
                                                this.git_commit_menu_open = false;
                                                this.git_fetch_menu_open = false;
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .px(px(2.0))
                                                .rounded(px(3.0))
                                                .bg(if self.git_commit_sel_all
                                                    && !self.git_commit_msg.is_empty()
                                                {
                                                    gpui::rgba(0x38bdf844)
                                                } else {
                                                    gpui::rgba(0x00000000)
                                                })
                                                .child(rendered_msg),
                                        )
                                })
                                .child(
                                    div()
                                        .relative()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .pr(px(8.0))
                                                .text_color(if self.git_commit_skip_hooks {
                                                    gpui::rgb(0xfacc15)
                                                } else {
                                                    gpui::rgb(0x71717a)
                                                })
                                                .child(if flags_summary.is_empty() {
                                                    "Ctrl+Enter".to_string()
                                                } else {
                                                    flags_summary
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .id("git-commit-submit")
                                                        .px(px(6.0))
                                                        .py(px(3.0))
                                                        .rounded(px(4.0))
                                                        .hover(|s| {
                                                            s.bg(gpui::rgba(0xffffff0f))
                                                                .text_color(gpui::white())
                                                        })
                                                        .text_size(px(12.0))
                                                        .text_color(gpui::rgb(0xf4f4f5))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.submit_git_commit(cx);
                                                        }))
                                                        .child(commit_btn_label),
                                                )
                                                .child(
                                                    div()
                                                        .id("git-commit-menu-btn")
                                                        .w(px(20.0))
                                                        .h(px(22.0))
                                                        .rounded(px(4.0))
                                                        .hover(|s| s.bg(gpui::rgba(0xffffff0f)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .cursor_pointer()
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| cx.stop_propagation(),
                                                        )
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.git_commit_menu_open =
                                                                !this.git_commit_menu_open;
                                                            this.git_fetch_menu_open = false;
                                                            this.git_branch_menu_open = false;
                                                            cx.notify();
                                                        }))
                                                        .child(render_icon(
                                                            if self.git_commit_menu_open {
                                                                Icon::ChevronUp
                                                            } else {
                                                                Icon::ArrowDown
                                                            },
                                                            px(11.5),
                                                            theme.text_secondary,
                                                        )),
                                                ),
                                        )
                                        .when(self.git_commit_menu_open, |row| {
                                            row.child(
                                                deferred(
                                                    div()
                                                        .id("git-commit-options-popover")
                                                        .occlude()
                                                        .absolute()
                                                        .bottom(px(30.0))
                                                        .right(px(0.0))
                                                        .w(px(196.0))
                                                        .max_h(px((f32::from(window.viewport_size().height) - 110.0).max(100.0)))
                                                        .overflow_y_scroll()
                                                        .py(px(4.0))
                                                        .rounded(px(8.0))
                                                        .bg(menu_glass_bg())
                                                        .border_1()
                                                        .border_color(gpui::rgba(0xffffff1a))
                                                        .shadow_lg()
                                                        .on_scroll(|_, _, cx| cx.stop_propagation())
                                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                            cx.stop_propagation();
                                                        })
                                                        .child(git_menu_opt(
                                                            "commit-opt-amend",
                                                            "Amend",
                                                            true,
                                                            self.git_commit_amend,
                                                            gpui::rgb(0xfacc15).into(),
                                                            "Ctrl-Shift-Enter",
                                                            theme,
                                                            cx.listener(|this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.git_commit_amend =
                                                                    !this.git_commit_amend;
                                                                cx.notify();
                                                            }),
                                                        ))
                                                        .child(git_menu_opt(
                                                            "commit-opt-signoff",
                                                            "Signoff",
                                                            true,
                                                            self.git_commit_signoff,
                                                            gpui::rgb(0xfacc15).into(),
                                                            "",
                                                            theme,
                                                            cx.listener(|this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.git_commit_signoff =
                                                                    !this.git_commit_signoff;
                                                                cx.notify();
                                                            }),
                                                        ))
                                                        .child(git_menu_opt(
                                                            "commit-opt-skip-hooks",
                                                            "Skip Hooks",
                                                            true,
                                                            self.git_commit_skip_hooks,
                                                            gpui::rgb(0xfacc15).into(),
                                                            "",
                                                            theme,
                                                            cx.listener(|this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.git_commit_skip_hooks =
                                                                    !this.git_commit_skip_hooks;
                                                                cx.notify();
                                                            }),
                                                        )),
                                                )
                                                .with_priority(20),
                                            )
                                        }),
                                )
                        })
                        .child(
                            div()
                                .h(px(28.0))
                                .px(px(12.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child(div().truncate().child(latest_title))
                                .child(render_icon(Icon::GitBranch, px(12.0), theme.text_muted)),
                        ),
                )
            })
            .when(!is_changes, |d| {
                d.child(
                    div()
                        .id("git-history-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .children(self.git_snapshot.history.iter().enumerate().map(|(hi, c)| {
                            let hash = c.hash.clone();
                            div()
                                .id(("git-hist", hi))
                                .px(px(10.0))
                                .py(px(6.0))
                                .border_b_1()
                                .border_color(gpui::rgb(0x18181b))
                                .hover(|s| s.bg(gpui::rgba(0xffffff09)))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_commit_diff_tab(hash.clone(), window, cx);
                                }))
                                .child(render_git_graph_canvas(c, 42.0, 56.0, !c.refs.is_empty()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.5))
                                                .text_color(theme.text_primary)
                                                .child(c.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child(self.render_author_avatar(
                                                    &c.email,
                                                    &c.author,
                                                    16.0,
                                                ))
                                                .child(c.author.clone())
                                                .child("Â·")
                                                .child(c.time.clone())
                                                .child("Â·")
                                                .child(c.hash.clone()),
                                        ),
                                )
                        })),
                )
            })
    }

    fn render_find_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let match_label = if self.find.query.is_empty() || self.find.matches.is_empty() {
            "0/0".to_string()
        } else {
            format!(
                "{}/{}",
                self.find.active_match.map(|i| i + 1).unwrap_or(0),
                self.find.matches.len()
            )
        };

        div()
            .id("find-bar")
            .absolute()
            .top(px(10.0))
            .right(px(14.0))
            .w(px(360.0))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(gpui::rgb(0x141417))
            .border_1()
            .border_color(gpui::rgba(0xffffff18))
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .id("find-query-box")
                            .flex_1()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(theme.bg_editor)
                            .border_1()
                            .border_color(if self.find.focused_field == FindFocusField::Query {
                                gpui::rgba(0xffffff33)
                            } else {
                                gpui::rgba(0xffffff12)
                            })
                            .text_size(px(12.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.editor_focused = false;
                                    this.find.focused_field = FindFocusField::Query;
                                    cx.notify();
                                }),
                            )
                            .child(render_input_field(
                                &self.find.query,
                                "Find...",
                                self.find.focused_field == FindFocusField::Query
                                    && !self.editor_focused,
                                theme.text_primary,
                                theme.text_dim,
                                gpui::white().into(),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .min_w(px(36.0))
                            .text_center()
                            .child(match_label),
                    )
                    .child(
                        div()
                            .id("find-case")
                            .px(px(6.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .text_size(px(11.0))
                            .bg(if self.find.case_sensitive {
                                theme.accent_muted
                            } else {
                                gpui::transparent_black()
                            })
                            .text_color(if self.find.case_sensitive {
                                gpui::white().into()
                            } else {
                                theme.text_muted
                            })
                            .hover(|s| s.bg(theme.bg_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.find.case_sensitive = !this.find.case_sensitive;
                                this.refresh_find_matches();
                                cx.notify();
                            }))
                            .child("Aa"),
                    )
                    .child(icon_btn(
                        "find-prev",
                        Icon::ArrowUp,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, window, cx| {
                            this.jump_to_find_match(false, window);
                            cx.notify();
                        }),
                    ))
                    .child(icon_btn(
                        "find-next",
                        Icon::ArrowDown,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, window, cx| {
                            this.jump_to_find_match(true, window);
                            cx.notify();
                        }),
                    ))
                    .child(icon_btn(
                        "find-close",
                        Icon::Close,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.find.open = false;
                            this.find.matches.clear();
                            this.find.active_match = None;
                            cx.notify();
                        }),
                    )),
            )
            .when(self.find.show_replace, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .id("replace-input-box")
                                .flex_1()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(theme.bg_editor)
                                .border_1()
                                .border_color(if self.find.focused_field == FindFocusField::Replace {
                                    gpui::rgba(0xffffff33)
                                } else {
                                    gpui::rgba(0xffffff12)
                                })
                                .text_size(px(12.0))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.editor_focused = false;
                                        this.find.focused_field = FindFocusField::Replace;
                                        cx.notify();
                                    }),
                                )
                                .child(render_input_field(
                                    &self.find.replacement,
                                    "Replace...",
                                    self.find.focused_field == FindFocusField::Replace
                                        && !self.editor_focused,
                                    theme.text_primary,
                                    theme.text_dim,
                                    gpui::white().into(),
                                )),
                        )
                        .child(icon_btn(
                            "replace-one",
                            Icon::Check,
                            theme.text_muted,
                            theme,
                            cx.listener(|this, _, window, cx| {
                                this.replace_current_match(window);
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .id("replace-all")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.replace_all_matches(cx);
                                    cx.notify();
                                }))
                                .child("All"),
                        ),
                )
            })
    }

    fn render_palette_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let is_quick_open = self.palette_mode == PaletteMode::QuickOpen;
        let is_theme_selector = self.palette_mode == PaletteMode::ThemeSelector;
        let placeholder = if is_quick_open {
            "Search files by name or path..."
        } else if is_theme_selector {
            "Select Theme..."
        } else {
            "Run a command..."
        };

        let files = if is_quick_open {
            self.file_tree.search_files(self.palette_query.as_str(), 14)
        } else {
            Vec::new()
        };
        let commands = if self.palette_mode == PaletteMode::CommandPalette {
            self.filtered_commands()
        } else {
            Vec::new()
        };
        let themes = if is_theme_selector {
            self.filtered_themes()
        } else {
            Vec::new()
        };

        div()
            .id("palette-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(if is_theme_selector {
                gpui::rgba(0x00000044)
            } else {
                gpui::rgba(0x00000088)
            })
            .flex()
            .justify_center()
            .pt(px(58.0))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.cancel_palette(cx);
                }),
            )
            .child(
                div()
                    .id("palette-box")
                    .w(px(if is_theme_selector { 460.0 } else { 540.0 }))
                    .max_h(px(420.0))
                    .bg(menu_glass_bg())
                    .border_1()
                    .border_color(gpui::rgba(0xffffff1a))
                    .rounded(px(10.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(11.0))
                            .border_b_1()
                            .border_color(theme.border_subtle)
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .when(!is_theme_selector, |d| {
                                d.child(render_icon(
                                    if is_quick_open {
                                        Icon::Search
                                    } else {
                                        Icon::Command
                                    },
                                    px(14.0),
                                    theme.text_muted,
                                ))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.0))
                                    .child(render_input_field(
                                        &self.palette_query,
                                        placeholder,
                                        self.cursor_blink_on,
                                        theme.text_primary,
                                        theme.text_dim,
                                        gpui::white().into(),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("palette-results")
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(6.0))
                            .when(is_quick_open, |d| {
                                if files.is_empty() {
                                    d.child(
                                        div()
                                            .px(px(12.0))
                                            .py(px(12.0))
                                            .text_size(px(12.0))
                                            .text_color(theme.text_muted)
                                            .child(if self.file_tree.root.is_none() {
                                                "Open a folder first (Ctrl+Shift+O) to search files."
                                            } else {
                                                "No matching files."
                                            }),
                                    )
                                } else {
                                    d.children(files.into_iter().enumerate().map(|(i, f)| {
                                        let selected = i == self.palette_selected_idx;
                                        let path_clone = f.path.clone();
                                        let icon_name = f.file_name.clone();
                                        div()
                                            .id(("qo-item", i))
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(6.0))
                                            .bg(if selected {
                                                theme.bg_hover
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.palette_mode = PaletteMode::None;
                                                this.open_file_path(path_clone.clone(), window, cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(render_file_icon(&icon_name))
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(theme.text_primary)
                                                            .child(f.file_name.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(theme.text_muted)
                                                    .child(f.rel_path.clone()),
                                            )
                                    }))
                                }
                            })
                            .when(self.palette_mode == PaletteMode::CommandPalette, |d| {
                                d.children(commands.into_iter().enumerate().map(|(i, cmd)| {
                                    let selected = i == self.palette_selected_idx;
                                    let cmd_id = cmd.id;
                                    div()
                                        .id(("cmd-item", i))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .bg(if selected {
                                            theme.bg_hover
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.execute_command(cmd_id, window, cx);
                                        }))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(theme.text_primary)
                                                .child(cmd.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child({
                                                    let s = self.settings.shortcut_for(cmd.id);
                                                    if s.is_empty() {
                                                        cmd.shortcut.to_string()
                                                    } else {
                                                        s
                                                    }
                                                }),
                                        )
                                }))
                            })
                            .when(is_theme_selector, |d| {
                                if themes.is_empty() {
                                    d.child(
                                        div()
                                            .px(px(12.0))
                                            .py(px(12.0))
                                            .text_size(px(12.0))
                                            .text_color(theme.text_muted)
                                            .child("No matching themes."),
                                    )
                                } else {
                                    d.children(themes.into_iter().enumerate().map(|(i, (id, label))| {
                                        let selected = i == self.palette_selected_idx;
                                        let is_active = self.settings.theme.eq_ignore_ascii_case(&id);
                                        let id_hover = id.clone();
                                        let id_click = id;
                                        div()
                                            .id(("theme-sel-item", i))
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(6.0))
                                            .bg(if selected {
                                                theme.bg_hover
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .hover(|s| s.bg(theme.bg_hover))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                                if *hovered && this.palette_selected_idx != i {
                                                    this.palette_selected_idx = i;
                                                    this.preview_theme_id(&id_hover);
                                                    cx.notify();
                                                }
                                            }))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.preview_theme_id(&id_click);
                                                this.theme_selector_original = None;
                                                this.palette_mode = PaletteMode::None;
                                                this.save_settings(cx);
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(if is_active || selected {
                                                        gpui::white().into()
                                                    } else {
                                                        theme.text_primary
                                                    })
                                                    .child(label),
                                            )
                                            .when(is_active, |row| {
                                                row.child(render_icon(
                                                    Icon::Check,
                                                    px(13.0),
                                                    theme.text_muted,
                                                ))
                                            })
                                    }))
                                }
                            }),
                    )
                    .when(is_theme_selector, |d| {
                        d.child(
                            div()
                                .h(px(34.0))
                                .px(px(12.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child("Press â†‘/â†“ or hover to preview")
                                .child(
                                    div()
                                        .id("theme-sel-import")
                                        .text_color(theme.text_secondary)
                                        .hover(|s| s.text_color(gpui::white()))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.theme_selector_original = None;
                                            this.palette_mode = PaletteMode::None;
                                            this.handle_settings_action(
                                                SettingsAction::ImportTheme,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child("Import Theme..."),
                                ),
                        )
                    }),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let (cursor_info, lang_name) = if let Some(buf) = self.active_buffer() {
            let (ln, col) = buf.cursor_line_col();
            (
                format!("Ln {}, Col {}", ln + 1, col + 1),
                buf.highlighter.language_name().to_string(),
            )
        } else {
            ("Ln 1, Col 1".to_string(), "Plain Text".to_string())
        };

        let branch_name = if self.git_snapshot.is_repo {
            self.git_snapshot.branch.clone()
        } else {
            "main".to_string()
        };
        let indent_label = format!("Spaces: {}", self.settings.tab_size);

        div()
            .h(px(24.0))
            .w_full()
            .bg(theme.bg_chrome)
            .border_t_1()
            .border_color(theme.border_subtle)
            .px(px(14.0))
            .flex()
            .items_center()
            .justify_between()
            .overflow_hidden()
            .text_size(px(11.0))
            .text_color(theme.text_muted)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .id("status-branch-label")
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_color(if self.git_drawer_open {
                                gpui::white().into()
                            } else {
                                theme.text_muted
                            })
                            .hover(|s| s.text_color(gpui::white()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git_drawer_open = !this.git_drawer_open;
                                if this.git_drawer_open {
                                    this.refresh_git_async(cx);
                                }
                                cx.notify();
                            }))
                            .child(render_icon(Icon::GitBranch, px(12.0), theme.text_muted))
                            .child(branch_name),
                    )
                    .when(
                        self.settings.git_graph_button_position == GitGraphButtonPosition::Bottom,
                        |d| d.child(self.render_git_graph_button("status-git-graph-btn", cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(cursor_info)
                    .child(indent_label)
                    .child("UTF-8")
                    .child(lang_name),
            )
    }

    fn render_git_graph_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let active = self.settings.show_git_graph
            && (self.settings.git_graph_position != GitGraphPosition::Page
                || (self.git_graph_active && self.inspected_commit.is_none()));
        div()
            .id(id)
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .bg(if active {
                gpui::rgba(0xffffff14)
            } else {
                gpui::rgba(0x00000000)
            })
            .flex()
            .items_center()
            .gap(px(5.0))
            .flex_shrink_0()
            .text_size(px(11.0))
            .text_color(if active {
                gpui::white().into()
            } else {
                theme.text_muted
            })
            .hover(|s| s.bg(gpui::rgba(0xffffff0e)).text_color(gpui::white()))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.settings.show_git_graph {
                    this.settings.show_git_graph = true;
                    this.git_graph_active = true;
                } else if this.settings.git_graph_position == GitGraphPosition::Page
                    && !this.git_graph_active
                {
                    this.git_graph_active = true;
                } else {
                    this.settings.show_git_graph = false;
                    this.git_graph_active = false;
                    this.editor_focused = true;
                }
                if this.settings.show_git_graph {
                    this.inspected_commit = None;
                    this.refresh_git_async(cx);
                    if this.git_graph_selected_hash.is_none()
                        && let Some(first_hash) =
                            this.git_snapshot.history.first().map(|c| c.hash.clone())
                    {
                        this.select_git_graph_commit(first_hash, cx);
                    }
                }
                this.save_settings(cx);
                cx.notify();
            }))
            .child(render_icon(
                Icon::GitCommit,
                px(12.0),
                if active {
                    gpui::white().into()
                } else {
                    theme.text_muted
                },
            ))
            .child("Git Graph")
    }

    fn select_git_graph_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        if self.git_graph_selected_hash.as_deref() == Some(hash.as_str())
            && self.git_graph_selected_details.is_some()
        {
            return;
        }
        self.git_graph_selected_hash = Some(hash.clone());
        cx.notify();
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        let requested = hash.clone();
        cx.spawn(async move |this, cx| {
            let details = cx
                .background_executor()
                .spawn(async move { git::load_commit_details(&root, &requested) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                if ws.git_graph_selected_hash.as_deref() == Some(details.hash.as_str()) {
                    ws.git_graph_selected_details = Some(details);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn render_git_graph_panel(&self, is_full_page: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let is_top = self.settings.git_graph_position == GitGraphPosition::Top;
        let panel_h = self.settings.git_graph_height.round().clamp(120.0, 460.0);
        let mono_font = font(self.settings.editor_font_family.clone());
        let query = self.git_graph_search.as_str().trim();
        let filtered: Vec<&GitCommit> = self
            .git_snapshot
            .history
            .iter()
            .filter(|c| {
                if query.is_empty() {
                    return true;
                }
                if self.git_graph_case_sensitive {
                    c.title.contains(query)
                        || c.author.contains(query)
                        || c.hash.contains(query)
                        || c.refs.iter().any(|r| r.contains(query))
                } else {
                    let q = query.to_lowercase();
                    c.title.to_lowercase().contains(&q)
                        || c.author.to_lowercase().contains(&q)
                        || c.hash.to_lowercase().contains(&q)
                        || c.refs.iter().any(|r| r.to_lowercase().contains(&q))
                }
            })
            .collect();
        let max_lanes = filtered
            .iter()
            .map(|c| c.lane_count)
            .max()
            .unwrap_or(1)
            .max(2);
        let graph_col_w = ((max_lanes as f32) * 14.0 + 30.0).clamp(72.0, 128.0);
        let match_count = filtered.len();

        let make_resize_handle = || {
            div()
                .id("git-graph-resizer")
                .h(px(5.0))
                .w_full()
                .flex_shrink_0()
                .cursor_row_resize()
                .hover(|s| s.bg(gpui::rgba(0xffffff1a)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.resizing_git_graph = true;
                        this.git_graph_resize_start_y = f32::from(e.position.y);
                        this.git_graph_resize_start_h = this.settings.git_graph_height;
                        cx.notify();
                    }),
                )
        };

        let header = div()
            .id("git-graph-header")
            .h(px(34.0))
            .w_full()
            .px(px(10.0))
            .border_b_1()
            .border_color(theme.border_subtle)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .flex_shrink_0()
            .child(
                div()
                    .id("git-graph-search-box")
                    .flex_1()
                    .min_w_0()
                    .h(px(24.0))
                    .px(px(8.0))
                    .rounded(px(5.0))
                    .bg(if self.git_graph_search_focused {
                        gpui::rgba(0xffffff0b)
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .flex()
                    .items_center()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.editor_focused = false;
                            this.sidebar_search_focused = false;
                            this.git_commit_focused = false;
                            this.git_graph_search_focused = true;
                            cx.notify();
                        }),
                    )
                    .child(render_input_field(
                        &self.git_graph_search,
                        "Search commits...",
                        self.git_graph_search_focused,
                        theme.text_primary,
                        theme.text_dim,
                        gpui::white().into(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_shrink_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id("git-graph-case-btn")
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(if self.git_graph_case_sensitive {
                                gpui::rgba(0xffffff1a)
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .text_size(px(11.0))
                            .text_color(if self.git_graph_case_sensitive {
                                gpui::white().into()
                            } else {
                                theme.text_muted
                            })
                            .hover(|s| s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::white()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git_graph_case_sensitive = !this.git_graph_case_sensitive;
                                cx.notify();
                            }))
                            .child("Aa"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_dim)
                            .child(format!("{} commits", match_count)),
                    )
                    .child(div().w(px(1.0)).h(px(14.0)).bg(theme.border_subtle))
                    .child(icon_btn(
                        "git-graph-refresh-btn",
                        Icon::Refresh,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.refresh_git_async(cx);
                        }),
                    ))
                    .child(icon_btn(
                        "git-graph-close-btn",
                        Icon::Close,
                        theme.text_muted,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.settings.show_git_graph = false;
                            this.git_graph_active = false;
                            this.editor_focused = true;
                            this.save_settings(cx);
                            cx.notify();
                        }),
                    )),
            );

        let columns_header = div()
            .h(px(26.0))
            .w_full()
            .px(px(10.0))
            .border_b_1()
            .border_color(theme.border_subtle)
            .flex()
            .items_center()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_muted)
            .flex_shrink_0()
            .child(div().w(px(154.0)).flex_shrink_0().child("Refs"))
            .child(div().w(px(graph_col_w)).flex_shrink_0().child("Graph"))
            .child(div().flex_1().min_w_0().pr(px(8.0)).child("Description"))
            .child(div().w(px(124.0)).flex_shrink_0().child("Date"))
            .child(div().w(px(108.0)).flex_shrink_0().child("Author"))
            .child(div().w(px(68.0)).flex_shrink_0().child("Commit"));

        let rows_list = div()
            .id("git-graph-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .children(filtered.into_iter().enumerate().map(|(i, c)| {
                let hash_click = c.hash.clone();
                let hash_dbl = c.hash.clone();
                let is_selected = self.git_graph_selected_hash.as_deref() == Some(c.hash.as_str());
                let has_refs = !c.refs.is_empty();
                let lane_col = git_lane_color(c.color_idx);
                let primary_ref = c.refs.first().cloned();
                let extra_refs = c.refs.len().saturating_sub(1);

                div()
                    .id(("git-graph-row", i))
                    .h(px(26.0))
                    .w_full()
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .bg(if is_selected {
                        gpui::rgba(0xffffff12)
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .hover(|s| s.bg(gpui::rgba(0xffffff0b)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        if e.click_count() >= 2 {
                            this.open_commit_diff_tab(hash_dbl.clone(), window, cx);
                        } else {
                            this.select_git_graph_commit(hash_click.clone(), cx);
                        }
                    }))
                    .child(
                        div()
                            .w(px(154.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .when_some(primary_ref, |d, r| {
                                let is_head_ref = r.starts_with("HEAD");
                                d.child(render_ref_chip(&r, is_head_ref, theme))
                                    .when(extra_refs > 0, |dd| {
                                        dd.child(
                                            div()
                                                .px(px(4.0))
                                                .py(px(1.0))
                                                .rounded(px(3.5))
                                                .bg(gpui::rgba(0xffffff12))
                                                .text_size(px(10.0))
                                                .text_color(theme.text_secondary)
                                                .flex_shrink_0()
                                                .child(format!("+{}", extra_refs)),
                                        )
                                    })
                                    .child(render_dashed_connector(lane_col))
                            }),
                    )
                    // Graph column
                    .child(render_git_graph_canvas(c, 26.0, graph_col_w, has_refs))
                    // Description column
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pr(px(8.0))
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(if is_selected {
                                gpui::white().into()
                            } else {
                                theme.text_primary
                            })
                            .child(c.title.clone()),
                    )
                    // Date column
                    .child(
                        div()
                            .w(px(124.0))
                            .flex_shrink_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .child(c.time.clone()),
                    )
                    // Author column
                    .child(
                        div()
                            .w(px(108.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .overflow_hidden()
                            .child(self.render_author_avatar(&c.email, &c.author, 14.0))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_secondary)
                                    .child(c.author.clone()),
                            ),
                    )
                    // Commit SHA column
                    .child(
                        div()
                            .w(px(68.0))
                            .flex_shrink_0()
                            .font(mono_font.clone())
                            .text_size(px(11.0))
                            .text_color(if is_selected {
                                gpui::white().into()
                            } else {
                                theme.text_dim
                            })
                            .child(c.hash.clone()),
                    )
            }));

        let selected_refs: Vec<String> = self
            .git_graph_selected_hash
            .as_deref()
            .and_then(|h| self.git_snapshot.history.iter().find(|c| c.hash == h))
            .map(|c| c.refs.clone())
            .unwrap_or_default();

        let details_sidebar = self.git_graph_selected_details.as_ref().map(|details| {
            let view_hash = details.hash.clone();
            let view_hash_file = details.hash.clone();
            let copy_sha = details.full_hash.clone();
            let file_count = details.files.len();
            let tree_rows = build_commit_file_tree_rows(&details.files);
            div()
                .w(px(300.0))
                .h_full()
                .flex_shrink_0()
                .border_l_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(28.0))
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_shrink_0()
                        .child(render_icon(Icon::ArrowDown, px(13.0), theme.text_muted))
                        .child(icon_btn(
                            "git-graph-details-close",
                            Icon::Close,
                            theme.text_muted,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.git_graph_selected_hash = None;
                                this.git_graph_selected_details = None;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .id("git-graph-details-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .px(px(14.0))
                        .py(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.0))
                                .child(self.render_author_avatar(
                                    &details.email,
                                    &details.author,
                                    34.0,
                                ))
                                .child(
                                    div()
                                        .pt(px(2.0))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .child(details.author.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_muted)
                                        .child(details.date.clone()),
                                )
                                .when(!selected_refs.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .pt(px(6.0))
                                            .flex()
                                            .flex_wrap()
                                            .justify_center()
                                            .gap(px(4.0))
                                            .children(selected_refs.iter().map(|r| {
                                                render_ref_chip(r, r.starts_with("HEAD"), theme)
                                            })),
                                    )
                                }),
                        )
                        // Email + Full SHA rows
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .when(!details.email.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.0))
                                            .child(
                                                gpui::svg()
                                                    .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/></svg>"#)
                                                    .size(px(12.5))
                                                    .flex_shrink_0()
                                                    .text_color(theme.text_muted),
                                            )
                                            .child(div().truncate().child(details.email.clone())),
                                    )
                                })
                                .child(
                                    div()
                                        .id("git-graph-copy-sha")
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(theme.text_primary))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_sha.clone(),
                                            ));
                                            this.show_toast("Copied commit SHA", cx);
                                        }))
                                        .child(
                                            div()
                                                .w(px(12.5))
                                                .text_center()
                                                .font(mono_font.clone())
                                                .text_size(px(11.5))
                                                .text_color(theme.text_muted)
                                                .child("#"),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .font(mono_font.clone())
                                                .text_size(px(11.0))
                                                .child(details.full_hash.clone()),
                                        ),
                                ),
                        )
                        // Message
                        .child(
                            div()
                                .flex_shrink_0()
                                .pt(px(8.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_size(px(11.0))
                                        .text_color(theme.text_muted)
                                        .child(render_icon(
                                            Icon::ArrowDown,
                                            px(11.5),
                                            theme.text_muted,
                                        ))
                                        .child("Message"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .line_height(px(18.0))
                                        .text_color(theme.text_primary)
                                        .child(details.title.clone()),
                                )
                                .when(!details.body.trim().is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(theme.text_secondary)
                                            .child(details.body.trim().to_string()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .pt(px(8.0))
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .pb(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.5))
                                        .child(
                                            div()
                                                .text_color(theme.text_secondary)
                                                .child(format!("{} Changed Files", file_count)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_color(gpui::rgb(0x4ade80))
                                                        .child(format!(
                                                            "+{}",
                                                            details.total_additions
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(gpui::rgb(0xf87171))
                                                        .child(format!(
                                                            "-{}",
                                                            details.total_deletions
                                                        )),
                                                ),
                                        ),
                                )
                                .children(tree_rows.into_iter().enumerate().map(|(ri, row)| {
                                    match row {
                                        CommitTreeRow::Folder { depth, label } => div()
                                            .id(("cg-dir", ri))
                                            .h(px(23.0))
                                            .flex_shrink_0()
                                            .pl(px((depth as f32) * 14.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(11.5))
                                            .text_color(theme.text_secondary)
                                            .child(render_icon(
                                                Icon::Folder,
                                                px(13.0),
                                                theme.text_muted,
                                            ))
                                            .child(div().truncate().child(label))
                                            .into_any_element(),
                                        CommitTreeRow::File {
                                            depth,
                                            name,
                                            full_path,
                                            adds,
                                            dels,
                                        } => {
                                            let h_open = view_hash_file.clone();
                                            let (badge_col, badge_icon) = if adds > 0 && dels == 0 {
                                                (gpui::rgb(0x52c47d).into(), Icon::DiffAdded)
                                            } else if adds == 0 && dels > 0 {
                                                (gpui::rgb(0xe06c75).into(), Icon::DiffDeleted)
                                            } else {
                                                (gpui::rgb(0xe5a55d).into(), Icon::DiffModified)
                                            };
                                            div()
                                                .id(("cg-file", ri))
                                                .h(px(23.0))
                                                .flex_shrink_0()
                                                .pl(px((depth as f32) * 14.0))
                                                .pr(px(4.0))
                                                .rounded(px(4.0))
                                                .hover(|s| s.bg(gpui::rgba(0xffffff0a)))
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.open_commit_diff_at_file(
                                                        h_open.clone(),
                                                        Some(full_path.clone()),
                                                        window,
                                                        cx,
                                                    );
                                                }))
                                                .child(render_icon(badge_icon, px(14.0), badge_col))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .truncate()
                                                        .text_size(px(11.5))
                                                        .text_color(theme.text_primary)
                                                        .child(name),
                                                )
                                                .into_any_element()
                                        }
                                    }
                                })),
                        ),
                )
                .child(
                    div()
                        .id("git-graph-view-commit-btn")
                        .h(px(32.0))
                        .border_t_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .hover(|s| s.bg(gpui::rgba(0xffffff0e)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_commit_diff_tab(view_hash.clone(), window, cx);
                        }))
                        .child(render_icon(Icon::GitCommit, px(13.0), theme.text_secondary))
                        .child("View Commit"),
                )
        });

        div()
            .id("git-graph-panel")
            .when(is_full_page, |d| d.flex_1().min_h_0())
            .when(!is_full_page, |d| d.h(px(panel_h)).flex_shrink_0())
            .w_full()
            .bg(if self.settings.translucent_sidebar {
                gpui::rgba(0x0b0c0fe8)
            } else {
                gpui::rgba(0x0f0f12ff)
            })
            .when(!is_full_page && is_top, |d| d.border_b_1())
            .when(!is_full_page && !is_top, |d| d.border_t_1())
            .border_color(theme.border_subtle)
            .flex()
            .flex_col()
            .when(!is_full_page && !is_top, |d| d.child(make_resize_handle()))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(columns_header)
                            .child(rows_list),
                    )
                    .when_some(details_sidebar, |d, sb| d.child(sb)),
            )
            .when(!is_full_page && is_top, |d| d.child(make_resize_handle()))
    }

    fn render_terminal_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let branch = if self.git_snapshot.is_repo {
            self.git_snapshot.branch.clone()
        } else {
            "local".to_string()
        };
        let mono_font = font(self.settings.editor_font_family.clone());

        div()
            .id("terminal-drawer")
            .h(px(144.0))
            .w_full()
            .border_t_1()
            .border_color(theme.border_subtle)
            .bg(if self.settings.translucent_sidebar {
                gpui::rgba(0x0a0b0d9c)
            } else {
                gpui::rgb(0x0d0d0f).into()
            })
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .h(px(28.0))
                    .px(px(14.0))
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child("Output"),
                            )
                            .child(
                                div()
                                    .font(mono_font.clone())
                                    .text_size(px(10.5))
                                    .child(format!("worktree: {}", branch)),
                            )
                            .when(self.terminal_running, |d| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(theme.added)
                                        .child("running..."),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("term-clear-btn")
                                    .hover(|s| s.text_color(gpui::white()))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.terminal_lines.clear();
                                        cx.notify();
                                    }))
                                    .child("Clear"),
                            )
                            .child(icon_btn(
                                "close-terminal-btn",
                                Icon::Close,
                                theme.text_muted,
                                theme,
                                cx.listener(|this, _, _, cx| {
                                    this.terminal_open = false;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .id("terminal-output")
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .font(mono_font)
                    .text_size(px(11.5))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .when(self.terminal_lines.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(theme.text_dim)
                                .child("Press Play or Ctrl+` to run the active file."),
                        )
                    })
                    .children(self.terminal_lines.iter().map(|(line, is_err)| {
                        div()
                            .text_color(if *is_err {
                                gpui::rgb(0xfb7185).into()
                            } else if line.starts_with('$') {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .child(line.clone())
                    })),
            )
    }

    fn menu_coords_in_workspace(
        &self,
        pos: gpui::Point<Pixels>,
        desired_w: f32,
        min_w: f32,
        menu_h: f32,
        flip_up: bool,
        window: &Window,
    ) -> (f32, f32, f32, f32) {
        let (ws_ox, ws_oy, ws_w, ws_h) = self
            .workspace_bounds
            .get()
            .map(|b| {
                (
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                )
            })
            .unwrap_or_else(|| {
                let vp = window.viewport_size();
                (0.0, 0.0, vp.width.into(), vp.height.into())
            });
        let menu_w = desired_w.min((ws_w - 16.0).max(min_w));
        let x = f32::from(pos.x) - ws_ox;
        let y = f32::from(pos.y) - ws_oy;
        let left = x.clamp(8.0, (ws_w - menu_w - 8.0).max(8.0));
        let top = if flip_up && y + menu_h > ws_h - 8.0 && y > menu_h {
            (y - menu_h).max(8.0)
        } else {
            y.clamp(8.0, (ws_h - menu_h - 8.0).max(8.0))
        };
        (left, top, menu_w, ws_h)
    }

    fn render_split_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(pos) = self.split_menu else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let menu_h = if self.split_open { 166.0_f32 } else { 128.0_f32 };
        let (left, top, menu_w, ws_h) =
            self.menu_coords_in_workspace(pos, 176.0, 140.0, menu_h, false, window);

        deferred(
            div()
                .id("split-context-menu")
                .occlude()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(menu_w))
                .max_h(px((ws_h - 16.0).max(100.0)))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(menu_glass_bg())
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .shadow_lg()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(menu_text_row(
                    "split-right",
                    "Split Right",
                    "Ctrl-\\",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_split_with(SplitLayout::Right, cx);
                    }),
                ))
                .child(menu_text_row(
                    "split-left",
                    "Split Left",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_split_with(SplitLayout::Left, cx);
                    }),
                ))
                .child(menu_text_row(
                    "split-down",
                    "Split Down",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_split_with(SplitLayout::Down, cx);
                    }),
                ))
                .child(menu_text_row(
                    "split-up",
                    "Split Up",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_split_with(SplitLayout::Up, cx);
                    }),
                ))
                .when(self.split_open, |d| {
                    d.child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                        .child(menu_text_row(
                            "split-close",
                            "Close Split",
                            "",
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_split(cx);
                            }),
                        ))
                }),
        )
        .with_priority(25)
        .into_any_element()
    }

    fn render_tree_context_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(menu) = self.tree_context_menu.clone() else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let target_dir = if menu.is_dir {
            menu.path.clone()
        } else {
            menu.path.parent().unwrap_or(&menu.path).to_path_buf()
        };
        let (left, top, menu_w, ws_h) =
            self.menu_coords_in_workspace(menu.position, 246.0, 160.0, 440.0, true, window);

        let path_new_file = target_dir.clone();
        let path_new_dir = target_dir.clone();
        let path_reveal = menu.path.clone();
        let path_default_app = menu.path.clone();
        let path_term = target_dir;
        let path_dup = menu.path.clone();
        let path_ren = menu.path.clone();
        let name_ren = menu
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let path_copy_abs = menu.path.clone();
        let path_copy_rel = menu.path.clone();
        let rel_display = self
            .file_tree
            .root
            .as_ref()
            .and_then(|r| path_copy_rel.strip_prefix(r).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| path_copy_rel.display().to_string());
        let path_del = menu.path.clone();
        let path_ignore = menu.path.clone();
        let path_exclude = menu.path.clone();
        let is_dir = menu.is_dir;

        deferred(
            div()
                .id("tree-context-menu")
                .occlude()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(menu_w))
                .max_h(px((ws_h - 16.0).max(120.0)))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(menu_glass_bg())
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .shadow_lg()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(menu_text_row(
                    "ctx-new-file",
                    "New File",
                    "Ctrl-N",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.tree_prompt = TreePrompt::NewFile(path_new_file.clone());
                        this.tree_prompt_text.clear();
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ctx-new-folder",
                    "New Folder",
                    "Alt-N",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.tree_prompt = TreePrompt::NewFolder(path_new_dir.clone());
                        this.tree_prompt_text.clear();
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ctx-reveal",
                    "Reveal in File Explorer",
                    "Ctrl-Alt-R",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        let arg = format!("/select,{}", path_reveal.display());
                        let _ = Command::new("explorer.exe").arg(arg).spawn();
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ctx-open-default",
                    "Open in Default App",
                    "Ctrl-Shift-Enter",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        let _ = Command::new("cmd")
                            .args(["/C", "start", ""])
                            .arg(path_default_app.as_os_str())
                            .spawn();
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ctx-open-terminal",
                    "Open in Terminal",
                    "",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        let _ = Command::new("cmd")
                            .args(["/C", "start", "cmd", "/K"])
                            .current_dir(&path_term)
                            .spawn();
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ctx-duplicate",
                    "Duplicate",
                    "",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.duplicate_tree_path(&path_dup, is_dir, cx);
                    }),
                ))
                .child(menu_text_row(
                    "ctx-copy-path",
                    "Copy Path",
                    "Alt-Shift-C",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            path_copy_abs.display().to_string(),
                        ));
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ctx-copy-rel",
                    "Copy Relative Path",
                    "Ctrl-K Ctrl-Shift-C",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(rel_display.clone()));
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ctx-gitignore",
                    "Add to .gitignore",
                    "",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.append_git_ignore_entry(&path_ignore, false, cx);
                    }),
                ))
                .child(menu_text_row(
                    "ctx-git-exclude",
                    "Add to .git/info/exclude",
                    "",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.append_git_ignore_entry(&path_exclude, true, cx);
                    }),
                ))
                .child(menu_text_row(
                    "ctx-view-history",
                    "View History",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.settings.show_git_graph = true;
                        this.git_graph_active = true;
                        this.inspected_commit = None;
                        this.refresh_git_async(cx);
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ctx-rename",
                    "Rename",
                    "F2",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.editor_focused = false;
                        this.tree_prompt = TreePrompt::Rename(path_ren.clone());
                        this.tree_prompt_text.set_stem_selected(name_ren.clone(), is_dir);
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ctx-delete",
                    "Delete",
                    "Delete",
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.tree_context_menu = None;
                        this.delete_tree_path(&path_del, is_dir, window, cx);
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ctx-collapse-all",
                    "Collapse All",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.tree_context_menu = None;
                        this.file_tree.collapse_subfolders();
                        this.save_session(cx);
                        cx.notify();
                    }),
                )),
        )
        .with_priority(25)
        .into_any_element()
    }

    fn append_git_ignore_entry(
        &mut self,
        target: &Path,
        exclude_file: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.file_tree.root.clone() else {
            return;
        };
        let rel = target
            .strip_prefix(&root)
            .unwrap_or(target)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.is_empty() {
            return;
        }
        let mut entry = rel;
        if target.is_dir() && !entry.ends_with('/') {
            entry.push('/');
        }
        let ignore_path = if exclude_file {
            let git_dir = root.join(".git");
            if !git_dir.exists() {
                self.show_toast("Not a git repository", cx);
                return;
            }
            let info_dir = git_dir.join("info");
            let _ = fs::create_dir_all(&info_dir);
            info_dir.join("exclude")
        } else {
            root.join(".gitignore")
        };
        let mut content = fs::read_to_string(&ignore_path).unwrap_or_default();
        if content.lines().any(|l| l.trim() == entry) {
            self.show_toast(
                format!(
                    "Already in {}",
                    if exclude_file {
                        ".git/info/exclude"
                    } else {
                        ".gitignore"
                    }
                ),
                cx,
            );
            return;
        }
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&entry);
        content.push('\n');
        if let Err(err) = fs::write(&ignore_path, content) {
            self.show_toast(format!("Failed: {}", err), cx);
            return;
        }
        self.file_tree.refresh();
        self.refresh_git_async(cx);
        self.show_toast(
            format!(
                "Added {} to {}",
                entry,
                if exclude_file {
                    ".git/info/exclude"
                } else {
                    ".gitignore"
                }
            ),
            cx,
        );
    }

    fn render_editor_context_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(menu) = self.editor_context_menu.clone() else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let tab_idx = match menu.pane {
            PaneFocus::Left => self.active_tab,
            PaneFocus::Right => self.right_tab.or(self.active_tab),
        };
        let buf_opt = tab_idx.and_then(|i| self.buffers.get(i));
        let is_md = buf_opt.is_some_and(is_markdown_buffer);
        let file_path = buf_opt.and_then(|b| b.path.clone());
        let is_runnable = file_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "rs" | "py" | "js" | "mjs" | "ts" | "go" | "sh" | "ps1" | "bat" | "cmd"
                )
            });

        let extra_rows = (if is_md { 1.0 } else { 0.0 })
            + (if is_runnable { 1.0 } else { 0.0 })
            + (if file_path.is_some() { 4.0 } else { 0.0 });
        let menu_h = 220.0 + extra_rows * 26.0;
        let (left, top, menu_w, ws_h) =
            self.menu_coords_in_workspace(menu.position, 238.0, 160.0, menu_h, true, window);

        let pane = menu.pane;
        let path_reveal = file_path.clone();
        let path_term = file_path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf());
        let path_copy = file_path.clone();

        deferred(
            div()
                .id("editor-context-menu")
                .occlude()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(menu_w))
                .max_h(px((ws_h - 16.0).max(120.0)))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(menu_glass_bg())
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .shadow_lg()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(menu_text_row(
                    "ed-ctx-format",
                    "Format Buffer",
                    "Alt-Shift-F",
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        this.format_active_buffer(cx);
                        this.ensure_cursor_in_view(window);
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ed-ctx-expand",
                    "Expand Selection",
                    "Alt-Shift-Up",
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        if let Some(buf) = this.active_buffer_mut() {
                            buf.expand_selection();
                        }
                        this.ensure_cursor_in_view(window);
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ed-ctx-comment",
                    "Toggle Line Comment",
                    "Ctrl-/",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        if let Some(buf) = this.active_buffer_mut() {
                            buf.toggle_line_comment();
                        }
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "ed-ctx-cut",
                    "Cut",
                    "Ctrl-X",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        if let Some(buf) = this.active_buffer_mut()
                            && let Some(sel) = buf.selected_text()
                        {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                            buf.backspace(false, false);
                        }
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ed-ctx-copy",
                    "Copy",
                    "Ctrl-C",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        if let Some(buf) = this.active_buffer()
                            && let Some(sel) = buf.selected_text()
                        {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                        }
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ed-ctx-copy-trim",
                    "Copy and Trim",
                    "",
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        if let Some(buf) = this.active_buffer() {
                            let text = buf.selected_text().unwrap_or_else(|| {
                                let (line, _) = buf.cursor_line_col();
                                buf.line_text_clean(line)
                            });
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                text.trim().to_string(),
                            ));
                        }
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "ed-ctx-paste",
                    "Paste",
                    "Ctrl-V",
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.editor_context_menu = None;
                        this.focused_pane = pane;
                        let auto_close = this.settings.auto_close_brackets;
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                            && let Some(buf) = this.active_buffer_mut()
                        {
                            buf.insert_text(&text, auto_close);
                        }
                        this.ensure_cursor_in_view(window);
                        cx.notify();
                    }),
                ))
                .when(is_md || is_runnable || file_path.is_some(), |d| {
                    d.child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                })
                .when(is_md, |d| {
                    d.child(menu_text_row(
                        "ed-ctx-md-preview",
                        "Open Markdown Preview",
                        "Alt-Click",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.editor_context_menu = None;
                            match pane {
                                PaneFocus::Left => this.left_preview = !this.left_preview,
                                PaneFocus::Right => this.right_preview = !this.right_preview,
                            }
                            cx.notify();
                        }),
                    ))
                })
                .when(is_runnable, |d| {
                    d.child(menu_text_row(
                        "ed-ctx-run",
                        "Run Active File",
                        "F5",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.editor_context_menu = None;
                            this.focused_pane = pane;
                            this.run_active_file(cx);
                        }),
                    ))
                })
                .when_some(path_reveal, |d, p_rev| {
                    d.child(menu_text_row(
                        "ed-ctx-reveal",
                        "Reveal in File Explorer",
                        "",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.editor_context_menu = None;
                            let arg = format!("/select,{}", p_rev.display());
                            let _ = Command::new("explorer.exe").arg(arg).spawn();
                            cx.notify();
                        }),
                    ))
                })
                .when_some(path_term, |d, p_term| {
                    d.child(menu_text_row(
                        "ed-ctx-term",
                        "Open in Terminal",
                        "",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.editor_context_menu = None;
                            let _ = Command::new("cmd")
                                .args(["/C", "start", "cmd", "/K"])
                                .current_dir(&p_term)
                                .spawn();
                            cx.notify();
                        }),
                    ))
                })
                .when_some(path_copy, |d, p_copy| {
                    d.child(menu_text_row(
                        "ed-ctx-copy-path",
                        "Copy Path",
                        "",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.editor_context_menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                p_copy.display().to_string(),
                            ));
                            cx.notify();
                        }),
                    ))
                })
                .when(file_path.is_some(), |d| {
                    d.child(menu_text_row(
                        "ed-ctx-history",
                        "View File History",
                        "",
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.editor_context_menu = None;
                            this.settings.show_git_graph = true;
                            this.git_graph_active = true;
                            this.inspected_commit = None;
                            this.refresh_git_async(cx);
                            cx.notify();
                        }),
                    ))
                }),
        )
        .with_priority(25)
        .into_any_element()
    }

    fn render_split_workspace_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(pos) = self.split_workspace_menu else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let vp = window.viewport_size();
        let vp_w: f32 = vp.width.into();
        let vp_h: f32 = vp.height.into();
        let menu_w = 196.0_f32.min((vp_w - 16.0).max(150.0));
        let has_sec = self.secondary_workspace.is_some();
        let menu_h = if has_sec { 166.0_f32 } else { 128.0_f32 };
        let x: f32 = pos.x.into();
        let y: f32 = pos.y.into();
        let left = x.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0));
        let top = y.clamp(8.0, (vp_h - menu_h - 8.0).max(8.0));

        deferred(
            div()
                .id("split-workspace-submenu")
                .occlude()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(menu_w))
                .max_h(px((vp_h - 16.0).max(100.0)))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(menu_glass_bg())
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .shadow_lg()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(menu_text_row(
                    "sws-right",
                    "Split Right",
                    "",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.split_workspace_menu = None;
                        this.pick_open_split_workspace(SplitLayout::Right, window, cx);
                    }),
                ))
                .child(menu_text_row(
                    "sws-left",
                    "Split Left",
                    "",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.split_workspace_menu = None;
                        this.pick_open_split_workspace(SplitLayout::Left, window, cx);
                    }),
                ))
                .child(menu_text_row(
                    "sws-down",
                    "Split Down",
                    "",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.split_workspace_menu = None;
                        this.pick_open_split_workspace(SplitLayout::Down, window, cx);
                    }),
                ))
                .child(menu_text_row(
                    "sws-up",
                    "Split Up",
                    "",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.split_workspace_menu = None;
                        this.pick_open_split_workspace(SplitLayout::Up, window, cx);
                    }),
                ))
                .when(has_sec, |d| {
                    d.child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                        .child(menu_text_row(
                            "sws-close",
                            "Close Split Workspace",
                            "",
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.sidebar_menu_open = false;
                                this.split_workspace_menu = None;
                                this.secondary_workspace = None;
                                this._secondary_subscription = None;
                                this.save_session(cx);
                                cx.notify();
                            }),
                        ))
                }),
        )
        .with_priority(28)
        .into_any_element()
    }

    fn render_sidebar_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let root_dir = self.file_tree.root.clone();
        let vp = window.viewport_size();
        let vp_w: f32 = vp.width.into();
        let vp_h: f32 = vp.height.into();
        let menu_w = 214.0_f32.min((vp_w - 16.0).max(140.0));
        let left = 12.0_f32.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0));
        let top = 44.0_f32.clamp(8.0, (vp_h - 140.0).max(8.0));

        deferred(
            div()
                .id("sidebar-menu-dropdown")
                .occlude()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(menu_w))
                .max_h(px((vp_h - top - 8.0).max(120.0)))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(menu_glass_bg())
                .border_1()
                .border_color(gpui::rgba(0xffffff1a))
                .shadow_lg()
                .flex()
                .flex_col()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when_some(root_dir.clone(), |d, dir_for_file| {
                    let dir_for_folder = dir_for_file.clone();
                    d.child(menu_text_row(
                        "menu-new-file",
                        "New File",
                        "Ctrl-N",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.sidebar_menu_open = false;
                            this.tree_prompt = TreePrompt::NewFile(dir_for_file.clone());
                            this.tree_prompt_text.clear();
                            cx.notify();
                        }),
                    ))
                    .child(menu_text_row(
                        "menu-new-folder",
                        "New Folder",
                        "Alt-N",
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.sidebar_menu_open = false;
                            this.tree_prompt = TreePrompt::NewFolder(dir_for_folder.clone());
                            this.tree_prompt_text.clear();
                            cx.notify();
                        }),
                    ))
                    .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                })
                .child(menu_text_row(
                    "menu-open-file",
                    "Open File...",
                    "Ctrl-O",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.pick_open_file(window, cx);
                    }),
                ))
                .child(menu_text_row(
                    "menu-open-folder",
                    "Open Folder...",
                    "Ctrl-Shift-O",
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.sidebar_menu_open = false;
                        this.split_workspace_menu = None;
                        this.pick_open_folder(window, cx);
                    }),
                ))
                .child(
                    div()
                        .id("menu-split-workspace-wrap")
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.split_workspace_menu = Some(e.position);
                                cx.notify();
                            }),
                        )
                        .child(menu_text_row(
                            "menu-split-open-workspace",
                            "Split Open Workspace...",
                            "Right-Click",
                            theme,
                            cx.listener(|this, _, window, cx| {
                                this.sidebar_menu_open = false;
                                this.split_workspace_menu = None;
                                this.pick_open_split_workspace(SplitLayout::Right, window, cx);
                            }),
                        )),
                )
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "menu-toggle-split",
                    "Toggle Split Editor",
                    "Ctrl-\\",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_menu_open = false;
                        this.toggle_split(cx);
                    }),
                ))
                .child(menu_text_row(
                    "menu-toggle-git",
                    "Toggle Git Drawer",
                    "Ctrl-G",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_menu_open = false;
                        this.git_drawer_open = !this.git_drawer_open;
                        if this.git_drawer_open {
                            this.refresh_git_async(cx);
                        }
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "menu-toggle-output",
                    "Toggle Output Drawer",
                    "Ctrl-`",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_menu_open = false;
                        this.terminal_open = !this.terminal_open;
                        cx.notify();
                    }),
                ))
                .child(menu_text_row(
                    "menu-cmd-palette",
                    "Command Palette...",
                    "Ctrl-Shift-P",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_menu_open = false;
                        this.palette_mode = PaletteMode::CommandPalette;
                        this.palette_query.clear();
                        this.palette_selected_idx = 0;
                        cx.notify();
                    }),
                ))
                .child(div().h(px(1.0)).my(px(4.0)).bg(gpui::rgba(0xffffff14)))
                .child(menu_text_row(
                    "menu-themes",
                    "Themes",
                    "",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_theme_selector(cx);
                    }),
                ))
                .child(menu_text_row(
                    "menu-settings",
                    "Settings",
                    "Ctrl-,",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_menu_open = false;
                        this.settings_open = true;
                        this.settings_focus = SettingsFocusField::None;
                        cx.notify();
                    }),
                )),
        )
        .with_priority(22)
        .into_any_element()
    }

    fn render_author_avatar(&self, email: &str, author: &str, size_px: f32) -> gpui::AnyElement {
        let clean_email = email.trim_matches(|c| c == '<' || c == '>');
        let key = git::avatar_cache_key(clean_email, author);
        if let Some(Some(image)) = self.avatar_cache.get(&key) {
            return img(image.clone())
                .w(px(size_px))
                .h(px(size_px))
                .rounded(px(size_px * 0.5))
                .object_fit(ObjectFit::Cover)
                .flex_shrink_0()
                .into_any_element();
        }
        let initial = author
            .chars()
            .next()
            .unwrap_or('U')
            .to_uppercase()
            .to_string();
        div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(size_px * 0.5))
            .bg(gpui::rgb(0x10b981))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .text_size(px((size_px * 0.55).max(8.0)))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::black())
            .child(initial)
            .into_any_element()
    }

    fn render_commit_inspector(
        &self,
        commit: &CommitDetails,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let mono_font = font(self.settings.editor_font_family.clone());
        let code_size = px(self.settings.editor_font_size);
        let hash_copy = commit.full_hash.clone();
        let short_copy = commit.hash.clone();
        let all_collapsed = !commit.files.is_empty()
            && self.collapsed_commit_files.len() >= commit.files.len();
        let total_files = commit.files.len();

        let mut meta_parts = Vec::new();
        if !commit.date.is_empty() {
            meta_parts.push(commit.date.clone());
        } else if !commit.relative.is_empty() {
            meta_parts.push(commit.relative.clone());
        }
        let clean_email = commit.email.trim_matches(|c| c == '<' || c == '>');
        if !clean_email.is_empty() {
            meta_parts.push(clean_email.to_string());
        }
        let meta_line = meta_parts.join("  â€¢  ");

        div()
            .id("commit-inspector")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme.bg_editor)
            .overflow_hidden()
            // Top Minimal Utility Bar
            .child(
                div()
                    .h(px(34.0))
                    .px(px(14.0))
                    .bg(theme.bg_chrome)
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("commit-back-btn")
                                    .px(px(7.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .hover(|s| {
                                        s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::white())
                                    })
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(11.5))
                                    .text_color(theme.text_secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspected_commit = None;
                                        cx.notify();
                                    }))
                                    .child(render_icon(
                                        Icon::ChevronLeft,
                                        px(13.0),
                                        theme.text_secondary,
                                    ))
                                    .child("Back"),
                            )
                            .when(total_files > 0 && !self.commit_raw_view, |d| {
                                d.child(icon_btn(
                                    "commit-collapse-all",
                                    Icon::ChevronsDownUp,
                                    theme.text_muted,
                                    theme,
                                    cx.listener(move |this, _, _, cx| {
                                        if all_collapsed {
                                            this.collapsed_commit_files.clear();
                                        } else {
                                            for idx in 0..total_files {
                                                this.collapsed_commit_files.insert(idx);
                                            }
                                        }
                                        this.rebuild_commit_rows();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .font(mono_font.clone())
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child(render_icon(
                                        Icon::GitCommit,
                                        px(13.0),
                                        theme.text_muted,
                                    ))
                                    .child(commit.hash.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .font(mono_font.clone())
                                    .text_size(px(11.5))
                                    .child(
                                        div()
                                            .text_color(gpui::rgb(0x4ade80))
                                            .child(format!("+{}", commit.total_additions)),
                                    )
                                    .child(
                                        div()
                                            .text_color(gpui::rgb(0xfb7185))
                                            .child(format!("-{}", commit.total_deletions)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("commit-view-toggle")
                                    .px(px(7.0))
                                    .py(px(2.5))
                                    .rounded(px(4.0))
                                    .hover(|s| {
                                        s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::white())
                                    })
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_raw_view = !this.commit_raw_view;
                                        cx.notify();
                                    }))
                                    .child(if self.commit_raw_view {
                                        "Visual Diff"
                                    } else {
                                        "Raw Patch"
                                    }),
                            )
                            .child(icon_btn(
                                "commit-inspector-close",
                                Icon::Close,
                                theme.text_muted,
                                theme,
                                cx.listener(|this, _, _, cx| {
                                    this.inspected_commit = None;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            // Flat Commit Header Banner
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(20.0))
                    .py(px(14.0))
                    .border_b_1()
                    .border_color(gpui::rgba(0xffffff12))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(self.render_author_avatar(
                                        &commit.email,
                                        &commit.author,
                                        36.0,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(gpui::white())
                                                    .child(commit.author.clone()),
                                            )
                                            .when(!meta_line.is_empty(), |dd| {
                                                dd.child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(gpui::rgb(0x8e8e93))
                                                        .child(meta_line),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("commit-copy-sha")
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .hover(|s| {
                                        s.bg(gpui::rgba(0xffffff0f)).text_color(gpui::white())
                                    })
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_size(px(12.0))
                                    .text_color(theme.text_secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            hash_copy.clone(),
                                        ));
                                        this.show_toast(format!("Copied {}", short_copy), cx);
                                    }))
                                    .child(render_icon(Icon::Copy, px(13.0), theme.text_muted))
                                    .child("Commit SHA"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(gpui::rgb(0xf4f4f5))
                            .child(commit.title.clone()),
                    )
                    .when(!commit.body.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_secondary)
                                .child(commit.body.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(if self.commit_raw_view {
                        let raw_lines: Vec<String> =
                            commit.raw_patch.lines().map(|s| s.to_string()).collect();
                        let line_count = raw_lines.len();
                        let mono = mono_font.clone();
                        uniform_list(
                            "commit-raw-list",
                            line_count,
                            move |range: std::ops::Range<usize>, _window, _cx| {
                                let mut out = Vec::with_capacity(range.len());
                                for idx in range {
                                    let raw_line = &raw_lines[idx];
                                    let (bg, color) = if raw_line.starts_with('+')
                                        && !raw_line.starts_with("+++")
                                    {
                                        (gpui::rgba(0x22c55e14), gpui::rgb(0xbbf7d0))
                                    } else if raw_line.starts_with('-')
                                        && !raw_line.starts_with("---")
                                    {
                                        (gpui::rgba(0xf43f5e14), gpui::rgb(0xfecdd3))
                                    } else if raw_line.starts_with("@@") {
                                        (gpui::rgba(0x38bdf812), gpui::rgb(0x7dd3fc))
                                    } else {
                                        (gpui::rgba(0x00000000), gpui::rgb(0xa1a1aa))
                                    };
                                    out.push(
                                        div()
                                            .h(px(24.0))
                                            .px(px(16.0))
                                            .font(mono.clone())
                                            .text_size(px(12.0))
                                            .bg(bg)
                                            .text_color(color)
                                            .flex()
                                            .items_center()
                                            .whitespace_nowrap()
                                            .child(raw_line.clone()),
                                    );
                                }
                                out
                            },
                        )
                        .flex_1()
                        .h_full()
                        .into_any_element()
                    } else if commit.files.is_empty() {
                        div()
                            .p(px(20.0))
                            .text_size(px(12.5))
                            .text_color(theme.text_muted)
                            .child("No textual file changes in this commit.")
                            .into_any_element()
                    } else {
                        let row_count = self.commit_rows.len();
                        let theme_c = theme.clone();
                        let mono = mono_font.clone();
                        uniform_list(
                            "commit-diff-list",
                            row_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                                let Some(commit_ref) = this.inspected_commit.as_ref() else {
                                    return Vec::new();
                                };
                                let mut out = Vec::with_capacity(range.len());
                                for row_idx in range {
                                    let row = this.commit_rows[row_idx].clone();
                                    match row {
                                        CommitInspectorRow::FileHeader(fi) => {
                                            let f = &commit_ref.files[fi];
                                            let p = Path::new(&f.path);
                                            let file_name = p
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or(&f.path)
                                                .to_string();
                                            let dir_part = p
                                                .parent()
                                                .and_then(|d| d.to_str())
                                                .filter(|d| !d.is_empty())
                                                .map(|d| format!("{}/", d))
                                                .unwrap_or_default();
                                            let open_target = this
                                                .file_tree
                                                .root
                                                .as_ref()
                                                .map(|r| r.join(&f.path));
                                            let can_open =
                                                open_target.as_ref().is_some_and(|pt| pt.exists());
                                            let is_collapsed =
                                                this.collapsed_commit_files.contains(&fi);

                                            out.push(
                                                div()
                                                    .id(("commit-file-hdr", fi))
                                                    .h(px(28.0))
                                                    .w_full()
                                                    .px(px(14.0))
                                                    .bg(gpui::rgba(0xffffff07))
                                                    .border_y_1()
                                                    .border_color(gpui::rgba(0xffffff0f))
                                                    .hover(|s| s.bg(gpui::rgba(0xffffff0d)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if this.collapsed_commit_files.contains(&fi)
                                                        {
                                                            this.collapsed_commit_files.remove(&fi);
                                                        } else {
                                                            this.collapsed_commit_files.insert(fi);
                                                        }
                                                        this.rebuild_commit_rows();
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(8.0))
                                                            .min_w_0()
                                                            .child(render_icon(
                                                                if is_collapsed {
                                                                    Icon::ChevronRight
                                                                } else {
                                                                    Icon::ArrowDown
                                                                },
                                                                px(13.0),
                                                                theme_c.text_muted,
                                                            ))
                                                            .child(render_file_icon(&file_name))
                                                            .child(
                                                                div()
                                                                    .text_size(px(12.5))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(gpui::rgb(0xe5c07b))
                                                                    .child(file_name),
                                                            )
                                                            .when(!dir_part.is_empty(), |d| {
                                                                d.child(
                                                                    div()
                                                                        .truncate()
                                                                        .text_size(px(12.0))
                                                                        .text_color(
                                                                            theme_c.text_muted,
                                                                        )
                                                                        .child(dir_part),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(10.0))
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(5.0))
                                                                    .font(mono.clone())
                                                                    .text_size(px(11.5))
                                                                    .child(
                                                                        div()
                                                                            .text_color(gpui::rgb(
                                                                                0x4ade80,
                                                                            ))
                                                                            .child(format!(
                                                                                "+{}",
                                                                                f.additions
                                                                            )),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_color(gpui::rgb(
                                                                                0xfb7185,
                                                                            ))
                                                                            .child(format!(
                                                                                "-{}",
                                                                                f.deletions
                                                                            )),
                                                                    ),
                                                            )
                                                            .when(can_open, |d| {
                                                                let path_to_open =
                                                                    open_target.clone().unwrap();
                                                                d.child(
                                                                    div()
                                                                        .id((
                                                                            "commit-open-file",
                                                                            fi,
                                                                        ))
                                                                        .px(px(7.0))
                                                                        .py(px(1.5))
                                                                        .rounded(px(4.0))
                                                                        .bg(gpui::rgba(0xffffff0a))
                                                                        .hover(|s| {
                                                                            s.bg(gpui::rgba(
                                                                                0xffffff18,
                                                                            ))
                                                                            .text_color(
                                                                                gpui::white(),
                                                                            )
                                                                        })
                                                                        .text_size(px(11.0))
                                                                        .text_color(
                                                                            theme_c.text_secondary,
                                                                        )
                                                                        .cursor_pointer()
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            |_, _, cx| {
                                                                                cx.stop_propagation();
                                                                            },
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |this,
                                                                                  _,
                                                                                  window,
                                                                                  cx| {
                                                                                cx.stop_propagation();
                                                                                this.open_file_path(
                                                                                    path_to_open
                                                                                        .clone(),
                                                                                    window,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                        .child("Open"),
                                                                )
                                                            }),
                                                    )
                                                    .into_any_element(),
                                            );
                                        }
                                        CommitInspectorRow::HunkHeader { file_idx, line_idx } => {
                                            let text = commit_ref.files[file_idx].lines[line_idx]
                                                .text
                                                .clone();
                                            out.push(
                                                div()
                                                    .h(px(26.0))
                                                    .w_full()
                                                    .px(px(14.0))
                                                    .bg(gpui::rgba(0xffffff04))
                                                    .border_y_1()
                                                    .border_color(gpui::rgba(0xffffff08))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(12.0))
                                                    .font(mono.clone())
                                                    .text_size(px(11.0))
                                                    .text_color(gpui::rgb(0x52525b))
                                                    .child("â†‘ â†“")
                                                    .child(text)
                                                    .into_any_element(),
                                            );
                                        }
                                        CommitInspectorRow::DiffLine {
                                            file_idx,
                                            line_idx,
                                            is_first,
                                            is_last,
                                        } => {
                                            let dl = &commit_ref.files[file_idx].lines[line_idx];
                                            let pre = this
                                                .cached_commit_files
                                                .get(file_idx)
                                                .and_then(|fl| fl.get(line_idx));
                                            let styled_code = if let Some(p) = pre {
                                                render_prehighlighted_diff_line(p, &theme_c)
                                            } else {
                                                div().child(dl.text.clone()).into_any_element()
                                            };

                                            let (code_bg, left_col, border_hl, gutter_num) =
                                                match dl.kind {
                                                    DiffLineKind::Del => (
                                                        gpui::rgba(0xf43f5e16),
                                                        gpui::rgb(0xf43f5e),
                                                        gpui::rgba(0xf43f5e55),
                                                        dl.old_line
                                                            .map(|n| n.to_string())
                                                            .unwrap_or_default(),
                                                    ),
                                                    DiffLineKind::Add => (
                                                        gpui::rgba(0x22c55e16),
                                                        gpui::rgb(0x4ade80),
                                                        gpui::rgba(0x22c55e55),
                                                        dl.new_line
                                                            .map(|n| n.to_string())
                                                            .unwrap_or_default(),
                                                    ),
                                                    DiffLineKind::Context
                                                    | DiffLineKind::HunkHeader => (
                                                        gpui::rgba(0x00000000),
                                                        gpui::rgba(0x00000000),
                                                        gpui::rgba(0x00000000),
                                                        dl.new_line
                                                            .or(dl.old_line)
                                                            .map(|n| n.to_string())
                                                            .unwrap_or_default(),
                                                    ),
                                                };

                                            let is_changed = matches!(
                                                dl.kind,
                                                DiffLineKind::Add | DiffLineKind::Del
                                            );

                                            out.push(
                                                div()
                                                    .h(px(26.0))
                                                    .w_full()
                                                    .font(mono.clone())
                                                    .text_size(code_size)
                                                    .flex()
                                                    .items_center()
                                                    .child(
                                                        div()
                                                            .w(px(64.0))
                                                            .h_full()
                                                            .pr(px(14.0))
                                                            .flex_shrink_0()
                                                            .flex()
                                                            .items_center()
                                                            .justify_end()
                                                            .text_size(px(11.5))
                                                            .text_color(if is_changed {
                                                                gpui::rgb(0x71717a)
                                                            } else {
                                                                gpui::rgb(0x4b5563)
                                                            })
                                                            .child(gutter_num),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .h_full()
                                                            .pl(px(16.0))
                                                            .pr(px(16.0))
                                                            .bg(code_bg)
                                                            .border_l_2()
                                                            .border_color(if is_changed {
                                                                left_col.into()
                                                            } else {
                                                                gpui::transparent_black()
                                                            })
                                                            .when(is_changed && is_first, |el| {
                                                                el.border_t_1()
                                                                    .border_color(border_hl)
                                                            })
                                                            .when(is_changed && is_last, |el| {
                                                                el.border_b_1()
                                                                    .border_color(border_hl)
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .text_color(theme_c.text_primary)
                                                            .whitespace_nowrap()
                                                            .child(styled_code),
                                                    )
                                                    .into_any_element(),
                                            );
                                        }
                                    }
                                }
                                out
                            }),
                        )
                        .track_scroll(&self.commit_scroll_handle)
                        .flex_1()
                        .h_full()
                        .into_any_element()
                    }),
            )
    }

    fn render_blame_popover(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let blame = self.active_inline_blame()?.clone();
        let bounds = self.blame_hit_bounds.get()?;
        let theme = &self.theme;
        let vp = window.viewport_size();
        let vp_w: f32 = vp.width.into();
        let vp_h: f32 = vp.height.into();
        let pop_w = 360.0_f32.min((vp_w - 24.0).max(180.0));
        let left = (f32::from(bounds.origin.x) - 12.0).clamp(12.0, (vp_w - pop_w - 12.0).max(12.0));
        let below_top = f32::from(bounds.origin.y) + f32::from(bounds.size.height) + 4.0;
        let flipped_above = below_top + 140.0 > vp_h - 8.0;
        let hash_copy = blame.hash.clone();
        let hash_diff = blame.hash.clone();
        let is_committed = blame.hash != "working";
        let mono_font = font(self.settings.editor_font_family.clone());

        Some(
            deferred(
                div()
                    .id("blame-popover")
                    .occlude()
                    .absolute()
                    .left(px(left))
                    .when(flipped_above, |d| {
                        d.bottom(px((vp_h - f32::from(bounds.origin.y) + 4.0).max(8.0)))
                            .max_h(px((f32::from(bounds.origin.y) - 12.0).max(60.0)))
                    })
                    .when(!flipped_above, |d| {
                        d.top(px(below_top))
                            .max_h(px((vp_h - below_top - 8.0).max(60.0)))
                    })
                    .overflow_y_scroll()
                    .w(px(pop_w))
                    .px(px(14.0))
                    .py(px(12.0))
                    .rounded(px(8.0))
                    .bg(menu_glass_bg())
                    .border_1()
                    .border_color(gpui::rgba(0xffffff1a))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.hovering_blame_popover = *hovered;
                        if !*hovered && !this.blame_hover_hit {
                            this.blame_popover_open = false;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(12.0))
                        .child(self.render_author_avatar(&blame.email, &blame.author, 18.0))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .child(blame.author),
                        )
                        .when(!blame.email.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(gpui::rgb(0x8e8e93))
                                    .child(blame.email),
                            )
                        }),
                )
                .when(!blame.summary.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(theme.text_primary)
                            .child(blame.summary),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.5))
                        .text_color(gpui::rgb(0x8e8e93))
                        .child(blame.date)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("blame-hash-btn")
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .font(mono_font)
                                        .text_size(px(11.0))
                                        .text_color(theme.text_secondary)
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(gpui::white()))
                                        .when(is_committed, |dd| {
                                            dd.on_click(cx.listener(move |this, _, window, cx| {
                                                this.blame_popover_open = false;
                                                this.open_commit_diff_tab(
                                                    hash_diff.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                        })
                                        .child(render_icon(
                                            Icon::GitBranch,
                                            px(12.0),
                                            theme.text_muted,
                                        ))
                                        .child(blame.hash),
                                )
                                .when(is_committed, |d| {
                                    d.child(icon_btn(
                                        "copy-blame-hash",
                                        Icon::Copy,
                                        theme.text_muted,
                                        theme,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                hash_copy.clone(),
                                            ));
                                            this.blame_popover_open = false;
                                            this.show_toast(format!("Copied {}", hash_copy), cx);
                                        }),
                                    ))
                                }),
                        ),
                ),
            )
            .with_priority(25),
        )
    }
}

fn render_preview_tooltip() -> gpui::AnyElement {
    deferred(
        div()
            .id("preview-md-tooltip")
            .occlude()
            .absolute()
            .top(px(30.0))
            .right(px(0.0))
            .w(px(196.0))
            .px(px(11.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(menu_glass_bg())
            .border_1()
            .border_color(gpui::rgba(0xffffff1a))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(gpui::white())
                    .child("Preview Markdown"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(gpui::rgb(0x8e8e93))
                    .child("Alt-Click to open in a split"),
            ),
    )
    .with_priority(24)
    .into_any_element()
}

fn menu_glass_bg() -> gpui::Rgba {
    gpui::rgba(0x0c0c0fe0)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn menu_text_row(
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(12.0))
        .py(px(4.5))
        .hover(|s| s.bg(gpui::rgba(0xffffff12)))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .text_size(px(12.0))
        .text_color(theme.text_primary)
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
        .when(!shortcut.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.0))
                    .text_color(gpui::rgb(0x71717a))
                    .child(shortcut),
            )
        })
}

fn format_keystroke(ks: &gpui::Keystroke) -> Option<String> {
    let key = ks.key.as_str();
    if matches!(
        key,
        "control" | "shift" | "alt" | "platform" | "super" | "meta" | "capslock"
    ) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if ks.modifiers.control {
        parts.push("Ctrl".to_string());
    }
    if ks.modifiers.alt {
        parts.push("Alt".to_string());
    }
    if ks.modifiers.shift {
        parts.push("Shift".to_string());
    }
    if ks.modifiers.platform {
        parts.push("Cmd".to_string());
    }
    let key_label = match key {
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Delete".to_string(),
        k if k.len() == 1 => k.to_ascii_uppercase(),
        k if k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => {
            k.to_ascii_uppercase()
        }
        k => k.to_string(),
    };
    parts.push(key_label);
    Some(parts.join("+"))
}

fn render_input_field(
    field: &InputField,
    placeholder: &str,
    focused: bool,
    text_color: Hsla,
    placeholder_color: Hsla,
    caret_color: Hsla,
) -> gpui::AnyElement {
    if field.text.is_empty() {
        return div()
            .relative()
            .h(px(16.0))
            .line_height(px(16.0))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .when(focused, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(1.5))
                        .w(px(1.5))
                        .h(px(13.0))
                        .bg(caret_color),
                )
            })
            .when(!placeholder.is_empty(), |d| {
                d.child(div().text_color(placeholder_color).child(placeholder.to_string()))
            })
            .into_any_element();
    }

    let (s0, s1) = field.sel_range();
    let b0 = InputField::byte_at(&field.text, s0);
    let b1 = InputField::byte_at(&field.text, s1);
    let bc = InputField::byte_at(&field.text, field.cursor);

    if s0 != s1 {
        let pre = field.text[..b0].to_string();
        let mid = field.text[b0..b1].to_string();
        let post = field.text[b1..].to_string();
        let cursor_at_start = field.cursor <= field.anchor;
        return div()
            .h(px(16.0))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .when(!pre.is_empty(), |d| {
                d.child(div().text_color(text_color).child(pre))
            })
            .when(focused && cursor_at_start, |d| {
                d.child(div().w(px(1.5)).h(px(14.0)).bg(caret_color))
            })
            .child(
                div()
                    .px(px(1.5))
                    .rounded(px(2.5))
                    .bg(gpui::rgba(0xffffff24))
                    .text_color(gpui::white())
                    .child(mid),
            )
            .when(focused && !cursor_at_start, |d| {
                d.child(div().w(px(1.5)).h(px(14.0)).bg(caret_color))
            })
            .when(!post.is_empty(), |d| {
                d.child(div().text_color(text_color).child(post))
            })
            .into_any_element();
    }

    let before = field.text[..bc].to_string();
    let after = field.text[bc..].to_string();
    div()
        .h(px(16.0))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .when(!before.is_empty(), |d| {
            d.child(div().text_color(text_color).child(before))
        })
        .when(focused, |d| {
            d.child(div().w(px(1.5)).h(px(14.0)).bg(caret_color))
        })
        .when(!after.is_empty(), |d| {
            d.child(div().text_color(text_color).child(after))
        })
        .into_any_element()
}

enum CommitTreeRow {
    Folder { depth: usize, label: String },
    File { depth: usize, name: String, full_path: String, adds: usize, dels: usize },
}

fn build_commit_file_tree_rows(files: &[crate::git::CommitFileDiff]) -> Vec<CommitTreeRow> {
    use std::collections::BTreeMap;
    let mut by_dir: BTreeMap<String, Vec<(String, String, usize, usize)>> = BTreeMap::new();
    for f in files {
        let norm = f.path.replace('\\', "/");
        if let Some((dir, name)) = norm.rsplit_once('/') {
            by_dir
                .entry(dir.to_string())
                .or_default()
                .push((name.to_string(), f.path.clone(), f.additions, f.deletions));
        } else {
            by_dir
                .entry(String::new())
                .or_default()
                .push((f.path.clone(), f.path.clone(), f.additions, f.deletions));
        }
    }

    let mut top_counts: BTreeMap<String, usize> = BTreeMap::new();
    for dir in by_dir.keys() {
        if let Some((top, _)) = dir.split_once('/') {
            *top_counts.entry(top.to_string()).or_default() += 1;
        }
    }

    let mut out = Vec::new();
    let mut emitted_top: HashSet<String> = HashSet::new();
    for (dir, entries) in by_dir {
        let file_depth = if dir.is_empty() {
            0
        } else if let Some((top, rest)) = dir.split_once('/') {
            if top_counts.get(top).copied().unwrap_or(0) > 1 {
                if emitted_top.insert(top.to_string()) {
                    out.push(CommitTreeRow::Folder {
                        depth: 0,
                        label: top.to_string(),
                    });
                }
                out.push(CommitTreeRow::Folder {
                    depth: 1,
                    label: rest.to_string(),
                });
                2
            } else {
                out.push(CommitTreeRow::Folder {
                    depth: 0,
                    label: dir,
                });
                1
            }
        } else {
            out.push(CommitTreeRow::Folder {
                depth: 0,
                label: dir,
            });
            1
        };

        for (name, full_path, adds, dels) in entries {
            out.push(CommitTreeRow::File {
                depth: file_depth,
                name,
                full_path,
                adds,
                dels,
            });
        }
    }
    out
}

fn git_lane_color(idx: usize) -> Hsla {
    const PALETTE: [u32; 6] = [0x38bdf8, 0xf97316, 0x4ade80, 0xc084fc, 0xf472b6, 0xfacc15];
    gpui::rgb(PALETTE[idx % PALETTE.len()]).into()
}

fn render_ref_chip(label: &str, is_head: bool, theme: &ThemePalette) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(1.5))
        .rounded(px(4.0))
        .bg(gpui::rgba(0x1b2330cc))
        .border_1()
        .border_color(if is_head {
            gpui::rgba(0xffffff2e)
        } else {
            gpui::rgba(0x38bdf844)
        })
        .flex()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .text_size(px(10.5))
        .text_color(if is_head {
            gpui::white().into()
        } else {
            theme.text_primary
        })
        .child(render_icon(
            if is_head {
                Icon::Check
            } else {
                Icon::GitBranch
            },
            px(10.5),
            if is_head {
                theme.text_secondary
            } else {
                gpui::rgb(0x38bdf8).into()
            },
        ))
        .child(div().truncate().max_w(px(110.0)).child(label.to_string()))
}

fn render_dashed_connector(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x0 = f32::from(bounds.origin.x) + 2.0;
            let x1 = f32::from(bounds.origin.x + bounds.size.width);
            let y = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let mut x = x0;
            while x + 2.0 < x1 {
                let seg_end = (x + 3.0).min(x1);
                let mut pb = PathBuilder::stroke(px(1.2));
                pb.move_to(point(px(x), px(y)));
                pb.line_to(point(px(seg_end), px(y)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
                x += 5.5;
            }
        },
    )
    .flex_1()
    .min_w(px(6.0))
    .h_full()
}

fn render_git_graph_canvas(
    commit: &GitCommit,
    row_h: f32,
    col_w: f32,
    has_refs: bool,
) -> impl IntoElement {
    let lane_w = 13.0_f32;
    let lane = commit.lane;
    let color_idx = commit.color_idx;
    let incoming = commit.incoming_lanes.clone();
    let outgoing = commit.outgoing_lanes.clone();
    let nx = 12.0 + (lane as f32) * lane_w;
    let cy = row_h * 0.5;
    let node_col = git_lane_color(color_idx);
    let halo_r = 5.2_f32;
    let dot_r = 3.6_f32;

    div()
        .relative()
        .w(px(col_w))
        .h(px(row_h))
        .flex_shrink_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);
                    let h = f32::from(bounds.size.height);
                    let b_cy = y0 + h * 0.5;
                    let lane_x = |l: usize| -> f32 { x0 + 12.0 + (l as f32) * lane_w };

                    if has_refs {
                        let target_x = lane_x(lane) - 5.5;
                        let col = git_lane_color(color_idx);
                        let mut x = x0;
                        while x + 2.0 < target_x {
                            let seg_end = (x + 3.0).min(target_x);
                            let mut pb = PathBuilder::stroke(px(1.2));
                            pb.move_to(point(px(x), px(b_cy)));
                            pb.line_to(point(px(seg_end), px(b_cy)));
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, col);
                            }
                            x += 5.5;
                        }
                    }

                    for (from_l, to_l, c_idx) in &incoming {
                        let mut pb = PathBuilder::stroke(px(1.75));
                        let fx = lane_x(*from_l);
                        let tx = lane_x(*to_l);
                        pb.move_to(point(px(fx), px(y0)));
                        if from_l == to_l {
                            pb.line_to(point(px(tx), px(b_cy)));
                        } else {
                            pb.cubic_bezier_to(
                                point(px(tx), px(b_cy)),
                                point(px(fx), px(y0 + h * 0.25)),
                                point(px(tx), px(y0 + h * 0.25)),
                            );
                        }
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, git_lane_color(*c_idx));
                        }
                    }

                    for (from_l, to_l, c_idx) in &outgoing {
                        let mut pb = PathBuilder::stroke(px(1.75));
                        let fx = lane_x(*from_l);
                        let tx = lane_x(*to_l);
                        pb.move_to(point(px(fx), px(b_cy)));
                        if from_l == to_l {
                            pb.line_to(point(px(tx), px(y0 + h)));
                        } else {
                            pb.cubic_bezier_to(
                                point(px(tx), px(y0 + h)),
                                point(px(fx), px(y0 + h * 0.75)),
                                point(px(tx), px(y0 + h * 0.75)),
                            );
                        }
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, git_lane_color(*c_idx));
                        }
                    }
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(nx - halo_r))
                .top(px(cy - halo_r))
                .w(px(halo_r * 2.0))
                .h(px(halo_r * 2.0))
                .rounded_full()
                .bg(gpui::rgb(0x0d0e11)),
        )
        .child(
            div()
                .absolute()
                .left(px(nx - dot_r))
                .top(px(cy - dot_r))
                .w(px(dot_r * 2.0))
                .h(px(dot_r * 2.0))
                .rounded_full()
                .bg(node_col),
        )
}

fn icon_btn(
    id: impl Into<gpui::ElementId>,
    icon: Icon,
    color: Hsla,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover_bg = theme.bg_hover;
    div()
        .id(id)
        .group("icon-btn-group")
        .w(px(26.0))
        .h(px(26.0))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            render_icon(icon, px(14.0), color)
                .group_hover("icon-btn-group", |s| s.text_color(gpui::white())),
        )
}

fn row_micro_btn(
    id: impl Into<gpui::ElementId>,
    icon: Icon,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(gpui::rgba(0xffffff16)))
        .cursor_pointer()
        .on_click(on_click)
        .child(render_icon(icon, px(12.0), theme.text_secondary))
}

fn win_ctrl_btn(
    id: &'static str,
    icon: Icon,
    is_close: bool,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover_bg = if is_close {
        gpui::rgb(0xd9303e)
    } else {
        gpui::rgba(0xffffff14)
    };
    let hover_fg: Hsla = gpui::white().into();
    let icon_size = match icon {
        Icon::Maximize | Icon::Restore => px(11.5),
        _ => px(14.0),
    };
    let fg = theme.text_secondary;
    div()
        .id(id)
        .group(id)
        .w(px(44.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            render_icon(icon, icon_size, fg).group_hover(id, move |s| s.text_color(hover_fg)),
        )
}

fn home_action_row(
    id: &'static str,
    icon: Icon,
    title: &'static str,
    shortcut: &'static str,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(8.0))
        .py(px(7.0))
        .rounded(px(4.0))
        .hover(|s| s.bg(theme.bg_hover))
        .flex()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(render_icon(icon, px(14.0), theme.text_secondary))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(theme.text_primary)
                        .child(title),
                ),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(shortcut),
        )
}

fn typed_text_from_keystroke(ks: &gpui::Keystroke) -> Option<String> {
    if let Some(ch) = &ks.key_char
        && !ch.is_empty()
        && !ch.chars().all(|c| c.is_control())
    {
        return Some(ch.clone());
    }
    if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
        return None;
    }
    if ks.key == "space" {
        return Some(" ".to_string());
    }
    if ks.key.chars().count() == 1 {
        return Some(ks.key.clone());
    }
    None
}

fn precompute_commit_highlights(
    commit: &CommitDetails,
    tab_size: usize,
) -> Vec<Vec<PreHighlightedLine>> {
    commit
        .files
        .iter()
        .map(|f| {
            let mut hl = SyntaxHighlighter::for_path(Some(Path::new(&f.path)));
            (0..f.lines.len())
                .map(|li| {
                    let raw_line = f.lines[li].text.as_str();
                    if f.lines[li].kind == DiffLineKind::HunkHeader || raw_line.is_empty() {
                        return PreHighlightedLine {
                            expanded: String::new(),
                            spans: Vec::new(),
                        };
                    }
                    let spans = hl.spans_for_line(li, |idx| {
                        f.lines
                            .get(idx)
                            .map(|l| l.text.clone())
                            .unwrap_or_default()
                    });
                    let mut expanded = String::with_capacity(raw_line.len());
                    let mut out_spans = Vec::with_capacity(spans.len());
                    let mut raw_pos = 0usize;
                    let mut disp_col = 0usize;

                    for sp in spans {
                        let raw_end =
                            floor_char_boundary(raw_line, (raw_pos + sp.len).min(raw_line.len()));
                        let safe_pos = floor_char_boundary(raw_line, raw_pos.min(raw_end));
                        let seg = &raw_line[safe_pos..raw_end];
                        let start_byte = expanded.len();
                        for ch in seg.chars() {
                            if ch == '\t' {
                                let adv = tab_size - (disp_col % tab_size);
                                for _ in 0..adv {
                                    expanded.push(' ');
                                }
                                disp_col += adv;
                            } else {
                                expanded.push(ch);
                                disp_col += 1;
                            }
                        }
                        let end_byte = expanded.len();
                        if end_byte > start_byte {
                            out_spans.push((start_byte..end_byte, sp.kind));
                        }
                        raw_pos = raw_end;
                    }
                    if raw_pos < raw_line.len() {
                        for ch in raw_line[raw_pos..].chars() {
                            if ch == '\t' {
                                let adv = tab_size - (disp_col % tab_size);
                                for _ in 0..adv {
                                    expanded.push(' ');
                                }
                                disp_col += adv;
                            } else {
                                expanded.push(ch);
                                disp_col += 1;
                            }
                        }
                    }

                    PreHighlightedLine {
                        expanded,
                        spans: out_spans,
                    }
                })
                .collect()
        })
        .collect()
}

fn render_prehighlighted_diff_line(
    pre: &PreHighlightedLine,
    theme: &ThemePalette,
) -> gpui::AnyElement {
    if pre.expanded.is_empty() {
        return div().child(" ").into_any_element();
    }
    let highlights = pre.spans.iter().map(|(range, kind)| {
        (
            range.clone(),
            HighlightStyle {
                color: Some(kind.color(theme)),
                font_weight: if *kind == TokenKind::Keyword {
                    Some(FontWeight::MEDIUM)
                } else {
                    None
                },
                ..Default::default()
            },
        )
    });
    StyledText::new(pre.expanded.clone())
        .with_highlights(highlights)
        .into_any_element()
}

fn git_menu_opt(
    id: &'static str,
    label: &'static str,
    show_check_slot: bool,
    checked: bool,
    check_color: Hsla,
    shortcut: &'static str,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(12.0))
        .py(px(4.5))
        .hover(|s| s.bg(gpui::rgba(0xffffff12)))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .text_size(px(12.0))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when(show_check_slot, |d| {
                    d.child(
                        div()
                            .w(px(12.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |c| {
                                c.child(render_icon(Icon::Check, px(11.5), check_color))
                            }),
                    )
                })
                .child(
                    div()
                        .text_color(if checked {
                            gpui::white().into()
                        } else {
                            theme.text_primary
                        })
                        .child(label),
                ),
        )
        .when(!shortcut.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.0))
                    .text_color(gpui::rgb(0x71717a))
                    .child(shortcut),
            )
        })
}
