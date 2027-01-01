//! The window shell: glass title bar, draggable tabs, editor/preview panes,
//! status bar, settings sheet, and confirmation dialogs.

use crate::document::Document;
use crate::model::{AppModel, UpdateState};
use crate::preview::resolve_image;
use crate::theme::{self, Palette};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::component::input::{Editor, GutterStyle, Redo, Undo};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{Icon, TitleBar, h_flex, h_resizable, resizable_panel, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quilldown::format::DocKind;
use quilldown::settings::{self, AppSettings, ThemePref};
use quilldown::stats::human_bytes;
use quilldown::system;
use quilldown::updater::ReleaseInfo;
use quilldown::{APP_NAME, APP_TAGLINE, AUTHOR, REPO_URL, VERSION};
use std::path::PathBuf;
use std::time::Duration;

gpui_kit::actions!(
    quilldown,
    [
        NewTab,
        OpenFile,
        SaveFile,
        SaveFileAs,
        CloseTab,
        ToggleSettings,
        ToggleSplit,
        NextTab,
        PrevTab,
        CloseOverlay
    ]
);

const TITLEBAR_H: f32 = 46.0;
const TAB_STRIP_H: f32 = 40.0;
const TAB_STRIP_PAD: f32 = 10.0;
const TAB_GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Edit,
    Split,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSection {
    Appearance,
    Editor,
    System,
    Update,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Success,
    Error,
}

#[derive(Clone)]
struct Notice {
    text: String,
    kind: NoticeKind,
}

#[derive(Clone)]
struct TabDrag {
    doc_id: u64,
    from_index: usize,
    start_x: f32,
    start_y: f32,
    active: bool,
    outside: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloseAction {
    Tab,
    Window,
}

#[derive(Clone)]
struct PendingClose {
    doc_id: u64,
    action: CloseAction,
}

pub struct Workspace {
    model: Entity<AppModel>,
    docs: Vec<Entity<Document>>,
    active: usize,
    mode: ViewMode,
    settings_open: bool,
    section: SettingsSection,
    tab_drag: Option<TabDrag>,
    tab_width: f32,
    notice: Option<Notice>,
    notice_seq: u64,
    pending_close: Option<PendingClose>,
    applied_dark: Option<bool>,
    applied_settings: Option<AppSettings>,
    last_window_title: String,
    /// Floating card that renders the highlighted Markdown snippet at its
    /// real preview size (the "指令实时预览" feature).
    completion_card: Entity<TextViewState>,
    completion_card_text: String,
    completion_card_detail: String,
    completion_sel: usize,
    completion_sig: (u64, String),
    _model_obs: Subscription,
    _doc_obs: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        model: Entity<AppModel>,
        docs: Vec<Entity<Document>>,
        active: usize,
    ) -> Self {
        let settings = model.read(cx).settings.clone();
        for doc in &docs {
            doc.update(cx, |doc, cx| doc.apply_settings(&settings, window, cx));
        }
        let obs = cx.observe(&model, |_, _, cx| cx.notify());
        let mut doc_obs = Vec::new();
        for doc in &docs {
            doc_obs.push(cx.observe(doc, |ws: &mut Workspace, _, cx| {
                ws.sync_completion_preview(cx);
                cx.notify();
            }));
            let editor = doc.read(cx).editor.clone();
            doc_obs.push(cx.observe(&editor, |ws: &mut Workspace, _, cx| {
                ws.sync_completion_preview(cx);
                cx.notify();
            }));
            let preview = doc.read(cx).preview.clone();
            doc_obs.push(cx.observe(&preview, |_, _, cx| cx.notify()));
        }
        let completion_card = cx.new(|cx| TextViewState::markdown("", cx));
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            let dirty = weak
                .read_with(cx, |ws, cx| ws.docs.iter().any(|d| d.read(cx).dirty))
                .unwrap_or(false);
            if !dirty {
                return true;
            }
            let _ = weak.update(cx, |ws, cx| ws.begin_close_window(cx));
            false
        });
        let active = if docs.is_empty() {
            0
        } else {
            active.min(docs.len() - 1)
        };
        Self {
            model,
            docs,
            active,
            mode: ViewMode::Split,
            settings_open: false,
            section: SettingsSection::Appearance,
            tab_drag: None,
            tab_width: 176.0,
            notice: None,
            notice_seq: 0,
            pending_close: None,
            applied_dark: None,
            applied_settings: Some(settings),
            last_window_title: String::new(),
            completion_card,
            completion_card_text: String::new(),
            completion_card_detail: String::new(),
            completion_sel: 0,
            completion_sig: (0, String::new()),
            _model_obs: obs,
            _doc_obs: doc_obs,
        }
    }

    fn settings(&self, cx: &App) -> AppSettings {
        self.model.read(cx).settings.clone()
    }

    fn active_doc(&self) -> Option<Entity<Document>> {
        self.docs.get(self.active).cloned()
    }

    fn show_notice(&mut self, text: impl Into<String>, kind: NoticeKind, cx: &mut Context<Self>) {
        self.notice_seq = self.notice_seq.wrapping_add(1);
        let seq = self.notice_seq;
        self.notice = Some(Notice {
            text: text.into(),
            kind,
        });
        let delay = if kind == NoticeKind::Error { 4800 } else { 2200 };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(delay)).await;
            let _ = this.update(cx, |ws, cx| {
                if ws.notice_seq == seq {
                    ws.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == ViewMode::Preview {
            return;
        }
        if let Some(doc) = self.active_doc() {
            doc.update(cx, |doc, cx| {
                doc.editor.update(cx, |editor, cx| editor.focus(window, cx));
            });
        }
    }

    // ------------------------------------------------------------------
    // File commands
    // ------------------------------------------------------------------

    fn watch_doc(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        self._doc_obs.push(cx.observe(doc, |ws: &mut Workspace, _, cx| {
            ws.sync_completion_preview(cx);
            cx.notify();
        }));
        let editor = doc.read(cx).editor.clone();
        self._doc_obs.push(cx.observe(&editor, |ws: &mut Workspace, _, cx| {
            ws.sync_completion_preview(cx);
            cx.notify();
        }));
        let preview = doc.read(cx).preview.clone();
        self._doc_obs.push(cx.observe(&preview, |_, _, cx| cx.notify()));
    }

    /// Keep the floating directive preview in sync with the completion menu:
    /// reset to the first candidate whenever the menu content changes, and
    /// render the highlighted snippet as real Markdown.
    fn sync_completion_preview(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        let info = if settings.completion_enabled && settings.completion_preview {
            self.active_doc().and_then(|doc| {
                let d = doc.read(cx);
                let editor = d.editor.read(cx);
                let menu = editor.completion_menu_state();
                if menu.open && !menu.items.is_empty() {
                    Some((menu.revision(), menu.query.clone(), menu.items.clone()))
                } else {
                    None
                }
            })
        } else {
            None
        };
        match info {
            Some((revision, query, items)) => {
                if self.completion_sig.0 != revision || self.completion_sig.1 != query {
                    self.completion_sig = (revision, query);
                    self.completion_sel = 0;
                }
                let sel = self.completion_sel.min(items.len() - 1);
                self.completion_sel = sel;
                let item = &items[sel];
                let source = quilldown::completion::preview_for_completion(item);
                let detail = item.detail.clone().unwrap_or_default();
                if self.completion_card_text != source || self.completion_card_detail != detail {
                    self.completion_card_text = source.clone();
                    self.completion_card_detail = detail;
                    self.completion_card
                        .update(cx, |state, cx| state.set_text(&source, cx));
                }
            }
            None => {
                if !self.completion_card_text.is_empty() {
                    self.completion_card_text.clear();
                    self.completion_card_detail.clear();
                    self.completion_card
                        .update(cx, |state, cx| state.set_text("", cx));
                }
            }
        }
    }

    /// Arrow keys move the completion menu selection; mirror that in the
    /// directive preview without consuming the key (the editor still handles
    /// it and confirms / dismisses the menu as usual).
    fn on_capture_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        if !(settings.completion_enabled && settings.completion_preview) {
            return;
        }
        let Some(doc) = self.active_doc() else {
            return;
        };
        let count = {
            let d = doc.read(cx);
            let editor = d.editor.read(cx);
            let menu = editor.completion_menu_state();
            if menu.open { menu.items.len() } else { 0 }
        };
        if count == 0 {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let changed = match key.as_str() {
            "up" => {
                self.completion_sel = (self.completion_sel + count - 1) % count;
                true
            }
            "down" => {
                self.completion_sel = (self.completion_sel + 1) % count;
                true
            }
            _ => false,
        };
        if changed {
            self.sync_completion_preview(cx);
            cx.notify();
        }
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = Document::empty(window, cx);
        let settings = self.settings(cx);
        doc.update(cx, |doc, cx| doc.apply_settings(&settings, window, cx));
        self.watch_doc(&doc, cx);
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.mode = ViewMode::Split;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self
            .active_doc()
            .and_then(|d| d.read(cx).path.as_ref().and_then(|p| p.parent().map(|p| p.to_path_buf())))
            .unwrap_or_else(settings::data_dir);
        let picked = rfd::FileDialog::new()
            .set_directory(start_dir)
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "mdx"])
            .add_filter(
                "文本与代码",
                &[
                    "txt", "text", "html", "htm", "csv", "tsv", "json", "yaml", "yml", "toml",
                    "xml", "ini", "log", "rs", "py", "js", "ts", "tsx", "c", "cpp", "go", "java",
                ],
            )
            .add_filter("所有文件", &["*"])
            .pick_files();
        let Some(paths) = picked else {
            return;
        };
        self.open_paths(paths, window, cx);
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths {
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if let Some(existing) = self.docs.iter().position(|d| {
                d.read(cx)
                    .path
                    .as_ref()
                    .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == canonical)
                    .unwrap_or(false)
            }) {
                self.active = existing;
                continue;
            }
            match Document::open(window, cx, &path) {
                Ok(doc) => {
                    let settings = self.settings(cx);
                    doc.update(cx, |doc, cx| doc.apply_settings(&settings, window, cx));
                    self.watch_doc(&doc, cx);
                    self.docs.push(doc);
                    self.active = self.docs.len() - 1;
                    self.model.update(cx, |m, _| m.remember_file(&path));
                }
                Err(e) => self.show_notice(e, NoticeKind::Error, cx),
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.active_doc() {
            self.save_doc(doc, window, cx);
        }
    }

    fn save_doc(&mut self, doc: Entity<Document>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if doc.read(cx).path.is_none() {
            return self.save_doc_as(doc, window, cx);
        }
        let result = doc.update(cx, |doc, cx| doc.save(cx));
        match result {
            Ok(()) => {
                if let Some(path) = doc.read(cx).path.clone() {
                    self.model.update(cx, |m, _| m.remember_file(&path));
                }
                self.watch_doc(&doc, cx);
                self.show_notice("已保存", NoticeKind::Success, cx);
                true
            }
            Err(e) => {
                self.show_notice(e, NoticeKind::Error, cx);
                false
            }
        }
    }

    fn save_doc_as(&mut self, doc: Entity<Document>, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (title, dir) = {
            let d = doc.read(cx);
            let dir = d
                .path
                .as_ref()
                .and_then(|p| p.parent().map(|p| p.to_path_buf()))
                .unwrap_or_else(settings::data_dir);
            (d.title.clone(), dir)
        };
        let picked = rfd::FileDialog::new()
            .set_directory(dir)
            .set_file_name(&title)
            .add_filter("Markdown", &["md", "markdown", "mdx"])
            .add_filter("纯文本", &["txt"])
            .add_filter("所有文件", &["*"])
            .save_file();
        let Some(path) = picked else {
            return false;
        };
        let result = doc.update(cx, |doc, cx| doc.save_as(path.clone(), cx));
        match result {
            Ok(()) => {
                let final_path = doc.read(cx).path.clone().unwrap_or(path);
                self.model.update(cx, |m, _| m.remember_file(&final_path));
                self.watch_doc(&doc, cx);
                self.show_notice(format!("已另存为 {}", final_path.display()), NoticeKind::Success, cx);
                true
            }
            Err(e) => {
                self.show_notice(e, NoticeKind::Error, cx);
                false
            }
        }
    }

    fn save_active_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.active_doc() {
            self.save_doc_as(doc, window, cx);
        }
    }

    fn undo_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.active_doc() {
            doc.update(cx, |doc, cx| {
                doc.editor.update(cx, |editor, cx| editor.focus(window, cx));
            });
            window.dispatch_action(Box::new(Undo), cx);
        }
    }

    fn redo_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.active_doc() {
            doc.update(cx, |doc, cx| {
                doc.editor.update(cx, |editor, cx| editor.focus(window, cx));
            });
            window.dispatch_action(Box::new(Redo), cx);
        }
    }

    fn select_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.docs.len() {
            self.active = index;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn next_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.docs.is_empty() {
            return;
        }
        let len = self.docs.len() as isize;
        let next = (self.active as isize + delta).rem_euclid(len) as usize;
        self.select_tab(next, window, cx);
    }

    fn remove_doc(&mut self, doc_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pos) = self.docs.iter().position(|d| d.read(cx).id == doc_id) {
            self.docs.remove(pos);
            if self.docs.is_empty() {
                self.active = 0;
            } else if self.active >= pos && self.active > 0 {
                self.active = (self.active - 1).min(self.docs.len() - 1);
            }
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn request_close_tab(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.iter().find(|d| d.read(cx).id == doc_id).cloned() else {
            return;
        };
        if doc.read(cx).dirty {
            self.pending_close = Some(PendingClose {
                doc_id,
                action: CloseAction::Tab,
            });
            cx.notify();
        } else if let Some(pos) = self.docs.iter().position(|d| d.read(cx).id == doc_id) {
            self.docs.remove(pos);
            if self.docs.is_empty() {
                self.active = 0;
            } else if self.active >= pos && self.active > 0 {
                self.active = (self.active - 1).min(self.docs.len() - 1);
            }
            cx.notify();
        }
    }

    fn close_active(&mut self, cx: &mut Context<Self>) {
        if let Some(doc) = self.active_doc() {
            let id = doc.read(cx).id;
            self.request_close_tab(id, cx);
        }
    }

    fn begin_close_window(&mut self, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.iter().find(|d| d.read(cx).dirty).cloned() {
            let id = doc.read(cx).id;
            self.pending_close = Some(PendingClose {
                doc_id: id,
                action: CloseAction::Window,
            });
            cx.notify();
        }
    }

    fn proceed_close(&mut self, action: CloseAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            CloseAction::Tab => {
                if let Some(pending) = self.pending_close.take() {
                    self.remove_doc(pending.doc_id, window, cx);
                }
            }
            CloseAction::Window => {
                self.pending_close = None;
                if let Some(doc) = self.docs.iter().find(|d| d.read(cx).dirty).cloned() {
                    let id = doc.read(cx).id;
                    self.pending_close = Some(PendingClose {
                        doc_id: id,
                        action: CloseAction::Window,
                    });
                    cx.notify();
                } else {
                    window.remove_window();
                }
            }
        }
    }

    fn confirm_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_close.clone() else {
            return;
        };
        let Some(doc) = self.docs.iter().find(|d| d.read(cx).id == pending.doc_id).cloned() else {
            self.pending_close = None;
            return;
        };
        let saved = self.save_doc(doc, window, cx);
        if saved {
            self.pending_close = None;
            self.proceed_close(pending.action, window, cx);
        }
    }

    fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_close.take() else {
            return;
        };
        self.proceed_close(pending.action, window, cx);
    }

    // ------------------------------------------------------------------
    // Tab dragging
    // ------------------------------------------------------------------

    fn tab_index_at(&self, x: f32) -> usize {
        let step = self.tab_width + TAB_GAP;
        let idx = ((x - TAB_STRIP_PAD) / step).floor();
        idx.max(0.0).min(self.docs.len().saturating_sub(1) as f32) as usize
    }

    fn begin_tab_press(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.docs.get(index) {
            let doc_id = doc.read(cx).id;
            self.active = index;
            self.tab_drag = Some(TabDrag {
                doc_id,
                from_index: index,
                start_x: event.position.x.as_f32(),
                start_y: event.position.y.as_f32(),
                active: false,
                outside: false,
            });
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn on_root_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.tab_drag.clone() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.tab_drag = None;
            cx.notify();
            return;
        }
        let x = event.position.x.as_f32();
        let y = event.position.y.as_f32();
        if !drag.active && ((x - drag.start_x).abs() > 5.0 || (y - drag.start_y).abs() > 5.0) {
            drag.active = true;
        }
        if !drag.active {
            return;
        }
        let strip_bottom = TITLEBAR_H + TAB_STRIP_H;
        let viewport = window.viewport_size();
        let outside = y > strip_bottom + 26.0 || y < 6.0 || x < 0.0 || x > viewport.width.as_f32();
        drag.outside = outside;
        if !outside && !self.docs.is_empty() {
            let target = self.tab_index_at(x);
            if target != drag.from_index && target < self.docs.len() {
                let from = drag.from_index.min(self.docs.len() - 1);
                self.docs.swap(from, target);
                self.active = target;
                drag.from_index = target;
                drag.doc_id = self.docs[target].read(cx).id;
            }
        }
        self.tab_drag = Some(drag);
        cx.notify();
    }

    fn on_root_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.tab_drag.take() else {
            return;
        };
        if drag.active {
            let y = event.position.y.as_f32();
            let strip_bottom = TITLEBAR_H + TAB_STRIP_H;
            let viewport = window.viewport_size();
            let x = event.position.x.as_f32();
            let outside = drag.outside
                || y > strip_bottom + 26.0
                || y < 6.0
                || x < 0.0
                || x > viewport.width.as_f32();
            if outside {
                self.detach_doc(drag.doc_id, window, cx);
            }
        }
        cx.notify();
    }

    fn detach_doc(&mut self, doc_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pos) = self.docs.iter().position(|d| d.read(cx).id == doc_id) else {
            return;
        };
        let doc = self.docs.remove(pos);
        if self.docs.is_empty() {
            self.active = 0;
        } else if self.active >= pos && self.active > 0 {
            self.active = (self.active - 1).min(self.docs.len() - 1);
        }
        let model = self.model.clone();
        match crate::open_workspace_window(cx, model, vec![doc], 0) {
            Ok(_) => {
                if self.docs.is_empty() {
                    window.remove_window();
                } else {
                    self.show_notice("标签已分离为独立窗口", NoticeKind::Success, cx);
                    self.focus_active(window, cx);
                }
            }
            Err(e) => self.show_notice(e, NoticeKind::Error, cx),
        }
    }

    // ------------------------------------------------------------------
    // Settings helpers
    // ------------------------------------------------------------------

    fn mutate_settings(&mut self, f: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        let mut next = self.settings(cx);
        f(&mut next);
        let result = self.model.update(cx, |m, cx| m.change_settings(next, cx));
        if let Err(e) = result {
            self.show_notice(e, NoticeKind::Error, cx);
        }
    }

    fn undo_settings(&mut self, cx: &mut Context<Self>) {
        let result = self.model.update(cx, |m, cx| m.undo_settings(cx));
        match result {
            Ok(()) => self.show_notice("已撤销上次设置更改", NoticeKind::Info, cx),
            Err(e) => self.show_notice(e, NoticeKind::Error, cx),
        }
    }

    fn reset_settings(&mut self, cx: &mut Context<Self>) {
        let result = self.model.update(cx, |m, cx| m.reset_settings(cx));
        match result {
            Ok(()) => self.show_notice("已恢复默认设置（可撤销）", NoticeKind::Info, cx),
            Err(e) => self.show_notice(e, NoticeKind::Error, cx),
        }
    }

    fn sync_theme_and_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.model.read(cx).settings.clone();
        let dark = theme::is_dark(s.theme, window);
        if self.applied_dark != Some(dark) {
            Theme::change(
                if dark { ThemeMode::Dark } else { ThemeMode::Light },
                Some(window),
                cx,
            );
            self.applied_dark = Some(dark);
        }
        if self.applied_settings.as_ref() != Some(&s) {
            for doc in &self.docs {
                doc.update(cx, |doc, cx| doc.apply_settings(&s, window, cx));
            }
            self.applied_settings = Some(s);
        }
    }

    fn palette_for(&self, window: &Window, cx: &App) -> Palette {
        let pref = self.model.read(cx).settings.theme;
        theme::palette(theme::is_dark(pref, window))
    }

    fn sync_window_title(&mut self, window: &mut Window, cx: &App) {
        let title = match self.active_doc() {
            Some(doc) => {
                let d = doc.read(cx);
                format!("{}{} — {}", if d.dirty { "• " } else { "" }, d.title, APP_NAME)
            }
            None => APP_NAME.to_string(),
        };
        if title != self.last_window_title {
            window.set_window_title(&title);
            self.last_window_title = title;
        }
    }

    // ------------------------------------------------------------------
    // Rendering: title bar & tabs
    // ------------------------------------------------------------------

    fn render_titlebar(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.mode;
        let has_doc = !self.docs.is_empty();
        let dark = p.dark;
        TitleBar::new()
            .h(px(TITLEBAR_H))
            .pl(px(10.))
            .pr(px(4.))
            .bg(p.glass)
            .border_color(p.border_soft)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .mr(px(6.))
                            .child(logo_mark(p, 26.0))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(APP_NAME),
                            )
                            .child(pill("PORTABLE", p.accent_soft, p.accent)),
                    )
                    .child(div().w(px(1.)).h(px(18.)).bg(p.border_soft).mx(px(4.)))
                    .child(
                        toolbar_button("tb-new", IconName::FilePlus, Some("新建"), false, true, p)
                            .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx))),
                    )
                    .child(
                        toolbar_button("tb-open", IconName::FolderOpen, Some("打开"), false, true, p)
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                    )
                    .child(
                        toolbar_button("tb-save", IconName::Save, Some("保存"), false, has_doc, p)
                            .when(has_doc, |e| {
                                e.on_click(cx.listener(|this, _, window, cx| this.save_active(window, cx)))
                            }),
                    )
                    .child(div().w(px(1.)).h(px(18.)).bg(p.border_soft).mx(px(2.)))
                    .child(
                        toolbar_button("tb-undo", IconName::Undo2, None, false, has_doc, p)
                            .when(has_doc, |e| {
                                e.on_click(cx.listener(|this, _, window, cx| this.undo_active(window, cx)))
                            }),
                    )
                    .child(
                        toolbar_button("tb-redo", IconName::Redo2, None, false, has_doc, p)
                            .when(has_doc, |e| {
                                e.on_click(cx.listener(|this, _, window, cx| this.redo_active(window, cx)))
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(px(2.))
                            .p(px(3.))
                            .rounded(px(11.))
                            .bg(p.glass_soft)
                            .border_1()
                            .border_color(p.border_soft)
                            .child(
                                mode_button("mode-edit", IconName::Pencil, "编辑", mode == ViewMode::Edit, p)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.mode = ViewMode::Edit;
                                        this.focus_active(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                mode_button(
                                    "mode-split",
                                    IconName::Columns2,
                                    "分栏",
                                    mode == ViewMode::Split,
                                    p,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.mode = ViewMode::Split;
                                    this.focus_active(window, cx);
                                    cx.notify();
                                })),
                            )
                            .child(
                                mode_button("mode-preview", IconName::Eye, "预览", mode == ViewMode::Preview, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mode = ViewMode::Preview;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().w(px(6.)))
                    .child(
                        toolbar_button("tb-settings", IconName::Settings2, None, self.settings_open, true, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_open = !this.settings_open;
                                cx.notify();
                            })),
                    )
                    .when(dark, |e| e),
            )
    }

    fn render_tab_strip(&mut self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_w = window.viewport_size().width.as_f32();
        let n = self.docs.len().max(1) as f32;
        let plus_w = 34.0;
        let available = viewport_w - TAB_STRIP_PAD * 2.0 - plus_w - TAB_GAP * n;
        self.tab_width = (available / n).clamp(84.0, 184.0);

        let mut strip = h_flex()
            .id("tab-strip")
            .h(px(TAB_STRIP_H))
            .w_full()
            .flex_shrink_0()
            .items_center()
            .gap(px(TAB_GAP))
            .px(px(TAB_STRIP_PAD))
            .bg(p.glass_soft)
            .border_b_1()
            .border_color(p.border_soft);

        for (idx, doc) in self.docs.clone().iter().enumerate() {
            let d = doc.read(cx);
            let active = idx == self.active;
            let dragging = self
                .tab_drag
                .as_ref()
                .map(|t| t.active && t.doc_id == d.id)
                .unwrap_or(false);
            let doc_id = d.id;
            let title = d.title.clone();
            let dirty = d.dirty;
            let icon = icon_for_kind(d.kind);
            let tab = h_flex()
                .id(("tab", idx))
                .w(px(self.tab_width))
                .h(px(30.))
                .px(px(9.))
                .gap(px(6.))
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(if active { p.border } else { transparent_black() })
                .bg(if active { p.tab_active } else { transparent_black() })
                .text_color(if active { p.text } else { p.text_muted })
                .cursor_pointer()
                .when(dragging, |e| e.opacity(0.55))
                .when(!active, |e| e.hover(move |s| s.bg(p.tab_hover).text_color(p.text)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.begin_tab_press(idx, event, window, cx);
                    }),
                )
                .child(Icon::new(icon).size(px(14.)).text_color(if active { p.accent } else { p.text_faint }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .child(title),
                )
                .child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(if dirty { p.accent } else { transparent_black() }),
                )
                .child(
                    h_flex()
                        .id(("tab-close", idx))
                        .size(px(20.))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .text_color(p.text_faint)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.danger_soft).text_color(p.danger))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_close_tab(doc_id, cx);
                        }))
                        .child(Icon::new(IconName::X).size(px(12.))),
                );
            strip = strip.child(tab);
        }

        strip.child(
            h_flex()
                .id("tab-plus")
                .size(px(28.))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .text_color(p.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(p.glass_hover).text_color(p.text))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx)))
                .child(Icon::new(IconName::Plus).size(px(15.))),
        )
    }

    // ------------------------------------------------------------------
    // Rendering: body
    // ------------------------------------------------------------------

    fn render_editor_pane(
        &self,
        doc: &Entity<Document>,
        p: &Palette,
        s: &AppSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = doc.read(cx);
        let editor = d.editor.clone();
        let kind = d.kind;
        let pending = d.preview_pending;
        let base_dir = d.base_dir();
        let menu_open = d.editor.read(cx).completion_menu_state().open;
        let show_completion_preview = s.completion_enabled
            && s.completion_preview
            && menu_open
            && !self.completion_card_text.is_empty();
        v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .rounded(px(16.))
            .bg(p.glass)
            .border_1()
            .border_color(p.border)
            .shadow(vec![BoxShadow::new(px(0.), px(10.), p.shadow).blur_radius(px(30.))])
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(34.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_soft)
                    .child(Icon::new(IconName::SquarePen).size(px(13.)).text_color(p.accent))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_muted)
                            .child("编辑"),
                    )
                    .child(pill(kind.label(), p.glass_soft, p.text_muted))
                    .child(div().flex_1())
                    .when(pending, |e| {
                        e.child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.text_faint)
                                .child("正在同步预览…"),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        Editor::new(&editor)
                            .size_full()
                            .appearance(false)
                            .bordered(false)
                            .font_family(theme::MONO_FONT)
                            .text_size(px(s.editor_font_size))
                            .line_height(relative(1.65))
                            .text_color(p.text)
                            .bg(p.glass)
                            .px(px(6.))
                            .py(px(10.))
                            .gutter_style(
                                GutterStyle::default()
                                    .with_gap(px(12.))
                                    .with_line_number_color(p.text_faint)
                                    .with_active_line_number_color(p.accent)
                                    .with_line_number_font_family(theme::MONO_FONT)
                                    .with_line_number_font_size(px((s.editor_font_size - 2.0).max(10.0))),
                            ),
                    )
                    .when(show_completion_preview, |e| {
                        e.child(self.render_completion_card(p, s, &base_dir))
                    }),
            )
            .into_any_element()
    }

    fn render_completion_card(&self, p: &Palette, s: &AppSettings, base: &PathBuf) -> AnyElement {
        let base = base.clone();
        div()
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .w(px(340.))
            .rounded(px(14.))
            .bg(p.glass_strong)
            .border_1()
            .border_color(p.border)
            .shadow(vec![BoxShadow::new(px(0.), px(10.), p.shadow).blur_radius(px(30.))])
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(12.))
                    .py(px(7.))
                    .gap(px(6.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_soft)
                    .child(Icon::new(IconName::Sparkles).size(px(12.)).text_color(p.accent))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_muted)
                            .child("指令预览"),
                    )
                    .child(div().flex_1())
                    .when(!self.completion_card_detail.is_empty(), |e| {
                        e.child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.text_faint)
                                .child(self.completion_card_detail.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .px(px(14.))
                    .py(px(12.))
                    .max_h(px(240.))
                    .overflow_hidden()
                    .child(
                        TextView::new(&self.completion_card)
                            .scrollable(false)
                            .text_size(px(s.preview_font_size))
                            .image_source(move |uri| resolve_image(uri, &base)),
                    ),
            )
            .into_any_element()
    }

    fn render_preview_pane(
        &self,
        doc: &Entity<Document>,
        p: &Palette,
        s: &AppSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = doc.read(cx);
        let preview = d.preview.clone();
        let format_label = match d.preview_format {
            quilldown::format::PreviewFormat::Markdown => "实时渲染",
            quilldown::format::PreviewFormat::Html => "HTML 渲染",
        };
        v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .rounded(px(16.))
            .bg(p.glass)
            .border_1()
            .border_color(p.border)
            .shadow(vec![BoxShadow::new(px(0.), px(10.), p.shadow).blur_radius(px(30.))])
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(34.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_soft)
                    .child(Icon::new(IconName::BookOpen).size(px(13.)).text_color(p.accent))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_muted)
                            .child("预览"),
                    )
                    .child(pill(format_label, p.glass_soft, p.text_muted))
                    .child(div().flex_1()),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(preview.read(cx).render_view(s.preview_font_size)),
            )
            .into_any_element()
    }

    fn render_empty(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let recent: Vec<PathBuf> = self.model.read(cx).recent.clone();
        let mut card = v_flex()
            .w(px(560.))
            .max_w(relative(0.9))
            .p(px(28.))
            .gap(px(14.))
            .rounded(px(24.))
            .bg(p.glass_strong)
            .border_1()
            .border_color(p.border)
            .shadow(vec![BoxShadow::new(px(0.), px(18.), p.shadow).blur_radius(px(50.))])
            .items_center()
            .child(logo_mark(p, 56.0))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child("还没有打开的文档"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.text_muted)
                    .child("新建一个标签页，或打开 Markdown、文本与代码文件开始书写。"),
            )
            .child(
                h_flex()
                    .gap(px(10.))
                    .mt(px(4.))
                    .child(
                        text_button("empty-new", "新建文档", true, false, p)
                            .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx))),
                    )
                    .child(
                        text_button("empty-open", "打开文件…", false, false, p)
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                    ),
            );
        if !recent.is_empty() {
            card = card.child(
                v_flex()
                    .w_full()
                    .mt(px(8.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_faint)
                            .mb(px(2.))
                            .child("最近打开"),
                    )
                    .children(recent.into_iter().take(5).enumerate().map(|(i, path)| {
                        let label = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("未命名")
                            .to_string();
                        let parent = path
                            .parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        h_flex()
                            .id(("recent", i))
                            .w_full()
                            .px(px(10.))
                            .py(px(7.))
                            .gap(px(8.))
                            .items_center()
                            .rounded(px(9.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.glass_hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_paths(vec![path.clone()], window, cx);
                            }))
                            .child(Icon::new(IconName::FileText).size(px(14.)).text_color(p.text_muted))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.text)
                                    .flex_shrink_0()
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.text_faint)
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(parent),
                            )
                    })),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(card)
            .into_any_element()
    }

    fn render_body(
        &mut self,
        p: &Palette,
        s: &AppSettings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.docs.is_empty() {
            return self.render_empty(p, cx);
        }
        let doc = self.docs[self.active].clone();
        match self.mode {
            ViewMode::Edit => h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(10.))
                .child(self.render_editor_pane(&doc, p, s, cx))
                .into_any_element(),
            ViewMode::Preview => h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(10.))
                .child(self.render_preview_pane(&doc, p, s, cx))
                .into_any_element(),
            ViewMode::Split => {
                let viewport_w = window.viewport_size().width.as_f32();
                let initial_left = (viewport_w * 0.5 - 18.0).clamp(320.0, 2400.0);
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(px(10.))
                    .child(
                        h_resizable("quilldown-split")
                            .child(
                                resizable_panel()
                                    .size(px(initial_left))
                                    .size_range(px(300.)..px(3200.))
                                    .child(self.render_editor_pane(&doc, p, s, cx)),
                            )
                            .child(
                                resizable_panel()
                                    .size_range(px(300.)..px(3200.))
                                    .child(self.render_preview_pane(&doc, p, s, cx)),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_statusbar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let mut left = h_flex().gap(px(10.)).items_center();
        let mut right = h_flex().gap(px(12.)).items_center();
        if let Some(doc) = self.active_doc() {
            let d = doc.read(cx);
            left = left
                .child(div().font_weight(FontWeight::MEDIUM).text_color(p.text_muted).child(d.kind.label()))
                .child(dot_sep(p))
                .child(div().child("UTF-8"))
                .child(dot_sep(p))
                .child(
                    div()
                        .text_color(if d.dirty { p.warn } else { p.success })
                        .child(if d.dirty { "未保存" } else { "已保存" }),
                );
            right = right
                .child(div().child(format!("{} 字", d.stats.words)))
                .child(dot_sep(p))
                .child(div().child(format!("{} 字符", d.stats.chars)))
                .child(dot_sep(p))
                .child(div().child(format!("{} 行", d.stats.lines)))
                .child(dot_sep(p))
                .child(div().child(human_bytes(d.bytes)))
                .child(dot_sep(p))
                .child(div().child(format!("约 {} 分钟", d.stats.reading_minutes().max(1))));
        } else {
            left = left.child(div().child("就绪"));
        }
        h_flex()
            .h(px(28.))
            .w_full()
            .flex_shrink_0()
            .px(px(14.))
            .gap(px(10.))
            .items_center()
            .justify_between()
            .bg(p.glass_soft)
            .border_t_1()
            .border_color(p.border_soft)
            .text_size(px(11.5))
            .text_color(p.text_faint)
            .child(left)
            .child(right)
    }

    // ------------------------------------------------------------------
    // Rendering: settings sheet
    // ------------------------------------------------------------------

    fn render_settings_overlay(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.section;
        let (title, subtitle) = match section {
            SettingsSection::Appearance => ("外观", "主题、字号与书写观感"),
            SettingsSection::Editor => ("编辑器", "让输入与补全贴合你的习惯"),
            SettingsSection::System => ("系统集成", "便携模式下的开机自启与右键“打开方式”"),
            SettingsSection::Update => ("更新", "通过 GitHub Releases 检测新版本"),
            SettingsSection::About => ("关于", "关于 Quilldown 与作者"),
        };
        let nav = [
            (SettingsSection::Appearance, IconName::Palette, "外观"),
            (SettingsSection::Editor, IconName::SquarePen, "编辑器"),
            (SettingsSection::System, IconName::Shield, "系统集成"),
            (SettingsSection::Update, IconName::RefreshCw, "更新"),
            (SettingsSection::About, IconName::Info, "关于"),
        ];
        let body = match section {
            SettingsSection::Appearance => self.settings_appearance(p, cx).into_any_element(),
            SettingsSection::Editor => self.settings_editor(p, cx).into_any_element(),
            SettingsSection::System => self.settings_system(p, cx).into_any_element(),
            SettingsSection::Update => self.settings_update(p, cx).into_any_element(),
            SettingsSection::About => self.settings_about(p, cx).into_any_element(),
        };
        let can_undo = self.model.read(cx).can_undo_settings();

        div()
            .id("settings-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.backdrop)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.settings_open = false;
                    cx.notify();
                }),
            )
            .child(
                h_flex()
                    .id("settings-card")
                    .w(px(880.))
                    .max_w(relative(0.94))
                    .h(px(610.))
                    .max_h(relative(0.9))
                    .rounded(px(24.))
                    .bg(p.glass_strong)
                    .border_1()
                    .border_color(p.border)
                    .shadow(vec![BoxShadow::new(px(0.), px(24.), p.shadow).blur_radius(px(70.))])
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        // Sidebar
                        v_flex()
                            .w(px(196.))
                            .h_full()
                            .flex_shrink_0()
                            .p(px(16.))
                            .gap(px(4.))
                            .bg(p.glass_soft)
                            .border_r_1()
                            .border_color(p.border_soft)
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .items_center()
                                    .px(px(6.))
                                    .py(px(8.))
                                    .mb(px(8.))
                                    .child(logo_mark(p, 24.0))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("设置"),
                                    ),
                            )
                            .children(nav.iter().map(|(sec, icon, label)| {
                                let sec = *sec;
                                let active = sec == section;
                                h_flex()
                                    .id(*label)
                                    .h(px(36.))
                                    .px(px(10.))
                                    .gap(px(9.))
                                    .items_center()
                                    .rounded(px(10.))
                                    .cursor_pointer()
                                    .bg(if active { p.accent_soft } else { transparent_black() })
                                    .text_color(if active { p.accent } else { p.text_muted })
                                    .when(!active, |e| e.hover(move |s| s.bg(p.glass_hover).text_color(p.text)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.section = sec;
                                        cx.notify();
                                    }))
                                    .child(Icon::new(*icon).size(px(15.)))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                            .child(*label),
                                    )
                            }))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .px(px(6.))
                                    .text_size(px(11.))
                                    .text_color(p.text_faint)
                                    .child(format!("Quilldown v{VERSION} · 便携版")),
                            ),
                    )
                    .child(
                        // Main column
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                h_flex()
                                    .h(px(64.))
                                    .flex_shrink_0()
                                    .px(px(22.))
                                    .items_center()
                                    .justify_between()
                                    .border_b_1()
                                    .border_color(p.border_soft)
                                    .child(
                                        v_flex()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(18.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child(title),
                                            )
                                            .child(div().text_size(px(12.)).text_color(p.text_muted).child(subtitle)),
                                    )
                                    .child(
                                        toolbar_button("settings-close", IconName::X, None, false, true, p)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_open = false;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .id("settings-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .p(px(22.))
                                    .gap(px(14.))
                                    .child(body),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .px(px(22.))
                                    .py(px(10.))
                                    .gap(px(10.))
                                    .items_center()
                                    .justify_between()
                                    .border_t_1()
                                    .border_color(p.border_soft)
                                    .child(
                                        h_flex()
                                            .gap(px(7.))
                                            .items_center()
                                            .text_size(px(11.5))
                                            .text_color(p.text_faint)
                                            .child(Icon::new(IconName::CircleCheck).size(px(13.)).text_color(p.success))
                                            .child("所有更改即时生效并自动保存"),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(8.))
                                            .child(
                                                text_button("settings-undo", "撤销上次更改", false, false, p)
                                                    .when(can_undo, |e| {
                                                        e.on_click(cx.listener(|this, _, _, cx| this.undo_settings(cx)))
                                                    })
                                                    .when(!can_undo, |e| e.opacity(0.4)),
                                            )
                                            .child(
                                                text_button("settings-reset", "恢复默认", false, false, p)
                                                    .on_click(cx.listener(|this, _, _, cx| this.reset_settings(cx))),
                                            ),
                                    ),
                            ),
                    ),
            )
    }

    fn settings_appearance(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.settings(cx);
        let theme = s.theme;
        let editor_font = s.editor_font_size;
        let preview_font = s.preview_font_size;
        let word_wrap = s.word_wrap;
        v_flex()
            .gap(px(14.))
            .child(
                settings_card(p)
                    .child(settings_row(
                        "主题",
                        "浅色、深色，或跟随 Windows 的外观自动切换",
                        p,
                        h_flex()
                            .gap(px(2.))
                            .p(px(3.))
                            .rounded(px(10.))
                            .bg(p.glass_soft)
                            .border_1()
                            .border_color(p.border_soft)
                            .child(
                                seg_option("theme-light", "浅色", theme == ThemePref::Light, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mutate_settings(|s| s.theme = ThemePref::Light, cx)
                                    })),
                            )
                            .child(
                                seg_option("theme-dark", "深色", theme == ThemePref::Dark, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mutate_settings(|s| s.theme = ThemePref::Dark, cx)
                                    })),
                            )
                            .child(
                                seg_option("theme-system", "跟随系统", theme == ThemePref::System, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mutate_settings(|s| s.theme = ThemePref::System, cx)
                                    })),
                            ),
                    )),
            )
            .child(
                settings_card(p)
                    .child(settings_row(
                        "编辑器字号",
                        "等宽字体，适合长时间书写 Markdown 源文",
                        p,
                        stepper("editor-font", editor_font, p)
                            .on_minus(cx.listener(|this, _, _, cx| {
                                let v = this.settings(cx).editor_font_size;
                                this.mutate_settings(|s| s.editor_font_size = (v - 1.0).max(12.0), cx)
                            }))
                            .on_plus(cx.listener(|this, _, _, cx| {
                                let v = this.settings(cx).editor_font_size;
                                this.mutate_settings(|s| s.editor_font_size = (v + 1.0).min(28.0), cx)
                            }))
                            .build(),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "预览字号",
                        "实时渲染区域的正文字号，标题按比例缩放",
                        p,
                        stepper("preview-font", preview_font, p)
                            .on_minus(cx.listener(|this, _, _, cx| {
                                let v = this.settings(cx).preview_font_size;
                                this.mutate_settings(|s| s.preview_font_size = (v - 1.0).max(12.0), cx)
                            }))
                            .on_plus(cx.listener(|this, _, _, cx| {
                                let v = this.settings(cx).preview_font_size;
                                this.mutate_settings(|s| s.preview_font_size = (v + 1.0).min(28.0), cx)
                            }))
                            .build(),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "自动换行",
                        "长行在编辑区内折行显示，关闭后改为横向滚动",
                        p,
                        toggle("toggle-wrap", word_wrap, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).word_wrap;
                            this.mutate_settings(|s| s.word_wrap = !v, cx)
                        })),
                    )),
            )
            .child(
                info_card(
                    IconName::Sparkles,
                    "液态玻璃设计语言",
                    "圆角、胶囊、发丝高光与克制的蓝色强调色借鉴自 Atrium Desktop；浅色与深色共用同一套层级规则。",
                    p,
                ),
            )
    }

    fn settings_editor(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.settings(cx);
        let completion = s.completion_enabled;
        let completion_preview = s.completion_preview;
        let wrap = s.word_wrap;
        v_flex()
            .gap(px(14.))
            .child(
                settings_card(p)
                    .child(settings_row(
                        "Markdown 指令补全",
                        "输入 #、-、**、`、[、| 等符号时弹出片段建议，↑↓ 选择，Enter / Tab 确认，Esc 关闭",
                        p,
                        toggle("toggle-completion", completion, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).completion_enabled;
                            this.mutate_settings(|s| s.completion_enabled = !v, cx)
                        })),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "指令实时预览",
                        "输入 #、-、** 等指令时，在编辑区右下角按实际排版大小预览将要插入的效果；↑↓ 切换候选会同步更新预览",
                        p,
                        toggle("toggle-completion-preview", completion_preview, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).completion_preview;
                            this.mutate_settings(|s| s.completion_preview = !v, cx);
                            this.sync_completion_preview(cx);
                        })),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "编辑区自动换行",
                        "与“外观”中的自动换行是同一项设置",
                        p,
                        toggle("toggle-wrap-2", wrap, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).word_wrap;
                            this.mutate_settings(|s| s.word_wrap = !v, cx)
                        })),
                    )),
            )
            .child(
                info_card(
                    IconName::Keyboard,
                    "快捷输入",
                    "输入 ```rust、| 表格、![ 图片、[ 链接 或 $$ 公式即可看到建议；Ctrl+Space 可在空行主动唤出常用片段。",
                    p,
                ),
            )
            .child(
                settings_card(p)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .mb(px(8.))
                            .child("常用快捷键"),
                    )
                    .child(shortcut_row("新建标签页", "Ctrl + N", p))
                    .child(shortcut_row("打开文件", "Ctrl + O", p))
                    .child(shortcut_row("保存 / 另存为", "Ctrl + S / Ctrl + Shift + S", p))
                    .child(shortcut_row("关闭标签页", "Ctrl + W", p))
                    .child(shortcut_row("撤销 / 重做", "Ctrl + Z / Ctrl + Y", p))
                    .child(shortcut_row("开关双列对照", "Ctrl + Shift + M", p))
                    .child(shortcut_row("切换标签页", "Ctrl + Tab / Ctrl + Shift + Tab", p))
                    .child(shortcut_row("设置", "Ctrl + ,", p)),
            )
    }

    fn settings_system(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.settings(cx);
        let auto_start = s.auto_start;
        let context_menu = s.context_menu;
        let data_dir = settings::data_dir();
        v_flex()
            .gap(px(14.))
            .child(
                settings_card(p)
                    .child(settings_row(
                        "开机自启",
                        "登录 Windows 后自动打开 Quilldown。仅写入当前用户的启动项，无需管理员权限，关闭开关即移除。",
                        p,
                        toggle("toggle-autostart", auto_start, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).auto_start;
                            this.mutate_settings(|s| s.auto_start = !v, cx)
                        })),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "注册到右键“打开方式”",
                        "把 .md / .markdown / .mdown / .mkd / .mdx / .txt 加入右键“打开方式”列表，不会强行篡改默认应用。",
                        p,
                        toggle("toggle-context", context_menu, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).context_menu;
                            this.mutate_settings(|s| s.context_menu = !v, cx)
                        })),
                    )),
            )
            .child(
                info_card(
                    IconName::Shield,
                    "只写当前用户，不动系统",
                    "所有注册表项都在 HKEY_CURRENT_USER 下，便携文件夹移动后再次打开 Quilldown 会自动刷新路径。",
                    p,
                ),
            )
            .child(
                settings_card(p)
                    .child(settings_row(
                        "默认应用设置",
                        "想将 Quilldown 设为 .md 的默认打开程序，可在 Windows 设置中一键选择。",
                        p,
                        text_button("open-default-apps", "打开默认应用设置", false, false, p).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Err(e) = system::open_default_apps() {
                                    this.show_notice(e, NoticeKind::Error, cx);
                                }
                            }),
                        ),
                    ))
                    .child(divider(p))
                    .child(
                        v_flex()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .child("便携数据目录"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.text_muted)
                                    .child(data_dir.display().to_string()),
                            )
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .mt(px(6.))
                                    .child(
                                        text_button("open-data-dir", "打开数据目录", false, false, p).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                if let Err(e) = system::reveal_in_explorer(&settings::data_dir()) {
                                                    this.show_notice(e, NoticeKind::Error, cx);
                                                }
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
    }

    fn settings_update(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.settings(cx);
        let auto = s.auto_check_update;
        let state = self.model.read(cx).update.clone();
        let mut col = v_flex()
            .gap(px(14.))
            .child(
                settings_card(p)
                    .child(settings_row(
                        "自动检查更新",
                        "启动时静默访问 GitHub Releases API 比较版本号，不会上传任何本地数据",
                        p,
                        toggle("toggle-autoupdate", auto, p).on_click(cx.listener(|this, _, _, cx| {
                            let v = this.settings(cx).auto_check_update;
                            this.mutate_settings(|s| s.auto_check_update = !v, cx)
                        })),
                    ))
                    .child(divider(p))
                    .child(settings_row(
                        "当前版本",
                        &format!("Quilldown v{VERSION} · 便携版"),
                        p,
                        text_button("check-update", "立即检查更新", true, false, p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.model.update(cx, |m, cx| m.check_updates(cx));
                            },
                        )),
                    )),
            );

        match state {
            UpdateState::Idle => {
                col = col.child(info_card(
                    IconName::Github,
                    "由 GitHub Releases 驱动",
                    "发布新版本后，这里会自动出现更新说明与下载入口。",
                    p,
                ));
            }
            UpdateState::Checking => {
                col = col.child(info_card(
                    IconName::LoaderCircle,
                    "正在检查更新…",
                    "正在连接 api.github.com 获取最新 Release。",
                    p,
                ));
            }
            UpdateState::UpToDate { latest, checked_at } => {
                col = col.child(info_card(
                    IconName::CircleCheck,
                    &format!("已是最新版本 v{latest}"),
                    &format!("上次检查：{checked_at}。有新版本发布时会在这里提示。"),
                    p,
                ));
            }
            UpdateState::NoRelease => {
                col = col.child(info_card(
                    IconName::Info,
                    "仓库尚未发布 Release",
                    "在 GitHub 上创建第一个 Release 后，更新检测就会生效。",
                    p,
                ));
            }
            UpdateState::Error(e) => {
                col = col.child(info_card(
                    IconName::TriangleAlert,
                    "检查更新失败",
                    &format!("{e}。请检查网络连接或代理设置后重试。"),
                    p,
                ));
            }
            UpdateState::Available(info) => {
                col = col.child(self.release_card(&info, p, cx, false));
            }
            UpdateState::Downloading(info) => {
                col = col.child(info_card(
                    IconName::LoaderCircle,
                    &format!("正在下载 v{}…", info.version),
                    "下载完成后会保存在便携数据目录的 updates 文件夹中。",
                    p,
                ));
            }
            UpdateState::Downloaded { info, path } => {
                col = col.child(
                    info_card(
                        IconName::CircleCheck,
                        &format!("v{} 已下载完成", info.version),
                        &path.display().to_string(),
                        p,
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .mt(px(10.))
                            .child(
                                text_button("reveal-update", "打开所在文件夹", true, false, p).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        if let Err(e) = system::reveal_in_explorer(&path) {
                                            this.show_notice(e, NoticeKind::Error, cx);
                                        }
                                    }),
                                ),
                            )
                            .child(
                                text_button("update-page-2", "前往发布页", false, false, p).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        if let Err(e) = system::open_url(&info.html_url) {
                                            this.show_notice(e, NoticeKind::Error, cx);
                                        }
                                    }),
                                ),
                            ),
                    ),
                );
            }
            UpdateState::DownloadError { info, error } => {
                col = col.child(info_card(
                    IconName::TriangleAlert,
                    "下载更新失败",
                    &error,
                    p,
                ))
                .child(self.release_card(&info, p, cx, false));
            }
        }

        col.child(
            div()
                .px(px(4.))
                .text_size(px(11.5))
                .text_color(p.text_faint)
                .child("下载的更新包会放在 Quilldown-data/updates，退出后解压覆盖即可完成便携升级。"),
        )
    }

    fn release_card(
        &self,
        info: &ReleaseInfo,
        p: &Palette,
        cx: &mut Context<Self>,
        _downloaded: bool,
    ) -> impl IntoElement {
        let notes = preview_notes(&info.notes, 900);
        let asset_line = match (&info.asset_name, info.asset_size) {
            (Some(name), Some(size)) => format!("{name} · {}", human_bytes(size as usize)),
            (Some(name), None) => name.clone(),
            _ => "发布页未附带可下载的构建产物".to_string(),
        };
        let html_url = info.html_url.clone();
        let info_clone = info.clone();
        settings_card(p)
            .border_color(p.accent.opacity(0.35))
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .size(px(34.))
                            .rounded(px(10.))
                            .bg(p.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::Sparkles).size(px(17.)).text_color(p.accent)),
                    )
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(format!("发现新版本 v{}", info.version)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.text_muted)
                                    .child(format!(
                                        "当前 v{VERSION} → 最新 v{} · {}",
                                        info.version,
                                        if info.published_at.is_empty() {
                                            "GitHub Release".to_string()
                                        } else {
                                            info.published_at.chars().take(10).collect()
                                        }
                                    )),
                            ),
                    ),
            )
            .when(!notes.is_empty(), |e| {
                e.child(
                    v_flex()
                        .gap(px(4.))
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(p.glass_soft)
                        .border_1()
                        .border_color(p.border_soft)
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_faint)
                                .child("更新说明"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .line_height(relative(1.55))
                                .text_color(p.text_muted)
                                .whitespace_normal()
                                .child(notes),
                        ),
                )
            })
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.text_faint)
                    .child(asset_line),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        text_button("download-update", "下载更新包", true, false, p)
                            .when(info.asset_url.is_some(), |e| {
                                e.on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.download_update(cx));
                                }))
                            })
                            .when(info.asset_url.is_none(), |e| e.opacity(0.4)),
                    )
                    .child(
                        text_button("open-release", "前往发布页", false, false, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Err(e) = system::open_url(&html_url) {
                                    this.show_notice(e, NoticeKind::Error, cx);
                                }
                            },
                        )),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.text_faint)
                            .child(format!("v{}", info_clone.version)),
                    ),
            )
    }

    fn settings_about(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let repo_url = REPO_URL.to_string();
        let releases_url = quilldown::RELEASES_URL.to_string();
        v_flex()
            .gap(px(14.))
            .items_center()
            .child(
                v_flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .child(logo_mark(p, 68.0))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(APP_NAME),
                    )
                    .child(div().text_size(px(13.)).text_color(p.accent).child(APP_TAGLINE))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .mt(px(2.))
                            .child(pill(&format!("v{VERSION}"), p.accent_soft, p.accent))
                            .child(pill("Rust · GPUI", p.glass_soft, p.text_muted))
                            .child(pill("便携模式", p.glass_soft, p.text_muted)),
                    ),
            )
            .child(
                settings_card(p)
                    .w_full()
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(relative(1.65))
                            .text_color(p.text_muted)
                            .whitespace_normal()
                            .child("Quilldown 是一款用 Rust 与 GPUI 打造的便携式 Markdown 编辑器：实时渲染预览、可开关的双列对照、多标签页与拖动分离窗口、常见文本与代码格式自动识别，以及输入时的 Markdown 指令补全。大文件采用后台解析、增量更新与按块虚拟渲染，保持落笔即所见。"),
                    )
                    .child(divider(p))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_size(px(12.5)).text_color(p.text_muted).child("作者"))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(AUTHOR),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_size(px(12.5)).text_color(p.text_muted).child("开源许可"))
                            .child(div().text_size(px(12.5)).text_color(p.text).child("MIT License")),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_size(px(12.5)).text_color(p.text_muted).child("项目仓库"))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .id("about-repo-link")
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(p.accent_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Err(e) = system::open_url(&repo_url) {
                                            this.show_notice(e, NoticeKind::Error, cx);
                                        }
                                    }))
                                    .child("github.com/Sohoad/quilldown"),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        text_button("about-github", "打开 GitHub 仓库", true, false, p).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Err(e) = system::open_url(REPO_URL) {
                                    this.show_notice(e, NoticeKind::Error, cx);
                                }
                            }),
                        ),
                    )
                    .child(
                        text_button("about-releases", "查看发布版本", false, false, p).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Err(e) = system::open_url(&releases_url) {
                                    this.show_notice(e, NoticeKind::Error, cx);
                                }
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(p.text_faint)
                    .child("© 2026 Sohoad · 用 Rust 与 GPUI 构建 · 感谢 Atrium Desktop 的设计启发"),
            )
    }

    // ------------------------------------------------------------------
    // Rendering: overlays
    // ------------------------------------------------------------------

    fn render_confirm(&self, p: &Palette, pending: &PendingClose, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .docs
            .iter()
            .find(|d| d.read(cx).id == pending.doc_id)
            .map(|d| d.read(cx).title.clone())
            .unwrap_or_else(|| "文档".into());
        div()
            .id("confirm-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.backdrop)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                v_flex()
                    .w(px(430.))
                    .max_w(relative(0.9))
                    .p(px(22.))
                    .gap(px(12.))
                    .rounded(px(20.))
                    .bg(p.glass_strong)
                    .border_1()
                    .border_color(p.border)
                    .shadow(vec![BoxShadow::new(px(0.), px(20.), p.shadow).blur_radius(px(60.))])
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(px(10.))
                                    .bg(p.warn_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(IconName::TriangleAlert).size(px(17.)).text_color(p.warn)),
                            )
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child("保存更改？"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(relative(1.6))
                            .text_color(p.text_muted)
                            .whitespace_normal()
                            .child(format!("“{title}” 有尚未保存的更改。关闭前要保存吗？")),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(px(8.))
                            .mt(px(6.))
                            .child(
                                text_button("confirm-cancel", "取消", false, false, p).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.pending_close = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                text_button("confirm-discard", "不保存", false, true, p).on_click(
                                    cx.listener(|this, _, window, cx| this.confirm_discard(window, cx)),
                                ),
                            )
                            .child(
                                text_button("confirm-save", "保存", true, false, p)
                                    .on_click(cx.listener(|this, _, window, cx| this.confirm_save(window, cx))),
                            ),
                    ),
            )
    }

    fn render_notice(&self, p: &Palette, notice: &Notice) -> impl IntoElement {
        let (icon, color, soft) = match notice.kind {
            NoticeKind::Info => (IconName::Info, p.accent, p.accent_soft),
            NoticeKind::Success => (IconName::CircleCheck, p.success, p.success_soft),
            NoticeKind::Error => (IconName::TriangleAlert, p.danger, p.danger_soft),
        };
        div()
            .absolute()
            .bottom(px(42.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                h_flex()
                    .max_w(px(640.))
                    .px(px(14.))
                    .py(px(9.))
                    .gap(px(8.))
                    .items_center()
                    .rounded_full()
                    .bg(p.glass_strong)
                    .border_1()
                    .border_color(color.opacity(0.35))
                    .shadow(vec![BoxShadow::new(px(0.), px(8.), p.shadow).blur_radius(px(26.))])
                    .child(
                        div()
                            .size(px(22.))
                            .rounded_full()
                            .bg(soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(13.)).text_color(color)),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.text)
                            .whitespace_normal()
                            .child(notice.text.clone()),
                    ),
            )
    }

    fn render_drag_hint(&self, p: &Palette) -> impl IntoElement {
        div()
            .absolute()
            .top(px(TITLEBAR_H + TAB_STRIP_H + 14.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                h_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .rounded_full()
                    .bg(p.accent)
                    .text_color(p.on_accent)
                    .shadow(vec![BoxShadow::new(px(0.), px(8.), p.shadow).blur_radius(px(24.))])
                    .child(Icon::new(IconName::Columns2).size(px(14.)))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("松开鼠标，把这个标签分离为独立窗口"),
                    ),
            )
    }

    // ------------------------------------------------------------------
    // Actions
    // ------------------------------------------------------------------

    fn on_new_action(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab(window, cx);
    }
    fn on_open_action(&mut self, _: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog(window, cx);
    }
    fn on_save_action(&mut self, _: &SaveFile, window: &mut Window, cx: &mut Context<Self>) {
        self.save_active(window, cx);
    }
    fn on_save_as_action(&mut self, _: &SaveFileAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_active_as(window, cx);
    }
    fn on_close_tab_action(&mut self, _: &CloseTab, _window: &mut Window, cx: &mut Context<Self>) {
        self.close_active(cx);
    }
    fn on_toggle_settings(&mut self, _: &ToggleSettings, _window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        cx.notify();
    }
    fn on_toggle_split(&mut self, _: &ToggleSplit, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = if self.mode == ViewMode::Split {
            ViewMode::Edit
        } else {
            ViewMode::Split
        };
        self.focus_active(window, cx);
        cx.notify();
    }
    fn on_next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.next_tab(1, window, cx);
    }
    fn on_prev_tab(&mut self, _: &PrevTab, window: &mut Window, cx: &mut Context<Self>) {
        self.next_tab(-1, window, cx);
    }
    fn on_close_overlay(&mut self, _: &CloseOverlay, _window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_close.is_some() {
            self.pending_close = None;
        } else if self.settings_open {
            self.settings_open = false;
        }
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme_and_docs(window, cx);
        self.sync_window_title(window, cx);
        let p = self.palette_for(window, cx);
        let settings = self.settings(cx);
        self.model.update(cx, |m, cx| m.maybe_auto_check(cx));
        let show_drag_hint = self
            .tab_drag
            .as_ref()
            .map(|d| d.active && d.outside)
            .unwrap_or(false);
        let pending_close = self.pending_close.clone();
        let notice = self.notice.clone();
        let settings_open = self.settings_open;

        let mut root = div()
            .id("workspace")
            .key_context("Workspace")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(theme::UI_FONT)
            .text_color(p.text)
            .bg(linear_gradient(
                155.,
                linear_color_stop(p.bg_top, 0.0),
                linear_color_stop(p.bg_bottom, 1.0),
            ))
            .on_action(cx.listener(Self::on_new_action))
            .on_action(cx.listener(Self::on_open_action))
            .on_action(cx.listener(Self::on_save_action))
            .on_action(cx.listener(Self::on_save_as_action))
            .on_action(cx.listener(Self::on_close_tab_action))
            .on_action(cx.listener(Self::on_toggle_settings))
            .on_action(cx.listener(Self::on_toggle_split))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_prev_tab))
            .on_action(cx.listener(Self::on_close_overlay))
            .on_mouse_move(cx.listener(Self::on_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .capture_key_down(cx.listener(Self::on_capture_key))
            // Ambient glass glows behind the panes (layered falloff instead of
            // hard-edged circles, so the glass has something soft to refract).
            .child(
                div()
                    .absolute()
                    .top(px(-220.))
                    .left(px(-180.))
                    .child(soft_glow(p.glow_a, 680., 0.11)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(-280.))
                    .right(px(-200.))
                    .child(soft_glow(p.glow_b, 760., 0.09)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(140.))
                    .right(px(90.))
                    .child(soft_glow(p.glow_c, 480., 0.07)),
            )
            .child(
                v_flex()
                    .relative()
                    .size_full()
                    .child(self.render_titlebar(&p, cx))
                    .child(self.render_tab_strip(&p, window, cx))
                    .child(self.render_body(&p, &settings, window, cx))
                    .child(self.render_statusbar(&p, cx)),
            );

        if settings_open {
            root = root.child(self.render_settings_overlay(&p, cx));
        }
        if let Some(pending) = pending_close {
            root = root.child(self.render_confirm(&p, &pending, cx));
        }
        if show_drag_hint {
            root = root.child(self.render_drag_hint(&p));
        }
        if let Some(notice) = notice {
            root = root.child(self.render_notice(&p, &notice));
        }
        root
    }
}

