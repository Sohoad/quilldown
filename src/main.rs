#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod document;
mod model;
mod preview;
mod theme;
mod workspace;

use document::Document;
use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::component::TitleBar;
use gpui_kit::*;
use model::AppModel;
use quilldown::settings;
use quilldown::{APP_NAME, VERSION};
use std::path::PathBuf;
use workspace::{
    CloseOverlay, CloseTab, NewTab, NextTab, OpenFile, PrevTab, SaveFile, SaveFileAs, ToggleSettings,
    ToggleSplit, Workspace,
};

#[derive(Clone)]
pub struct GlobalModel(pub Entity<AppModel>);

impl Global for GlobalModel {}

// The default component bundle already carries the common icons. Only the
// handful Quilldown adds on top is embedded, which keeps the portable exe slim.
icon_assets!(
    ExtraIcons,
    [Columns2, FileCode, FilePlus, Keyboard, Pencil, Shield, Sparkles, SquarePen, Table]
);

struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

fn window_options(cx: &mut App, model: &Entity<AppModel>) -> WindowOptions {
    let s = model.read(cx).settings.clone();
    let w = s.window_width.unwrap_or(1180.0).clamp(760.0, 3840.0);
    let h = s.window_height.unwrap_or(760.0).clamp(520.0, 2160.0);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(w), px(h)),
            cx,
        ))),
        window_min_size: Some(size(px(760.), px(520.))),
        ..TitleBar::window_options()
    }
}

/// Open a fresh window that owns `docs`, sharing the same `AppModel`.
pub fn open_workspace_window(
    cx: &mut App,
    model: Entity<AppModel>,
    docs: Vec<Entity<Document>>,
    active: usize,
) -> Result<Entity<Workspace>, String> {
    let options = window_options(cx, &model);
    let model_for_view = model.clone();
    let (_, view) = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Workspace::new(window, cx, model_for_view, docs, active))
    })
    .map_err(|e| format!("无法创建新窗口：{e}"))?;
    Ok(view)
}

fn write_welcome_image() -> String {
    let dir = settings::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("welcome.png");
    if !path.exists() {
        let _ = std::fs::write(&path, include_bytes!("../assets/welcome.png"));
    }
    path.display().to_string().replace('\\', "/")
}

fn welcome_markdown() -> String {
    let _ = write_welcome_image();
    format!(
        r#"# 欢迎使用 Quilldown

> 轻巧落笔，安静成文。一款用 **Rust + GPUI** 打造的便携式 Markdown 编辑器。

![Quilldown](welcome.png)

## 三步开始

1. 在左侧写下 Markdown，右侧会**实时渲染**。
2. 点击顶部的 **分栏 / 编辑 / 预览** 切换视图，`Ctrl + Shift + M` 可快速开关双列对照。
3. 拖动标签页到编辑区并松手，就能把它**分离为独立窗口**；`Ctrl + N` 新建标签页。

## 常用语法一屏看完

- **粗体**、*斜体*、~~删除线~~、`行内代码`
- [x] 任务清单：已完成
- [ ] 任务清单：待办
- [Quilldown on GitHub](https://github.com/Sohoad/quilldown)

### 表格

| 功能 | 快捷键 | 说明 |
| --- | --- | --- |
| 新建标签页 | `Ctrl + N` | 立刻开始一篇新文档 |
| 打开文件 | `Ctrl + O` | 支持 Markdown、TXT、HTML、CSV、配置与源码 |
| 保存 / 另存为 | `Ctrl + S` / `Ctrl + Shift + S` | 原子写入，避免半截文件 |
| 设置 | `Ctrl + ,` | 开机自启、右键“打开方式”、主题与更新 |

### 代码块

```rust
fn main() {{
    println!("Hello, Quilldown!");
}}
```

### 输入补全

在行首输入 `#`、`-`、`1.`、`>`、`|`、`![` 或 ```` ``` ````，会弹出 Markdown 指令建议；
在正文里输入 `**`、`*`、`~~`、`$` 也能唤出对应片段。`↑` `↓` 选择，`Enter` 确认，`Esc` 关闭。

---

*这是启动时生成的示例文档，没有绑定文件路径。按 `Ctrl + S` 即可把它保存成自己的第一篇笔记。*
"#
    )
}

fn initial_docs(window: &mut Window, cx: &mut App, files: &[PathBuf]) -> Vec<Entity<Document>> {
    let mut docs = Vec::new();
    for path in files {
        match Document::open(window, cx, path) {
            Ok(doc) => docs.push(doc),
            Err(e) => eprintln!("Quilldown: {e}"),
        }
    }
    if docs.is_empty() {
        docs.push(Document::welcome(window, cx, &welcome_markdown()));
    }
    docs
}

fn print_help() {
    println!(
        "{APP_NAME} {VERSION} — 便携式 Markdown 编辑器\n\n用法：\n  quilldown [文件…]\n\n选项：\n  --version     显示版本\n  --help        显示本帮助\n  --autostart   由开机启动项调用（正常打开窗口）\n\n数据目录：程序同级的 Quilldown-data/"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{APP_NAME} {VERSION}");
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }

    settings::init_data_dir();

    let files: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .filter(|p: &PathBuf| p.exists())
        .collect();

    application().with_assets(AppAssets).run(move |cx| {
        init(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-n", NewTab, Some("Workspace")),
            KeyBinding::new("ctrl-o", OpenFile, Some("Workspace")),
            KeyBinding::new("ctrl-s", SaveFile, Some("Workspace")),
            KeyBinding::new("ctrl-shift-s", SaveFileAs, Some("Workspace")),
            KeyBinding::new("ctrl-w", CloseTab, Some("Workspace")),
            KeyBinding::new("ctrl-,", ToggleSettings, Some("Workspace")),
            KeyBinding::new("ctrl-shift-m", ToggleSplit, Some("Workspace")),
            KeyBinding::new("ctrl-tab", NextTab, Some("Workspace")),
            KeyBinding::new("ctrl-shift-tab", PrevTab, Some("Workspace")),
            KeyBinding::new("escape", CloseOverlay, Some("Workspace")),
        ]);

        let model = cx.new(|cx| AppModel::new(cx));
        cx.set_global(GlobalModel(model.clone()));

        let model_for_window = model.clone();
        let options = window_options(cx, &model);
        let result = gpui_kit::open_window(options, cx, move |window, cx| {
            let docs = initial_docs(window, cx, &files);
            cx.new(|cx| Workspace::new(window, cx, model_for_window, docs, 0))
        });
        if let Err(e) = result {
            eprintln!("Quilldown: 无法打开窗口：{e}");
        }
    });
}
