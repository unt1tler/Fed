use crate::syntax::{HighlightSpan, SyntaxHighlighter};
use crate::treesitter::AstDocument;
use ropey::Rope;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub anchor: usize,
    pub head: usize,
    pub preferred_col: Option<usize>,
}

impl Cursor {
    pub fn at(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
            preferred_col: None,
        }
    }

    pub fn range(self) -> std::ops::Range<usize> {
        if self.anchor <= self.head {
            self.anchor..self.head
        } else {
            self.head..self.anchor
        }
    }

    pub fn has_selection(self) -> bool {
        self.anchor != self.head
    }
}

#[derive(Debug, Clone)]
struct EditRecord {
    pos: usize,
    deleted: String,
    inserted: String,
    cursor_before: Cursor,
    cursor_after: Cursor,
    groupable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: usize,
    pub end: usize,
}

pub struct TextBuffer {
    pub id: usize,
    pub revision: u64,
    pub active_scope_cache: Option<(u64, usize, usize, Option<usize>, std::ops::Range<usize>)>,
    pub path: Option<PathBuf>,
    pub title: String,
    pub rope: Rope,
    pub cursor: Cursor,
    pub dirty: bool,
    pub is_preview: bool,
    pub scroll_top_line: f32,
    pub scroll_left_px: f32,
    pub highlighter: SyntaxHighlighter,
    ast: Option<AstDocument>,
    ast_dirty: bool,
    ast_highlight_lines: Vec<Vec<HighlightSpan>>,
    ast_error_lines: Vec<Vec<std::ops::Range<usize>>>,
    selection_history: Vec<(usize, usize)>,
    undo_stack: Vec<EditRecord>,
    redo_stack: Vec<EditRecord>,
    saved_undo_depth: usize,
    line_ending: &'static str,
}

impl TextBuffer {
    pub fn new_untitled(id: usize) -> Self {
        Self {
            id,
            revision: 0,
            active_scope_cache: None,
            path: None,
            title: "untitled".to_string(),
            rope: Rope::new(),
            cursor: Cursor::at(0),
            dirty: false,
            is_preview: false,
            scroll_top_line: 0.0,
            scroll_left_px: 0.0,
            highlighter: SyntaxHighlighter::for_path(None),
            ast: None,
            ast_dirty: false,
            ast_highlight_lines: Vec::new(),
            ast_error_lines: Vec::new(),
            selection_history: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            saved_undo_depth: 0,
            line_ending: "\n",
        }
    }