// ----------------------------------------------------------------------
// Small presentational helpers
// ----------------------------------------------------------------------

fn soft_glow(color: Hsla, size: f32, peak: f32) -> Div {
    let mut g = div().relative().size(px(size)).flex_shrink_0();
    let layers = 9;
    for i in (0..layers).rev() {
        let t = (i + 1) as f32 / layers as f32;
        let s = size * (0.28 + 0.72 * t);
        let alpha = peak * (1.0 - t * 0.92);
        g = g.child(
            div()
                .absolute()
                .top(px((size - s) / 2.0))
                .left(px((size - s) / 2.0))
                .size(px(s))
                .rounded_full()
                .bg(color.opacity(alpha)),
        );
    }
    g
}

fn logo_mark(p: &Palette, size: f32) -> Div {
    let (a, b) = if p.dark {
        (theme::c(0x5AB0FFFF), theme::c(0x39D6C4FF))
    } else {
        (theme::c(0x1F6FEBFF), theme::c(0x18B8A6FF))
    };
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.3))
        .bg(linear_gradient(135., linear_color_stop(a, 0.0), linear_color_stop(b, 1.0)))
        .shadow(vec![BoxShadow::new(px(0.), px(4.), a.opacity(0.35)).blur_radius(px(12.))])
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme::c(0xFFFFFFFF))
        .font_family(theme::UI_FONT_DISPLAY)
        .font_weight(FontWeight::BOLD)
        .text_size(px(size * 0.56))
        .child("Q")
}

