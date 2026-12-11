use crate::theme::ThemePalette;
use gpui::Hsla;
use std::path::Path;
use std::sync::OnceLock;
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Comment,
    Keyword,
    String,
    Number,
    Function,
    Type,
    Variable,
    Constant,
    Operator,
    Punctuation,
    Attribute,
}

impl TokenKind {
    pub fn color(self, theme: &ThemePalette) -> Hsla {
        match self {
            TokenKind::Plain => theme.text_primary,
            TokenKind::Comment => theme.syn_comment,
            TokenKind::Keyword => theme.syn_keyword,
            TokenKind::String => theme.syn_string,
            TokenKind::Number => theme.syn_number,
            TokenKind::Function => theme.syn_function,
            TokenKind::Type => theme.syn_type,
            TokenKind::Variable => theme.syn_variable,
            TokenKind::Constant => theme.syn_constant,
            TokenKind::Operator => theme.syn_operator,
            TokenKind::Punctuation => theme.syn_punctuation,
            TokenKind::Attribute => theme.syn_attribute,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub len: usize,
    pub kind: TokenKind,
}

#[derive(Debug, Clone)]
struct CachedLine {
    spans: Vec<HighlightSpan>,
    end_state: ParseState,
}

pub struct SyntaxHighlighter {
    syntax: &'static SyntaxReference,
    language_name: String,
    comment_prefix: &'static str,
    use_js_enhancer: bool,
    cached_lines: Vec<CachedLine>,
}

impl SyntaxHighlighter {
    pub fn for_path(path: Option<&Path>) -> Self {
        let ss = syntax_set();
        let syntax = path
            .and_then(|p| detect_syntax(ss, p))
            .unwrap_or_else(|| ss.find_syntax_plain_text());
        let ext_lower = path
            .and_then(|p| p.extension().and_then(|e| e.to_str()))
            .map(|e| e.to_ascii_lowercase());
        let file_name_lower = path
            .and_then(|p| p.file_name().and_then(|n| n.to_str()))
            .map(|n| n.to_ascii_lowercase());
        let is_plain_text = syntax.name == "Plain Text"
            && match ext_lower.as_deref() {
                Some("txt" | "log" | "lock") => true,
                Some(_) => false,
                None => !matches!(
                    file_name_lower.as_deref(),
                    Some(".gitignore" | ".gitattributes" | ".gitmodules" | ".env" | ".editorconfig")
                ),
            };
        let use_js_enhancer = !is_plain_text
            && matches!(
                ext_lower.as_deref(),
                Some("js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts")
            );
        let language_name = path
            .and_then(|p| custom_language_name(p))
            .unwrap_or_else(|| display_language_name(&syntax.name));
        let comment_prefix = path
            .and_then(|p| custom_comment_prefix(p))
            .unwrap_or_else(|| comment_prefix_for_language(&syntax.name));
        Self {
            syntax,
            language_name,
            comment_prefix,
            use_js_enhancer,
            cached_lines: Vec::new(),
        }
    }

    pub fn language_name(&self) -> &str {
        &self.language_name
    }

    pub fn comment_prefix(&self) -> &'static str {
        self.comment_prefix
    }

    pub fn invalidate_from(&mut self, from_line: usize) {
        if from_line < self.cached_lines.len() {
            self.cached_lines.truncate(from_line);
        }
    }

    pub fn spans_for_line<'a, F>(&mut self, line_idx: usize, mut get_line: F) -> &[HighlightSpan]
    where
        F: FnMut(usize) -> String,
    {
        if line_idx < self.cached_lines.len() {
            return &self.cached_lines[line_idx].spans;
        }

        let ss = syntax_set();
        let mut state = self
            .cached_lines
            .last()
            .map(|c| c.end_state.clone())
            .unwrap_or_else(|| ParseState::new(self.syntax));

        for idx in self.cached_lines.len()..=line_idx {
            let line_with_nl = get_line(idx);
            let mut line_str = line_with_nl.as_str();
            let clean_len = line_str.trim_end_matches(['\r', '\n']).len();

            let owned;
            if !line_str.ends_with('\n') {
                owned = format!("{}\n", &line_str[..clean_len]);
                line_str = &owned;
            }

            let spans = highlight_single_line(
                ss,
                &mut state,
                line_str,
                clean_len,
                self.use_js_enhancer,
            );
            self.cached_lines.push(CachedLine {
                spans,
                end_state: state.clone(),
            });
        }

        &self.cached_lines[line_idx].spans
    }
}

#[inline]
pub(crate) fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

#[inline]
fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn highlight_single_line(
    ss: &SyntaxSet,
    state: &mut ParseState,
    line_with_nl: &str,
    clean_len: usize,
    enhance_tokens: bool,
) -> Vec<HighlightSpan> {
    if clean_len == 0 {
        let _ = state.parse_line(line_with_nl, ss);
        return Vec::new();
    }

    let Ok(ops) = state.parse_line(line_with_nl, ss) else {
        return vec![HighlightSpan {
            len: clean_len,
            kind: TokenKind::Plain,
        }];
    };

    let mut stack = ScopeStack::new();
    let mut raw_spans: Vec<HighlightSpan> = Vec::new();
    let mut pos = 0usize;

    for (byte_offset, op) in ops {
        let clamped = byte_offset.min(clean_len);
        if clamped > pos {
            let kind = classify_scope(&stack);
            push_span(&mut raw_spans, clamped - pos, kind);
            pos = clamped;
        }
        let _ = stack.apply(&op);
        if pos >= clean_len {
            break;
        }
    }

    if pos < clean_len {
        let kind = classify_scope(&stack);
        push_span(&mut raw_spans, clean_len - pos, kind);
    }

    if !enhance_tokens {
        return raw_spans;
    }

    let clean_line = &line_with_nl[..floor_char_boundary(line_with_nl, clean_len)];
    let clean_len = clean_line.len();
    let mut spans: Vec<HighlightSpan> = Vec::with_capacity(raw_spans.len() * 2);
    let mut cur = 0usize;

    for sp in raw_spans {
        let end = ceil_char_boundary(clean_line, (cur + sp.len).min(clean_len));
        if end <= cur {
            continue;
        }
        match sp.kind {
            TokenKind::Comment => push_span(&mut spans, end - cur, TokenKind::Comment),
            TokenKind::String => {
                let before = clean_line[..cur].trim_end();
                let after = clean_line[end..].trim_start();
                let slice = &clean_line[cur..end];
                let inner = slice
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| slice.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .or_else(|| slice.strip_prefix('`').and_then(|s| s.strip_suffix('`')))
                    .unwrap_or(slice);
                let kind = if after.starts_with(':') {
                    TokenKind::Attribute
                } else if inner.starts_with("./")
                    || inner.starts_with("../")
                    || inner.starts_with('/')
                    || before.ends_with("from")
                    || before.ends_with("import")
                    || before.ends_with("import(")
                    || before.ends_with("require(")
                    || before.ends_with("include")
                {
                    TokenKind::String
                } else if (before.ends_with('=')
                    && !before.ends_with("==")
                    && !before.ends_with("!="))
                    || before.ends_with("===")
                    || before.ends_with("==")
                    || before.ends_with("!==")
                    || before.ends_with("!=")
                    || before.ends_with("||")
                    || before.ends_with("??")
                    || before.ends_with('|')
                    || after.starts_with('|')
                    || before.ends_with('?')
                {
                    TokenKind::Variable
                } else if before.ends_with(':')
                    && (inner.starts_with('#') || (inner.len() <= 26 && !inner.ends_with('.')))
                {
                    TokenKind::Variable
                } else {
                    TokenKind::String
                };
                push_span(&mut spans, end - cur, kind);
            }
            _ => {
                tokenize_popping_slice(clean_line, cur, end, &mut spans);
            }
        }
        cur = end;
    }

    spans
}

fn tokenize_popping_slice(
    line: &str,
    start: usize,
    end: usize,
    out: &mut Vec<HighlightSpan>,
) {
    let mut i = floor_char_boundary(line, start);
    let end = floor_char_boundary(line, end);
    while i < end {
        let rest = &line[i..end];
        let Some(ch) = rest.chars().next() else {
            break;
        };

        // Whitespace
        if ch.is_whitespace() {
            let len = rest
                .char_indices()
                .find(|&(_, c)| !c.is_whitespace())
                .map(|(b, _)| b)
                .unwrap_or(rest.len());
            push_span(out, len, TokenKind::Plain);
            i += len;
            continue;
        }

        // Line comments
        if rest.starts_with("//") || (ch == '#' && !is_hex_color_after(rest)) {
            let next_c = rest[ch.len_utf8()..].chars().next();
            if ch == '/' || (ch == '#' && next_c.is_none_or(|c| c == ' ' || c == '\t' || c == '#')) {
                push_span(out, end - i, TokenKind::Comment);
                break;
            }
        }

        if ch == '#' && is_hex_color_after(rest) {
            let len = 1 + rest[1..]
                .char_indices()
                .find(|&(_, c)| !c.is_ascii_hexdigit())
                .map(|(b, _)| b)
                .unwrap_or(rest.len() - 1);
            push_span(out, len, TokenKind::Variable);
            i += len;
            continue;
        }

        if ch == '\''
            && let Some(next) = rest[1..].chars().next()
            && (next.is_ascii_alphabetic() || next == '_')
        {
            let rest_after = &rest[1..];
            let id_len = rest_after
                .char_indices()
                .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_'))
                .map(|(b, _)| b)
                .unwrap_or(rest_after.len());
            let after_id = &rest_after[id_len..];
            if !after_id.starts_with('\'') {
                push_span(out, 1 + id_len, TokenKind::Type);
                i += 1 + id_len;
                continue;
            }
        }

        if ch == '@'
            && let Some(next) = rest[1..].chars().next()
            && (next.is_ascii_alphabetic() || next == '_')
        {
            let len = 1 + rest[1..]
                .char_indices()
                .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .map(|(b, _)| b)
                .unwrap_or(rest.len() - 1);
            push_span(out, len, TokenKind::Keyword);
            i += len;
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let len = rest
                .char_indices()
                .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
                .map(|(b, _)| b)
                .unwrap_or(rest.len());
            push_span(out, len, TokenKind::Number);
            i += len;
            continue;
        }

        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let len = rest
                .char_indices()
                .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
                .map(|(b, _)| b)
                .unwrap_or(rest.len());
            let word = &line[i..i + len];
            let trimmed_before = line[..i].trim_end();
            let prev_non_ws = trimmed_before.chars().last();
            let after_close_tag = trimmed_before.ends_with("</");
            let after_slice = &line[i + len..];
            let after_trimmed = after_slice.trim_start();
            let next_char = after_trimmed.chars().next();

            let kind = classify_identifier(word, prev_non_ws, after_close_tag, after_trimmed, next_char);
            push_span(out, len, kind);
            i += len;
            continue;
        }

        if rest.starts_with("===")
            || rest.starts_with("!==")
            || rest.starts_with("=>")
            || rest.starts_with("==")
            || rest.starts_with("!=")
            || rest.starts_with("<=")
            || rest.starts_with(">=")
            || rest.starts_with("&&")
            || rest.starts_with("||")
            || rest.starts_with("??")
            || rest.starts_with("</")
            || rest.starts_with("/>")
        {
            let len = if rest.starts_with("===") || rest.starts_with("!==") {
                3
            } else {
                2
            };
            push_span(out, len, TokenKind::Operator);
            i += len;
            continue;
        }

        let clen = ch.len_utf8();
        let kind = if matches!(
            ch,
            '=' | '+' | '-' | '*' | '/' | '%' | '!' | '&' | '^' | '~' | '<' | '>'
        ) {
            TokenKind::Operator
        } else {
            TokenKind::Punctuation
        };
        push_span(out, clen, kind);
        i += clen;
    }
}

