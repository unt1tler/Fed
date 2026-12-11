use crate::syntax::SyntaxHighlighter;
use crate::theme::ThemePalette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, FontStyle, FontWeight, HighlightStyle, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, StyledText, div, font, img, px,
};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct BadgeChip {
    left: String,
    right: String,
    right_bg: gpui::Rgba,
}

enum MdBlock {
    Heading(usize, String),
    Paragraph(String),
    Bullet(usize, String),
    Ordered(usize, String, String),
    Blockquote(String),
    CodeBlock { lang: String, code: String },
    Rule,
    Image { alt: String, src: String },
    Badges(Vec<BadgeChip>),
}

pub fn render_markdown_preview(
    source: &str,
    base_dir: Option<&Path>,
    ui_font_family: &str,
    mono_font_family: &str,
    theme: &ThemePalette,
) -> AnyElement {
    let blocks = parse_markdown_blocks(source);
    let ui_font = font(ui_font_family.to_string());
    let mono_font = font(mono_font_family.to_string());

    div()
        .id("md-preview-scroll")
        .flex_1()
        .size_full()
        .overflow_y_scroll()
        .bg(theme.bg_editor)
        .font(ui_font)
        .text_color(theme.text_primary)
        .child(
            div()
                .w_full()
                .max_w(px(820.0))
                .px(px(40.0))
                .py(px(28.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .children(blocks.into_iter().map(|b| {
                    render_block(b, base_dir, &mono_font, theme)
                })),
        )
        .into_any_element()
}

fn render_block(
    block: MdBlock,
    base_dir: Option<&Path>,
    mono_font: &gpui::Font,
    theme: &ThemePalette,
) -> AnyElement {
    match block {
        MdBlock::Heading(level, text) => {
            let size = match level {
                1 => px(26.0),
                2 => px(20.0),
                3 => px(16.0),
                4 => px(14.5),
                _ => px(13.5),
            };
            let pt = if level <= 2 { px(10.0) } else { px(6.0) };
            div()
                .pt(pt)
                .when(level <= 2, |d| {
                    d.pb(px(6.0))
                        .border_b_1()
                        .border_color(gpui::rgba(0xffffff14))
                })
                .text_size(size)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gpui::white())
                .child(render_inline(&text, theme))
                .into_any_element()
        }
        MdBlock::Paragraph(text) => div()
            .text_size(px(14.0))
            .line_height(px(22.0))
            .text_color(theme.text_secondary)
            .child(render_inline(&text, theme))
            .into_any_element(),
        MdBlock::Bullet(indent, text) => {
            let pl = px(6.0 + (indent as f32) * 16.0);
            div()
                .pl(pl)
                .flex()
                .items_start()
                .gap(px(10.0))
                .text_size(px(14.0))
                .line_height(px(21.0))
                .text_color(theme.text_secondary)
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(gpui::rgb(0xa1a1aa))
                        .child("â€¢"),
                )
                .child(div().flex_1().min_w_0().child(render_inline(&text, theme)))
                .into_any_element()
        }
        MdBlock::Ordered(indent, num, text) => {
            let pl = px(6.0 + (indent as f32) * 16.0);
            div()
                .pl(pl)
                .flex()
                .items_start()
                .gap(px(8.0))
                .text_size(px(14.0))
                .line_height(px(21.0))
                .text_color(theme.text_secondary)
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme.text_muted)
                        .child(format!("{}.", num)),
                )
                .child(div().flex_1().min_w_0().child(render_inline(&text, theme)))
                .into_any_element()
        }
        MdBlock::Blockquote(text) => div()
            .pl(px(14.0))
            .py(px(6.0))
            .border_l_2()
            .border_color(gpui::rgba(0xffffff38))
            .bg(gpui::rgba(0xffffff06))
            .rounded_r(px(4.0))
            .text_size(px(13.5))
            .line_height(px(21.0))
            .text_color(theme.text_muted)
            .child(render_inline(&text, theme))
            .into_any_element(),
        MdBlock::Rule => div()
            .my(px(4.0))
            .h(px(1.0))
            .w_full()
            .bg(gpui::rgba(0xffffff16))
            .into_any_element(),
        MdBlock::CodeBlock { lang, code } => {
            let fake_name = if lang.is_empty() {
                "code.txt".to_string()
            } else {
                format!("snippet.{}", lang)
            };
            let mut hl = SyntaxHighlighter::for_path(Some(Path::new(&fake_name)));
            let lines: Vec<String> = code.lines().map(|l| l.to_string()).collect();

            div()
                .w_full()
                .rounded(px(8.0))
                .bg(gpui::rgba(0x0b0c0fe8))
                .border_1()
                .border_color(gpui::rgba(0xffffff14))
                .px(px(16.0))
                .py(px(12.0))
                .font(mono_font.clone())
                .text_size(px(12.5))
                .line_height(px(19.0))
                .flex()
                .flex_col()
                .children((0..lines.len()).map(|li| {
                    let raw = lines[li].clone();
                    if raw.is_empty() {
                        return div().h(px(19.0)).into_any_element();
                    }
                    let spans = hl
                        .spans_for_line(li, |i| lines.get(i).cloned().unwrap_or_default())
                        .to_vec();
                    let mut highlights = Vec::new();
                    let mut pos = 0usize;
                    for sp in spans {
                        let end = crate::syntax::floor_char_boundary(
                            &raw,
                            (pos + sp.len).min(raw.len()),
                        );
                        let start = crate::syntax::floor_char_boundary(&raw, pos.min(end));
                        if end > start {
                            highlights.push((
                                start..end,
                                HighlightStyle {
                                    color: Some(sp.kind.color(theme)),
                                    ..Default::default()
                                },
                            ));
                        }
                        pos = end;
                    }
                    div()
                        .child(StyledText::new(raw).with_highlights(highlights))
                        .into_any_element()
                }))
                .into_any_element()
        }
        MdBlock::Image { alt, src } => {
            if let Some(resolved) = resolve_local_image(&src, base_dir) {
                div()
                    .py(px(4.0))
                    .child(
                        img(resolved)
                            .max_h(px(160.0))
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(6.0)),
                    )
                    .into_any_element()
            } else if !alt.is_empty() {
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(gpui::rgba(0xffffff0a))
                    .border_1()
                    .border_color(gpui::rgba(0xffffff14))
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child(format!("[image: {}]", alt))
                    .into_any_element()
            } else {
                div().into_any_element()
            }
        }
        MdBlock::Badges(chips) => div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .py(px(2.0))
            .children(chips.into_iter().map(|c| {
                div()
                    .flex()
                    .items_center()
                    .rounded(px(4.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(gpui::rgba(0xffffff16))
                    .text_size(px(11.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.5))
                            .bg(gpui::rgb(0x27272a))
                            .text_color(gpui::rgb(0xe4e4e7))
                            .child(c.left),
                    )
                    .when(!c.right.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(8.0))
                                .py(px(2.5))
                                .bg(c.right_bg)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .child(c.right),
                        )
                    })
            }))
            .into_any_element(),
    }
}

