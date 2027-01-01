//! Markdown syntax completion for the editor.
//!
//! Typing a Markdown sigil (`#`, `-`, `**`, `` ` ``, `[`, `|`, ...) opens a
//! small completion menu with ready-to-use snippets. The provider is stateless
//! and reads only the current line, so it stays O(line length) even in huge
//! documents.

use gpui_kit::Task;
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use gpui_kit::{App, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Range, TextEdit,
};
use std::rc::Rc;

pub struct MarkdownCompletionProvider;

#[derive(Clone, Copy)]
struct Snippet {
    label: &'static str,
    detail: &'static str,
    insert: &'static str,
    keywords: &'static str,
}

const SNIPPETS: &[Snippet] = &[
    Snippet { label: "# 一级标题", detail: "一级标题", insert: "# ", keywords: "h1 heading title 标题" },
    Snippet { label: "## 二级标题", detail: "二级标题", insert: "## ", keywords: "h2 heading 标题" },
    Snippet { label: "### 三级标题", detail: "三级标题", insert: "### ", keywords: "h3 heading 标题" },
    Snippet { label: "#### 四级标题", detail: "四级标题", insert: "#### ", keywords: "h4 heading 标题" },
    Snippet { label: "##### 五级标题", detail: "五级标题", insert: "##### ", keywords: "h5 heading 标题" },
    Snippet { label: "###### 六级标题", detail: "六级标题", insert: "###### ", keywords: "h6 heading 标题" },
    Snippet { label: "> 引用", detail: "引用块", insert: "> ", keywords: "quote blockquote 引用" },
    Snippet { label: "- 无序列表", detail: "无序列表项", insert: "- ", keywords: "ul bullet list 列表" },
    Snippet { label: "* 无序列表", detail: "无序列表项（星号）", insert: "* ", keywords: "ul bullet list 列表" },
    Snippet { label: "1. 有序列表", detail: "有序列表项", insert: "1. ", keywords: "ol numbered list 列表" },
    Snippet { label: "- [ ] 任务清单", detail: "未完成任务", insert: "- [ ] ", keywords: "task todo checkbox 任务 清单" },
    Snippet { label: "- [x] 已完成任务", detail: "已完成任务", insert: "- [x] ", keywords: "task done checkbox 任务 完成" },
    Snippet { label: "--- 分隔线", detail: "水平分隔线", insert: "\n---\n", keywords: "hr rule divider 分隔线" },
    Snippet { label: "``` 代码块", detail: "围栏代码块", insert: "```\n\n```", keywords: "code fence 代码块" },
    Snippet { label: "```rust", detail: "Rust 代码块", insert: "```rust\n\n```", keywords: "code rust 代码" },
    Snippet { label: "```python", detail: "Python 代码块", insert: "```python\n\n```", keywords: "code python 代码" },
    Snippet { label: "```javascript", detail: "JavaScript 代码块", insert: "```javascript\n\n```", keywords: "code js javascript 代码" },
    Snippet { label: "```typescript", detail: "TypeScript 代码块", insert: "```typescript\n\n```", keywords: "code ts typescript 代码" },
    Snippet { label: "```json", detail: "JSON 代码块", insert: "```json\n\n```", keywords: "code json 代码" },
    Snippet { label: "```bash", detail: "Bash 代码块", insert: "```bash\n\n```", keywords: "code shell bash 代码" },
    Snippet { label: "```sql", detail: "SQL 代码块", insert: "```sql\n\n```", keywords: "code sql 代码" },
    Snippet { label: "**粗体**", detail: "加粗文本", insert: "**粗体**", keywords: "bold strong 粗体" },
    Snippet { label: "*斜体*", detail: "斜体文本", insert: "*斜体*", keywords: "italic em 斜体" },
    Snippet { label: "~~删除线~~", detail: "删除线文本", insert: "~~删除线~~", keywords: "strike strikethrough 删除线" },
    Snippet { label: "`行内代码`", detail: "行内代码", insert: "`行内代码`", keywords: "code inline 行内代码" },
    Snippet { label: "$$ 公式块", detail: "数学公式块", insert: "$$\n\n$$", keywords: "math latex formula 公式" },
    Snippet { label: "$行内公式$", detail: "行内数学公式", insert: "$x$", keywords: "math latex inline 公式" },
    Snippet { label: "[链接文字](https://)", detail: "超链接", insert: "[链接文字](https://)", keywords: "link url 链接" },
    Snippet { label: "![图片描述](图片路径)", detail: "插入图片（本地路径或网址）", insert: "![图片描述](图片路径)", keywords: "image picture img 图片" },
    Snippet { label: "[^1] 脚注", detail: "脚注引用", insert: "[^1]", keywords: "footnote 脚注" },
    Snippet { label: "| 表格 |", detail: "插入 2×2 表格", insert: "| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |", keywords: "table grid 表格" },
    Snippet { label: "<details> 折叠块", detail: "可折叠内容块", insert: "<details>\n<summary>展开查看</summary>\n\n内容\n\n</details>", keywords: "details collapse 折叠" },
    Snippet { label: "<!-- 注释 -->", detail: "Markdown 注释", insert: "<!-- 注释 -->", keywords: "comment 注释" },
];