fn is_hex_color_after(s: &str) -> bool {
    let hex_len = s[1..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .count();
    matches!(hex_len, 3 | 4 | 6 | 8)
}

fn classify_identifier(
    word: &str,
    prev_non_ws: Option<char>,
    after_close_tag: bool,
    after_trimmed: &str,
    next_char: Option<char>,
) -> TokenKind {
    if next_char == Some(':')
        && !after_trimmed.starts_with("::")
        && matches!(prev_non_ws, Some('{') | Some(','))
    {
        return TokenKind::Attribute;
    }

    match word {
        "import" | "from" => return TokenKind::String,
        "const" | "let" | "var" | "export" | "default" | "function" | "async" | "await"
        | "return" | "if" | "else" | "for" | "while" | "loop" | "match" | "switch" | "case"
        | "break" | "continue" | "try" | "catch" | "finally" | "throw" | "new" | "typeof"
        | "instanceof" | "interface" | "type" | "enum" | "implements" | "extends" | "pub"
        | "fn" | "struct" | "impl" | "trait" | "use" | "mod" | "mut" | "ref" | "where" | "in"
        | "as" | "def" | "class" | "elif" | "yield" | "with" | "pass" | "go" | "func"
        | "package" | "unsafe" | "extern" | "dyn" | "move" | "static" | "readonly" => {
            return TokenKind::Keyword;
        }
        "true" | "false" | "null" | "undefined" | "None" | "Some" | "Ok" | "Err" | "self"
        | "Self" | "this" | "super" | "crate" => {
            return TokenKind::Constant;
        }
        "string" | "number" | "boolean" | "void" | "any" | "unknown" | "never" | "u8" | "u16"
        | "u32" | "u64" | "u128" | "i8" | "i16" | "i32" | "i64" | "i128" | "f32" | "f64"
        | "usize" | "isize" | "bool" | "str" | "char" => {
            return TokenKind::Type;
        }
        _ => {}
    }

    if next_char == Some('(')
        || after_trimmed.starts_with("!(")
        || after_trimmed.starts_with("::<")
        || (word.starts_with("use")
            && word.as_bytes().get(3).is_some_and(|b| b.is_ascii_uppercase()))
    {
        return TokenKind::Function;
    }

    if next_char == Some(':') && !after_trimmed.starts_with("::") {
        return TokenKind::Attribute;
    }

    if prev_non_ws == Some('<') || after_close_tag {
        return if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            TokenKind::Type
        } else {
            TokenKind::Attribute
        };
    }

    if prev_non_ws == Some('.') {
        return TokenKind::Attribute;
    }

    // ALL_CAPS constant
    if word.len() >= 2
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && word.chars().any(|c| c.is_ascii_uppercase())
    {
        return TokenKind::Constant;
    }

    if word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
    {
        return TokenKind::Type;
    }

    TokenKind::Variable
}