fn pill(text: &str, bg: Hsla, fg: Hsla) -> Div {
    div()
        .px(px(7.))
        .py(px(2.))
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .flex_shrink_0()
        .child(text.to_string())
}

fn dot_sep(p: &Palette) -> Div {
    div().size(px(3.)).rounded_full().bg(p.text_faint.opacity(0.6))
}

fn divider(p: &Palette) -> Div {
    div().h(px(1.)).w_full().bg(p.border_soft)
}

fn toolbar_button(
    id: &'static str,
    icon: IconName,
    label: Option<&'static str>,
    active: bool,
    enabled: bool,
    p: &Palette,
) -> Stateful<Div> {
    let fg = if active {
        p.accent
    } else if enabled {
        p.text_muted
    } else {
        p.text_faint.opacity(0.55)
    };
    h_flex()
        .id(id)
        .h(px(30.))
        .px(if label.is_some() { px(9.) } else { px(8.) })
        .gap(px(5.))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(9.))
        .text_color(fg)
        .when(active, |e| e.bg(p.accent_soft))
        .when(enabled, move |e| {
            e.cursor_pointer()
                .hover(move |s| s.bg(p.glass_hover).text_color(p.text))
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(Icon::new(icon).size(px(15.)))
        .when_some(label, |e, l| {
            e.child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(l),
            )
        })
}