    pub fn from_file(id: usize, path: PathBuf) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(&path)?;
        let line_ending = if raw.contains("\r\n") { "\r\n" } else { "\n" };
        let normalized = if line_ending == "\r\n" {
            raw.replace("\r\n", "\n")
        } else {
            raw
        };
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let highlighter = SyntaxHighlighter::for_path(Some(&path));
        let ast = AstDocument::new(Some(&path));
        let ast_dirty = ast.is_some();
        Ok(Self {
            id,
            revision: 0,
            active_scope_cache: None,
            path: Some(path),
            title,
            rope: Rope::from_str(&normalized),
            cursor: Cursor::at(0),
            dirty: false,
            is_preview: true,
            scroll_top_line: 0.0,
            scroll_left_px: 0.0,
            highlighter,
            ast,
            ast_dirty,
            ast_highlight_lines: Vec::new(),
            ast_error_lines: Vec::new(),
            selection_history: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            saved_undo_depth: 0,
            line_ending,
        })
    }

    pub fn save(&mut self, trim_trailing: bool) -> anyhow::Result<()> {
        let Some(path) = self.path.clone() else {
            anyhow::bail!("Buffer has no path");
        };
        if trim_trailing {
            self.trim_trailing_whitespace();
        }
        let mut content = self.rope.to_string();
        if self.line_ending == "\r\n" {
            content = content.replace('\n', "\r\n");
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
        self.dirty = false;
        self.saved_undo_depth = self.undo_stack.len();
        Ok(())
    }

    pub fn set_path(&mut self, path: PathBuf) {
        self.title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        self.highlighter = SyntaxHighlighter::for_path(Some(&path));
        self.ast = AstDocument::new(Some(&path));
        self.ast_dirty = self.ast.is_some();
        self.ast_highlight_lines.clear();
        self.ast_error_lines.clear();
        self.selection_history.clear();
        self.path = Some(path);
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn line_text_clean(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let mut s = slice.to_string();
        while s.ends_with('\n') || s.ends_with('\r') {
            s.pop();
        }
        s
    }

    fn ensure_ast(&mut self) {
        if !self.ast_dirty {
            return;
        }
        if self.rope.len_bytes() > 512_000 {
            self.ast_highlight_lines.clear();
            self.ast_error_lines.clear();
            self.ast_dirty = false;
            return;
        }
        let Some(ast) = self.ast.as_mut() else {
            self.ast_highlight_lines.clear();
            self.ast_error_lines.clear();
            self.ast_dirty = false;
            return;
        };
        let text = self.rope.to_string();
        ast.parse(&text);
        self.ast_highlight_lines = ast.highlight_lines(&text);
        self.ast_error_lines = ast.error_ranges_by_line(&text);
        self.ast_dirty = false;
    }

    pub fn highlight_spans(&mut self, line_idx: usize) -> &[HighlightSpan] {
        if self.ast.is_some() && self.rope.len_bytes() <= 512_000 {
            self.ensure_ast();
            if let Some(spans) = self.ast_highlight_lines.get(line_idx) {
                return spans.as_slice();
            }
        }
        let rope = &self.rope;
        self.highlighter.spans_for_line(line_idx, |idx| {
            if idx < rope.len_lines() {
                rope.line(idx).to_string()
            } else {
                String::new()
            }
        })
    }

    pub fn syntax_error_ranges(&mut self, line_idx: usize) -> &[std::ops::Range<usize>] {
        if self.ast.is_some() && self.rope.len_bytes() <= 512_000 {
            self.ensure_ast();
        }
        self.ast_error_lines
            .get(line_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let pos = self.cursor.head.min(self.rope.len_chars());
        let line = self.rope.char_to_line(pos);
        let line_start = self.rope.line_to_char(line);
        (line, pos - line_start)
    }

    pub fn selected_text(&self) -> Option<String> {
        if !self.cursor.has_selection() {
            return None;
        }
        let r = self.cursor.range();
        Some(self.rope.slice(r).to_string())
    }

    pub fn line_byte_col_to_char(&self, line_idx: usize, byte_col: usize) -> usize {
        let line_idx = line_idx.min(self.line_count().saturating_sub(1));
        let line_start_char = self.rope.line_to_char(line_idx);
        let line_text = self.line_text_clean(line_idx);
        let clamped = byte_col.min(line_text.len());
        let mut boundary = clamped;
        while boundary > 0 && !line_text.is_char_boundary(boundary) {
            boundary -= 1;
        }
        let char_col = line_text[..boundary].chars().count();
        line_start_char + char_col
    }

    fn apply_edit(&mut self, start: usize, end: usize, inserted: &str, groupable: bool) {
        let start = start.min(self.rope.len_chars());
        let end = end.min(self.rope.len_chars());
        let (start, end) = if start <= end { (start, end) } else { (end, start) };

        let deleted = if start < end {
            self.rope.slice(start..end).to_string()
        } else {
            String::new()
        };

        let cursor_before = self.cursor;
        let edit_line = self.rope.char_to_line(start);

        if start < end {
            self.rope.remove(start..end);
        }
        if !inserted.is_empty() {
            self.rope.insert(start, inserted);
        }
        let new_head = start + inserted.chars().count();
        self.cursor = Cursor::at(new_head);
        let cursor_after = self.cursor;

        self.highlighter.invalidate_from(edit_line);
        self.revision = self.revision.wrapping_add(1);
        if self.ast.is_some() {
            self.ast_dirty = true;
        }
        self.selection_history.clear();
        self.redo_stack.clear();

        let can_merge = groupable
            && deleted.is_empty()
            && inserted.chars().count() == 1
            && inserted != "\n"
            && self.undo_stack.last().is_some_and(|prev| {
                prev.groupable
                    && prev.deleted.is_empty()
                    && prev.pos + prev.inserted.chars().count() == start
                    && prev.inserted != "\n"
                    && !prev.inserted.ends_with(' ')
            });

        if can_merge && let Some(last) = self.undo_stack.last_mut() {
            last.inserted.push_str(inserted);
            last.cursor_after = cursor_after;
        } else {
            self.undo_stack.push(EditRecord {
                pos: start,
                deleted,
                inserted: inserted.to_string(),
                cursor_before,
                cursor_after,
                groupable,
            });
        }

        self.dirty = self.undo_stack.len() != self.saved_undo_depth;
        self.is_preview = false;
    }

    pub fn insert_text(&mut self, text: &str, auto_close_brackets: bool) {
        let normalized = text.replace("\r\n", "\n");

        if auto_close_brackets && !self.cursor.has_selection() && normalized.chars().count() == 1 {
            let ch = normalized.chars().next().unwrap();
            let head = self.cursor.head;
            let next_char = if head < self.rope.len_chars() {
                Some(self.rope.char(head))
            } else {
                None
            };

            if matches!(ch, ')' | ']' | '}' | '"' | '\'') && next_char == Some(ch) {
                self.cursor = Cursor::at(head + 1);
                return;
            }

            if let Some(close) = matching_close(ch) {
                let should_close = match next_char {
                    None => true,
                    Some(nc) => nc.is_whitespace() || matches!(nc, ')' | ']' | '}' | ',' | ';' | ':'),
                };
                if should_close {
                    let mut pair = String::with_capacity(2);
                    pair.push(ch);
                    pair.push(close);
                    self.apply_edit(head, head, &pair, false);
                    self.cursor = Cursor::at(head + 1);
                    return;
                }
            }
        }

        if auto_close_brackets && self.cursor.has_selection() && normalized.chars().count() == 1 {
            let ch = normalized.chars().next().unwrap();
            if let Some(close) = matching_close(ch) {
                let r = self.cursor.range();
                let selected = self.rope.slice(r.clone()).to_string();
                let mut wrapped = String::with_capacity(selected.len() + 2);
                wrapped.push(ch);
                wrapped.push_str(&selected);
                wrapped.push(close);
                self.apply_edit(r.start, r.end, &wrapped, false);
                self.cursor = Cursor {
                    anchor: r.start + 1,
                    head: r.start + 1 + selected.chars().count(),
                    preferred_col: None,
                };
                return;
            }
        }

        let r = self.cursor.range();
        let groupable = normalized.chars().count() == 1 && normalized != "\n";
        self.apply_edit(r.start, r.end, &normalized, groupable);
    }

    pub fn insert_newline(&mut self, tab_size: usize, insert_spaces: bool) {
        let r = self.cursor.range();
        let line_idx = self.rope.char_to_line(r.start);
        let line_str = self.line_text_clean(line_idx);
        let col = r.start - self.rope.line_to_char(line_idx);

        let before_cursor: String = line_str.chars().take(col).collect();
        let after_cursor: String = line_str.chars().skip(col).collect();
        let base_indent: String = before_cursor
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();

        let trimmed_before = before_cursor.trim_end();
        let extra_indent = if trimmed_before.ends_with('{')
            || trimmed_before.ends_with('[')
            || trimmed_before.ends_with('(')
            || trimmed_before.ends_with(':')
        {
            if insert_spaces {
                " ".repeat(tab_size)
            } else {
                "\t".to_string()
            }
        } else {
            String::new()
        };

        let between_braces = trimmed_before.ends_with('{') && after_cursor.trim_start().starts_with('}');
        if between_braces {
            let insert_str = format!("\n{}{}\n{}", base_indent, extra_indent, base_indent);
            let target_pos = r.start + 1 + base_indent.chars().count() + extra_indent.chars().count();
            self.apply_edit(r.start, r.end, &insert_str, false);
            self.cursor = Cursor::at(target_pos);
            return;
        }

        let insert_str = format!("\n{}{}", base_indent, extra_indent);
        self.apply_edit(r.start, r.end, &insert_str, false);
    }

    pub fn backspace(&mut self, by_word: bool, auto_close_brackets: bool) {
        if self.cursor.has_selection() {
            let r = self.cursor.range();
            self.apply_edit(r.start, r.end, "", false);
            return;
        }
        let head = self.cursor.head;
        if head == 0 {
            return;
        }

        if !by_word && auto_close_brackets && head < self.rope.len_chars() {
            let prev = self.rope.char(head - 1);
            let next = self.rope.char(head);
            if matching_close(prev) == Some(next) {
                self.apply_edit(head - 1, head + 1, "", false);
                return;
            }
        }

        let start = if by_word {
            self.prev_word_boundary(head)
        } else {
            head - 1
        };
        self.apply_edit(start, head, "", false);
    }

    pub fn delete(&mut self, by_word: bool) {
        if self.cursor.has_selection() {
            let r = self.cursor.range();
            self.apply_edit(r.start, r.end, "", false);
            return;
        }
        let head = self.cursor.head;
        let len = self.rope.len_chars();
        if head >= len {
            return;
        }
        let end = if by_word {
            self.next_word_boundary(head)
        } else {
            head + 1
        };
        self.apply_edit(head, end, "", false);
    }

    pub fn indent_or_insert_tab(&mut self, tab_size: usize, insert_spaces: bool, dedent: bool) {
        let indent_unit = if insert_spaces {
            " ".repeat(tab_size)
        } else {
            "\t".to_string()
        };

        if !dedent && !self.cursor.has_selection() {
            let (line, col) = self.cursor_line_col();
            let _ = line;
            if insert_spaces {
                let spaces = tab_size - (col % tab_size);
                let s = " ".repeat(spaces);
                self.apply_edit(self.cursor.head, self.cursor.head, &s, false);
            } else {
                self.apply_edit(self.cursor.head, self.cursor.head, "\t", false);
            }
            return;
        }

        let r = self.cursor.range();
        let start_line = self.rope.char_to_line(r.start);
        let end_line = if r.end > r.start && r.end == self.rope.line_to_char(self.rope.char_to_line(r.end)) {
            self.rope.char_to_line(r.end).saturating_sub(1)
        } else {
            self.rope.char_to_line(r.end)
        };

        let block_start = self.rope.line_to_char(start_line);
        let block_end = if end_line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(end_line + 1)
        } else {
            self.rope.len_chars()
        };

        let block = self.rope.slice(block_start..block_end).to_string();
        let mut updated = String::with_capacity(block.len() + 32);
        for (i, segment) in block.split_inclusive('\n').enumerate() {
            let _ = i;
            if dedent {
                if let Some(stripped) = segment.strip_prefix('\t') {
                    updated.push_str(stripped);
                } else {
                    let spaces = segment.chars().take(tab_size).take_while(|c| *c == ' ').count();
                    updated.push_str(&segment[spaces..]);
                }
            } else if !segment.trim().is_empty() || start_line == end_line {
                updated.push_str(&indent_unit);
                updated.push_str(segment);
            } else {
                updated.push_str(segment);
            }
        }

        let new_len = updated.chars().count();
        self.apply_edit(block_start, block_end, &updated, false);
        self.cursor = Cursor {
            anchor: block_start,
            head: block_start + new_len.saturating_sub(if block.ends_with('\n') { 1 } else { 0 }),
            preferred_col: None,
        };
    }

    pub fn toggle_line_comment(&mut self) {
        let prefix = self.highlighter.comment_prefix();
        let r = self.cursor.range();
        let start_line = self.rope.char_to_line(r.start);
        let end_line = self.rope.char_to_line(r.end);

        let block_start = self.rope.line_to_char(start_line);
        let block_end = if end_line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(end_line + 1)
        } else {
            self.rope.len_chars()
        };

        let lines: Vec<String> = (start_line..=end_line)
            .map(|idx| self.line_text_clean(idx))
            .collect();
        let all_commented = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .all(|l| l.trim_start().starts_with(prefix.trim_end()));

        let had_trailing_nl = end_line + 1 < self.rope.len_lines()
            || self.rope.slice(block_start..block_end).to_string().ends_with('\n');

        let mut out = String::new();
        for (idx, line) in lines.iter().enumerate() {
            if all_commented {
                let indent_len = line.len() - line.trim_start().len();
                let rest = &line[indent_len..];
                let stripped = rest
                    .strip_prefix(prefix)
                    .or_else(|| rest.strip_prefix(prefix.trim_end()))
                    .unwrap_or(rest);
                out.push_str(&line[..indent_len]);
                out.push_str(stripped);
            } else if line.trim().is_empty() {
                out.push_str(line);
            } else {
                out.push_str(prefix);
                out.push_str(line);
            }
            if idx + 1 < lines.len() || had_trailing_nl {
                out.push('\n');
            }
        }

        self.apply_edit(block_start, block_end, &out, false);
    }

    pub fn move_lines(&mut self, down: bool) {
        let r = self.cursor.range();
        let start_line = self.rope.char_to_line(r.start);
        let end_line = self.rope.char_to_line(r.end);
        let total = self.line_count();

        if (!down && start_line == 0) || (down && end_line + 1 >= total) {
            return;
        }

        let (swap_start, swap_end) = if down {
            (start_line, end_line + 1)
        } else {
            (start_line - 1, end_line)
        };

        let mut lines: Vec<String> = (swap_start..=swap_end)
            .map(|i| self.line_text_clean(i))
            .collect();

        if down {
            let last = lines.pop().unwrap();
            lines.insert(0, last);
        } else {
            let first = lines.remove(0);
            lines.push(first);
        }

        let char_start = self.rope.line_to_char(swap_start);
        let char_end = if swap_end + 1 < self.rope.len_lines() {
            self.rope.line_to_char(swap_end + 1)
        } else {
            self.rope.len_chars()
        };
        let had_nl = self.rope.slice(char_start..char_end).to_string().ends_with('\n');
        let mut replacement = lines.join("\n");
        if had_nl {
            replacement.push('\n');
        }

        let old_head = self.cursor.head;
        let line_delta_chars = if down {
            self.line_text_clean(start_line).chars().count() as isize
                + 1
                + (self.line_text_clean(end_line + 1).chars().count() as isize - self.line_text_clean(start_line).chars().count() as isize)
        } else {
            -(self.line_text_clean(start_line - 1).chars().count() as isize + 1)
        };
        let _ = line_delta_chars;
        let old_line = self.rope.char_to_line(old_head);
        let old_col = old_head - self.rope.line_to_char(old_line);

        self.apply_edit(char_start, char_end, &replacement, false);
        let target_line = if down { old_line + 1 } else { old_line - 1 };
        let new_line_len = self.line_text_clean(target_line).chars().count();
        let new_pos = self.rope.line_to_char(target_line) + old_col.min(new_line_len);
        self.cursor = Cursor::at(new_pos);
    }

    pub fn undo(&mut self) -> bool {
        let Some(rec) = self.undo_stack.pop() else {
            return false;
        };
        let edit_line = self.rope.char_to_line(rec.pos.min(self.rope.len_chars()));
        let ins_chars = rec.inserted.chars().count();
        if ins_chars > 0 {
            self.rope.remove(rec.pos..rec.pos + ins_chars);
        }
        if !rec.deleted.is_empty() {
            self.rope.insert(rec.pos, &rec.deleted);
        }
        self.cursor = rec.cursor_before;
        self.highlighter.invalidate_from(edit_line);
        self.revision = self.revision.wrapping_add(1);
        if self.ast.is_some() {
            self.ast_dirty = true;
        }
        self.selection_history.clear();
        self.redo_stack.push(rec);
        self.dirty = self.undo_stack.len() != self.saved_undo_depth;
        self.is_preview = false;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(rec) = self.redo_stack.pop() else {
            return false;
        };
        let edit_line = self.rope.char_to_line(rec.pos.min(self.rope.len_chars()));
        let del_chars = rec.deleted.chars().count();
        if del_chars > 0 {
            self.rope.remove(rec.pos..rec.pos + del_chars);
        }
        if !rec.inserted.is_empty() {
            self.rope.insert(rec.pos, &rec.inserted);
        }
        self.cursor = rec.cursor_after;
        self.highlighter.invalidate_from(edit_line);
        self.revision = self.revision.wrapping_add(1);
        if self.ast.is_some() {
            self.ast_dirty = true;
        }
        self.selection_history.clear();
        self.undo_stack.push(rec);
        self.dirty = self.undo_stack.len() != self.saved_undo_depth;
        self.is_preview = false;
        true
    }

    pub fn select_all(&mut self) {
        self.cursor = Cursor {
            anchor: 0,
            head: self.rope.len_chars(),
            preferred_col: None,
        };
    }

    pub fn select_word_at(&mut self, pos: usize) {
        let len = self.rope.len_chars();
        if len == 0 {
            return;
        }
        let pos = pos.min(len.saturating_sub(1));
        let ch = self.rope.char(pos);
        let mut start = pos;
        let mut end = pos + 1;
        if is_word_char(ch) {
            while start > 0 && is_word_char(self.rope.char(start - 1)) {
                start -= 1;
            }
            while end < len && is_word_char(self.rope.char(end)) {
                end += 1;
            }
        }
        self.cursor = Cursor {
            anchor: start,
            head: end,
            preferred_col: None,
        };
    }

    pub fn expand_selection(&mut self) -> bool {
        if self.ast.is_none() {
            return false;
        }
        self.ensure_ast();
        let range = self.cursor.range();
        let start_byte = self.rope.char_to_byte(range.start.min(self.rope.len_chars()));
        let end_byte = self.rope.char_to_byte(range.end.min(self.rope.len_chars()));
        let Some((new_sb, new_eb)) = self
            .ast
            .as_ref()
            .and_then(|ast| ast.expand_selection(start_byte, end_byte))
        else {
            return false;
        };
        let total_bytes = self.rope.len_bytes();
        let new_start = self.rope.byte_to_char(new_sb.min(total_bytes));
        let new_end = self.rope.byte_to_char(new_eb.min(total_bytes));
        if (new_start, new_end) == (range.start, range.end) {
            return false;
        }
        self.selection_history.push((self.cursor.anchor, self.cursor.head));
        self.cursor = Cursor {
            anchor: new_start,
            head: new_end,
            preferred_col: None,
        };
        true
    }

    pub fn shrink_selection(&mut self) -> bool {
        let Some((anchor, head)) = self.selection_history.pop() else {
            return false;
        };
        let max_c = self.rope.len_chars();
        self.cursor = Cursor {
            anchor: anchor.min(max_c),
            head: head.min(max_c),
            preferred_col: None,
        };
        true
    }

    #[allow(dead_code)]
    pub fn enclosing_block_lines(&mut self, line: usize) -> Option<(usize, usize)> {
        if self.ast.is_none() {
            return None;
        }
        self.ensure_ast();
        self.ast.as_ref()?.enclosing_block_lines(line)
    }

    pub fn replace_entire_text_formatted(&mut self, new_text: String) {
        let normalized = if new_text.contains("\r\n") {
            new_text.replace("\r\n", "\n")
        } else {
            new_text
        };
        let (old_line, old_col) = self.cursor_line_col();
        let total = self.rope.len_chars();
        self.apply_edit(0, total, &normalized, false);
        let target_line = old_line.min(self.line_count().saturating_sub(1));
        let line_len = self.line_text_clean(target_line).chars().count();
        let pos = self.rope.line_to_char(target_line) + old_col.min(line_len);
        self.cursor = Cursor::at(pos);
    }

    pub fn select_line_at(&mut self, line_idx: usize) {
        let line_idx = line_idx.min(self.line_count().saturating_sub(1));
        let start = self.rope.line_to_char(line_idx);
        let end = if line_idx + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line_idx + 1)
        } else {
            self.rope.len_chars()
        };
        self.cursor = Cursor {
            anchor: start,
            head: end,
            preferred_col: None,
        };
    }

    pub fn move_left(&mut self, select: bool, by_word: bool) {
        if !select && self.cursor.has_selection() && !by_word {
            let r = self.cursor.range();
            self.cursor = Cursor::at(r.start);
            return;
        }
        let new_head = if by_word {
            self.prev_word_boundary(self.cursor.head)
        } else {
            self.cursor.head.saturating_sub(1)
        };
        self.set_cursor_head(new_head, select, None);
    }

    pub fn move_right(&mut self, select: bool, by_word: bool) {
        if !select && self.cursor.has_selection() && !by_word {
            let r = self.cursor.range();
            self.cursor = Cursor::at(r.end);
            return;
        }
        let len = self.rope.len_chars();
        let new_head = if by_word {
            self.next_word_boundary(self.cursor.head)
        } else {
            (self.cursor.head + 1).min(len)
        };
        self.set_cursor_head(new_head, select, None);
    }

    pub fn move_vertical(&mut self, delta_lines: isize, select: bool) {
        let (cur_line, cur_col) = self.cursor_line_col();
        let target_col = self.cursor.preferred_col.unwrap_or(cur_col);
        let max_line = self.line_count().saturating_sub(1) as isize;
        let target_line = (cur_line as isize + delta_lines).clamp(0, max_line) as usize;
        let line_len = self.line_text_clean(target_line).chars().count();
        let new_head = self.rope.line_to_char(target_line) + target_col.min(line_len);
        self.set_cursor_head(new_head, select, Some(target_col));
    }

    pub fn move_home(&mut self, select: bool, to_file_start: bool) {
        if to_file_start {
            self.set_cursor_head(0, select, None);
            return;
        }
        let (line, col) = self.cursor_line_col();
        let line_start = self.rope.line_to_char(line);
        let line_str = self.line_text_clean(line);
        let first_non_ws = line_str
            .chars()
            .take_while(|c| c.is_whitespace())
            .count();
        let target_col = if col == first_non_ws || first_non_ws == line_str.chars().count() {
            0
        } else {
            first_non_ws
        };
        self.set_cursor_head(line_start + target_col, select, None);
    }

    pub fn move_end(&mut self, select: bool, to_file_end: bool) {
        if to_file_end {
            self.set_cursor_head(self.rope.len_chars(), select, None);
            return;
        }
        let (line, _) = self.cursor_line_col();
        let line_start = self.rope.line_to_char(line);
        let line_len = self.line_text_clean(line).chars().count();
        self.set_cursor_head(line_start + line_len, select, None);
    }

    pub fn set_cursor_head(&mut self, new_head: usize, select: bool, preferred_col: Option<usize>) {
        let clamped = new_head.min(self.rope.len_chars());
        if select {
            self.cursor.head = clamped;
            self.cursor.preferred_col = preferred_col;
        } else {
            self.cursor = Cursor {
                anchor: clamped,
                head: clamped,
                preferred_col,
            };
        }
    }

    pub fn find_matches(&self, query: &str, case_sensitive: bool) -> Vec<SearchMatch> {
        if query.is_empty() {
            return Vec::new();
        }
        let haystack = self.rope.to_string();
        let mut matches = Vec::new();
        if case_sensitive {
            let mut offset = 0usize;
            while let Some(found) = haystack[offset..].find(query) {
                let byte_start = offset + found;
                let byte_end = byte_start + query.len();
                matches.push(SearchMatch {
                    start: self.rope.byte_to_char(byte_start),
                    end: self.rope.byte_to_char(byte_end),
                });
                offset = byte_end.max(offset + 1);
            }
        } else {
            let lower_haystack = haystack.to_lowercase();
            let lower_query = query.to_lowercase();
            if lower_query.is_empty() {
                return Vec::new();
            }
            let mut offset = 0usize;
            while let Some(found) = lower_haystack[offset..].find(&lower_query) {
                let byte_start = offset + found;
                let byte_end = byte_start + lower_query.len();
                let char_start = lower_haystack[..byte_start].chars().count();
                let char_len = lower_query.chars().count();
                matches.push(SearchMatch {
                    start: char_start,
                    end: (char_start + char_len).min(self.rope.len_chars()),
                });
                offset = byte_end.max(offset + 1);
            }
        }
        matches
    }

    pub fn replace_range(&mut self, start: usize, end: usize, replacement: &str) {
        self.apply_edit(start, end, replacement, false);
        self.cursor = Cursor {
            anchor: start,
            head: start + replacement.chars().count(),
            preferred_col: None,
        };
    }

    pub fn replace_all(&mut self, query: &str, replacement: &str, case_sensitive: bool) -> usize {
        let matches = self.find_matches(query, case_sensitive);
        let count = matches.len();
        if count == 0 {
            return 0;
        }
        for m in matches.into_iter().rev() {
            self.apply_edit(m.start, m.end, replacement, false);
        }
        count
    }

    pub fn matching_bracket_pair(&self) -> Option<(usize, usize)> {
        let len = self.rope.len_chars();
        if len == 0 {
            return None;
        }
        let head = self.cursor.head;
        let check_positions = [head, head.saturating_sub(1)];
        for &pos in &check_positions {
            if pos >= len {
                continue;
            }
            let ch = self.rope.char(pos);
            let (target, forward) = match ch {
                '(' => (')', true),
                '[' => (']', true),
                '{' => ('}', true),
                ')' => ('(', false),
                ']' => ('[', false),
                '}' => ('{', false),
                _ => continue,
            };
            let mut depth = 0i32;
            let max_scan = 4000usize;
            if forward {
                for (steps, i) in (pos..len).enumerate() {
                    if steps > max_scan {
                        break;
                    }
                    let c = self.rope.char(i);
                    if c == ch {
                        depth += 1;
                    } else if c == target {
                        depth -= 1;
                        if depth == 0 {
                            return Some((pos, i));
                        }
                    }
                }
            } else {
                for (steps, i) in (0..=pos).rev().enumerate() {
                    if steps > max_scan {
                        break;
                    }
                    let c = self.rope.char(i);
                    if c == ch {
                        depth += 1;
                    } else if c == target {
                        depth -= 1;
                        if depth == 0 {
                            return Some((pos, i));
                        }
                    }
                }
            }
        }
        None
    }

    fn trim_trailing_whitespace(&mut self) {
        let mut changed = false;
        let mut new_text = String::with_capacity(self.rope.len_bytes());
        let total = self.rope.len_lines();
        for idx in 0..total {
            let line = self.rope.line(idx).to_string();
            let has_nl = line.ends_with('\n');
            let body = line.trim_end_matches(['\r', '\n']);
            let trimmed = body.trim_end_matches([' ', '\t']);
            if trimmed.len() != body.len() {
                changed = true;
            }
            new_text.push_str(trimmed);
            if has_nl {
                new_text.push('\n');
            }
        }
        if changed {
            let len = self.rope.len_chars();
            let old_cursor = self.cursor;
            self.apply_edit(0, len, &new_text, false);
            let new_len = self.rope.len_chars();
            self.cursor = Cursor {
                anchor: old_cursor.anchor.min(new_len),
                head: old_cursor.head.min(new_len),
                preferred_col: None,
            };
        }
    }

    fn prev_word_boundary(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let mut i = pos;
        while i > 0 && self.rope.char(i - 1).is_whitespace() {
            i -= 1;
        }
        if i > 0 && is_word_char(self.rope.char(i - 1)) {
            while i > 0 && is_word_char(self.rope.char(i - 1)) {
                i -= 1;
            }
        } else if i > 0 {
            while i > 0
                && !self.rope.char(i - 1).is_whitespace()
                && !is_word_char(self.rope.char(i - 1))
            {
                i -= 1;
            }
        }
        i
    }

    fn next_word_boundary(&self, pos: usize) -> usize {
        let len = self.rope.len_chars();
        if pos >= len {
            return len;
        }
        let mut i = pos;
        if is_word_char(self.rope.char(i)) {
            while i < len && is_word_char(self.rope.char(i)) {
                i += 1;
            }
        } else if !self.rope.char(i).is_whitespace() {
            while i < len
                && !self.rope.char(i).is_whitespace()
                && !is_word_char(self.rope.char(i))
            {
                i += 1;
            }
        }
        while i < len && self.rope.char(i).is_whitespace() && self.rope.char(i) != '\n' {
            i += 1;
        }
        i
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn matching_close(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_undo_redo_roundtrip() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.insert_text("hello world", false);
        assert_eq!(buf.rope.to_string(), "hello world");
        assert!(buf.dirty);

        assert!(buf.undo());
        assert_eq!(buf.rope.to_string(), "");
        assert!(!buf.dirty);

        assert!(buf.redo());
        assert_eq!(buf.rope.to_string(), "hello world");
        assert!(buf.dirty);
    }

    #[test]
    fn auto_indent_and_comment_toggle() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.set_path(PathBuf::from("main.rs"));
        buf.insert_text("fn main() {", false);
        buf.insert_newline(4, true);
        assert_eq!(buf.rope.to_string(), "fn main() {\n    ");

        buf.insert_text("let x = 1;", false);
        buf.toggle_line_comment();
        assert_eq!(buf.line_text_clean(1), "//     let x = 1;");
        buf.toggle_line_comment();
        assert_eq!(buf.line_text_clean(1), "    let x = 1;");
    }

    #[test]
    fn find_and_replace_all() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.insert_text("foo bar FOO baz foo", false);
        let matches = buf.find_matches("foo", false);
        assert_eq!(matches.len(), 3);
        let replaced = buf.replace_all("foo", "qux", true);
        assert_eq!(replaced, 2);
        assert_eq!(buf.rope.to_string(), "qux bar FOO baz qux");
    }

    #[test]
    fn expand_and_shrink_selection_uses_ast() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.set_path(PathBuf::from("test.rs"));
        buf.insert_text("fn demo() { let x = 1; }", false);
        buf.cursor = Cursor::at(16); // on `x`
        assert!(buf.expand_selection());
        let first_sel = buf.cursor.range();
        assert!(first_sel.len() >= 1);
        assert!(buf.expand_selection());
        let second_sel = buf.cursor.range();
        assert!(second_sel.len() > first_sel.len());
        assert!(buf.shrink_selection());
        assert_eq!(buf.cursor.range(), first_sel);
    }

    #[test]
    fn replace_entire_text_formatted_is_undoable() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.set_path(PathBuf::from("test.rs"));
        buf.insert_text("fn a(){let x=1;}", false);
        buf.replace_entire_text_formatted("fn a() {\n    let x = 1;\n}\n".to_string());
        assert_eq!(buf.rope.to_string(), "fn a() {\n    let x = 1;\n}\n");
        assert!(buf.undo());
        assert_eq!(buf.rope.to_string(), "fn a(){let x=1;}");
    }

    #[test]
    fn buffer_edge_cases_empty_undo_redo_and_selection() {
        let mut buf = TextBuffer::new_untitled(1);
        assert!(!buf.undo());
        assert!(!buf.redo());
        assert!(!buf.shrink_selection());
        assert!(!buf.expand_selection());
        buf.set_cursor_head(999, false, None);
        assert_eq!(buf.cursor.head, 0);
    }
}