fn push_span(spans: &mut Vec<HighlightSpan>, len: usize, kind: TokenKind) {
    if len == 0 {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
    {
        last.len += len;
    } else {
        spans.push(HighlightSpan { len, kind });
    }
}

fn classify_scope(stack: &ScopeStack) -> TokenKind {
    let mut dict_key_ctx = false;
    for scope in stack.scopes.iter() {
        let s = scope.build_string();
        if s.starts_with("meta.structure.dictionary.key") || s.starts_with("meta.mapping.key") {
            dict_key_ctx = true;
        } else if s.starts_with("meta.structure.dictionary.value")
            || s.starts_with("meta.mapping.value")
        {
            dict_key_ctx = false;
        }
    }

    for scope in stack.scopes.iter().rev() {
        let s = scope.build_string();
        if s.starts_with("comment") || s.starts_with("markup.quote") {
            return TokenKind::Comment;
        }
        if s.starts_with("markup.raw") {
            return TokenKind::Attribute;
        }
        if s.starts_with("markup.underline.link") || s.starts_with("string.other.link") {
            return TokenKind::Variable;
        }
        if s.starts_with("punctuation.definition.heading") {
            return TokenKind::Keyword;
        }
        if s.starts_with("entity.name.section") || s.starts_with("markup.heading") {
            return TokenKind::Function;
        }
        if s.starts_with("markup.bold") {
            return TokenKind::Type;
        }
        if s.starts_with("markup.italic") {
            return TokenKind::String;
        }
        if s.starts_with("punctuation.definition.list") || s.starts_with("markup.list") {
            return TokenKind::Operator;
        }
        if s.starts_with("meta.separator") {
            return TokenKind::Comment;
        }
        if dict_key_ctx
            && (s.starts_with("string")
                || s.starts_with("punctuation.definition.string")
                || s.starts_with("punctuation.support.type.property-name"))
        {
            return TokenKind::Attribute;
        }
        if s.starts_with("support.type.property-name")
            || s.starts_with("meta.attribute")
            || s.starts_with("meta.annotation")
            || s.starts_with("variable.annotation")
            || s.starts_with("entity.other.attribute-name")
            || s.starts_with("entity.name.tag")
            || s.starts_with("variable.other.member")
            || s.starts_with("variable.other.property")
            || s.starts_with("meta.object-literal.key")
        {
            return TokenKind::Attribute;
        }
        if s.starts_with("punctuation.definition.string") || s.starts_with("string") {
            return TokenKind::String;
        }
        if s.starts_with("constant.numeric") || s.starts_with("keyword.other.unit") {
            return TokenKind::Number;
        }
        if s.starts_with("constant.language")
            || s.starts_with("constant.character")
            || s.starts_with("constant.other")
            || s.starts_with("support.constant")
        {
            return TokenKind::Constant;
        }
        if s.starts_with("keyword.operator") || s.starts_with("punctuation.definition.tag") {
            return TokenKind::Operator;
        }
        if s.starts_with("storage.type.primitive") {
            return TokenKind::Type;
        }
        if s.starts_with("keyword") || s.starts_with("storage") {
            return TokenKind::Keyword;
        }
        if s.starts_with("entity.name.function")
            || s.starts_with("support.function")
            || s.starts_with("support.macro")
            || s.starts_with("entity.name.macro")
            || s.starts_with("variable.function")
        {
            return TokenKind::Function;
        }
        if s.starts_with("entity.name.type")
            || s.starts_with("entity.name.struct")
            || s.starts_with("entity.name.enum")
            || s.starts_with("entity.name.trait")
            || s.starts_with("entity.name.impl")
            || s.starts_with("entity.name.class")
            || s.starts_with("entity.other.inherited-class")
            || s.starts_with("support.type")
            || s.starts_with("support.class")
        {
            return TokenKind::Type;
        }
        if s.starts_with("punctuation") {
            return TokenKind::Punctuation;
        }
        if s.starts_with("variable") {
            return TokenKind::Variable;
        }
    }
    TokenKind::Plain
}

fn detect_syntax<'a>(ss: &'a SyntaxSet, path: &Path) -> Option<&'a SyntaxReference> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if name.eq_ignore_ascii_case("Cargo.toml") || name.ends_with(".toml") {
            return ss.find_syntax_by_extension("toml").or_else(|| ss.find_syntax_by_extension("ini"));
        }
        if name.eq_ignore_ascii_case("Cargo.lock") {
            return ss.find_syntax_by_extension("toml");
        }
        if let Some(s) = ss.find_syntax_by_token(name) {
            return Some(s);
        }
    }
    let ext = path.extension().and_then(|e| e.to_str())?;
    match ext.to_ascii_lowercase().as_str() {
        "tsx" => ss
            .find_syntax_by_extension("tsx")
            .or_else(|| ss.find_syntax_by_extension("js")),
        "ts" | "mts" | "cts" => ss
            .find_syntax_by_extension("ts")
            .or_else(|| ss.find_syntax_by_extension("js")),
        "jsx" => ss
            .find_syntax_by_extension("jsx")
            .or_else(|| ss.find_syntax_by_extension("js")),
        "cjs" | "mjs" => ss.find_syntax_by_extension("js"),
        "mdx" | "markdown" => ss.find_syntax_by_extension("md"),
        "scss" | "sass" => ss.find_syntax_by_extension("css"),
        "jsonc" => ss.find_syntax_by_extension("json"),
        "toml" => ss
            .find_syntax_by_extension("toml")
            .or_else(|| ss.find_syntax_by_extension("ini")),
        _ => ss.find_syntax_by_extension(ext),
    }
}

