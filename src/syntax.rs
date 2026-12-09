//! Hafif sözdizimi renklendirme: satır satır çalışan basit bir sözcük çözümleyici.
//! Ağaç kurmaz, dosyanın tamamını taramaz; yalnızca ekranda görünen satırlar işlenir.
//! (Çok satırlı yorumlar için satır başı durumu ayrıca tutulur.)

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Comment,
    String,
    Number,
    Keyword,
    Type,
    Function,
    Heading,
}

pub struct Lang {
    pub line_comment: &'static [&'static str],
    pub block: Option<(&'static str, &'static str)>,
    pub quotes: &'static str,
    pub keywords: &'static [&'static str],
    /// Markdown: `#` ile başlayan satırlar başlık.
    pub markdown: bool,
    /// Büyük harfle başlayan kelimeler tür olarak boyansın mı.
    pub types: bool,
}

const C_LIKE: &[&str] = &[
    "if", "else", "for", "while", "do", "return", "break", "continue", "switch", "case", "default", "new",
    "class", "struct", "enum", "interface", "public", "private", "protected", "static", "const", "void",
    "true", "false", "null", "this", "import", "export", "from", "package", "try", "catch", "finally",
    "throw", "throws", "extends", "implements", "typeof", "instanceof", "var", "let", "function", "async",
    "await", "yield", "of", "in", "as", "type", "namespace", "using", "func", "go", "defer", "chan", "map",
    "range", "select", "nil", "int", "char", "float", "double", "bool", "string", "auto", "virtual",
    "override", "template", "typename", "sizeof", "undefined", "readonly", "abstract", "final", "super",
];
const RUST: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while",
    "Some", "None", "Ok", "Err",
];
const PYTHON: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else",
    "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "None",
    "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while", "with", "yield", "self",
];
const SHELL: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function", "return",
    "in", "foreach", "param", "begin", "process", "end", "try", "catch", "finally", "switch", "export",
    "local", "echo", "true", "false",
];
const DATA: &[&str] = &["true", "false", "null"];
const SQL: &[&str] = &[
    "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table",
    "drop", "alter", "join", "left", "right", "inner", "outer", "on", "and", "or", "not", "null", "as",
    "group", "by", "order", "limit", "having", "distinct", "union", "primary", "key", "index", "local",
    "function", "end", "then", "if", "else", "return", "nil", "true", "false",
];