fn mode_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    active: bool,
    p: &Palette,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(26.))
        .px(px(9.))
        .gap(px(5.))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .when(active, |e| e.bg(p.accent).text_color(p.on_accent))
        .when(!active, |e| {
            e.text_color(p.text_muted)
                .hover(move |s| s.bg(p.glass_hover).text_color(p.text))
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(Icon::new(icon).size(px(13.)))
        .child(div().child(label))
}

fn text_button(
    id: &'static str,
    label: &str,
    primary: bool,
    danger: bool,
    p: &Palette,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(32.))
        .px(px(14.))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(10.))
        .cursor_pointer()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, move |e| {
            e.bg(p.accent)
                .text_color(p.on_accent)
                .hover(move |s| s.bg(p.accent_hover))
        })
        .when(danger, move |e| {
            e.bg(p.danger_soft)
                .text_color(p.danger)
                .hover(move |s| s.bg(p.danger.opacity(0.28)))
        })
        .when(!primary && !danger, move |e| {
            e.bg(p.card)
                .text_color(p.text)
                .border_1()
                .border_color(p.border)
                .hover(move |s| s.bg(p.card_hover))
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| {
            window.prevent_default();
        })
        .child(label.to_string())
}

fn seg_option(id: &'static str, label: &str, active: bool, p: &Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(26.))
        .px(px(11.))
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .when(active, move |e| {
            e.bg(p.accent_soft).text_color(p.accent).border_1().border_color(p.accent.opacity(0.35))
        })
        .when(!active, |e| e.text_color(p.text_muted).hover(move |s| s.text_color(p.text)))
        .child(label.to_string())
}

