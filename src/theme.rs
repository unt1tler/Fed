use crate::settings::{FedSettings, ThemeOverrides};
use gpui::{Hsla, Rgba, rgba};
use std::fs;
use std::path::{Path, PathBuf};

pub const PRESET_THEMES: &[(&str, &str)] = &[
    ("minimal-dark", "Minimal Dark (Default)"),
    ("carbon", "Carbon"),
    ("noir", "Pitch Noir"),
    ("gruvbox", "Gruvbox Dark"),
];

#[derive(Debug, Clone)]
pub struct ThemePalette {
    #[allow(dead_code)]
    pub name: &'static str,
    pub bg_chrome: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_sidebar_top: Hsla,
    pub bg_sidebar_mid: Hsla,
    pub bg_sidebar_bottom: Hsla,
    pub bg_editor: Hsla,
    pub bg_surface: Hsla,
    pub bg_hover: Hsla,
    pub bg_active_tab: Hsla,
    pub bg_active_row: Hsla,
    pub bg_active_line: Hsla,
    pub bg_selection: Hsla,
    pub bg_find_match: Hsla,
    pub bg_find_current: Hsla,
    pub bg_bracket_match: Hsla,
    pub bg_git_drawer: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,

    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_dim: Hsla,

    pub accent: Hsla,
    pub accent_muted: Hsla,
    pub modified: Hsla,
    pub added: Hsla,
    pub indent_guide: Hsla,
    pub indent_guide_active: Hsla,

    pub syn_comment: Hsla,
    pub syn_keyword: Hsla,
    pub syn_string: Hsla,
    pub syn_number: Hsla,
    pub syn_function: Hsla,
    pub syn_type: Hsla,
    pub syn_variable: Hsla,
    pub syn_constant: Hsla,
    pub syn_operator: Hsla,
    pub syn_punctuation: Hsla,
    pub syn_attribute: Hsla,
}

fn hex(rgb_val: u32) -> Hsla {
    Rgba {
        r: ((rgb_val >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb_val >> 8) & 0xff) as f32 / 255.0,
        b: (rgb_val & 0xff) as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

fn hex_alpha(rgba_val: u32) -> Hsla {
    rgba(rgba_val).into()
}

pub fn parse_hex_color(input: &str) -> Option<Hsla> {
    let s = input.trim().trim_start_matches('#');
    match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            Some(hex(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)))
        }
        6 => Some(hex(u32::from_str_radix(s, 16).ok()?)),
        8 => Some(hex_alpha(u32::from_str_radix(s, 16).ok()?)),
        _ => None,
    }
}

pub fn hsla_to_hex(color: Hsla) -> String {
    let rgba_col: Rgba = color.into();
    let r = (rgba_col.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba_col.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba_col.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (rgba_col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a < 255 {
        format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a)
    } else {
        format!("#{:02x}{:02x}{:02x}", r, g, b)
    }
}

pub fn custom_themes_dir() -> PathBuf {
    FedSettings::config_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("themes")
}

pub fn list_available_themes() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = PRESET_THEMES
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    let dir = custom_themes_dir();
    if let Ok(entries) = fs::read_dir(dir) {
        let mut custom: Vec<(String, String)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let ext = p.extension()?.to_str()?.to_ascii_lowercase();
                if ext != "css" && ext != "json" {
                    return None;
                }
                let fname = p.file_name()?.to_str()?.to_string();
                let stem = p.file_stem()?.to_str()?.to_string();
                Some((format!("custom:{}", fname), format!("{} ({})", stem, ext)))
            })
            .collect();
        custom.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        out.extend(custom);
    }
    out
}

