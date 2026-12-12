use crate::syntax::{HighlightSpan, TokenKind};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsLanguage {
    Rust,
    JavaScript,
    Jsx,
    TypeScript,
    Tsx,
    Json,
    Css,
    Html,
}

impl TsLanguage {
    pub fn from_path(path: Option<&Path>) -> Option<Self> {
        let ext = path?.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "js" | "mjs" | "cjs" => Some(Self::JavaScript),
            "jsx" => Some(Self::Jsx),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "json" | "jsonc" => Some(Self::Json),
            "css" | "scss" => Some(Self::Css),
            "html" | "htm" => Some(Self::Html),
            _ => None,
        }
    }

    fn language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::JavaScript | Self::Jsx => tree_sitter_javascript::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Json => tree_sitter_json::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
            Self::Html => tree_sitter_html::LANGUAGE.into(),
        }
    }

    fn highlight_query(self) -> &'static Query {
        match self {
            Self::Rust => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    Query::new(&Self::Rust.language(), tree_sitter_rust::HIGHLIGHTS_QUERY)
                        .expect("valid rust tree-sitter highlights query")
                })
            }
            Self::JavaScript => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    Query::new(
                        &Self::JavaScript.language(),
                        tree_sitter_javascript::HIGHLIGHT_QUERY,
                    )
                    .expect("valid js tree-sitter highlights query")
                })
            }
            Self::Jsx => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    let src = format!(
                        "{}\n{}",
                        tree_sitter_javascript::HIGHLIGHT_QUERY,
                        tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
                    );
                    Query::new(&Self::Jsx.language(), &src)
                        .expect("valid jsx tree-sitter highlights query")
                })
            }
            Self::TypeScript => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    let src = format!(
                        "{}\n{}",
                        tree_sitter_javascript::HIGHLIGHT_QUERY,
                        tree_sitter_typescript::HIGHLIGHTS_QUERY
                    );
                    Query::new(&Self::TypeScript.language(), &src)
                        .expect("valid ts tree-sitter highlights query")
                })
            }
            Self::Tsx => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    let src = format!(
                        "{}\n{}\n{}",
                        tree_sitter_javascript::HIGHLIGHT_QUERY,
                        tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                        tree_sitter_typescript::HIGHLIGHTS_QUERY
                    );
                    Query::new(&Self::Tsx.language(), &src)
                        .expect("valid tsx tree-sitter highlights query")
                })
            }
            Self::Json => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    Query::new(&Self::Json.language(), tree_sitter_json::HIGHLIGHTS_QUERY)
                        .expect("valid json tree-sitter highlights query")
                })
            }
            Self::Css => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    Query::new(&Self::Css.language(), tree_sitter_css::HIGHLIGHTS_QUERY)
                        .expect("valid css tree-sitter highlights query")
                })
            }
            Self::Html => {
                static Q: OnceLock<Query> = OnceLock::new();
                Q.get_or_init(|| {
                    Query::new(&Self::Html.language(), tree_sitter_html::HIGHLIGHTS_QUERY)
                        .expect("valid html tree-sitter highlights query")
                })
            }
        }
    }
}

pub struct AstDocument {
    lang: TsLanguage,
    parser: Parser,
    tree: Option<Tree>,
}

impl AstDocument {
    pub fn new(path: Option<&Path>) -> Option<Self> {
        let lang = TsLanguage::from_path(path)?;
        let mut parser = Parser::new();
        parser.set_language(&lang.language()).ok()?;
        Some(Self {
            lang,
            parser,
            tree: None,
        })
    }

    pub fn parse(&mut self, text: &str) {
        self.tree = self.parser.parse(text, None);
    }

    pub fn expand_selection(&self, start_byte: usize, end_byte: usize) -> Option<(usize, usize)> {
        let tree = self.tree.as_ref()?;
        let root = tree.root_node();
        let mut node = root.descendant_for_byte_range(start_byte, end_byte)?;
        while node.start_byte() >= start_byte && node.end_byte() <= end_byte {
            let Some(parent) = node.parent() else {
                break;
            };
            node = parent;
        }
        let s = node.start_byte();
        let e = node.end_byte();
        if s < start_byte || e > end_byte {
            Some((s, e))
        } else {
            None
        }
    }