fn toggle(id: &'static str, checked: bool, p: &Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w(px(44.))
        .h(px(25.))
        .flex_shrink_0()
        .p(px(3.))
        .rounded_full()
        .cursor_pointer()
        .items_center()
        .when(checked, move |e| e.bg(p.accent).justify_end())
        .when(!checked, move |e| {
            e.bg(p.glass_soft).border_1().border_color(p.border).justify_start()
        })
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .bg(if checked { p.on_accent } else { p.text_faint })
                .shadow(vec![BoxShadow::new(px(0.), px(1.), theme::c(0x00000033)).blur_radius(px(4.))]),
        )
}

struct Stepper {
    id: &'static str,
    value: f32,
    p: Palette,
    minus: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    plus: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Stepper {
    fn on_minus(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.minus = Some(Box::new(f));
        self
    }
    fn on_plus(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.plus = Some(Box::new(f));
        self
    }
    fn build(self) -> Stateful<Div> {
        let p = self.p;
        let step_btn = |id: &'static str, icon: IconName| {
            h_flex()
                .id(id)
                .size(px(26.))
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .text_color(p.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(p.glass_hover).text_color(p.text))
                .child(Icon::new(icon).size(px(13.)))
        };
        let mut minus_btn = step_btn("stepper-minus", IconName::Minus);
        if let Some(f) = self.minus {
            minus_btn = minus_btn.on_click(f);
        }
        let mut plus_btn = step_btn("stepper-plus", IconName::Plus);
        if let Some(f) = self.plus {
            plus_btn = plus_btn.on_click(f);
        }
        h_flex()
            .id(self.id)
            .h(px(30.))
            .flex_shrink_0()
            .p(px(2.))
            .gap(px(2.))
            .items_center()
            .rounded(px(10.))
            .bg(p.glass_soft)
            .border_1()
            .border_color(p.border_soft)
            .child(minus_btn)
            .child(
                div()
                    .w(px(38.))
                    .text_align(TextAlign::Center)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(format!("{:.0}", self.value)),
            )
            .child(plus_btn)
    }
}