fn resolve_local_image(src: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = src.trim().trim_matches('"').trim_matches('\'');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    if let Some(dir) = base_dir {
        let clean = trimmed.trim_start_matches("./");
        let joined = dir.join(clean);
        if joined.is_file() {
            return Some(joined);
        }
    }
    None
}

fn render_inline(raw: &str, theme: &ThemePalette) -> AnyElement {
    let (plain, spans) = parse_inline_spans(raw, theme);
    if spans.is_empty() {
        div().child(plain).into_any_element()
    } else {
        StyledText::new(plain)
            .with_highlights(spans)
            .into_any_element()
    }
}

fn parse_inline_spans(
    raw: &str,
    theme: &ThemePalette,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut plain = String::with_capacity(raw.len());
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut rest = raw;

    while !rest.is_empty() {
        if rest.starts_with("**")
            && let Some(end) = rest[2..].find("**")
        {
            let inner = &rest[2..2 + end];
            let s = plain.len();
            plain.push_str(inner);
            let e = plain.len();
            if e > s {
                highlights.push((
                    s..e,
                    HighlightStyle {
                        font_weight: Some(FontWeight::SEMIBOLD),
                        color: Some(gpui::white().into()),
                        ..Default::default()
                    },
                ));
            }
            rest = &rest[2 + end + 2..];
            continue;
        }
        if rest.starts_with("__")
            && let Some(end) = rest[2..].find("__")
        {
            let inner = &rest[2..2 + end];
            let s = plain.len();
            plain.push_str(inner);
            let e = plain.len();
            if e > s {
                highlights.push((
                    s..e,
                    HighlightStyle {
                        font_weight: Some(FontWeight::SEMIBOLD),
                        color: Some(gpui::white().into()),
                        ..Default::default()
                    },
                ));
            }
            rest = &rest[2 + end + 2..];
            continue;
        }
        if rest.starts_with('`')
            && let Some(end) = rest[1..].find('`')
        {
            let inner = &rest[1..1 + end];
            let s = plain.len();
            plain.push_str(inner);
            let e = plain.len();
            if e > s {
                highlights.push((
                    s..e,
                    HighlightStyle {
                        color: Some(gpui::rgb(0x38bdf8).into()),
                        background_color: Some(gpui::rgba(0xffffff12).into()),
                        ..Default::default()
                    },
                ));
            }
            rest = &rest[1 + end + 1..];
            continue;
        }
        if rest.starts_with('*')
            && !rest.starts_with("**")
            && let Some(end) = rest[1..].find('*')
        {
            let inner = &rest[1..1 + end];
            let s = plain.len();
            plain.push_str(inner);
            let e = plain.len();
            if e > s {
                highlights.push((
                    s..e,
                    HighlightStyle {
                        font_style: Some(FontStyle::Italic),
                        color: Some(theme.text_primary),
                        ..Default::default()
                    },
                ));
            }
            rest = &rest[1 + end + 1..];
            continue;
        }
        if rest.starts_with('[')
            && let Some(close_b) = rest.find("](")
            && let Some(close_p) = rest[close_b + 2..].find(')')
        {
            let label = &rest[1..close_b];
            let s = plain.len();
            plain.push_str(label);
            let e = plain.len();
            if e > s {
                highlights.push((
                    s..e,
                    HighlightStyle {
                        color: Some(gpui::rgb(0x38bdf8).into()),
                        ..Default::default()
                    },
                ));
            }
            rest = &rest[close_b + 2 + close_p + 1..];
            continue;
        }

        let Some(ch) = rest.chars().next() else {
            break;
        };
        plain.push(ch);
        rest = &rest[ch.len_utf8()..];
    }

    (plain, highlights)
}