fn is_trigger(c: char) -> bool {
    matches!(c, '#' | '>' | '-' | '+' | '*' | '`' | '|' | '[' | '!' | '~' | '$' | '_' | '<')
}

/// Pull the part of the typed token that starts with a Markdown sigil.
/// `"hello **"` → `"**"`, `"```r"` → `"```r"`, `"plain"` → `None`.
fn trigger_token(query: &str) -> Option<&str> {
    let q = query.rsplit('\n').next().unwrap_or(query);
    if q.is_empty() {
        return None;
    }
    if q.starts_with(is_trigger) {
        return Some(q);
    }
    let last = q.rsplit(char::is_whitespace).next().unwrap_or("");
    if !last.is_empty() && last.starts_with(is_trigger) {
        Some(last)
    } else {
        None
    }
}

/// Pure matching logic, kept separate from GPUI so it can be unit-tested.
fn match_snippets(prefix: &str, query: &str) -> Vec<(&'static Snippet, String)> {
    let q = query.rsplit('\n').next().unwrap_or(query);
    let token = match trigger_token(q) {
        Some(t) => t,
        None => {
            // Explicit invocation (Ctrl+Space) on an empty line offers the
            // most useful block starters.
            if query.is_empty() && prefix.trim().is_empty() {
                ""
            } else {
                return Vec::new();
            }
        }
    };
    let line = prefix.trim_start_matches([' ', '\t']);
    let token_trim = token.trim_start_matches([' ', '\t']);
    // A heading/quote/list marker followed by content is prose, not a command.
    if token != token_trim {
        return Vec::new();
    }
    if line.starts_with("# ") || line.starts_with("> ") {
        return Vec::new();
    }
    // Once the space after a block marker is typed the marker is complete and
    // the menu should get out of the way.
    if token.ends_with(' ')
        && (token.starts_with('#')
            || token.starts_with('>')
            || token.starts_with('-')
            || token.starts_with('*')
            || token.starts_with('+')
            || token.starts_with("1."))
    {
        return Vec::new();
    }
    let needle = token.to_ascii_lowercase();
    let mut out: Vec<(&'static Snippet, String)> = SNIPPETS
        .iter()
        .filter(|s| {
            if needle.is_empty() {
                return true;
            }
            s.label.to_ascii_lowercase().starts_with(&needle)
                || s.insert.to_ascii_lowercase().starts_with(&needle)
                || s.keywords
                    .split_whitespace()
                    .any(|k| k.to_ascii_lowercase().starts_with(&needle))
        })
        .take(12)
        .map(|s| (s, token.to_owned()))
        .collect();
    // If the token already is a complete insertion (e.g. "- " or "# "), the
    // menu has done its job and should get out of the way.
    if out.len() == 1 && out[0].0.insert == token {
        out.clear();
    }
    out
}

/// Markdown used by the directive preview card for a completion candidate.
/// Headings are shown at their real preview size, code fences are filled with
/// a short sample, and blocks that render to nothing (comments, `<details>`)
/// fall back to a readable hint.
pub fn preview_for_item(label: &str, insert: &str) -> String {
    if let Some(rest) = insert.strip_prefix("```") {
        let lang = rest.split(['\n', '\r']).next().unwrap_or("").trim();
        let sample = match lang.to_ascii_lowercase().as_str() {
            "" => "let x = 1;",
            "rust" => "fn main() {\n    println!(\"Hello, Quilldown!\");\n}",
            "python" => "def greet(name):\n    print(f\"Hello, {name}!\")",
            "javascript" => "const greet = (name) => `Hello, ${name}!`;",
            "typescript" => "const greet = (name: string) => `Hello, ${name}!`;",
            "json" => "{\n  \"name\": \"Quilldown\"\n}",
            "bash" => "echo \"Hello, Quilldown!\"",
            "sql" => "SELECT name FROM documents WHERE dirty = 0;",
            _ => "Hello, Quilldown!",
        };
        return format!("```{}\n{}\n```", lang.to_ascii_lowercase(), sample);
    }
    if insert.starts_with("$$") {
        return "$$\nE = mc^2\n$$".to_string();
    }
    if insert.starts_with("<!--") {
        return "（注释不会显示在预览里）".to_string();
    }
    if insert.starts_with("<details") {
        return "折叠块：点击标题展开 / 收起内容".to_string();
    }
    if insert.starts_with("![") {
        return format!("图片：`{label}`");
    }
    if insert.trim() == "---" {
        return "---".to_string();
    }
    if insert.starts_with('|') {
        return insert.to_string();
    }
    label.to_string()
}

/// Convenience wrapper that reads the insertion text off a completion item.
pub fn preview_for_completion(item: &CompletionItem) -> String {
    let insert = match item.text_edit.as_ref() {
        Some(CompletionTextEdit::Edit(edit)) => edit.new_text.as_str(),
        Some(CompletionTextEdit::InsertAndReplace(edit)) => edit.new_text.as_str(),
        None => item.insert_text.as_deref().unwrap_or(""),
    };
    preview_for_item(&item.label, insert)
}

impl CompletionProvider for MarkdownCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let offset = offset.min(text.len());
        let point = text.offset_to_point(offset);
        let line_start = text.line_start_offset(point.row);
        let prefix = text.slice(line_start..offset).to_string();
        let query = trigger.trigger_character.unwrap_or_default();
        let matched = match_snippets(&prefix, &query);
        if matched.is_empty() {
            return Task::ready(Ok(CompletionResponse::Array(vec![])));
        }
        let token_len = matched[0].1.len();
        let start = offset.saturating_sub(token_len);
        let start_pos = text.offset_to_position(start);
        let end_pos = text.offset_to_position(offset);
        let items = matched
            .into_iter()
            .enumerate()
            .map(|(i, (snippet, _))| CompletionItem {
                label: snippet.label.to_string(),
                kind: Some(CompletionItemKind::SNIPPET),
                detail: Some(snippet.detail.to_string()),
                filter_text: Some(snippet.label.to_string()),
                sort_text: Some(format!("{i:02}")),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range: Range {
                        start: start_pos,
                        end: end_pos,
                    },
                    new_text: snippet.insert.to_string(),
                })),
                ..Default::default()
            })
            .collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        // Cheap gate: the provider itself decides whether anything matches.
        // Every short insertion is inspected so symbols typed after plain text
        // (`hello **`) still raise the menu.
        !new_text.is_empty() && new_text.len() <= 16 && !new_text.contains('\n')
    }
}

