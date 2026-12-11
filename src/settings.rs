use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    #[default]
    Bar,
    Block,
    Underline,
}

impl CursorStyle {
    pub fn label(self) -> &'static str {
        match self {
            CursorStyle::Bar => "Bar",
            CursorStyle::Block => "Block",
            CursorStyle::Underline => "Underline",
        }
    }
}

pub const DEFAULT_KEYBINDINGS: &[(&str, &str, &str, &str)] = &[
    ("new_file", "Files & Workspace", "New Untitled File", "Ctrl+N"),
    ("open_file", "Files & Workspace", "Open File", "Ctrl+O"),
    ("open_folder", "Files & Workspace", "Open Folder", "Ctrl+Shift+O"),
    ("quick_open", "Files & Workspace", "Quick Open File", "Ctrl+P"),
    ("save_file", "Files & Workspace", "Save File", "Ctrl+S"),
    ("save_as", "Files & Workspace", "Save As", "Ctrl+Shift+S"),
    ("close_tab", "Files & Workspace", "Close Tab", "Ctrl+W"),
    ("find", "Editing", "Find in File", "Ctrl+F"),
    ("replace", "Editing", "Find & Replace", "Ctrl+H"),
    ("toggle_comment", "Editing", "Toggle Line Comment", "Ctrl+/"),
    ("format_document", "Editing", "Format Document", "Alt+Shift+F"),
    ("expand_selection", "Editing", "Expand Selection (AST)", "Alt+Shift+Up"),
    ("shrink_selection", "Editing", "Shrink Selection (AST)", "Alt+Shift+Down"),
    ("command_palette", "Navigation & View", "Command Palette", "Ctrl+Shift+P"),
    ("search_sidebar", "Navigation & View", "Search Sidebar Files", "Ctrl+K"),
    ("toggle_sidebar", "Navigation & View", "Toggle Explorer Sidebar", "Ctrl+B"),
    ("toggle_split", "Navigation & View", "Toggle Split Pane", "Ctrl+\\"),
    ("toggle_terminal", "Navigation & View", "Toggle Output Drawer", "Ctrl+`"),
    ("open_settings", "Navigation & View", "Open Settings", "Ctrl+,"),
    ("toggle_git", "Git & Run", "Toggle Git Drawer", "Ctrl+G"),
    ("run_active_file", "Git & Run", "Execute Active File", "F5"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PathDisplayStyle {
    #[default]
    Path,
    Breadcrumbs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GitGraphPosition {
    #[default]
    Page,
    Bottom,
    Top,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GitGraphButtonPosition {
    #[default]
    Bottom,
    Top,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ThemeOverrides {
    pub bg_editor: Option<String>,
    pub bg_sidebar: Option<String>,
    pub bg_chrome: Option<String>,
    pub bg_surface: Option<String>,
    pub bg_active_line: Option<String>,
    pub bg_selection: Option<String>,
    pub border: Option<String>,
    pub text_primary: Option<String>,
    pub text_muted: Option<String>,
    pub text_dim: Option<String>,
    pub accent: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FedSettings {
    pub theme: String,
    pub editor_font_family: String,
    pub editor_font_size: f32,
    pub ui_font_family: String,
    pub ui_font_size: f32,
    pub line_height: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub highlight_active_line: bool,
    pub show_indent_guides: bool,
    pub auto_close_brackets: bool,
    pub trim_trailing_whitespace_on_save: bool,
    pub format_on_save: bool,
    pub cursor_style: CursorStyle,
    pub show_sidebar: bool,
    pub translucent_sidebar: bool,
    pub sidebar_width: f32,
    pub header_width: f32,
    pub independent_header_resize: bool,
    pub path_display_style: PathDisplayStyle,
    pub show_git_graph: bool,
    pub git_graph_position: GitGraphPosition,
    pub git_graph_button_position: GitGraphButtonPosition,
    pub git_graph_height: f32,
    pub show_status_bar: bool,
    pub respect_gitignore: bool,
    pub discord_rpc_enabled: bool,
    pub discord_rpc_client_id: String,
    pub discord_rpc_show_while_idle: bool,
    pub discord_rpc_show_file: bool,
    pub discord_rpc_show_workspace: bool,
    pub discord_rpc_show_elapsed: bool,
    pub discord_rpc_show_fed_icon: bool,
    pub last_workspace: Option<String>,
    pub theme_overrides: ThemeOverrides,
    pub keymap: BTreeMap<String, String>,
}

impl Default for FedSettings {
    fn default() -> Self {
        Self {
            theme: "minimal-dark".to_string(),
            editor_font_family: default_editor_font().to_string(),
            editor_font_size: 13.0,
            ui_font_family: default_ui_font().to_string(),
            ui_font_size: 12.5,
            line_height: 1.65,
            tab_size: 2,
            insert_spaces: true,
            show_line_numbers: true,
            highlight_active_line: true,
            show_indent_guides: true,
            auto_close_brackets: true,
            trim_trailing_whitespace_on_save: false,
            format_on_save: true,
            cursor_style: CursorStyle::Bar,
            show_sidebar: true,
            translucent_sidebar: true,
            sidebar_width: 256.0,
            header_width: 256.0,
            independent_header_resize: true,
            path_display_style: PathDisplayStyle::Path,
            show_git_graph: false,
            git_graph_position: GitGraphPosition::Page,
            git_graph_button_position: GitGraphButtonPosition::Bottom,
            git_graph_height: 210.0,
            show_status_bar: true,
            respect_gitignore: false,
            discord_rpc_enabled: true,
            discord_rpc_client_id: "1580979933017149672".to_string(),
            discord_rpc_show_while_idle: true,
            discord_rpc_show_file: true,
            discord_rpc_show_workspace: true,
            discord_rpc_show_elapsed: true,
            discord_rpc_show_fed_icon: false,
            last_workspace: None,
            theme_overrides: ThemeOverrides::default(),
            keymap: BTreeMap::new(),
        }
    }
}

fn default_editor_font() -> &'static str {
    "JetBrains Mono"
}

fn default_ui_font() -> &'static str {
    "Inter"
}

impl FedSettings {
    pub fn config_path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("dev", "fed", "fed") {
            dirs.config_dir().join("settings.json")
        } else {
            PathBuf::from("settings.json")
        }
    }

    pub fn load_or_create() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(mut parsed) = serde_json::from_str::<FedSettings>(&raw)
        {
            parsed.sanitize();
            return parsed;
        }
        let defaults = Self::default();
        let _ = defaults.save();
        defaults
    }

    pub fn from_json_str(raw: &str) -> anyhow::Result<Self> {
        let mut parsed: FedSettings = serde_json::from_str(raw)?;
        parsed.sanitize();
        Ok(parsed)
    }

    pub fn sanitize(&mut self) {
        self.editor_font_size = self.editor_font_size.clamp(9.0, 32.0);
        self.ui_font_size = self.ui_font_size.clamp(10.0, 22.0);
        self.line_height = self.line_height.clamp(1.1, 2.4);
        self.tab_size = self.tab_size.clamp(1, 16);
        self.sidebar_width = self.sidebar_width.round().clamp(160.0, 520.0);
        self.header_width = self.header_width.round().clamp(180.0, 520.0);
        self.git_graph_height = self.git_graph_height.round().clamp(120.0, 460.0);
        if self.editor_font_family.trim().is_empty() {
            self.editor_font_family = default_editor_font().to_string();
        }
        if self.ui_font_family.trim().is_empty() {
            self.ui_font_family = default_ui_font().to_string();
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }

    pub fn workspace_config_path(root: &std::path::Path) -> PathBuf {
        root.join(".fed").join("settings.json")
    }

    pub fn load_workspace(root: &std::path::Path) -> Option<Self> {
        let path = Self::workspace_config_path(root);
        let raw = fs::read_to_string(&path).ok()?;
        let mut parsed = serde_json::from_str::<FedSettings>(&raw).ok()?;
        parsed.sanitize();
        Some(parsed)
    }

    pub fn save_workspace(&self, root: &std::path::Path) -> anyhow::Result<()> {
        let path = Self::workspace_config_path(root);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }

    pub fn line_height_px(&self) -> f32 {
        (self.editor_font_size * self.line_height).round()
    }

    pub fn shortcut_for(&self, action_id: &str) -> String {
        if let Some(custom) = self.keymap.get(action_id)
            && !custom.trim().is_empty()
        {
            return custom.clone();
        }
        DEFAULT_KEYBINDINGS
            .iter()
            .find(|(id, _, _, _)| *id == action_id)
            .map(|(_, _, _, def)| (*def).to_string())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenFileState {
    pub path: String,
    pub cursor: usize,
    pub scroll_top_line: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorkspaceSession {
    pub root: Option<String>,
    pub open_files: Vec<String>,
    pub active_file: Option<String>,
    pub split_open: bool,
    pub split_layout: String,
    pub right_file: Option<String>,
    pub expanded_dirs: Vec<String>,
    pub show_sidebar: Option<bool>,
    pub sidebar_width: Option<f32>,
    pub file_states: Vec<OpenFileState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FedSession {
    pub primary: WorkspaceSession,
    pub secondary: Option<WorkspaceSession>,
    pub secondary_layout: String,
    pub workspace_split_ratio: f32,
}

impl Default for FedSession {
    fn default() -> Self {
        Self {
            primary: WorkspaceSession::default(),
            secondary: None,
            secondary_layout: "right".to_string(),
            workspace_split_ratio: 0.5,
        }
    }
}

impl FedSession {
    pub fn session_path() -> PathBuf {
        FedSettings::config_path()
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("session.json")
    }

    pub fn load() -> Option<Self> {
        let content = fs::read_to_string(Self::session_path()).ok()?;
        serde_json::from_str::<Self>(&content).ok()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::session_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_sanitize_and_json_roundtrip() {
        let json = r#"{
            "theme": "midnight",
            "editor_font_family": "JetBrains Mono",
            "editor_font_size": 99.0,
            "tab_size": 0,
            "sidebar_width": 40.0
        }"#;
        let parsed = FedSettings::from_json_str(json).unwrap();
        assert_eq!(parsed.theme, "midnight");
        assert_eq!(parsed.editor_font_family, "JetBrains Mono");
        assert_eq!(parsed.editor_font_size, 32.0);
        assert_eq!(parsed.tab_size, 1);
        assert_eq!(parsed.sidebar_width, 160.0);
        assert_eq!(parsed.shortcut_for("save_file"), "Ctrl+S");

        let mut custom = parsed;
        custom.keymap.insert("save_file".to_string(), "Ctrl+Shift+W".to_string());
        assert_eq!(custom.shortcut_for("save_file"), "Ctrl+Shift+W");
    }
}
