//! A single open document: editor state, live preview state, path, and dirty
//! tracking. Documents are shared entities, which is what lets a dragged tab
//! move to a new window without copying text.

use gpui_kit::component::input::{CompletionMenuOptions, EditorState, InputEvent, TabSize};
use gpui_kit::component::text::TextViewState;
use gpui_kit::*;
use quilldown::completion;
use quilldown::format::{self, DocKind, PreviewFormat};
use quilldown::settings::{self, AppSettings};
use quilldown::stats::{self, DocStats};
use quilldown::{HUGE_FILE_BYTES, LARGE_FILE_BYTES};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT_DOC_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_UNTITLED: AtomicU64 = AtomicU64::new(1);

pub fn next_untitled_name() -> String {
    format!("未命名-{}.md", NEXT_UNTITLED.fetch_add(1, Ordering::Relaxed))
}

fn hash_text(text: &str) -> u64 {
    // FNV-1a: cheap enough to run on every debounce even for multi-megabyte files.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in text.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

pub struct Document {
    pub id: u64,
    pub path: Option<PathBuf>,
    /// File name, or the placeholder name for an untitled buffer.
    pub title: String,
    pub kind: DocKind,
    pub preview_format: PreviewFormat,
    pub editor: Entity<EditorState>,
    pub preview: Entity<TextViewState>,
    pub dirty: bool,
    pub revision: u64,
    saved_hash: u64,
    pub stats: DocStats,
    pub bytes: usize,
    pub is_large: bool,
    pub is_huge: bool,
    /// Large documents open in source-first mode and only build the full
    /// preview when the user actually shows it.
    pub preview_loaded: bool,
    /// Preview source split into layout-friendly chunks for large documents.
    pub preview_chunks: Vec<String>,
    pub preview_chunk: usize,
    pub chunked_preview: bool,
    pub preview_pending: bool,
    pub last_error: Option<String>,
    _subscriptions: Vec<Subscription>,
    _debounce: Option<Task<()>>,
}

impl Document {
    pub fn empty(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let title = next_untitled_name();
        Self::create(window, cx, "", None, DocKind::Markdown, title, true)
    }

    pub fn welcome(window: &mut Window, cx: &mut App, sample: &str) -> Entity<Self> {
        Self::create(
            window,
            cx,
            sample,
            None,
            DocKind::Markdown,
            "欢迎使用 Quilldown.md".to_string(),
            true,
        )
    }

    pub fn open(window: &mut Window, cx: &mut App, path: &Path) -> Result<Entity<Self>, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
        let text = format::decode_text(&bytes)?;
        let kind = format::detect_kind(Some(path), &text);
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("未命名")
            .to_string();
        Ok(Self::create(
            window,
            cx,
            &text,
            Some(path.to_path_buf()),
            kind,
            title,
            true,
        ))
    }

    pub fn create(
        window: &mut Window,
        cx: &mut App,
        text: &str,
        path: Option<PathBuf>,
        kind: DocKind,
        title: String,
        clean: bool,
    ) -> Entity<Self> {
        let settings = settings::load_settings();
        let bytes = text.len();
        let initial_stats = stats::stats(text);
        let hash = hash_text(text);
        let is_large = bytes >= LARGE_FILE_BYTES;
        // Large files do not pay for a preview until the user opens one:
        // a single table with thousands of rows can take seconds to lay out,
        // so the preview starts empty and is built on demand.
        let seed: &str = if is_large { "" } else { text };
        let (preview_format, preview_src) = format::preview_source(kind, path.as_deref(), seed);
        let preview_loaded = !is_large;
        let language = kind.language(path.as_deref());
        let id = NEXT_DOC_ID.fetch_add(1, Ordering::Relaxed);

        cx.new(|cx| {
            let completion_enabled = settings.completion_enabled;
            let word_wrap = settings.word_wrap;
            let editor = cx.new(|cx| {
                let mut editor_state = EditorState::new(window, cx)
                    .default_value(text.to_string())
                    .language(language)
                    .soft_wrap(word_wrap && !is_large)
                    .tab_size(TabSize {
                        tab_size: 2,
                        hard_tabs: false,
                    });
                if completion_enabled {
                    let lsp = editor_state.lsp_mut();
                    lsp.completion_provider = Some(completion::provider());
                    lsp.completion_menu = CompletionMenuOptions {
                        max_width: px(440.),
                    };
                }
                editor_state
            });

            let preview = cx.new(|cx| {
                let state = match preview_format {
                    PreviewFormat::Markdown => TextViewState::markdown(&preview_src, cx),
                    PreviewFormat::Html => TextViewState::html(&preview_src, cx),
                };
                state.scrollable(true).selectable(true)
            });

            let sub = cx.subscribe_in(&editor, &*window, |doc: &mut Document, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    doc.on_edited(window, cx);
                }
            });

            Document {
                id,
                path,
                title,
                kind,
                preview_format,
                editor,
                preview,
                dirty: !clean,
                revision: 0,
                saved_hash: hash,
                stats: initial_stats,
                bytes,
                is_large,
                is_huge: bytes >= HUGE_FILE_BYTES,
                preview_loaded,
                preview_chunks: Vec::new(),
                preview_chunk: 0,
                chunked_preview: false,
                preview_pending: false,
                last_error: None,
                _subscriptions: vec![sub],
                _debounce: None,
            }
        })
    }

    fn on_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        self.preview_pending = true;
        let revision = self.revision;
        // Large documents wait a little longer before re-parsing, so a burst
        // of typing never queues more than one background layout.
        let delay = if self.is_huge {
            420
        } else if self.is_large {
            280
        } else {
            110
        };
        self._debounce = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(delay)).await;
            let _ = this.update_in(cx, |doc, _window, cx| {
                if doc.revision == revision {
                    doc.refresh_preview(cx);
                }
            });
        }));
        cx.notify();
    }

    /// Recompute statistics and push the latest text into the preview.
    /// `TextViewState::set_text` parses large replacements on a background
    /// thread, appends incrementally, and virtualizes blocks when scrolling.
    pub fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let value = self.editor.read(cx).value();
        let text: &str = value.as_ref();
        self.dirty = hash_text(text) != self.saved_hash;
        self.stats = stats::stats(text);
        self.bytes = text.len();
        self.is_large = self.bytes >= LARGE_FILE_BYTES;
        self.is_huge = self.bytes >= HUGE_FILE_BYTES;
        if self.preview_loaded {
            self.push_preview(text, cx);
        }
        self.preview_pending = false;
        cx.notify();
    }

    /// Build the full preview for a large document the first time the user
    /// switches to a layout that shows it.
    pub fn ensure_preview_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.preview_loaded {
            self.preview_loaded = true;
            self.refresh_preview(cx);
        }
    }

    fn push_preview(&mut self, text: &str, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let (fmt, chunks, chunked) = if self.is_large {
            let (fmt, full) = format::preview_source(self.kind, path.as_deref(), text);
            let chunks = match self.kind {
                DocKind::Markdown | DocKind::Mdx | DocKind::PlainText => {
                    format::chunk_markdown(text, format::PREVIEW_CHUNK_BYTES)
                }
                DocKind::Html => format::chunk_lines(text, format::PREVIEW_CHUNK_BYTES),
                DocKind::Code | DocKind::Config | DocKind::Log => format::chunk_fenced_code(
                    self.kind.language(path.as_deref()),
                    text,
                    format::PREVIEW_CHUNK_BYTES,
                ),
                DocKind::Csv => vec![full],
            };
            (fmt, chunks, true)
        } else {
            let (fmt, source) = format::preview_source(self.kind, path.as_deref(), text);
            (fmt, vec![source], false)
        };
        self.preview_chunks = chunks;
        self.chunked_preview = chunked;
        if self.preview_chunk >= self.preview_chunks.len() {
            self.preview_chunk = 0;
        }
        let source = self.preview_chunks.get(self.preview_chunk).cloned().unwrap_or_default();
        if fmt != self.preview_format {
            self.preview_format = fmt;
            self.preview = cx.new(|cx| {
                let state = match fmt {
                    PreviewFormat::Markdown => TextViewState::markdown(&source, cx),
                    PreviewFormat::Html => TextViewState::html(&source, cx),
                };
                state.scrollable(true).selectable(true)
            });
        } else {
            self.preview.update(cx, |state, cx| {
                state.set_text(&source, cx);
            });
        }
    }

    /// Move to another preview chunk (large documents only), wrapping around.
    pub fn step_preview_chunk(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.preview_chunks.len() <= 1 {
            return;
        }
        let n = self.preview_chunks.len() as isize;
        self.preview_chunk = (self.preview_chunk as isize + delta).rem_euclid(n) as usize;
        let source = self.preview_chunks[self.preview_chunk].clone();
        self.preview.update(cx, |state, cx| state.set_text(&source, cx));
        cx.notify();
    }

    pub fn apply_settings(&mut self, s: &AppSettings, window: &mut Window, cx: &mut Context<Self>) {
        let provider = if s.completion_enabled {
            Some(completion::provider())
        } else {
            None
        };
        self.editor.update(cx, |editor, cx| {
            editor.set_soft_wrap(s.word_wrap && !self.is_large, window, cx);
            editor.lsp_mut().completion_provider = provider;
            cx.notify();
        });
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err("需要另存为".into());
        };
        self.save_to(&path, cx)
    }

    /// Save to a new path. A missing extension becomes `.md`, since Markdown
    /// is Quilldown's native format.
    pub fn save_as(&mut self, mut path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        if path.extension().is_none() {
            path.set_extension("md");
        }
        self.save_to(&path, cx)
    }

    fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self.editor.read(cx).value().to_string();
        settings::atomic_write(path, text.as_bytes())?;
        let new_kind = format::detect_kind(Some(path), &text);
        let kind_changed = new_kind != self.kind;
        self.kind = new_kind;
        self.path = Some(path.to_path_buf());
        self.title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("未命名")
            .to_string();
        self.saved_hash = hash_text(&text);
        self.dirty = false;
        self.bytes = text.len();
        self.stats = stats::stats(&text);
        self.is_large = self.bytes >= LARGE_FILE_BYTES;
        self.is_huge = self.bytes >= HUGE_FILE_BYTES;
        self.last_error = None;
        if kind_changed {
            if self.preview_loaded {
                self.push_preview(&text, cx);
            } else {
                self.preview_loaded = true;
                self.refresh_preview(cx);
            }
        }
        cx.notify();
        Ok(())
    }

    /// Directory used to resolve relative image paths in the preview.
    pub fn base_dir(&self) -> PathBuf {
        self.path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(settings::data_dir)
    }

    pub fn display_title(&self) -> String {
        self.title.clone()
    }
}