fn custom_language_name(path: &Path) -> Option<String> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        match name.to_ascii_lowercase().as_str() {
            ".gitignore" => return Some("Git Ignore".to_string()),
            ".gitattributes" => return Some("Git Attributes".to_string()),
            ".env" => return Some("Dotenv".to_string()),
            _ => {}
        }
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "tsx" => Some("TypeScript React".to_string()),
        "ts" | "mts" | "cts" => Some("TypeScript".to_string()),
        "jsx" => Some("JavaScript React".to_string()),
        "cjs" | "mjs" => Some("JavaScript".to_string()),
        "mdx" => Some("MDX".to_string()),
        "scss" => Some("SCSS".to_string()),
        "sass" => Some("Sass".to_string()),
        "toml" => Some("TOML".to_string()),
        "jsonc" => Some("JSON with Comments".to_string()),
        _ => None,
    }
}

fn custom_comment_prefix(path: &Path) -> Option<&'static str> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str())
        && matches!(
            name.to_ascii_lowercase().as_str(),
            ".gitignore" | ".gitattributes" | ".env"
        )
    {
        return Some("# ");
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "ts" | "tsx" | "js" | "jsx" | "mts" | "cts" | "rs" | "jsonc" => Some("// "),
        "toml" => Some("# "),
        _ => None,
    }
}