fn parse_markdown_blocks(source: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0usize;
    let mut pending_badges: Vec<BadgeChip> = Vec::new();

    let flush_badges = |pending: &mut Vec<BadgeChip>, out: &mut Vec<MdBlock>| {
        if !pending.is_empty() {
            out.push(MdBlock::Badges(std::mem::take(pending)));
        }
    };

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.is_empty() {
            flush_badges(&mut pending_badges, &mut blocks);
            i += 1;
            continue;
        }

        // Fenced code blocks ```
        if trimmed.starts_with("```") {
            flush_badges(&mut pending_badges, &mut blocks);
            let lang = trimmed.trim_start_matches('`').trim().to_string();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        if trimmed.starts_with('<') {
            if let Some(src) = extract_attr(trimmed, "src=") {
                let alt = extract_attr(trimmed, "alt=").unwrap_or_default();
                if src.contains("shields.io") {
                    pending_badges.push(badge_from_url(&alt, &src));
                } else {
                    flush_badges(&mut pending_badges, &mut blocks);
                    blocks.push(MdBlock::Image { alt, src });
                }
            } else if trimmed.starts_with("<!--") || trimmed.starts_with('<') && trimmed.ends_with('>') {
            } else {
                flush_badges(&mut pending_badges, &mut blocks);
                blocks.push(MdBlock::Paragraph(trimmed.to_string()));
            }
            i += 1;
            continue;
        }

        if trimmed.starts_with("[![") || trimmed.starts_with("![") {
            let line_badges = extract_line_badges(trimmed);
            if !line_badges.is_empty() {
                pending_badges.extend(line_badges);
                i += 1;
                continue;
            }
            if let Some((alt, src)) = extract_md_image(trimmed) {
                flush_badges(&mut pending_badges, &mut blocks);
                blocks.push(MdBlock::Image { alt, src });
                i += 1;
                continue;
            }
        }

        flush_badges(&mut pending_badges, &mut blocks);

        // Horizontal rules
        if (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == ' '))
            || (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '*' || c == ' '))
            || (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '_' || c == ' '))
        {
            blocks.push(MdBlock::Rule);
            i += 1;
            continue;
        }

        // Headings # .. ######
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
            let title = trimmed[hashes..].trim().to_string();
            blocks.push(MdBlock::Heading(hashes, title));
            i += 1;
            continue;
        }

        // Blockquotes >
        if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(MdBlock::Blockquote(rest.trim().to_string()));
            i += 1;
            continue;
        }

        // Bullet lists
        let leading_spaces = raw.chars().take_while(|c| *c == ' ').count();
        let indent = leading_spaces / 2;
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(MdBlock::Bullet(indent, rest.trim().to_string()));
            i += 1;
            continue;
        }

        // Ordered lists
        if let Some(dot) = trimmed.find(". ") {
            let num_part = &trimmed[..dot];
            if !num_part.is_empty() && num_part.chars().all(|c| c.is_ascii_digit()) {
                blocks.push(MdBlock::Ordered(
                    indent,
                    num_part.to_string(),
                    trimmed[dot + 2..].trim().to_string(),
                ));
                i += 1;
                continue;
            }
        }

        let mut para = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next = lines[i].trim();
            if next.is_empty()
                || next.starts_with('#')
                || next.starts_with("```")
                || next.starts_with('>')
                || next.starts_with("- ")
                || next.starts_with("* ")
                || next.starts_with("+ ")
                || next.starts_with('<')
                || next.starts_with("![")
                || next.starts_with("[![")
            {
                break;
            }
            para.push(next);
            i += 1;
        }
        blocks.push(MdBlock::Paragraph(para.join(" ")));
    }

    flush_badges(&mut pending_badges, &mut blocks);
    blocks
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let idx = tag.find(attr)?;
    let rest = &tag[idx + attr.len()..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &rest[1..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string())
}