pub fn lang_for(path: &std::path::Path) -> Option<Lang> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let lang = |line_comment, block, quotes, keywords, types| Lang { line_comment, block, quotes, keywords, markdown: false, types };
    Some(match ext.as_str() {
        "rs" => lang(&["//"], Some(("/*", "*/")), "\"", RUST, true),
        "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "go"
        | "swift" | "kt" | "dart" | "scala" | "css" | "scss" | "less" | "zig" => {
            lang(&["//"], Some(("/*", "*/")), "\"'`", C_LIKE, true)
        }
        "py" | "pyw" => lang(&["#"], None, "\"'", PYTHON, true),
        "ps1" | "psm1" | "psd1" => lang(&["#"], Some(("<#", "#>")), "\"'", SHELL, false),
        "sh" | "bash" | "zsh" | "fish" | "nu" => lang(&["#"], None, "\"'", SHELL, false),
        "toml" | "yaml" | "yml" | "conf" | "cfg" | "env" => lang(&["#"], None, "\"'", DATA, false),
        "ini" => lang(&[";", "#"], None, "\"", DATA, false),
        "json" | "jsonc" | "json5" => lang(&["//"], Some(("/*", "*/")), "\"", DATA, false),
        "sql" | "lua" => lang(&["--"], None, "\"'", SQL, false),
        "html" | "htm" | "xml" | "svg" | "vue" | "svelte" => lang(&[], Some(("<!--", "-->")), "\"'", &[], false),
        "md" | "markdown" => Lang { line_comment: &[], block: None, quotes: "`", keywords: &[], markdown: true, types: false },
        _ => match name.as_str() {
            "dockerfile" | "makefile" | ".gitignore" | ".gitattributes" | ".editorconfig" => {
                lang(&["#"], None, "\"'", SHELL, false)
            }
            _ => return None,
        },
    })
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Bir satırı renklendirir. `in_block` satır başında çok satırlı yorumun içinde olup
/// olmadığımızdır; dönen ikinci değer satır sonundaki durumdur.
pub fn highlight(text: &str, lang: &Lang, mut in_block: bool) -> (Vec<(Range<usize>, Kind)>, bool) {
    let mut out = Vec::new();
    if lang.markdown {
        let t = text.trim_start();
        if t.starts_with('#') {
            out.push((0..text.len(), Kind::Heading));
            return (out, false);
        }
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        if in_block {
            let (_, close) = lang.block.unwrap();
            match text[i..].find(close) {
                Some(j) => {
                    let end = i + j + close.len();
                    out.push((i..end, Kind::Comment));
                    i = end;
                    in_block = false;
                    continue;
                }
                None => {
                    out.push((i..text.len(), Kind::Comment));
                    return (out, true);
                }
            }
        }
        let rest = &text[i..];
        if lang.line_comment.iter().any(|c| rest.starts_with(c)) {
            out.push((i..text.len(), Kind::Comment));
            break;
        }
        if let Some((open, _)) = lang.block
            && rest.starts_with(open)
        {
            in_block = true;
            // Kapanış aynı satırdaysa döngü başında bulunur.
            out.push((i..i + open.len(), Kind::Comment));
            i += open.len();
            continue;
        }
        let c = rest.chars().next().unwrap();
        if lang.quotes.contains(c) {
            let mut j = i + c.len_utf8();
            let mut escaped = false;
            let mut closed = false;
            for (k, ch) in text[j..].char_indices() {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == c {
                    j += k + ch.len_utf8();
                    closed = true;
                    break;
                }
            }
            if !closed {
                j = text.len();
            }
            out.push((i..j, Kind::String));
            i = j;
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_ident(text[..i].chars().next_back().unwrap_or(' '))) {
            let mut j = i;
            while j < text.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_') {
                j += 1;
            }
            out.push((i..j, Kind::Number));
            i = j;
            continue;
        }
        if is_ident(c) {
            let mut j = i;
            for (k, ch) in text[i..].char_indices() {
                if !is_ident(ch) {
                    j = i + k;
                    break;
                }
                j = i + k + ch.len_utf8();
            }
            let word = &text[i..j];
            let next = text[j..].chars().next();
            let kind = if lang.keywords.contains(&word)
                || (lang.keywords == SQL && lang.keywords.contains(&word.to_lowercase().as_str()))
            {
                Some(Kind::Keyword)
            } else if next == Some('(') || (next == Some('!') && lang.keywords == RUST) {
                Some(Kind::Function)
            } else if lang.types && word.chars().next().is_some_and(|f| f.is_uppercase()) {
                Some(Kind::Type)
            } else {
                None
            };
            if let Some(kind) = kind {
                out.push((i..j, kind));
            }
            i = j;
            continue;
        }
        i += c.len_utf8();
    }
    (out, in_block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_line() {
        let lang = lang_for(std::path::Path::new("a.rs")).unwrap();
        let (spans, open) = highlight("let x = foo(\"hi\"); // yorum", &lang, false);
        assert!(!open);
        let kinds: Vec<Kind> = spans.iter().map(|s| s.1).collect();
        assert_eq!(kinds, vec![Kind::Keyword, Kind::Function, Kind::String, Kind::Comment]);
    }

    #[test]
    fn block_comment_spans_lines() {
        let lang = lang_for(std::path::Path::new("a.ts")).unwrap();
        let (_, open) = highlight("a /* başla", &lang, false);
        assert!(open);
        let (spans, open) = highlight("bitti */ b", &lang, true);
        assert!(!open);
        assert_eq!(spans[0], (0..8, Kind::Comment));
    }
}