fn display_language_name(raw: &str) -> String {
    match raw {
        "Plain Text" => "Plain Text".to_string(),
        "JavaScript (Babel)" => "JavaScript".to_string(),
        "Bourne Again Shell (bash)" => "Shell".to_string(),
        other => other.to_string(),
    }
}

fn comment_prefix_for_language(raw: &str) -> &'static str {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("python")
        || lower.contains("ruby")
        || lower.contains("yaml")
        || lower.contains("toml")
        || lower.contains("ini")
        || lower.contains("bash")
        || lower.contains("shell")
        || lower.contains("makefile")
    {
        "# "
    } else if lower.contains("sql") || lower.contains("lua") || lower.contains("haskell") {
        "-- "
    } else {
        "// "
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popping_highlighter_colors_tsx_and_rust_tokens() {
        let mut hl = SyntaxHighlighter::for_path(Some(Path::new("CommandPalette.tsx")));
        assert_eq!(hl.language_name(), "TypeScript React");
        let line = "export const quickCommands = [ { id: 1, item: workspaceConfig } ];";
        let spans = hl.spans_for_line(0, |_| line.to_string()).to_vec();
        let total: usize = spans.iter().map(|s| s.len).sum();
        assert_eq!(total, line.len());
        assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Variable));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Attribute));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Number));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Operator));

        let jsx = "<div className=\"relative\">";
        let jsx_spans = hl.spans_for_line(1, |_| jsx.to_string()).to_vec();
        let jsx_total: usize = jsx_spans.iter().map(|s| s.len).sum();
        assert_eq!(jsx_total, jsx.len());
        assert_eq!(jsx_spans[0].kind, TokenKind::Operator);
        assert_eq!(jsx_spans[1].kind, TokenKind::Attribute);
        assert_eq!(jsx_spans[2].kind, TokenKind::Plain);
        assert_eq!(jsx_spans[3].kind, TokenKind::Variable);
        assert_eq!(jsx_spans[4].kind, TokenKind::Operator);
        assert_eq!(jsx_spans[5].kind, TokenKind::Variable);
        assert_eq!(jsx_spans[6].kind, TokenKind::Operator);

        let obj_line = "const x = ({ default: m.View });";
        let obj_spans = hl.spans_for_line(2, |_| obj_line.to_string()).to_vec();
        assert!(
            obj_spans.iter().any(|s| s.kind == TokenKind::Attribute),
            "default object key should highlight as Attribute"
        );

        let badge = "const tone = status === \"active\" ? \"#6fb975\" : \"#71717a\";";
        let badge_spans = hl.spans_for_line(3, |_| badge.to_string()).to_vec();
        assert!(badge_spans.iter().all(|s| s.kind != TokenKind::String));
        assert!(badge_spans.iter().any(|s| s.kind == TokenKind::Punctuation));
        assert!(badge_spans.iter().any(|s| s.kind == TokenKind::Operator));

        let utf8_line = "const title = 'â€¢ â†’ âœ“ Ready â€” AppShell'; // âœ“ done ðŸš€";
        let utf8_spans = hl.spans_for_line(4, |_| utf8_line.to_string()).to_vec();
        assert_eq!(utf8_spans.iter().map(|s| s.len).sum::<usize>(), utf8_line.len());

        let md_line = "âœ“ item â€” foo";
        let mut ts_hl = SyntaxHighlighter::for_path(Some(Path::new("file.ts")));
        let md_spans = ts_hl.spans_for_line(0, |_| md_line.to_string()).to_vec();
        assert_eq!(md_spans.iter().map(|s| s.len).sum::<usize>(), md_line.len());
    }

    #[test]
    fn non_js_languages_use_their_own_grammars() {
        let mut md_hl = SyntaxHighlighter::for_path(Some(Path::new("README.md")));
        assert_eq!(md_hl.language_name(), "Markdown");
        let h1 = "# Fed Minimal Editor";
        let h1_spans = md_hl.spans_for_line(0, |_| h1.to_string()).to_vec();
        assert_eq!(h1_spans.iter().map(|s| s.len).sum::<usize>(), h1.len());
        assert!(h1_spans.iter().any(|s| s.kind == TokenKind::Function));

        let prose = "A clean text editor for return async import const words in prose.";
        let prose_spans = md_hl.spans_for_line(1, |_| prose.to_string()).to_vec();
        assert!(
            prose_spans.iter().all(|s| s.kind == TokenKind::Plain),
            "Markdown prose should not highlight JS keywords like return/const/import"
        );

        let link = "See [docs](https://example.com) and `inline`.";
        let link_spans = md_hl.spans_for_line(2, |_| link.to_string()).to_vec();
        assert!(link_spans.iter().any(|s| s.kind == TokenKind::Variable));
        assert!(link_spans.iter().any(|s| s.kind == TokenKind::Attribute));

        let mut rs_hl = SyntaxHighlighter::for_path(Some(Path::new("src/main.rs")));
        assert_eq!(rs_hl.language_name(), "Rust");
        let rs_lines = [
            "#[derive(Debug)]",
            "pub fn main() -> &'static str { \"ok\" }",
        ];
        let attr_spans = rs_hl.spans_for_line(0, |i| rs_lines[i].to_string()).to_vec();
        assert!(attr_spans.iter().any(|s| s.kind == TokenKind::Attribute));
        let fn_spans = rs_hl.spans_for_line(1, |i| rs_lines[i].to_string()).to_vec();
        assert!(fn_spans.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(fn_spans.iter().any(|s| s.kind == TokenKind::Function));
        assert!(fn_spans.iter().any(|s| s.kind == TokenKind::String));

        let mut json_hl = SyntaxHighlighter::for_path(Some(Path::new("package.json")));
        assert_eq!(json_hl.language_name(), "JSON");
        let json_line = "{ \"name\": \"fed\", \"version\": 1 }";
        let json_spans = json_hl.spans_for_line(0, |_| json_line.to_string()).to_vec();
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::Attribute));
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::String));
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::Number));
    }
}