    #[allow(dead_code)]
    pub fn enclosing_block_lines(&self, line: usize) -> Option<(usize, usize)> {
        let tree = self.tree.as_ref()?;
        let point = tree_sitter::Point::new(line, 0);
        let mut node = tree.root_node().descendant_for_point_range(point, point)?;
        loop {
            let sr = node.start_position().row;
            let er = node.end_position().row;
            if er > sr && is_scope_node_kind(node.kind()) {
                return Some((sr, er));
            }
            let Some(p) = node.parent() else {
                break;
            };
            node = p;
        }
        None
    }

    pub fn highlight_lines(&self, text: &str) -> Vec<Vec<HighlightSpan>> {
        let mut line_starts = vec![0usize];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        let line_count = line_starts.len();
        let mut line_tokens: Vec<Vec<TokenKind>> = (0..line_count)
            .map(|li| {
                let start = line_starts[li];
                let end = line_starts
                    .get(li + 1)
                    .copied()
                    .unwrap_or(text.len())
                    .saturating_sub(if li + 1 < line_count { 1 } else { 0 });
                vec![TokenKind::Plain; end.saturating_sub(start)]
            })
            .collect();

        if let Some(tree) = &self.tree {
            let query = self.lang.highlight_query();
            let capture_names = query.capture_names();
            let mut cursor = QueryCursor::new();
            let mut matches = cursor.matches(query, tree.root_node(), text.as_bytes());
            while let Some(m) = matches.next() {
                for cap in m.captures {
                    let kind = capture_to_token_kind(capture_names[cap.index as usize]);
                    if kind == TokenKind::Plain {
                        continue;
                    }
                    let start = cap.node.start_byte();
                    let end = cap.node.end_byte().min(text.len());
                    if end <= start {
                        continue;
                    }
                    let first_line = line_starts
                        .partition_point(|&ls| ls <= start)
                        .saturating_sub(1);
                    let last_line = line_starts
                        .partition_point(|&ls| ls < end)
                        .saturating_sub(1);
                    for li in first_line..=last_line {
                        let ls = line_starts[li];
                        let len = line_tokens[li].len();
                        let s_local = start.saturating_sub(ls).min(len);
                        let e_local = end.saturating_sub(ls).min(len);
                        for slot in &mut line_tokens[li][s_local..e_local] {
                            *slot = kind;
                        }
                    }
                }
            }
        }

        line_tokens
            .into_iter()
            .map(|kinds| {
                if kinds.is_empty() {
                    return Vec::new();
                }
                let mut spans = Vec::new();
                let mut cur_kind = kinds[0];
                let mut cur_len = 1usize;
                for k in kinds.into_iter().skip(1) {
                    if k == cur_kind {
                        cur_len += 1;
                    } else {
                        spans.push(HighlightSpan {
                            len: cur_len,
                            kind: cur_kind,
                        });
                        cur_kind = k;
                        cur_len = 1;
                    }
                }
                spans.push(HighlightSpan {
                    len: cur_len,
                    kind: cur_kind,
                });
                spans
            })
            .collect()
    }

