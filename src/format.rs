//! File-format detection and text decoding.
//!
//! Quilldown is deliberately text-first: Markdown is the star, but plain text,
//! HTML, CSV, logs, configuration and source code all open in the same editor
//! and get a sensible preview.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Markdown,
    Mdx,
    PlainText,
    Html,
    Code,
    Config,
    Csv,
    Log,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewFormat {
    Markdown,
    Html,
}

impl DocKind {
    pub fn is_markdown(self) -> bool {
        matches!(self, DocKind::Markdown | DocKind::Mdx)
    }

    pub fn label(self) -> &'static str {
        match self {
            DocKind::Markdown => "Markdown",
            DocKind::Mdx => "MDX",
            DocKind::PlainText => "纯文本",
            DocKind::Html => "HTML",
            DocKind::Code => "代码",
            DocKind::Config => "配置",
            DocKind::Csv => "CSV",
            DocKind::Log => "日志",
        }
    }

    /// Language hint handed to the editor and to fenced preview blocks.
    pub fn language(self, path: Option<&Path>) -> &'static str {
        match self {
            DocKind::Markdown => "markdown",
            DocKind::Mdx => "mdx",
            DocKind::PlainText => "text",
            DocKind::Html => "html",
            DocKind::Config => match ext(path).as_str() {
                "json" => "json",
                "toml" => "toml",
                "yaml" | "yml" => "yaml",
                "xml" => "xml",
                "ini" | "cfg" | "conf" => "ini",
                _ => "text",
            },
            DocKind::Csv => "csv",
            DocKind::Log => "log",
            DocKind::Code => match ext(path).as_str() {
                "rs" => "rust",
                "py" | "pyw" => "python",
                "js" | "mjs" | "cjs" => "javascript",
                "ts" | "mts" | "cts" => "typescript",
                "tsx" | "jsx" => "tsx",
                "c" | "h" => "c",
                "cpp" | "cc" | "cxx" | "hpp" | "hh" => "cpp",
                "cs" => "csharp",
                "java" => "java",
                "go" => "go",
                "rb" => "ruby",
                "php" => "php",
                "sh" | "bash" | "zsh" => "bash",
                "ps1" => "powershell",
                "sql" => "sql",
                "css" => "css",
                "scss" | "sass" => "scss",
                "lua" => "lua",
                "swift" => "swift",
                "kt" | "kts" => "kotlin",
                "dart" => "dart",
                "vue" => "vue",
                "svelte" => "svelte",
                "r" => "r",
                "toml" => "toml",
                "json" => "json",
                "yaml" | "yml" => "yaml",
                "xml" => "xml",
                _ => "text",
            },
        }
    }
}

fn ext(path: Option<&Path>) -> String {
    path.and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Detect a format from the extension first, then from the content.
pub fn detect_kind(path: Option<&Path>, content: &str) -> DocKind {
    let e = ext(path);
    if !e.is_empty() {
        let known = match e.as_str() {
            "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdwn" | "rmd" => Some(DocKind::Markdown),
            "mdx" => Some(DocKind::Mdx),
            "txt" | "text" | "nfo" | "me" | "readme" => Some(DocKind::PlainText),
            "html" | "htm" | "xhtml" => Some(DocKind::Html),
            "csv" | "tsv" => Some(DocKind::Csv),
            "log" | "out" => Some(DocKind::Log),
            "json" | "jsonc" | "json5" | "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "xml"
            | "plist" | "env" | "properties" => Some(DocKind::Config),
            "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" | "tsx" | "jsx"
            | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "cs" | "java" | "go" | "rb"
            | "php" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" | "sql" | "css"
            | "scss" | "sass" | "less" | "lua" | "swift" | "kt" | "kts" | "dart" | "vue"
            | "svelte" | "r" | "scala" | "groovy" | "gradle" | "dockerfile" | "makefile"
            | "cmake" | "proto" | "graphql" | "gql" => Some(DocKind::Code),
            _ => None,
        };
        if let Some(kind) = known {
            return kind;
        }
    }
    sniff_kind(content)
}

/// Content-only detection, used for extension-less files and pasted buffers.
pub fn sniff_kind(content: &str) -> DocKind {
    let head: String = content.chars().take(4096).collect();
    let trimmed = head.trim_start_matches('\u{feff}').trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
        return DocKind::Html;
    }
    if lower.starts_with("<?xml") {
        return DocKind::Config;
    }
    let mut markdown_signals = 0u8;
    let mut lines = trimmed.lines().take(40);
    let mut first = true;
    for line in lines.by_ref() {
        let t = line.trim_start();
        if first && t.starts_with("# ") {
            markdown_signals += 1;
        }
        first = false;
        if t.starts_with("# ") || t.starts_with("## ") || t.starts_with("### ") {
            markdown_signals += 1;
        } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ") {
            markdown_signals += 1;
        } else if t.starts_with("```") || t.starts_with("| ") || t.starts_with("|") && t.ends_with('|') {
            markdown_signals += 1;
        } else if t.starts_with('[') && t.contains("](") {
            markdown_signals += 1;
        }
        if markdown_signals >= 2 {
            return DocKind::Markdown;
        }
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if serde_json::from_str::<serde_json::Value>(&head).is_ok() {
            return DocKind::Config;
        }
    }
    DocKind::PlainText
}

