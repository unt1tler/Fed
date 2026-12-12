use crate::buffer::{SearchMatch, TextBuffer};
use crate::settings::{CursorStyle, FedSettings};
use crate::syntax::{HighlightSpan, TokenKind, floor_char_boundary};
use crate::theme::ThemePalette;
use gpui::{
    BorderStyle, Bounds, ContentMask, Corners, Edges, FontWeight, Hsla, PathBuilder, Pixels, Point,
    ShapedLine, SharedString, TextAlign, TextRun, Window, fill, font, point, px, quad, size,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

#[derive(Debug, Clone, Copy)]
pub struct EditorLayoutMetrics {
    pub bounds: Bounds<Pixels>,
    pub gutter_width: Pixels,
    pub code_origin_x: Pixels,
    pub line_height: Pixels,
    pub font_size: Pixels,
    pub char_width: Pixels,
    pub visible_lines: usize,
    pub first_line: usize,
    pub total_lines: usize,
}

impl EditorLayoutMetrics {
    pub fn compute(
        bounds: Bounds<Pixels>,
        buffer: &TextBuffer,
        settings: &FedSettings,
        window: &Window,
    ) -> Self {
        let font_size = px(settings.editor_font_size);
        let line_height = px(settings.line_height_px());
        let editor_font = font(settings.editor_font_family.clone());
        let char_width = measure_char_width(window, &editor_font, font_size);

        let total_lines = buffer.line_count();
        let gutter_width = if settings.show_line_numbers {
            let digits = total_lines.max(1).ilog10() as usize + 1;
            let num_cols = digits.max(3) as f32;
            px(num_cols * f32::from(char_width) + 28.0)
        } else {
            px(14.0)
        };

        let code_origin_x = bounds.origin.x + gutter_width + px(12.0);
        let height_f = f32::from(bounds.size.height).max(1.0);
        let lh_f = f32::from(line_height).max(1.0);
        let visible_lines = (height_f / lh_f).ceil() as usize + 1;
        let first_line = (buffer.scroll_top_line.floor().max(0.0) as usize)
            .min(total_lines.saturating_sub(1));

        Self {
            bounds,
            gutter_width,
            code_origin_x,
            line_height,
            font_size,
            char_width,
            visible_lines,
            first_line,
            total_lines,
        }
    }
}

pub fn measure_char_width(window: &Window, editor_font: &gpui::Font, font_size: Pixels) -> Pixels {
    let shaped = window.text_system().shape_line(
        SharedString::from("M"),
        font_size,
        &[TextRun {
            len: 1,
            font: editor_font.clone(),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    );
    if f32::from(shaped.width) > 1.0 {
        shaped.width
    } else {
        font_size * 0.6
    }
}

pub fn ensure_cursor_visible(
    buffer: &mut TextBuffer,
    viewport_bounds: Bounds<Pixels>,
    settings: &FedSettings,
    window: &Window,
) {
    let metrics = EditorLayoutMetrics::compute(viewport_bounds, buffer, settings, window);
    let (cur_line, cur_col) = buffer.cursor_line_col();
    let visible_rows = (f32::from(viewport_bounds.size.height) / f32::from(metrics.line_height))
        .floor()
        .max(1.0);

    let padding_lines = 2.0f32.min((visible_rows - 1.0) * 0.25);
    let cur_f = cur_line as f32;
    if cur_f < buffer.scroll_top_line + padding_lines {
        buffer.scroll_top_line = (cur_f - padding_lines).max(0.0);
    } else if cur_f + 1.0 + padding_lines > buffer.scroll_top_line + visible_rows {
        buffer.scroll_top_line = (cur_f + 1.0 + padding_lines - visible_rows).max(0.0);
    }

    let max_scroll = (buffer.line_count().saturating_sub(1)) as f32;
    buffer.scroll_top_line = buffer.scroll_top_line.clamp(0.0, max_scroll);

    // Horizontal visibility
    let line_str = buffer.line_text_clean(cur_line);
    let (expanded, raw_byte_to_disp) = expand_tabs_with_map(&line_str, settings.tab_size);
    let raw_byte = line_str
        .char_indices()
        .nth(cur_col)
        .map(|(b, _)| b)
        .unwrap_or(line_str.len());
    let disp_byte = raw_byte_to_disp(raw_byte);
    let editor_font = font(settings.editor_font_family.clone());
    let shaped = shape_plain_line(window, &expanded, metrics.font_size, &editor_font, gpui::white());
    let cursor_x = f32::from(shaped.x_for_index(disp_byte));
    let code_viewport_w =
        (f32::from(viewport_bounds.size.width) - f32::from(metrics.gutter_width) - 24.0).max(40.0);

    if cursor_x < buffer.scroll_left_px + 12.0 {
        buffer.scroll_left_px = (cursor_x - 24.0).max(0.0);
    } else if cursor_x > buffer.scroll_left_px + code_viewport_w - 24.0 {
        buffer.scroll_left_px = (cursor_x - code_viewport_w + 36.0).max(0.0);
    }
}

pub fn hit_test_point(
    point_px: Point<Pixels>,
    viewport_bounds: Bounds<Pixels>,
    buffer: &TextBuffer,
    settings: &FedSettings,
    window: &Window,
) -> usize {
    let metrics = EditorLayoutMetrics::compute(viewport_bounds, buffer, settings, window);
    let subline_px =
        (buffer.scroll_top_line - buffer.scroll_top_line.floor()) * f32::from(metrics.line_height);
    let rel_y = f32::from(point_px.y - viewport_bounds.origin.y).max(0.0) + subline_px;
    let line_offset = (rel_y / f32::from(metrics.line_height)).floor() as usize;
    let line_idx = (metrics.first_line + line_offset).min(metrics.total_lines.saturating_sub(1));

    let line_str = buffer.line_text_clean(line_idx);
    let (expanded, _) = expand_tabs_with_map(&line_str, settings.tab_size);
    let capped = cap_line_bytes(&expanded, 4096);
    let editor_font = font(settings.editor_font_family.clone());
    let shaped = shape_plain_line(window, capped, metrics.font_size, &editor_font, gpui::white());

    let local_x = (point_px.x - metrics.code_origin_x + px(buffer.scroll_left_px)).max(px(0.0));
    let disp_byte = shaped.closest_index_for_x(local_x);
    let raw_byte = display_byte_to_raw_byte(&line_str, disp_byte, settings.tab_size);
    buffer.line_byte_col_to_char(line_idx, raw_byte)
}

pub struct PreparedEditorPaint {
    pub metrics: EditorLayoutMetrics,
    pub lines: Vec<PreparedLine>,
    pub scroll_left_px: f32,
    pub scroll_top_line: f32,
    pub cursor_line: usize,
    pub cursor_disp_byte: usize,
    pub has_selection: bool,
    pub selection_range: Range<usize>,
    pub indent_step: usize,
    pub active_scope_col: Option<usize>,
    pub active_scope_range: Range<usize>,
    pub inline_blame_shaped: Option<ShapedLine>,
    pub blame_hovered: bool,
}

pub struct PreparedLine {
    pub line_idx: usize,
    pub line_end_char_clean: usize,
    pub indent_levels: usize,
    pub shaped: ShapedLine,
    pub gutter_shaped: Option<ShapedLine>,
    pub selection_bytes: Option<Range<usize>>,
    pub match_byte_ranges: Vec<(Range<usize>, bool)>,
    pub bracket_byte_ranges: Vec<Range<usize>>,
    pub syntax_error_byte_ranges: Vec<Range<usize>>,
}

pub fn prepare_editor_paint(
    bounds: Bounds<Pixels>,
    buffer: &mut TextBuffer,
    settings: &FedSettings,
    theme: &ThemePalette,
    search_matches: &[SearchMatch],
    active_match_idx: Option<usize>,
    inline_blame_text: Option<&str>,
    blame_hovered: bool,
    window: &Window,
) -> PreparedEditorPaint {
    let metrics = EditorLayoutMetrics::compute(bounds, buffer, settings, window);
    let editor_font = font(settings.editor_font_family.clone());
    let ui_font = font(settings.editor_font_family.clone());

    let last_line = (metrics.first_line + metrics.visible_lines).min(metrics.total_lines);
    let (cursor_line, cursor_col) = buffer.cursor_line_col();
    let sel_range = buffer.cursor.range();
    let has_selection = buffer.cursor.has_selection();
    let brackets = buffer.matching_bracket_pair();
    let indent_step = detect_indent_step(buffer, settings.tab_size);
    let (active_scope_col, active_scope_range) = match &buffer.active_scope_cache {
        Some((revision, cached_line, cached_step, scope_col, scope_range))
            if *revision == buffer.revision
                && *cached_line == cursor_line
                && *cached_step == indent_step =>
        {
            (*scope_col, scope_range.clone())
        }
        _ => {
            let (scope_col, scope_range) = compute_active_scope(buffer, cursor_line, indent_step);
            buffer.active_scope_cache = Some((
                buffer.revision,
                cursor_line,
                indent_step,
                scope_col,
                scope_range.clone(),
            ));
            (scope_col, scope_range)
        }
    };

    let visible_count = last_line.saturating_sub(metrics.first_line);
    let raw_indent_levels = compute_visible_indent_levels(
        buffer,
        metrics.first_line,
        last_line,
        indent_step,
        &active_scope_range,
        active_scope_col,
    );

    let mut cursor_disp_byte = 0usize;
    let mut prepared_lines = Vec::with_capacity(visible_count);

    for (vis_i, line_idx) in (metrics.first_line..last_line).enumerate() {
        let raw_line = buffer.line_text_clean(line_idx);
        let line_start_char = buffer.rope.line_to_char(line_idx);
        let line_char_len = raw_line.chars().count();
        let line_end_char_clean = line_start_char + line_char_len;
        let spans = buffer.highlight_spans(line_idx);

        let (expanded, raw_to_disp) = expand_tabs_with_map(&raw_line, settings.tab_size);
        if line_idx == cursor_line {
            let raw_byte = char_col_to_raw_byte(&raw_line, cursor_col);
            cursor_disp_byte = raw_to_disp(raw_byte).min(4096);
        }

        let runs = build_text_runs(&raw_line, &expanded, spans, &editor_font, theme, settings.tab_size);
        let (capped_text, capped_runs) = clamp_runs_to_bytes(&expanded, runs, 4096);
        let shaped = window.text_system().shape_line(
            SharedString::from(capped_text),
            metrics.font_size,
            &capped_runs,
            None,
        );

        let gutter_shaped = if settings.show_line_numbers {
            let num_str = format!("{}", line_idx + 1);
            let num_len = num_str.len();
            let color = if line_idx == cursor_line {
                theme.text_primary
            } else {
                theme.text_dim
            };
            Some(window.text_system().shape_line(
                SharedString::from(num_str),
                metrics.font_size * 0.9,
                &[TextRun {
                    len: num_len,
                    font: ui_font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            ))
        } else {
            None
        };

        let selection_bytes = if has_selection
            && sel_range.end > line_start_char
            && sel_range.start <= line_end_char_clean
        {
            let s_char = sel_range.start.saturating_sub(line_start_char).min(line_char_len);
            let e_char = if sel_range.end > line_end_char_clean {
                line_char_len
            } else {
                (sel_range.end - line_start_char).min(line_char_len)
            };
            let b_start = raw_to_disp(char_col_to_raw_byte(&raw_line, s_char));
            let b_end = raw_to_disp(char_col_to_raw_byte(&raw_line, e_char));
            Some(b_start..b_end)
        } else {
            None
        };

        let mut match_byte_ranges = Vec::new();
        for (m_idx, m) in search_matches.iter().enumerate() {
            if m.end <= line_start_char || m.start >= line_end_char_clean {
                continue;
            }
            let s_char = m.start.saturating_sub(line_start_char).min(line_char_len);
            let e_char = (m.end - line_start_char).min(line_char_len);
            let b_start = raw_to_disp(char_col_to_raw_byte(&raw_line, s_char));
            let b_end = raw_to_disp(char_col_to_raw_byte(&raw_line, e_char));
            if b_end > b_start {
                match_byte_ranges.push((b_start..b_end, active_match_idx == Some(m_idx)));
            }
        }

        let mut bracket_byte_ranges = Vec::new();
        if let Some((b1, b2)) = brackets {
            for bpos in [b1, b2] {
                if bpos >= line_start_char && bpos < line_end_char_clean {
                    let c_col = bpos - line_start_char;
                    let r0 = char_col_to_raw_byte(&raw_line, c_col);
                    let r1 = char_col_to_raw_byte(&raw_line, c_col + 1);
                    bracket_byte_ranges.push(raw_to_disp(r0)..raw_to_disp(r1));
                }
            }
        }

        let syntax_error_byte_ranges = buffer
            .syntax_error_ranges(line_idx)
            .iter()
            .map(|range| raw_to_disp(range.start).min(4096)..raw_to_disp(range.end).min(4096))
            .collect();

        drop(raw_to_disp);

        prepared_lines.push(PreparedLine {
            line_idx,
            line_end_char_clean,
            indent_levels: raw_indent_levels[vis_i],
            shaped,
            gutter_shaped,
            selection_bytes,
            match_byte_ranges,
            bracket_byte_ranges,
            syntax_error_byte_ranges,
        });
    }

    let blame_color: Hsla = if blame_hovered {
        gpui::rgb(0xa1a1aa).into()
    } else {
        gpui::rgb(0x787880).into()
    };
    let inline_blame_shaped = inline_blame_text.and_then(|msg| {
        if msg.is_empty() {
            return None;
        }
        let len = msg.len();
        Some(window.text_system().shape_line(
            SharedString::from(msg.to_string()),
            px((settings.editor_font_size - 1.0).max(10.5)),
            &[TextRun {
                len,
                font: editor_font.clone(),
                color: blame_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        ))
    });

    PreparedEditorPaint {
        metrics,
        lines: prepared_lines,
        scroll_left_px: buffer.scroll_left_px,
        scroll_top_line: buffer.scroll_top_line,
        cursor_line,
        cursor_disp_byte,
        has_selection,
        selection_range: sel_range,
        indent_step,
        active_scope_col,
        active_scope_range,
        inline_blame_shaped,
        blame_hovered,
    }
}

pub fn editor_scrollbar_rects(
    bounds: Bounds<Pixels>,
    total_lines: usize,
    scroll_top_line: f32,
    line_height: Pixels,
    thick: bool,
) -> Option<(Bounds<Pixels>, Bounds<Pixels>, f32)> {
    let lh_f = f32::from(line_height).max(1.0);
    let track_h = f32::from(bounds.size.height);
    let visible_rows = track_h / lh_f;
    let total_f = total_lines as f32;
    if total_f <= visible_rows {
        return None;
    }
    let thumb_h = ((visible_rows / total_f) * track_h).clamp(24.0, track_h * 0.75);
    let max_top = (total_f - 1.0).max(1.0);
    let clamped_top = scroll_top_line.clamp(0.0, max_top);
    let thumb_y = (clamped_top / max_top) * (track_h - thumb_h);
    let hit_w = 14.0_f32;
    let track_hit = Bounds::new(
        point(bounds.origin.x + bounds.size.width - px(hit_w), bounds.origin.y),
        size(px(hit_w), bounds.size.height),
    );
    let thumb_w = if thick { 8.0_f32 } else { 4.0_f32 };
    let right_pad = if thick { 3.0_f32 } else { 3.0_f32 };
    let thumb = Bounds::new(
        point(
            bounds.origin.x + bounds.size.width - px(thumb_w + right_pad),
            bounds.origin.y + px(thumb_y),
        ),
        size(px(thumb_w), px(thumb_h)),
    );
    Some((track_hit, thumb, max_top))
}

pub fn paint_editor(
    prepared: PreparedEditorPaint,
    settings: &FedSettings,
    theme: &ThemePalette,
    is_focused: bool,
    scrollbar_hot: bool,
    blame_bounds_cell: Option<&Rc<Cell<Option<Bounds<Pixels>>>>>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let m = prepared.metrics;
    let bounds = m.bounds;

    if let Some(cell) = blame_bounds_cell {
        cell.set(None);
    }

    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let code_clip = Bounds::new(
            point(bounds.origin.x + m.gutter_width + px(1.0), bounds.origin.y),
            size(
                (bounds.size.width - m.gutter_width - px(1.0)).max(px(0.0)),
                bounds.size.height,
            ),
        );

        let scroll_subline_px = px(
            (prepared.scroll_top_line - prepared.scroll_top_line.floor())
                * f32::from(m.line_height),
        );

        for (row_i, line) in prepared.lines.iter().enumerate() {
            let y = bounds.origin.y + m.line_height * (row_i as f32) - scroll_subline_px;
            let row_bounds = Bounds::new(
                point(bounds.origin.x + m.gutter_width + px(1.0), y),
                size(
                    (bounds.size.width - m.gutter_width - px(1.0)).max(px(0.0)),
                    m.line_height,
                ),
            );

            // Active line highlight
            if settings.highlight_active_line
                && line.line_idx == prepared.cursor_line
                && !prepared.has_selection
            {
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, m.line_height)),
                    theme.bg_active_line,
                ));
            }

            if let Some(gutter) = &line.gutter_shaped {
                let gx = bounds.origin.x + m.gutter_width - gutter.width - px(12.0);
                let _ = gutter.paint(point(gx, y), m.line_height, TextAlign::Left, None, window, cx);
            }

            window.with_content_mask(Some(ContentMask { bounds: code_clip }), |window| {
                let text_origin = point(m.code_origin_x - px(prepared.scroll_left_px), y);

                if settings.show_indent_guides {
                    for level in 0..line.indent_levels {
                        let col = level * prepared.indent_step;
                        let gx = text_origin.x + m.char_width * (col as f32);
                        if gx >= code_clip.origin.x
                            && gx <= code_clip.origin.x + code_clip.size.width
                        {
                            let is_active_scope = prepared.active_scope_col == Some(level)
                                && prepared.active_scope_range.contains(&line.line_idx);
                            let guide_color = if is_active_scope {
                                theme.indent_guide_active
                            } else {
                                theme.indent_guide
                            };
                            window.paint_quad(fill(
                                Bounds::new(point(gx, y), size(px(1.0), m.line_height)),
                                guide_color,
                            ));
                        }
                    }
                }

                // Selection highlight
                if let Some(sel) = &line.selection_bytes {
                    let sx = text_origin.x + line.shaped.x_for_index(sel.start);
                    let mut ex = text_origin.x + line.shaped.x_for_index(sel.end);
                    if prepared.selection_range.end > line.line_end_char_clean {
                        ex += m.char_width * 0.7;
                    }
                    let w = (ex - sx).max(px(2.0));
                    window.paint_quad(fill(
                        Bounds::new(point(sx, y), size(w, m.line_height)),
                        theme.bg_selection,
                    ));
                }

                // Search match highlights
                for (mr, is_current) in &line.match_byte_ranges {
                    let mx = text_origin.x + line.shaped.x_for_index(mr.start);
                    let ex = text_origin.x + line.shaped.x_for_index(mr.end);
                    let bg = if *is_current {
                        theme.bg_find_current
                    } else {
                        theme.bg_find_match
                    };
                    window.paint_quad(fill(
                        Bounds::new(point(mx, y), size((ex - mx).max(px(2.0)), m.line_height)),
                        bg,
                    ));
                }

                for br in &line.bracket_byte_ranges {
                    let bx = text_origin.x + line.shaped.x_for_index(br.start);
                    let ex = text_origin.x + line.shaped.x_for_index(br.end);
                    window.paint_quad(fill(
                        Bounds::new(point(bx, y), size((ex - bx).max(px(2.0)), m.line_height)),
                        theme.bg_bracket_match,
                    ));
                }

                // Syntax-highlighted text
                if !line.shaped.text.is_empty() {
                    let _ = line.shaped.paint(
                        text_origin,
                        m.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }

                // Wavy red underlines mark Tree-sitter syntax errors.
                let error_color: Hsla = gpui::rgb(0xf87171).into();
                for error_range in &line.syntax_error_byte_ranges {
                    let x_start = text_origin.x + line.shaped.x_for_index(error_range.start);
                    let x_range_end = text_origin.x + line.shaped.x_for_index(error_range.end);
                    let x_end = x_range_end.max(x_start + px(6.0));
                    let base_y = y + m.line_height - px(2.0);
                    let mut path = PathBuilder::stroke(px(1.25));
                    path.move_to(point(x_start, base_y));
                    let mut x = x_start;
                    let mut up = true;
                    while x < x_end {
                        let next_x = (x + px(3.0)).min(x_end);
                        let next_y = if up { base_y - px(1.5) } else { base_y };
                        path.line_to(point(next_x, next_y));
                        x = next_x;
                        up = !up;
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, error_color);
                    }
                }

                if line.line_idx == prepared.cursor_line
                    && let Some(blame) = &prepared.inline_blame_shaped
                {
                    let bx = text_origin.x + line.shaped.width + px(26.0);
                    let icon_w = px(12.0);
                    let gap = px(5.0);
                    let icon_y = y + (m.line_height - icon_w) * 0.5;
                    let blame_color: Hsla = if prepared.blame_hovered {
                        gpui::rgb(0xa1a1aa).into()
                    } else {
                        gpui::rgb(0x787880).into()
                    };
                    if let Some(cell) = blame_bounds_cell {
                        cell.set(Some(Bounds::new(
                            point(bx, y),
                            size(icon_w + gap + blame.width, m.line_height),
                        )));
                    }
                    paint_git_branch_icon(point(bx, icon_y), icon_w, blame_color, window);
                    let _ = blame.paint(
                        point(bx + icon_w + gap, y),
                        m.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }

                // Cursor / caret
                if is_focused && line.line_idx == prepared.cursor_line {
                    let cx_pos = text_origin.x + line.shaped.x_for_index(prepared.cursor_disp_byte);
                    let pad_y = px(2.0);
                    let caret_h = (m.line_height - pad_y * 2.0).max(px(8.0));
                    let caret_bounds = match settings.cursor_style {
                        CursorStyle::Bar => Bounds::new(
                            point(cx_pos, y + pad_y),
                            size(px(1.5), caret_h),
                        ),
                        CursorStyle::Block => Bounds::new(
                            point(cx_pos, y + pad_y),
                            size(m.char_width, caret_h),
                        ),
                        CursorStyle::Underline => Bounds::new(
                            point(cx_pos, y + m.line_height - px(3.0)),
                            size(m.char_width, px(2.0)),
                        ),
                    };
                    let caret_color = if settings.cursor_style == CursorStyle::Block {
                        Hsla { a: 0.45, ..theme.accent }
                    } else {
                        theme.accent
                    };
                    window.paint_quad(fill(caret_bounds, caret_color));
                }
                let _ = row_bounds;
            });
        }

        if let Some((_, thumb_bounds, _)) = editor_scrollbar_rects(
            bounds,
            m.total_lines,
            prepared.scroll_top_line,
            m.line_height,
            scrollbar_hot,
        ) {
            let mut thumb_color = if scrollbar_hot {
                theme.text_secondary
            } else {
                theme.text_dim
            };
            thumb_color.a = if scrollbar_hot { 0.82 } else { 0.48 };
            let radius = thumb_bounds.size.width * 0.5;
            window.paint_quad(quad(
                thumb_bounds,
                Corners::all(radius),
                thumb_color,
                Edges::default(),
                gpui::transparent_black(),
                BorderStyle::Solid,
            ));
        }
    });
}

fn shape_plain_line(
    window: &Window,
    text: &str,
    font_size: Pixels,
    editor_font: &gpui::Font,
    color: Hsla,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: editor_font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(
        SharedString::from(text.to_string()),
        font_size,
        if text.is_empty() { &[] } else { std::slice::from_ref(&run) },
        None,
    )
}

fn build_text_runs(
    raw_line: &str,
    expanded: &str,
    spans: &[HighlightSpan],
    editor_font: &gpui::Font,
    theme: &ThemePalette,
    tab_size: usize,
) -> Vec<TextRun> {
    if expanded.is_empty() {
        return Vec::new();
    }
    if spans.is_empty() {
        return vec![TextRun {
            len: expanded.len(),
            font: editor_font.clone(),
            color: theme.text_primary,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
    }

    let mut runs = Vec::with_capacity(spans.len());
    let mut raw_pos = 0usize;
    let mut disp_col = 0usize;

    let mut bold_font = editor_font.clone();
    bold_font.weight = FontWeight::MEDIUM;

    for span in spans {
        let raw_end = floor_char_boundary(raw_line, (raw_pos + span.len).min(raw_line.len()));
        let safe_start = floor_char_boundary(raw_line, raw_pos.min(raw_end));
        let segment = &raw_line[safe_start..raw_end];
        let mut disp_len = 0usize;
        for ch in segment.chars() {
            if ch == '\t' {
                let adv = tab_size - (disp_col % tab_size);
                disp_len += adv;
                disp_col += adv;
            } else {
                disp_len += ch.len_utf8();
                disp_col += 1;
            }
        }
        if disp_len > 0 {
            let run_font = if span.kind == TokenKind::Keyword {
                bold_font.clone()
            } else {
                editor_font.clone()
            };
            runs.push(TextRun {
                len: disp_len,
                font: run_font,
                color: span.kind.color(theme),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        raw_pos = raw_end;
    }

    let covered: usize = runs.iter().map(|r| r.len).sum();
    if covered < expanded.len() {
        runs.push(TextRun {
            len: expanded.len() - covered,
            font: editor_font.clone(),
            color: theme.text_primary,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    runs
}

fn expand_tabs_with_map(raw: &str, tab_size: usize) -> (String, impl Fn(usize) -> usize + '_) {
    if !raw.contains('\t') {
        return (raw.to_string(), Box::new(|b: usize| b) as Box<dyn Fn(usize) -> usize>);
    }

    let mut out = String::with_capacity(raw.len() + 8);
    let mut col = 0usize;
    for ch in raw.chars() {
        if ch == '\t' {
            let adv = tab_size - (col % tab_size);
            for _ in 0..adv {
                out.push(' ');
            }
            col += adv;
        } else {
            out.push(ch);
            col += 1;
        }
    }

    let mapper = move |raw_byte: usize| -> usize {
        let clamped = raw_byte.min(raw.len());
        let mut disp = 0usize;
        let mut c = 0usize;
        for (idx, ch) in raw.char_indices() {
            if idx >= clamped {
                break;
            }
            if ch == '\t' {
                let adv = tab_size - (c % tab_size);
                disp += adv;
                c += adv;
            } else {
                disp += ch.len_utf8();
                c += 1;
            }
        }
        disp
    };

    (out, Box::new(mapper))
}

fn display_byte_to_raw_byte(raw: &str, target_disp_byte: usize, tab_size: usize) -> usize {
    if !raw.contains('\t') {
        return target_disp_byte.min(raw.len());
    }
    let mut disp = 0usize;
    let mut col = 0usize;
    for (idx, ch) in raw.char_indices() {
        let adv_bytes = if ch == '\t' {
            tab_size - (col % tab_size)
        } else {
            ch.len_utf8()
        };
        if disp + adv_bytes / 2 >= target_disp_byte {
            return idx;
        }
        disp += adv_bytes;
        col += if ch == '\t' { adv_bytes } else { 1 };
        if disp >= target_disp_byte {
            return idx + ch.len_utf8();
        }
    }
    raw.len()
}

fn char_col_to_raw_byte(raw: &str, char_col: usize) -> usize {
    raw.char_indices()
        .nth(char_col)
        .map(|(b, _)| b)
        .unwrap_or(raw.len())
}

fn count_leading_indent_cols(raw: &str, tab_size: usize) -> usize {
    let mut cols = 0usize;
    for ch in raw.chars() {
        match ch {
            ' ' => cols += 1,
            '\t' => cols += tab_size - (cols % tab_size),
            _ => break,
        }
    }
    cols
}

fn cap_line_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    &s[..floor_char_boundary(s, max_bytes)]
}

fn clamp_runs_to_bytes(text: &str, runs: Vec<TextRun>, max_bytes: usize) -> (String, Vec<TextRun>) {
    if text.len() <= max_bytes {
        return (text.to_string(), runs);
    }
    let capped = cap_line_bytes(text, max_bytes);
    let cap_len = capped.len();
    let mut out_runs = Vec::with_capacity(runs.len());
    let mut acc = 0usize;
    for mut r in runs {
        if acc >= cap_len {
            break;
        }
        let take = r.len.min(cap_len - acc);
        if take > 0 {
            r.len = take;
            out_runs.push(r);
            acc += take;
        }
    }
    (capped.to_string(), out_runs)
}

fn detect_indent_step(buffer: &TextBuffer, default_tab: usize) -> usize {
    let limit = buffer.rope.len_lines().min(120);
    let mut two_only = 0usize;
    let mut four_mult = 0usize;
    for idx in 0..limit {
        let line = buffer.rope.line(idx);
        let mut spaces = 0usize;
        let mut has_non_ws = false;
        for ch in line.chars() {
            if !has_non_ws && ch == ' ' {
                spaces += 1;
            } else if ch == '\n' || ch == '\r' || ch == ' ' || ch == '\t' {
                if !has_non_ws && ch == '\t' {
                    break;
                }
            } else {
                has_non_ws = true;
                break;
            }
        }
        if spaces == 0 || !has_non_ws {
            continue;
        }
        if spaces % 4 == 0 {
            four_mult += 1;
        } else if spaces % 2 == 0 {
            two_only += 1;
        }
    }
    if two_only > 0 {
        2
    } else if four_mult > 0 {
        4
    } else {
        default_tab.max(2)
    }
}

fn compute_visible_indent_levels(
    buffer: &TextBuffer,
    first_line: usize,
    last_line: usize,
    indent_step: usize,
    active_scope_range: &Range<usize>,
    active_scope_col: Option<usize>,
) -> Vec<usize> {
    let step = indent_step.max(1);
    let count = last_line.saturating_sub(first_line);
    let mut out = vec![0usize; count];
    let mut is_blank = vec![false; count];

    for (i, line_idx) in (first_line..last_line).enumerate() {
        let s = buffer.line_text_clean(line_idx);
        if s.trim().is_empty() {
            is_blank[i] = true;
        } else {
            let cols = count_leading_indent_cols(&s, step);
            let mut lvl = cols / step;
            let trimmed = s.trim_start();
            if trimmed.starts_with('}') || trimmed.starts_with(']') || trimmed.starts_with(')') {
                lvl = lvl.saturating_add(1).min((cols / step) + 1);
                if cols == 0 {
                    lvl = 0;
                }
            }
            out[i] = lvl;
        }
    }

    for i in 0..count {
        if !is_blank[i] {
            continue;
        }
        let prev = (0..i).rev().find(|&p| !is_blank[p]).map(|p| out[p]).unwrap_or(0);
        let next = ((i + 1)..count).find(|&n| !is_blank[n]).map(|n| out[n]).unwrap_or(0);
        let mut lvl = prev.max(next);
        if let Some(sc) = active_scope_col
            && active_scope_range.contains(&(first_line + i))
        {
            lvl = lvl.max(sc + 1);
        }
        out[i] = lvl;
    }

    out
}

fn compute_active_scope(
    buffer: &TextBuffer,
    cursor_line: usize,
    indent_step: usize,
) -> (Option<usize>, Range<usize>) {
    let total = buffer.line_count();
    if total == 0 || cursor_line >= total {
        return (None, 0..0);
    }
    let step = indent_step.max(1);

    let scan_start = cursor_line.saturating_sub(300);
    let scan_end = (cursor_line + 300).min(total);
    let mut open_line: Option<usize> = None;
    let mut depth_back: i32 = 0;

    for idx in (scan_start..=cursor_line).rev() {
        let s = buffer.line_text_clean(idx);
        for ch in s.chars().rev() {
            if ch == '}' {
                if idx < cursor_line {
                    depth_back += 1;
                }
            } else if ch == '{' {
                if depth_back > 0 {
                    depth_back -= 1;
                } else {
                    open_line = Some(idx);
                    break;
                }
            }
        }
        if open_line.is_some() {
            break;
        }
    }

    if let Some(ol) = open_line {
        let mut depth_fwd: i32 = 0;
        let mut close_line: Option<usize> = None;
        for idx in ol..scan_end {
            let s = buffer.line_text_clean(idx);
            for ch in s.chars() {
                if ch == '{' {
                    depth_fwd += 1;
                } else if ch == '}' {
                    depth_fwd -= 1;
                    if depth_fwd <= 0 {
                        close_line = Some(idx);
                        break;
                    }
                }
            }
            if close_line.is_some() {
                break;
            }
        }
        if let Some(cl) = close_line
            && cl > ol
        {
            let open_cols = count_leading_indent_cols(&buffer.line_text_clean(ol), step);
            let scope_col = open_cols / step;
            return (Some(scope_col), (ol + 1)..cl);
        }
    }

    let window_start = cursor_line.saturating_sub(120);
    let window_end = (cursor_line + 120).min(total);
    let mut levels = Vec::with_capacity(window_end - window_start);
    for idx in window_start..window_end {
        let s = buffer.line_text_clean(idx);
        if s.trim().is_empty() {
            levels.push(None);
        } else {
            levels.push(Some(count_leading_indent_cols(&s, step) / step));
        }
    }
    let rel_cur = cursor_line - window_start;
    let cur_level = levels
        .get(rel_cur)
        .copied()
        .flatten()
        .unwrap_or_else(|| {
            levels[..rel_cur.min(levels.len())]
                .iter()
                .rev()
                .flatten()
                .copied()
                .next()
                .unwrap_or(0)
        });
    if cur_level == 0 {
        return (None, 0..0);
    }
    let target_col = cur_level - 1;
    let mut start = rel_cur;
    while start > 0 && levels[start - 1].unwrap_or(cur_level) >= cur_level {
        start -= 1;
    }
    let mut end = rel_cur;
    while end + 1 < levels.len() && levels[end + 1].unwrap_or(cur_level) >= cur_level {
        end += 1;
    }
    (Some(target_col), (window_start + start)..(window_start + end + 1))
}

fn paint_git_branch_icon(
    origin: Point<Pixels>,
    size_px: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let s = f32::from(size_px) / 24.0;
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));

    let mut pb = PathBuilder::stroke(px(1.25));
    // Vertical trunk
    pb.move_to(pt(6.0, 3.0));
    pb.line_to(pt(6.0, 15.0));
    pb.move_to(pt(18.0, 9.0));
    pb.cubic_bezier_to(pt(6.0, 15.0), pt(18.0, 14.5), pt(10.5, 15.0));

    for (cx_u, cy_u) in [(18.0_f32, 6.0_f32), (6.0_f32, 18.0_f32)] {
        let r = 2.7_f32;
        let pts: Vec<Point<Pixels>> = (0..12)
            .map(|i| {
                let ang = (i as f32) * std::f32::consts::TAU / 12.0;
                pt(cx_u + r * ang.cos(), cy_u + r * ang.sin())
            })
            .collect();
        pb.add_polygon(&pts, true);
    }

    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}