    pub fn error_ranges_by_line(&self, text: &str) -> Vec<Vec<Range<usize>>> {
        let mut line_starts = vec![0usize];
        for (i, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(i + 1);
            }
        }
        let mut ranges = vec![Vec::new(); line_starts.len()];
        let Some(tree) = &self.tree else {
            return ranges;
        };

        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            let is_error = node.is_error();
            let is_missing = node.is_missing();
            if is_error || is_missing {
                let start = node.start_byte().min(text.len());
                let mut end = node.end_byte().min(text.len());
                if end <= start && start < text.len() {
                    end = start + 1;
                }
                let first_line = line_starts
                    .partition_point(|&line_start| line_start <= start)
                    .saturating_sub(1);
                if end == start && is_missing {
                    let line_start = line_starts[first_line];
                    let local = start.saturating_sub(line_start);
                    ranges[first_line].push(local..local);
                } else if end > start {
                    let last_line = line_starts
                        .partition_point(|&line_start| line_start < end)
                        .saturating_sub(1);
                    for line in first_line..=last_line.min(ranges.len().saturating_sub(1)) {
                        let line_start = line_starts[line];
                        let line_end = line_starts
                            .get(line + 1)
                            .copied()
                            .unwrap_or(text.len())
                            .saturating_sub(usize::from(line + 1 < line_starts.len()));
                        let local_start = start.saturating_sub(line_start).min(line_end - line_start);
                        let local_end = end.saturating_sub(line_start).min(line_end - line_start);
                        if local_end > local_start {
                            ranges[line].push(local_start..local_end);
                        }
                    }
                }
                // Avoid underlining all descendants of a recovery ERROR node.
                if is_error {
                    continue;
                }
            }
            for child_index in (0..node.child_count()).rev() {
                if let Some(child) = node.child(child_index) {
                    stack.push(child);
                }
            }
        }

        for line_ranges in &mut ranges {
            line_ranges.sort_by_key(|range| range.start);
            let mut merged: Vec<Range<usize>> = Vec::with_capacity(line_ranges.len());
            for range in line_ranges.drain(..) {
                if let Some(last) = merged.last_mut()
                    && range.start <= last.end
                {
                    last.end = last.end.max(range.end);
                } else {
                    merged.push(range);
                }
            }
            *line_ranges = merged;
        }
        ranges
    }
}

#[allow(dead_code)]
fn is_scope_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "block"
            | "statement_block"
            | "function_item"
            | "function_declaration"
            | "function_definition"
            | "method_definition"
            | "arrow_function"
            | "impl_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "mod_item"
            | "match_expression"
            | "if_expression"
            | "if_statement"
            | "for_expression"
            | "for_statement"
            | "while_expression"
            | "loop_expression"
            | "object"
            | "array"
            | "jsx_element"
    )
}

fn capture_to_token_kind(name: &str) -> TokenKind {
    if name.starts_with("comment") {
        return TokenKind::Comment;
    }
    if name.starts_with("string") {
        return TokenKind::String;
    }
    if name.starts_with("number") || name.starts_with("float") {
        return TokenKind::Number;
    }
    if name.starts_with("constant") || name == "boolean" || name == "variable.builtin" {
        return TokenKind::Constant;
    }
    if name.starts_with("keyword") {
        return TokenKind::Keyword;
    }
    if name.starts_with("operator") {
        return TokenKind::Operator;
    }
    if name.starts_with("function")
        || name.starts_with("method")
        || name == "constructor"
    {
        return TokenKind::Function;
    }
    if name.starts_with("type") {
        return TokenKind::Type;
    }
    if name.starts_with("property")
        || name.starts_with("attribute")
        || name.starts_with("tag")
        || name == "label"
    {
        return TokenKind::Attribute;
    }
    if name.starts_with("punctuation") {
        return TokenKind::Punctuation;
    }
    if name.starts_with("variable") {
        return TokenKind::Variable;
    }
    TokenKind::Plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treesitter_rust_ast_highlights_and_expands_selection() {
        let mut ast = AstDocument::new(Some(Path::new("src/main.rs"))).unwrap();
        let src = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
        ast.parse(src);

        let lines = ast.highlight_lines(src);
        assert!(lines[0].iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(lines[0].iter().any(|s| s.kind == TokenKind::Function));
        assert!(lines[0].iter().any(|s| s.kind == TokenKind::Type));

        let pos = src.find("a + b").unwrap();
        let (s1, e1) = ast.expand_selection(pos, pos).unwrap();
        assert_eq!(&src[s1..e1], "a");
        let (s2, e2) = ast.expand_selection(s1, e1).unwrap();
        assert_eq!(&src[s2..e2], "a + b");
    }

    #[test]
    fn treesitter_handles_empty_malformed_and_unicode_input() {
        let mut ast = AstDocument::new(Some(Path::new("broken.rs"))).unwrap();
        ast.parse("");
        assert_eq!(ast.highlight_lines("").len(), 1);
        assert_eq!(ast.expand_selection(0, 0), None);

        let weird = "fn cafÃ©() { let s = \"ðŸš€\"; let broken = ((((;";
        ast.parse(weird);
        let lines = ast.highlight_lines(weird);
        assert_eq!(lines.len(), 1);
        let total_bytes: usize = lines[0].iter().map(|s| s.len).sum();
        assert_eq!(total_bytes, weird.len());
    }
}
