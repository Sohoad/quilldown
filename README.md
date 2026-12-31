# Quilldown · 墨羽

> **轻巧落笔，安静成文。** 一款用 **Rust + GPUI** 打造的便携式 Markdown 编辑器。

Quilldown 取意于 *Quill（羽毛笔）+ Markdown*。它只有一个可执行文件（约 **3.2 MB**），双击即用、不弹控制台；所有设置、最近记录和更新包都放在程序同级的 `Quilldown-data/` 目录里，拷贝整个文件夹就能带走你的写作环境。

界面设计语言借鉴 [Atrium Desktop](https://github.com/wynter-yaxley/atrium-desktop)：液态玻璃质感的半透明面板、发丝高光、胶囊控件、克制的蓝色强调色，以及一套在浅色与深色之间共用的层级规则。

![Quilldown 界面预览](docs/screenshot.png)

## 功能特性

- **实时渲染预览**：标题、段落、强调、删除线、引用、有序 / 无序 / 任务列表、表格、围栏代码块、行内代码、链接、图片（本地相对路径、绝对路径、HTTP/HTTPS 与 Data URL）、分隔线、HTML 内联、任务复选框等 GFM 常见语法。
- **可开关的双列对照**：顶部「编辑 / 分栏 / 预览」分段控件，或 `Ctrl + Shift + M` 一键开关双列对照；中间分隔条可拖动，自由调整左右宽度。
- **完整文件操作**：新建、打开（支持多选）、保存、另存为；原子写入避免半截文件；未保存的标签页与窗口关闭前会询问「保存 / 不保存 / 取消」。
- **多标签页 + 拖动分离**：`+` 新建标签；按住标签左右拖动可排序；把标签拖出标签栏、在编辑区松手即可**分离为独立窗口**。分离后的文档是共享实体，不复制文本、不丢撤销历史。
- **自动识别常见文本与文档格式**：Markdown（`.md/.markdown/.mdown/.mkd/...`）、MDX、纯文本、HTML、CSV/TSV、JSON / YAML / TOML / XML / INI 等配置、日志，以及 Rust / Python / JS / TS / C / C++ / Go / Java 等源码。没有扩展名时按内容嗅探；支持 UTF-8（含 BOM）、UTF-16 LE/BE 与 GB18030 回退解码，自动拒绝二进制文件。CSV 会直接转成表格预览，代码与配置以围栏代码块展示。
- **大文件不卡顿**：超过 512 KiB 自动关闭编辑区自动换行并以编辑模式打开，预览按需加载；预览按约 20 KB 分块排版，超长表格自动拆行并重复表头，标题栏提供 `‹ 分块 n / N ›` 翻页。
- **Markdown 指令补全**：输入 `#`、`>`、`-`、`1.`、`- [ ]`、```` ``` ````、`**`、`*`、`~~`、`` ` ``、`[`、`![`、`|`、`$` 等符号时弹出片段建议；继续输入可过滤（如 ```` ```r ```` → Rust 代码块）；`↑` `↓` 选择，`Enter` 确认，`Esc` 关闭，`Ctrl + Space` 主动唤出。
- **设置面板**：侧边栏 + 分组卡片 + 底部状态胶囊，改动即时生效并自动保存，支持**撤销上次设置更改**与**恢复默认**。
  - **开机自启**：写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，无需管理员权限，关闭即移除。
  - **注册到右键「打开方式」**：在 `HKCU\Software\Classes` 下注册 `Quilldown.Markdown` ProgID 与 `Applications\quilldown.exe`，把常见文本扩展名加入 `OpenWithProgids`，不篡改默认应用；另提供「打开默认应用设置」入口。
  - **更新**：通过 GitHub Releases API 检查新版本，展示更新说明、下载便携包到 `Quilldown-data/updates/`，并可跳转发布页。
  - **关于**：版本、作者 **Sohoad**、MIT 许可、项目仓库与发布页入口。
- **撤销**：编辑区支持 `Ctrl + Z` / `Ctrl + Y`（工具栏亦有撤销 / 重做按钮）；设置面板可撤销上一次设置更改。

## 性能策略

Quilldown 面向「打开快、占用低、大文件不卡」设计：

| 环节 | 策略 |
| --- | --- |
| 启动 | 原生 Rust 单可执行文件（UPX 压缩后约 3.2 MB）；只内嵌默认组件图标 + 9 个额外图标；无运行时资源目录；首屏只创建当前文档的编辑器 |
| 编辑 | GPUI 代码编辑器按可视行虚拟布局；输入不触发同步解析 |
| 预览同步 | 输入后防抖（普通 110ms / 大文件 280ms / 超大文件 420ms），只取最新版本刷新，过期任务自动作废 |
| Markdown 解析 | 预览使用 `TextViewState` 后台解析；追加文本走增量解析；替换超过 4 KiB 的文档不在 UI 线程解析 |
| 大文件渲染 | `> 512 KiB` 以「编辑」模式打开并自动关闭自动换行（改为横向滚动），预览按需加载；预览切成约 20 KB 分块，每块独立排版，超长表格按行拆分并重复表头，跨块代码围栏自动闭合重开；`> 3 MiB` 提升防抖并标记「增量预览」 |
| 补全 | 无状态提供器，只读取当前行前缀，复杂度 O(行长度) |
| 统计 | 字数 / 字符 / 行数单次线性扫描，仅在防抖后计算 |

仓库内提供大文件基准脚本（`scripts/bench.ps1`）与合成大文档生成器（`scripts/make_large_md.py`）。

### 实测参考

在开发机（Windows 11，Release 构建）上的冒烟数据：

| 场景 | 首窗可见 | 工作集内存 |
| --- | --- | --- |
| 小文档（约 30 字节） | 约 0.9–1.2 s | 约 130 MiB |
| 2.23 MiB / 7,359 行 / 7,254 行表格的真实清单（编辑模式） | 约 1.2 s | 约 127 MiB |
| 4.16 MiB / 170,469 行合成 Markdown（编辑模式，预览按需加载） | 约 1.4 s | 约 226 MiB |

表格式大文档切到分栏 / 预览后按 20 KB 分块排版，仍然保持可交互（示例文件共 165 个分块）。复现：运行 `scripts/bench.ps1`。不同显卡、DPI 与系统版本会带来差异。

## 快捷键

| 操作 | 快捷键 |
| --- | --- |
| 新建标签页 | `Ctrl + N` |
| 打开文件 | `Ctrl + O` |
| 保存 / 另存为 | `Ctrl + S` / `Ctrl + Shift + S` |
| 关闭标签页 | `Ctrl + W` |
| 撤销 / 重做 | `Ctrl + Z` / `Ctrl + Y` |
| 开关双列对照 | `Ctrl + Shift + M` |
| 下一个 / 上一个标签页 | `Ctrl + Tab` / `Ctrl + Shift + Tab` |
| 设置 | `Ctrl + ,` |
| 关闭弹层 | `Esc` |
| 主动唤出补全 | `Ctrl + Space` |

## 便携模式

```
Quilldown-v0.1.1-windows-x64-portable/
├─ quilldown.exe          # 双击即用，无需安装
├─ Quilldown-data/        # 首次运行自动生成
│  ├─ settings.json       # 主题、字号、自启、右键打开方式等
│  ├─ recent.json         # 最近打开的文件
│  ├─ welcome.png         # 欢迎文档示例图
│  └─ updates/            # 通过应用下载的更新包
├─ README.md
└─ LICENSE
```

- 不写注册表，除非你主动打开「开机自启」或「注册到右键“打开方式”」；两项都只写 `HKCU`，可随时在设置中关闭。
- 若程序位于只读目录（如 `Program Files`），数据目录自动回退到 `%APPDATA%\Quilldown`。
- 也可在命令行执行 `quilldown.exe <文件…>` 一次打开多个文件，或把文件拖到程序图标上打开。

## 更新机制

1. 应用启动时（可在设置中关闭）或点击「立即检查更新」，请求  
   `GET https://api.github.com/repos/Sohoad/quilldown/releases/latest`
2. 将 `tag_name` 与当前版本做语义化版本比较；有新版本时展示更新说明、构建产物名称与大小。
3. 「下载更新包」将优先选择文件名包含 `portable` 的 `.zip`（其次任意 `.zip`、`.exe`），保存到 `Quilldown-data/updates/`；「前往发布页」在浏览器打开对应 Release。
4. 升级方式：退出 Quilldown，用新包中的 `quilldown.exe` 覆盖旧文件即可，`Quilldown-data/` 会原样保留。

发布新版本只需推送形如 `v0.2.0` 的标签，GitHub Actions（`.github/workflows/release.yml`）会自动构建、用 UPX 压缩并上传 `Quilldown-vX.Y.Z-windows-x64-portable.zip` 与独立的 `quilldown.exe`。

## 从源码构建

环境要求：Rust（stable，MSVC 工具链）与 Visual Studio Build Tools（C++ 桌面开发负载）。

```powershell
# 开发构建
cargo build

# 发布构建（thin LTO、strip）
cargo build --release

# 运行
cargo run --release
```

> 注意：请确保 PATH 中 `cargo` / `rustc` 指向同一套 MSVC 工具链。若机器同时装有 `gnullvm` 版本，可把 `%USERPROFILE%\.cargo\bin` 放到 PATH 最前。

构建产物：`target/release/quilldown.exe`。Windows 图标与版本资源由 `build.rs`（`tauri-winres`）嵌入。

## 测试

```powershell
cargo test
```

核心库测试覆盖：格式识别与内容嗅探、BOM / UTF-16 解码、二进制拒绝、代码围栏转义、CSV 转表格、设置读写与缺省字段兼容、最近文件去重、Markdown 补全触发与过滤、版本比较与 Release JSON 解析、字数统计等。

## 项目结构

```
src/
├─ main.rs          入口、窗口创建、快捷键、欢迎文档
├─ lib.rs           核心库导出与常量
├─ format.rs        格式识别、解码、CSV→表格、围栏包装
├─ settings.rs      便携数据目录、设置与最近文件持久化
├─ system.rs        HKCU 开机自启 / 打开方式注册、资源管理器与 URL 辅助
├─ updater.rs       GitHub Releases 检测、版本比较、更新包下载
├─ completion.rs    Markdown 指令补全提供器
├─ stats.rs         字数 / 字符 / 行数统计
├─ model.rs         应用级共享状态（设置、撤销栈、更新状态）
├─ document.rs      文档实体（编辑器、预览、脏标记、防抖刷新）
├─ theme.rs         液态玻璃调色板（浅色 / 深色）
└─ workspace.rs     标题栏、标签页、编辑 / 预览面板、状态栏、设置与对话框
assets/             应用图标、欢迎图
scripts/            大文件生成与基准脚本
docs/               截图与设计说明
```

## 设计说明

- **一套调色板，两种外观**：`theme.rs` 定义浅色 / 深色全部语义色；编辑器、预览、标签、设置卡片都从同一个 `Palette` 取色。
- **玻璃层次**：背景为柔和渐变 + 三团低透明度色晕；面板使用半透明 `glass` 与 1px 高光描边；浮层使用更实的 `glass_strong` 与柔和投影。
- **排版**：界面使用 Segoe UI Variable（Windows 11 自带），编辑区使用 Consolas；等宽数字与清晰的字号层级保证长时间阅读舒适。
- **交互反馈**：按钮悬停、标签选中、模式分段、开关与拖拽提示都有即时状态；设置改动即时生效，底部胶囊提示「自动保存」并提供撤销。

## 已知边界

- 仅提供便携模式，不提供安装包 / MSI。
- 目前聚焦文本类文档；Word `.docx`、PDF 等二进制文档不会直接编辑（打开时会给出明确提示）。
- 开机自启与「打开方式」注册目前仅支持 Windows；其他平台可正常构建核心库与运行测试。
- 自动更新只负责「检测 + 下载 + 跳转发布页」，不静默替换正在运行的可执行文件；网络请求优先使用 Windows 自带的 WinHTTP，出口 IP 被限流时回退到系统自带的 `curl.exe`。
- 发布用 UPX 压缩且未签名，个别安全软件可能提示未知发布者；可自行从源码构建未压缩版本。

## 作者与许可

- 作者：**Sohoad**
- 仓库：[github.com/Sohoad/quilldown](https://github.com/Sohoad/quilldown)
- 许可：[MIT License](LICENSE)

界面设计灵感来自 [Atrium Desktop](https://github.com/wynter-yaxley/atrium-desktop)（MIT）。感谢 GPUI 与 GPUI Kit 社区。