fn extract_md_image(s: &str) -> Option<(String, String)> {
    let idx = s.find("![")?;
    let rest = &s[idx + 2..];
    let close_alt = rest.find("](")?;
    let alt = rest[..close_alt].to_string();
    let after_alt = &rest[close_alt + 2..];
    let close_src = after_alt.find(')')?;
    let src = after_alt[..close_src].to_string();
    Some((alt, src))
}

fn extract_line_badges(s: &str) -> Vec<BadgeChip> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(idx) = rest.find("![") {
        let sub = &rest[idx..];
        if let Some((alt, src)) = extract_md_image(sub) {
            if src.contains("shields.io") || sub.contains("](") && s.starts_with("[![") {
                out.push(badge_from_url(&alt, &src));
            }
            let step = sub
                .find(')')
                .map(|p| idx + p + 1)
                .unwrap_or(rest.len());
            rest = &rest[step..];
        } else {
            break;
        }
    }
    out
}

fn badge_from_url(alt: &str, src: &str) -> BadgeChip {
    if let Some(idx) = src.find("/badge/") {
        let seg = &src[idx + 7..];
        let seg = seg.split('?').next().unwrap_or(seg);
        let parts: Vec<&str> = seg.split('-').collect();
        if parts.len() >= 3 {
            let color_str = parts.last().copied().unwrap_or("");
            let right = url_decode_badge(parts[parts.len() - 2]);
            let left = url_decode_badge(&parts[..parts.len() - 2].join(" "));
            return BadgeChip {
                left,
                right,
                right_bg: parse_badge_color(color_str),
            };
        }
        if parts.len() == 2 {
            return BadgeChip {
                left: url_decode_badge(parts[0]),
                right: String::new(),
                right_bg: parse_badge_color(parts[1]),
            };
        }
    }
    BadgeChip {
        left: alt.to_string(),
        right: String::new(),
        right_bg: gpui::rgb(0x3f3f46),
    }
}

fn url_decode_badge(s: &str) -> String {
    s.replace("%20", " ")
        .replace('_', " ")
        .replace("--", "-")
        .replace("%28", "(")
        .replace("%29", ")")
}

fn parse_badge_color(c: &str) -> gpui::Rgba {
    let clean = c.trim_start_matches('#').to_ascii_lowercase();
    if clean.len() == 6
        && let Ok(val) = u32::from_str_radix(&clean, 16)
    {
        return gpui::rgb(val);
    }
    match clean.as_str() {
        "blue" | "007ec6" => gpui::rgb(0x2563eb),
        "brightgreen" | "green" | "4c1" => gpui::rgb(0x16a34a),
        "yellow" | "dfb317" => gpui::rgb(0xca8a04),
        "orange" | "fe7d37" => gpui::rgb(0xea580c),
        "red" | "e05d44" => gpui::rgb(0xdc2626),
        "blueviolet" | "5865f2" => gpui::rgb(0x5865f2),
        "cyan" | "informational" => gpui::rgb(0x0284c7),
        _ => gpui::rgb(0x3f3f46),
    }
}
