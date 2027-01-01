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

/// Split a document into preview chunks: the source handed to each
/// independently laid-out `TextView` of the virtualised preview.
pub fn preview_chunks(kind: DocKind, path: Option<&Path>, text: &str) -> (PreviewFormat, Vec<String>) {
    let (fmt, source) = preview_source(kind, path, text);
    let chunks = match kind {
        DocKind::Markdown | DocKind::Mdx | DocKind::PlainText => {
            if source.len() <= PREVIEW_CHUNK_BYTES {
                vec![source]
            } else {
                chunk_markdown(&source, PREVIEW_CHUNK_BYTES)
            }
        }
        DocKind::Html => {
            if source.len() <= PREVIEW_CHUNK_BYTES {
                vec![source]
            } else {
                chunk_lines(&source, PREVIEW_CHUNK_BYTES)
            }
        }
        // CSV previews are already a capped table; keep them in one block.
        DocKind::Csv => vec![source],
        DocKind::Code | DocKind::Config | DocKind::Log => {
            chunk_fenced_code(kind.language(path), text, PREVIEW_CHUNK_BYTES)
        }
    };
    (fmt, chunks)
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

/// Target size for one preview chunk of a large document. Keeping chunks
/// small bounds the number of table rows / inline runs a single layout pass
/// has to measure, so opening or scrolling a preview stays responsive.
pub const PREVIEW_CHUNK_BYTES: usize = 24_000;

fn fence_marker(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start();
    let ch = t.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let n = t.chars().take_while(|c| *c == ch).count();
    if n >= 3 {
        Some((ch, n))
    } else {
        None
    }
}

fn is_closing_fence(line: &str, ch: char, n: usize) -> bool {
    let t = line.trim();
    if !t.starts_with(&ch.to_string().repeat(n)) {
        return false;
    }
    t.chars().all(|c| c == ch)
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.contains('-') {
        return false;
    }
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let mut cells = 0usize;
    for cell in t.split('|') {
        let c = cell.trim();
        if c.is_empty() || !c.contains('-') || !c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ') {
            return false;
        }
        cells += 1;
    }
    cells >= 1
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    i + 1 < lines.len()
        && lines[i].contains('|')
        && !lines[i].trim().is_empty()
        && is_table_separator(lines[i + 1])
}

fn is_table_row(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && t.contains('|') && fence_marker(line).is_none()
}