/// Attach the Markdown provider to an editor's LSP configuration.
pub fn provider() -> Rc<dyn CompletionProvider> {
    Rc::new(MarkdownCompletionProvider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trigger_tokens() {
        assert_eq!(trigger_token("#"), Some("#"));
        assert_eq!(trigger_token("hello **"), Some("**"));
        assert_eq!(trigger_token("```r"), Some("```r"));
        assert_eq!(trigger_token("plain words"), None);
        assert_eq!(trigger_token("**粗体**"), Some("**粗体**"));
    }

    #[test]
    fn suggests_headings_for_hash() {
        let m = match_snippets("#", "#");
        assert!(m.len() >= 6);
        assert_eq!(m[0].0.insert, "# ");
        assert!(m.iter().any(|(s, _)| s.insert == "## "));
    }

    #[test]
    fn bold_and_italic_filter_by_stars() {
        let one = match_snippets("**", "**");
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0.insert, "**粗体**");
        let both = match_snippets("*", "*");
        assert!(both.iter().any(|(s, _)| s.insert == "* "));
        assert!(both.iter().any(|(s, _)| s.insert == "**粗体**"));
    }

    #[test]
    fn code_fence_language_filter() {
        let m = match_snippets("```r", "```r");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].0.insert, "```rust\n\n```");
    }

    #[test]
    fn table_image_and_link() {
        assert!(match_snippets("|", "|").iter().any(|(s, _)| s.insert.contains("| --- |")));
        assert!(match_snippets("!", "!").iter().any(|(s, _)| s.insert.starts_with("![")));
        assert!(match_snippets("[", "[").iter().any(|(s, _)| s.insert.contains("](https://)")));
    }

    #[test]
    fn prose_does_not_pop_up() {
        assert!(match_snippets("hello", "hello").is_empty());
        assert!(match_snippets("# 一级标题", "# 一级标题").is_empty());
        assert!(match_snippets("normal * emphasis", "* emphasis").is_empty());
    }

    #[test]
    fn complete_marker_closes_menu() {
        // Typing the space after "-" finishes the marker.
        assert!(match_snippets("- ", "- ").is_empty());
        assert!(match_snippets("# ", "# ").is_empty());
    }

    #[test]
    fn explicit_invocation_on_empty_line_lists_snippets() {
        let all = match_snippets("", "");
        assert!(all.len() >= 10);
        assert!(all.len() <= 12);
    }
    #[test]
    fn preview_keeps_heading_labels_and_fills_code_fences() {
        assert_eq!(preview_for_item("# 一级标题", "# "), "# 一级标题");
        assert_eq!(preview_for_item("## 二级标题", "## "), "## 二级标题");
        assert!(preview_for_item("```rust", "```rust\n\n```").starts_with("```rust\n"));
        assert!(preview_for_item("```rust", "```rust\n\n```").contains("fn main"));
        assert_eq!(preview_for_item("--- 分隔线", "\n---\n"), "---");
        assert!(preview_for_item("| 表格 |", "| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |").contains("| --- |"));
        assert_eq!(preview_for_item("<!-- 注释 -->", "<!-- 注释 -->"), "（注释不会显示在预览里）");
    }

}