pub fn parse_css_theme_overrides(css: &str) -> ThemeOverrides {
    let mut ov = ThemeOverrides::default();
    let mut cleaned = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(nc) = chars.next() {
                if nc == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
        } else {
            cleaned.push(c);
        }
    }
    for decl in cleaned.split([';', '\n', '{']) {
        let trimmed = decl.trim();
        let Some(rest) = trimmed.strip_prefix("--") else {
            continue;
        };
        let Some((raw_key, raw_val)) = rest.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase().replace('-', "_");
        let val = raw_val
            .split("/*")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('}')
            .trim()
            .to_string();
        if parse_hex_color(&val).is_none() {
            continue;
        }
        match key.as_str() {
            "bg_editor" => ov.bg_editor = Some(val),
            "bg_sidebar" => ov.bg_sidebar = Some(val),
            "bg_chrome" => ov.bg_chrome = Some(val),
            "bg_surface" => ov.bg_surface = Some(val),
            "bg_active_line" => ov.bg_active_line = Some(val),
            "bg_selection" => ov.bg_selection = Some(val),
            "border" => ov.border = Some(val),
            "text_primary" => ov.text_primary = Some(val),
            "text_muted" => ov.text_muted = Some(val),
            "text_dim" => ov.text_dim = Some(val),
            "accent" => ov.accent = Some(val),
            _ => {
                ov.extra.insert(key, val);
            }
        }
    }
    ov
}

pub fn export_theme_css(palette: &ThemePalette, name: &str) -> String {
    format!(
        "/* Fed Custom Theme: {} */\n:root {{\n  --bg-editor: {};\n  --bg-sidebar: {};\n  --bg-chrome: {};\n  --bg-surface: {};\n  --bg-active-line: {};\n  --bg-selection: {};\n  --border: {};\n  --text-primary: {};\n  --text-muted: {};\n  --text-dim: {};\n  --accent: {};\n  --syn-comment: {};\n  --syn-keyword: {};\n  --syn-string: {};\n  --syn-number: {};\n  --syn-function: {};\n  --syn-type: {};\n  --syn-variable: {};\n  --syn-constant: {};\n  --syn-operator: {};\n  --syn-punctuation: {};\n  --syn-attribute: {};\n}}\n",
        name,
        hsla_to_hex(palette.bg_editor),
        hsla_to_hex(palette.bg_sidebar),
        hsla_to_hex(palette.bg_chrome),
        hsla_to_hex(palette.bg_surface),
        hsla_to_hex(palette.bg_active_line),
        hsla_to_hex(palette.bg_selection),
        hsla_to_hex(palette.border),
        hsla_to_hex(palette.text_primary),
        hsla_to_hex(palette.text_muted),
        hsla_to_hex(palette.text_dim),
        hsla_to_hex(palette.accent),
        hsla_to_hex(palette.syn_comment),
        hsla_to_hex(palette.syn_keyword),
        hsla_to_hex(palette.syn_string),
        hsla_to_hex(palette.syn_number),
        hsla_to_hex(palette.syn_function),
        hsla_to_hex(palette.syn_type),
        hsla_to_hex(palette.syn_variable),
        hsla_to_hex(palette.syn_constant),
        hsla_to_hex(palette.syn_operator),
        hsla_to_hex(palette.syn_punctuation),
        hsla_to_hex(palette.syn_attribute),
    )
}