fn stepper(id: &'static str, value: f32, p: &Palette) -> Stepper {
    Stepper {
        id,
        value,
        p: *p,
        minus: None,
        plus: None,
    }
}

fn settings_card(p: &Palette) -> Div {
    v_flex()
        .w_full()
        .p(px(16.))
        .gap(px(12.))
        .rounded(px(16.))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
}

fn settings_row(title: &str, desc: &str, p: &Palette, control: impl IntoElement) -> Div {
    h_flex()
        .gap(px(16.))
        .items_center()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(relative(1.5))
                        .text_color(p.text_muted)
                        .whitespace_normal()
                        .child(desc.to_string()),
                ),
        )
        .child(control.into_any_element())
}

fn info_card(icon: IconName, title: &str, body: &str, p: &Palette) -> Div {
    v_flex()
        .w_full()
        .p(px(15.))
        .gap(px(6.))
        .rounded(px(14.))
        .bg(p.accent_soft)
        .border_1()
        .border_color(p.accent.opacity(0.22))
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(Icon::new(icon).size(px(14.)).text_color(p.accent))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(title.to_string()),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(relative(1.55))
                .text_color(p.text_muted)
                .whitespace_normal()
                .child(body.to_string()),
        )
}

fn shortcut_row(label: &str, keys: &str, p: &Palette) -> Div {
    h_flex()
        .justify_between()
        .items_center()
        .py(px(4.))
        .child(div().text_size(px(12.5)).text_color(p.text_muted).child(label.to_string()))
        .child(
            div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(p.glass_soft)
                .border_1()
                .border_color(p.border_soft)
                .text_size(px(11.))
                .font_family(theme::MONO_FONT)
                .text_color(p.text)
                .child(keys.to_string()),
        )
}

fn icon_for_kind(kind: DocKind) -> IconName {
    match kind {
        DocKind::Markdown | DocKind::Mdx => IconName::FileText,
        DocKind::Html | DocKind::Code => IconName::FileCode,
        DocKind::Csv => IconName::Table,
        DocKind::Config | DocKind::Log => IconName::File,
        DocKind::PlainText => IconName::FileText,
    }
}

fn preview_notes(notes: &str, max_chars: usize) -> String {
    let trimmed = notes.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push_str("…");
        out
    }
}