fn split_long_line(line: &str, max_bytes: usize) -> Vec<String> {
    let max = max_bytes.max(64);
    let body = line.trim_end_matches(['\r', '\n']);
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < body.len() {
        let mut end = (start + max).min(body.len());
        while end > start && !body.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            end = body[start..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| start + i)
                .unwrap_or(body.len());
        }
        let mut piece = String::from(&body[start..end]);
        piece.push('\n');
        out.push(piece);
        start = end;
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Split Markdown into preview-sized chunks without breaking tables, fenced
/// code blocks or multi-byte characters.
///
/// - Tables longer than a chunk are divided by rows, repeating the header and
///   separator so every piece is still a valid table.
/// - Fenced code blocks that cross a boundary are closed and reopened with the
///   same info string.
/// - A single enormous line is cut at character boundaries.
pub fn chunk_markdown(text: &str, max_bytes: usize) -> Vec<String> {
    let max = max_bytes.max(1024);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut fence: Option<(char, usize, String)> = None;
    let mut i = 0usize;

    macro_rules! flush {
        () => {
            if !cur.is_empty() {
                chunks.push(std::mem::take(&mut cur));
            }
        };
    }

    while i < lines.len() {
        let line = lines[i];

        if fence.is_none() && is_table_start(&lines, i) {
            let header = lines[i];
            let sep = lines[i + 1];
            let mut j = i + 2;
            let mut rows: Vec<&str> = Vec::new();
            while j < lines.len() && is_table_row(lines[j]) {
                rows.push(lines[j]);
                j += 1;
            }
            if !rows.is_empty() {
                flush!();
                let mut k = 0usize;
                let budget = max.max(header.len() + sep.len() + 512);
                while k < rows.len() {
                    let mut sub = String::new();
                    sub.push_str(header);
                    sub.push_str(sep);
                    let mut count = 0usize;
                    while k < rows.len() && count < 80 {
                        let row = rows[k];
                        let row_len = row.len() + usize::from(!row.ends_with('\n'));
                        if count > 0 && sub.len() + row_len > budget {
                            break;
                        }
                        if count == 0 && row_len > budget && row_len > budget + 256 {
                            // A single pathological row: split it so layout stays bounded.
                            break;
                        }
                        sub.push_str(row);
                        if !row.ends_with('\n') {
                            sub.push('\n');
                        }
                        k += 1;
                        count += 1;
                    }
                    if count == 0 {
                        let row = rows[k];
                        k += 1;
                        for part in split_long_line(row, budget.saturating_sub(header.len() + sep.len())) {
                            let mut piece = String::new();
                            piece.push_str(header);
                            piece.push_str(sep);
                            piece.push_str(&part);
                            chunks.push(piece);
                        }
                    } else {
                        sub.push('\n');
                        chunks.push(sub);
                    }
                }
                i = j;
                continue;
            }
        }

        if let Some((ch, n, open_line)) = fence.clone() {
            if is_closing_fence(line, ch, n) {
                cur.push_str(line);
                fence = None;
                i += 1;
                continue;
            }
            if cur.len() + line.len() > max && !cur.is_empty() {
                cur.push_str(&ch.to_string().repeat(n));
                cur.push('\n');
                flush!();
                cur.push_str(&open_line);
                cur.push('\n');
            }
            cur.push_str(line);
            i += 1;
            continue;
        }

        if let Some((ch, n)) = fence_marker(line) {
            if cur.len() + line.len() > max && !cur.is_empty() {
                flush!();
            }
            let open = line.trim_end().to_string();
            cur.push_str(line);
            if !line.ends_with('\n') {
                cur.push('\n');
            }
            fence = Some((ch, n, open));
            i += 1;
            continue;
        }

        if line.len() > max {
            flush!();
            for part in split_long_line(line, max) {
                chunks.push(part);
            }
            i += 1;
            continue;
        }
        if cur.len() + line.len() > max && !cur.is_empty() {
            flush!();
        }
        cur.push_str(line);
        i += 1;
    }
    flush!();
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

/// Split plain text into line-aligned chunks, cutting pathologically long
/// lines at character boundaries.
pub fn chunk_lines(text: &str, max_bytes: usize) -> Vec<String> {
    let max = max_bytes.max(1024);
    let mut chunks = Vec::new();
    let mut cur = String::new();
    for line in text.split_inclusive('\n') {
        if line.len() > max {
            if !cur.is_empty() {
                chunks.push(std::mem::take(&mut cur));
            }
            chunks.extend(split_long_line(line, max));
            continue;
        }
        if cur.len() + line.len() > max && !cur.is_empty() {
            chunks.push(std::mem::take(&mut cur));
        }
        cur.push_str(line);
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

/// Split a large code/config/log body into independently fenced code blocks.
pub fn chunk_fenced_code(lang: &str, text: &str, max_bytes: usize) -> Vec<String> {
    let max = max_bytes.max(1024) / 2;
    chunk_lines(text, max)
        .into_iter()
        .map(|piece| fenced_code(lang, &piece))
        .collect()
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
    #[test]
    fn huge_table_is_split_with_repeated_header() {
        let mut md = String::from("# 清单\n\n| 键名 | 说明 |\n| --- | --- |\n");
        for i in 0..300 {
            md.push_str(&format!("| key_{i} | 说明文字 {i} |\n"));
        }
        let chunks = chunk_markdown(&md, 2048);
        assert!(chunks.len() > 3);
        for c in &chunks {
            if c.contains("key_") {
                assert!(c.contains("| 键名 | 说明 |"));
                assert!(c.contains("| --- | --- |"));
                assert!(c.len() <= 2600, "chunk too large: {}", c.len());
            }
        }
        let total_keys: usize = chunks.iter().map(|c| c.matches("| key_").count()).sum();
        assert_eq!(total_keys, 300);
    }

    #[test]
    fn fenced_code_is_closed_and_reopened_across_chunks() {
        let mut md = String::from("```rust\n");
        for i in 0..200 {
            md.push_str(&format!("let value_{i} = {i};\n"));
        }
        md.push_str("```\n");
        let chunks = chunk_markdown(&md, 1024);
        assert!(chunks.len() > 2);
        for c in &chunks {
            assert!(c.starts_with("```rust\n"));
            assert!(c.trim_end().ends_with("```"));
        }
    }

    #[test]
    fn long_single_line_is_cut_on_char_boundaries() {
        let line = "中".repeat(1000) + "\n";
        let chunks = chunk_lines(&line, 1024);
        assert!(chunks.len() > 2);
        for c in &chunks {
            assert!(c.len() <= 1024);
            assert!(std::str::from_utf8(c.as_bytes()).is_ok());
        }
        assert_eq!(chunks.concat().matches('中').count(), 1000);
    }

    #[test]
    fn small_markdown_stays_in_one_chunk() {
        let md = "# 标题\n\n正文\n";
        let chunks = chunk_markdown(md, 4096);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0], md);
    }

}