fn load_custom_theme_overrides(theme_id: &str) -> Option<ThemeOverrides> {
    let fname = theme_id.strip_prefix("custom:")?;
    let path = custom_themes_dir().join(fname);
    let content = fs::read_to_string(&path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "css" {
        Some(parse_css_theme_overrides(&content))
    } else if ext == "json" {
        serde_json::from_str::<ThemeOverrides>(&content).ok()
    } else {
        None
    }
}

impl ThemePalette {
    pub fn from_settings(settings: &FedSettings) -> Self {
        let mut palette = match settings.theme.to_lowercase().as_str() {
            "carbon" => Self::carbon(),
            "noir" => Self::noir(),
            "gruvbox" => Self::gruvbox(),
            _ => Self::minimal_dark(),
        };
        if let Some(custom_ov) = load_custom_theme_overrides(&settings.theme) {
            palette.apply_overrides(&custom_ov);
        }
        if !settings.translucent_sidebar {
            palette.bg_sidebar.a = 1.0;
            palette.bg_sidebar_top.a = 1.0;
            palette.bg_sidebar_mid.a = 1.0;
            palette.bg_sidebar_bottom.a = 1.0;
            palette.bg_editor.a = 1.0;
            palette.bg_chrome.a = 1.0;
            palette.bg_active_tab.a = 1.0;
            palette.bg_git_drawer.a = 1.0;
        }
        palette.apply_overrides(&settings.theme_overrides);
        palette
    }

    pub fn minimal_dark() -> Self {
        Self {
            name: "Minimal Dark",
            bg_chrome: hex_alpha(0x0c0d0fc0),
            bg_sidebar: hex_alpha(0x1a1918c0),
            bg_sidebar_top: hex_alpha(0x24292eb8),
            bg_sidebar_mid: hex_alpha(0x1a1918c0),
            bg_sidebar_bottom: hex_alpha(0x131212c6),
            bg_editor: hex_alpha(0x111111d0),
            bg_surface: hex(0x18181b),
            bg_hover: hex_alpha(0xffffff10),
            bg_active_tab: hex_alpha(0x181a1fc4),
            bg_active_row: hex_alpha(0xffffff1c),
            bg_active_line: hex_alpha(0xffffff0c),
            bg_selection: hex_alpha(0xffffff26),
            bg_find_match: hex_alpha(0xfacc1530),
            bg_find_current: hex_alpha(0xffffff38),
            bg_bracket_match: hex_alpha(0xffffff24),
            bg_git_drawer: hex_alpha(0x0d0d10d0),
            border: hex(0x282828),
            border_subtle: hex(0x1e1e1e),

            text_primary: hex(0xf4f4f5),
            text_secondary: hex(0xd4d4d8),
            text_muted: hex(0x71717a),
            text_dim: hex(0x4b5563),

            accent: hex(0xffffff),
            accent_muted: hex_alpha(0xffffff14),
            modified: hex(0xfbbf24),
            added: hex(0x4ade80),
            indent_guide: hex_alpha(0xffffff16),
            indent_guide_active: hex_alpha(0xffffff4d),

            syn_comment: hex(0x71717a),
            syn_keyword: hex(0xe879f9),
            syn_string: hex(0xfb923c),
            syn_number: hex(0xf472b6),
            syn_function: hex(0xfde047),
            syn_type: hex(0xfacc15),
            syn_variable: hex(0x38bdf8),
            syn_constant: hex(0xf472b6),
            syn_operator: hex(0xc084fc),
            syn_punctuation: hex(0xe4e4e7),
            syn_attribute: hex(0x4ade80),
        }
    }

    pub fn carbon() -> Self {
        Self {
            name: "Carbon",
            bg_chrome: hex_alpha(0x0e0f12c4),
            bg_sidebar: hex_alpha(0x1c1e22d4),
            bg_sidebar_top: hex_alpha(0x242830c8),
            bg_sidebar_mid: hex_alpha(0x1c1e22d4),
            bg_sidebar_bottom: hex_alpha(0x141519e0),
            bg_editor: hex_alpha(0x101114a8),
            bg_surface: hex(0x17191e),
            bg_hover: hex_alpha(0xffffff0f),
            bg_active_tab: hex_alpha(0x191a1fba),
            bg_active_row: hex_alpha(0xffffff18),
            bg_active_line: hex_alpha(0xffffff0a),
            bg_selection: hex_alpha(0xffffff1c),
            bg_find_match: hex_alpha(0xd4a4552e),
            bg_find_current: hex_alpha(0xe6e8ec38),
            bg_bracket_match: hex_alpha(0xffffff1f),
            bg_git_drawer: hex_alpha(0x0c0d10eb),
            border: hex(0x252830),
            border_subtle: hex(0x1c1e24),

            text_primary: hex(0xe4e4e7),
            text_secondary: hex(0xa1a1aa),
            text_muted: hex(0x71717a),
            text_dim: hex(0x4b5563),

            accent: hex(0xe4e6eb),
            accent_muted: hex_alpha(0xffffff14),
            modified: hex(0xd9a85b),
            added: hex(0x4ade80),
            indent_guide: hex_alpha(0xffffff12),
            indent_guide_active: hex_alpha(0xffffff44),

            syn_comment: hex(0x71717a),
            syn_keyword: hex(0xe879f9),
            syn_string: hex(0xfb923c),
            syn_number: hex(0xf472b6),
            syn_function: hex(0xfde047),
            syn_type: hex(0xfacc15),
            syn_variable: hex(0x38bdf8),
            syn_constant: hex(0xf472b6),
            syn_operator: hex(0xc084fc),
            syn_punctuation: hex(0xe4e4e7),
            syn_attribute: hex(0x4ade80),
        }
    }

    pub fn noir() -> Self {
        Self {
            name: "Pitch Noir",
            bg_chrome: hex_alpha(0x08080ac8),
            bg_sidebar: hex_alpha(0x16171ad8),
            bg_sidebar_top: hex_alpha(0x1e2126cc),
            bg_sidebar_mid: hex_alpha(0x16171ad8),
            bg_sidebar_bottom: hex_alpha(0x0f0f11e4),
            bg_editor: hex_alpha(0x09090ba8),
            bg_surface: hex(0x121215),
            bg_hover: hex_alpha(0xffffff0f),
            bg_active_tab: hex_alpha(0x141418ba),
            bg_active_row: hex_alpha(0xffffff1a),
            bg_active_line: hex_alpha(0xffffff0a),
            bg_selection: hex_alpha(0xffffff20),
            bg_find_match: hex_alpha(0xfacc1530),
            bg_find_current: hex_alpha(0xffffff36),
            bg_bracket_match: hex_alpha(0xffffff22),
            bg_git_drawer: hex_alpha(0x09090ceb),
            border: hex(0x222226),
            border_subtle: hex(0x18181b),

            text_primary: hex(0xf4f4f5),
            text_secondary: hex(0xa1a1aa),
            text_muted: hex(0x71717a),
            text_dim: hex(0x3f3f46),

            accent: hex(0xffffff),
            accent_muted: hex_alpha(0xffffff14),
            modified: hex(0xfbbf24),
            added: hex(0x4ade80),
            indent_guide: hex_alpha(0xffffff10),
            indent_guide_active: hex_alpha(0xffffff42),

            syn_comment: hex(0x71717a),
            syn_keyword: hex(0xe879f9),
            syn_string: hex(0xfb923c),
            syn_number: hex(0xf472b6),
            syn_function: hex(0xfde047),
            syn_type: hex(0xfacc15),
            syn_variable: hex(0x38bdf8),
            syn_constant: hex(0xf472b6),
            syn_operator: hex(0xc084fc),
            syn_punctuation: hex(0xe4e4e7),
            syn_attribute: hex(0x4ade80),
        }
    }

    pub fn gruvbox() -> Self {
        Self {
            name: "Gruvbox Dark",
            bg_chrome: hex_alpha(0x141413c4),
            bg_sidebar: hex_alpha(0x282521d4),
            bg_sidebar_top: hex_alpha(0x302c27c8),
            bg_sidebar_mid: hex_alpha(0x282521d4),
            bg_sidebar_bottom: hex_alpha(0x1e1b18e0),
            bg_editor: hex_alpha(0x121110a8),
            bg_surface: hex(0x1f1d1a),
            bg_hover: hex_alpha(0xebdbb214),
            bg_active_tab: hex_alpha(0x1d1b18ba),
            bg_active_row: hex_alpha(0xebdbb21c),
            bg_active_line: hex(0x1a1816),
            bg_selection: hex_alpha(0xebdbb222),
            bg_find_match: hex_alpha(0xfabd2f30),
            bg_find_current: hex_alpha(0xfe801944),
            bg_bracket_match: hex_alpha(0xebdbb224),
            bg_git_drawer: hex(0x100f0e),
            border: hex(0x322f2a),
            border_subtle: hex(0x24221e),

            text_primary: hex(0xebdbb2),
            text_secondary: hex(0xa89984),
            text_muted: hex(0x7c6f64),
            text_dim: hex(0x504945),

            accent: hex(0xfabd2f),
            accent_muted: hex_alpha(0xfabd2f1c),
            modified: hex(0xfe8019),
            added: hex(0xb8bb26),
            indent_guide: hex_alpha(0xebdbb212),
            indent_guide_active: hex_alpha(0xebdbb244),

            syn_comment: hex(0x7c6f64),
            syn_keyword: hex(0xfb4934),
            syn_string: hex(0xb8bb26),
            syn_number: hex(0xd3869b),
            syn_function: hex(0xfabd2f),
            syn_type: hex(0xfe8019),
            syn_variable: hex(0xebdbb2),
            syn_constant: hex(0xd3869b),
            syn_operator: hex(0x8ec07c),
            syn_punctuation: hex(0xa89984),
            syn_attribute: hex(0x8ec07c),
        }
    }

    fn apply_overrides(&mut self, ov: &ThemeOverrides) {
        if let Some(c) = ov.bg_editor.as_deref().and_then(parse_hex_color) {
            self.bg_editor = c;
        }
        if let Some(c) = ov.bg_sidebar.as_deref().and_then(parse_hex_color) {
            self.bg_sidebar = c;
            self.bg_sidebar_top = c;
            self.bg_sidebar_mid = c;
            self.bg_sidebar_bottom = c;
        }
        if let Some(c) = ov.bg_chrome.as_deref().and_then(parse_hex_color) {
            self.bg_chrome = c;
        }
        if let Some(c) = ov.bg_surface.as_deref().and_then(parse_hex_color) {
            self.bg_surface = c;
        }
        if let Some(c) = ov.bg_active_line.as_deref().and_then(parse_hex_color) {
            self.bg_active_line = c;
        }
        if let Some(c) = ov.bg_selection.as_deref().and_then(parse_hex_color) {
            self.bg_selection = c;
        }
        if let Some(c) = ov.border.as_deref().and_then(parse_hex_color) {
            self.border = c;
        }
        if let Some(c) = ov.text_primary.as_deref().and_then(parse_hex_color) {
            self.text_primary = c;
        }
        if let Some(c) = ov.text_muted.as_deref().and_then(parse_hex_color) {
            self.text_muted = c;
        }
        if let Some(c) = ov.text_dim.as_deref().and_then(parse_hex_color) {
            self.text_dim = c;
        }
        if let Some(c) = ov.accent.as_deref().and_then(parse_hex_color) {
            self.accent = c;
        }
        let extra_map: &[(&str, fn(&mut ThemePalette, Hsla))] = &[
            ("syn_comment", |p, c| p.syn_comment = c),
            ("syn_keyword", |p, c| p.syn_keyword = c),
            ("syn_string", |p, c| p.syn_string = c),
            ("syn_number", |p, c| p.syn_number = c),
            ("syn_function", |p, c| p.syn_function = c),
            ("syn_type", |p, c| p.syn_type = c),
            ("syn_variable", |p, c| p.syn_variable = c),
            ("syn_constant", |p, c| p.syn_constant = c),
            ("syn_operator", |p, c| p.syn_operator = c),
            ("syn_punctuation", |p, c| p.syn_punctuation = c),
            ("syn_attribute", |p, c| p.syn_attribute = c),
        ];
        for (k, setter) in extra_map {
            if let Some(c) = ov.extra.get(*k).and_then(|v| parse_hex_color(v)) {
                setter(self, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_theme_export_and_parse_roundtrip() {
        let p = ThemePalette::minimal_dark();
        let css = export_theme_css(&p, "Test");
        let ov = parse_css_theme_overrides(&css);
        assert!(ov.bg_editor.as_deref().is_some_and(|s| s.starts_with("#111111")));
        assert!(ov.text_primary.is_some());
        assert!(ov.extra.contains_key("syn_keyword"));
    }

    #[test]
    fn css_theme_parser_ignores_invalid_values_and_comments() {
        let css = "/* header */ :root { --bg-editor: #123; --accent: notacolor; /* --text-primary: #fff; */ }";
        let ov = parse_css_theme_overrides(css);
        assert_eq!(ov.bg_editor.as_deref(), Some("#123"));
        assert_eq!(ov.accent, None);
        assert_eq!(ov.text_primary, None);
        assert!(parse_hex_color("#abc").is_some());
        assert!(parse_hex_color("xyz").is_none());
    }
}