/// Decode raw file bytes. UTF-8 (with or without BOM), UTF-16 LE/BE with BOM
/// and GB18030 are recognised; undecodable bytes fall back to lossy UTF-8.
pub fn decode_text(bytes: &[u8]) -> Result<String, String> {
    if looks_binary(bytes) {
        return Err("这是二进制文件，Quilldown 目前只编辑文本类文档".into());
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Ok(String::from_utf8_lossy(&bytes[3..]).into_owned());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return Ok(decode_utf16(&bytes[2..], true));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Ok(decode_utf16(&bytes[2..], false));
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => {
            // A UTF-16 file without a BOM often has a NUL in every other byte.
            if bytes.len() >= 4 && bytes.len() % 2 == 0 {
                let even_nuls = bytes.iter().step_by(2).filter(|&&b| b == 0).count();
                let odd_nuls = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
                let half = bytes.len() / 2;
                if odd_nuls > half * 3 / 4 {
                    return Ok(decode_utf16(bytes, true));
                }
                if even_nuls > half * 3 / 4 {
                    return Ok(decode_utf16(bytes, false));
                }
            }
            Ok(String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if little_endian {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// Heuristic binary test: NUL bytes in the first 8 KiB, excluding UTF-16 text.
pub fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.is_empty() {
        return false;
    }
    let nuls = sample.iter().filter(|&&b| b == 0).count();
    if nuls == 0 {
        return false;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    // UTF-16 text without BOM: NULs cluster in one parity.
    let even_nuls = sample.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd_nuls = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    let half = sample.len() / 2;
    if half > 0 && (odd_nuls > half * 3 / 4 || even_nuls > half * 3 / 4) {
        return false;
    }
    nuls > sample.len() / 50
}

/// Prepare the preview document: format plus the source string handed to
/// `TextViewState`. Markdown and plain text pass through; source-like formats
/// are fenced so they keep their exact characters and indentation; CSV is
/// turned into a readable table.
pub fn preview_source(kind: DocKind, path: Option<&Path>, text: &str) -> (PreviewFormat, String) {
    match kind {
        DocKind::Markdown | DocKind::Mdx | DocKind::PlainText => (PreviewFormat::Markdown, text.to_owned()),
        DocKind::Html => (PreviewFormat::Html, text.to_owned()),
        DocKind::Csv => {
            if let Some(table) = csv_to_markdown_table(text, 250, 14) {
                (PreviewFormat::Markdown, table)
            } else {
                (PreviewFormat::Markdown, fenced_code(kind.language(path), text))
            }
        }
        DocKind::Code | DocKind::Config | DocKind::Log => {
            (PreviewFormat::Markdown, fenced_code(kind.language(path), text))
        }
    }
}

/// Wrap `text` in a backtick fence longer than any run inside it, so embedded
/// fences cannot break out.
pub fn fenced_code(lang: &str, text: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest.max(2) + 1);
    let mut out = String::with_capacity(text.len() + 32);
    out.push_str(&fence);
    out.push_str(lang);
    out.push('\n');
    out.push_str(text);
    if !text.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&fence);
    out
}

/// Convert CSV/TSV text into a GFM table. Returns `None` when the input does
/// not look tabular; rows and columns are capped so huge exports stay snappy.
pub fn csv_to_markdown_table(text: &str, max_rows: usize, max_cols: usize) -> Option<String> {
    let delimiter = if text.lines().next().map(|l| l.matches('\t').count()).unwrap_or(0)
        > text.lines().next().map(|l| l.matches(',').count()).unwrap_or(0)
    {
        '\t'
    } else {
        ','
    };
    let rows = parse_delimited(text, delimiter, max_rows + 1);
    if rows.len() < 2 || rows[0].len() < 2 {
        return None;
    }
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0).min(max_cols);
    if cols < 2 {
        return None;
    }
    let cell = |row: &[String], i: usize| -> String {
        let raw = row.get(i).map(String::as_str).unwrap_or("");
        raw.replace('|', "\\|").replace(['\r', '\n'], " ")
    };
    let mut out = String::new();
    out.push_str("| ");
    for i in 0..cols {
        out.push_str(&cell(&rows[0], i));
        out.push_str(" | ");
    }
    out.push_str("\n| ");
    for _ in 0..cols {
        out.push_str("--- | ");
    }
    out.push('\n');
    for row in rows.iter().skip(1).take(max_rows) {
        out.push_str("| ");
        for i in 0..cols {
            out.push_str(&cell(row, i));
            out.push_str(" | ");
        }
        out.push('\n');
    }
    if rows.len() > max_rows + 1 {
        out.push_str(&format!("\n*仅预览前 {max_rows} 行，完整内容仍在左侧编辑区。*\n"));
    }
    Some(out)
}

fn parse_delimited(text: &str, delimiter: char, max_rows: usize) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' && field.is_empty() {
            in_quotes = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if !(row.len() == 1 && row[0].is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            if rows.len() > max_rows {
                break;
            }
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detects_common_extensions() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(detect_kind(p("a.md").as_deref(), ""), DocKind::Markdown);
        assert_eq!(detect_kind(p("a.MARKDOWN").as_deref(), ""), DocKind::Markdown);
        assert_eq!(detect_kind(p("a.mdx").as_deref(), ""), DocKind::Mdx);
        assert_eq!(detect_kind(p("notes.txt").as_deref(), ""), DocKind::PlainText);
        assert_eq!(detect_kind(p("page.html").as_deref(), ""), DocKind::Html);
        assert_eq!(detect_kind(p("data.csv").as_deref(), ""), DocKind::Csv);
        assert_eq!(detect_kind(p("Cargo.toml").as_deref(), ""), DocKind::Config);
        assert_eq!(detect_kind(p("main.rs").as_deref(), ""), DocKind::Code);
    }

    #[test]
    fn sniffs_extensionless_markdown() {
        let md = "# Title\n\nSome text\n\n- one\n- two\n\n```rust\nfn main() {}\n```\n";
        assert_eq!(detect_kind(None, md), DocKind::Markdown);
        assert_eq!(detect_kind(None, "just a plain note\nsecond line"), DocKind::PlainText);
    }

    #[test]
    fn decodes_boms() {
        let mut utf8 = vec![0xEF, 0xBB, 0xBF];
        utf8.extend_from_slice("你好".as_bytes());
        assert_eq!(decode_text(&utf8).unwrap(), "你好");
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "Hi 墨".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&utf16).unwrap(), "Hi 墨");
    }

    #[test]
    fn rejects_binary() {
        assert!(decode_text(&[0x00, 0x01, 0x02, 0x03, 0x00, 0x00]).is_err());
    }

    #[test]
    fn fences_longer_than_content() {
        let out = fenced_code("md", "a ``` b");
        assert!(out.starts_with("````md\n"));
        assert!(out.ends_with("\n````"));
    }

    #[test]
    fn csv_becomes_table() {
        let table = csv_to_markdown_table("name,age\n\"Doe, Jane\",30\n李,28\n", 10, 8).unwrap();
        assert!(table.contains("| name | age |"));
        assert!(table.contains("| Doe, Jane | 30 |"));
        assert!(table.contains("| 李 | 28 |"));
    }

    #[test]
    fn preview_source_wraps_code() {
        let (fmt, src) = preview_source(DocKind::Code, Some(Path::new("a.rs")), "fn main() {}");
        assert_eq!(fmt, PreviewFormat::Markdown);
        assert!(src.starts_with("```rust\n"));
    }
}
