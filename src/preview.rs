//! Continuous, virtualised document preview.
//!
//! A document is split into layout-sized chunks. Only the chunks inside a
//! moving window around the viewport — what is on screen plus a preload margin
//! below it — are materialised into `TextView`s and parsed. Everything else is
//! a fixed-height placeholder that the virtualised list can measure for free.
//! Scrolling moves the window, layout is reused for unchanged chunks, and a
//! table with thousands of rows never has to be parsed or kept in memory all
//! at once.

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::*;
use quilldown::format::PreviewFormat;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How far below the viewport chunks are laid out and painted ahead of time,
/// so scrolling reveals already-rendered content.
const PRELOAD_PX: f32 = 1600.0;
/// Extra chunks kept materialised below the visible range.
const PRELOAD_CHUNKS_AHEAD: usize = 3;
/// Chunks up to this size are parsed synchronously by `TextViewState`;
/// larger ones report readiness once their background parse commits.
const SYNC_PARSE_BYTES: usize = 4 * 1024;

/// Resolve a Markdown image URI against the document directory.
pub fn resolve_image(uri: &SharedUri, base: &Path) -> ImageSource {
    let s = uri.to_string();
    if s.starts_with("http://")
        || s.starts_with("https://")
        || s.starts_with("data:")
        || s.starts_with("file:")
        || s.starts_with("asset:")
    {
        return uri.clone().into();
    }
    let raw = s.trim();
    let path = PathBuf::from(raw);
    let full = if path.is_absolute() {
        path
    } else {
        base.join(path)
    };
    ImageSource::from(full)
}


type StateSlot = Option<Entity<TextViewState>>;

pub struct PreviewModel {
    format: PreviewFormat,
    base_dir: PathBuf,
    /// Chunk sources, indexed by chunk number.
    sources: Rc<RefCell<Vec<String>>>,
    /// Materialised `TextViewState` per chunk. `None` means the chunk is
    /// outside the window (a placeholder) or not reached yet.
    states: Rc<RefCell<Vec<StateSlot>>>,
    /// Whether a chunk's first parse has committed, so its height is stable.
    ready: Rc<RefCell<Vec<bool>>>,
    /// Materialised chunk range `[start, end)`.
    window: Rc<Cell<(usize, usize)>>,
    /// Rough height of one chunk, used for placeholders and the scrollbar.
    hint: f32,
    list: ListState,
    subs: Vec<Option<Subscription>>,
    weak: WeakEntity<Self>,
}

impl PreviewModel {
    pub fn new(format: PreviewFormat, base_dir: PathBuf, weak: WeakEntity<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(PRELOAD_PX));
        let sources: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let states: Rc<RefCell<Vec<StateSlot>>> = Rc::new(RefCell::new(Vec::new()));
        let ready: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(Vec::new()));
        let window: Rc<Cell<(usize, usize)>> = Rc::new(Cell::new((0, 0)));
        {
            let ready = ready.clone();
            list.set_item_measurement_readiness(move |ix, _cx| {
                ready.borrow().get(ix).copied().unwrap_or(false)
            });
        }
        {
            let weak = weak.clone();
            list.set_scroll_handler(move |event, window_handle, cx| {
                let start = event.visible_range.start;
                let end = event.visible_range.end;
                let weak = weak.clone();
                // The handler runs while the list is mutably borrowed; defer
                // window changes until the scroll event has been handled.
                window_handle.defer(cx, move |_window, cx| {
                    if let Some(model) = weak.upgrade() {
                        let _ = model.update(cx, |model, cx| {
                            model.ensure_window(
                                start.saturating_sub(1),
                                end + PRELOAD_CHUNKS_AHEAD,
                                cx,
                            );
                        });
                    }
                });
            });
        }
        Self {
            format,
            base_dir,
            sources,
            states,
            ready,
            window,
            hint: 600.0,
            list,
            subs: Vec::new(),
            weak,
        }
    }

    pub fn format(&self) -> PreviewFormat {
        self.format
    }

    /// Attach the commit observer for a chunk state that was just created by
    /// the list while laying out the visible / preload window.
    fn attach_chunk(&mut self, ix: usize, state: Entity<TextViewState>, cx: &mut Context<Self>) {
        if self.subs.get(ix).map(|s| s.is_some()).unwrap_or(true) {
            return;
        }
        let small = self
            .sources
            .borrow()
            .get(ix)
            .map(|s| s.len() <= SYNC_PARSE_BYTES || s.trim().is_empty())
            .unwrap_or(true);
        if let Some(flag) = self.ready.borrow_mut().get_mut(ix) {
            *flag = small;
        }
        let sub = cx.observe(&state, |model: &mut PreviewModel, state, cx| {
            let ix = {
                let states = model.states.borrow();
                states.iter().position(|slot| {
                    slot.as_ref()
                        .is_some_and(|entity| entity.entity_id() == state.entity_id())
                })
            };
            if let Some(ix) = ix {
                let was_ready = model.ready.borrow().get(ix).copied().unwrap_or(true);
                if !was_ready {
                    if let Some(flag) = model.ready.borrow_mut().get_mut(ix) {
                        *flag = true;
                    }
                    // The chunk's first parse just committed: swap its
                    // provisional height for the real one and let the list
                    // measure further. Later notifications (hover, selection,
                    // reflow) must not re-measure again or they would loop.
                    model.list.remeasure_items(ix..ix + 1);
                    cx.notify();
                }
            }
        });
        if let Some(slot) = self.subs.get_mut(ix) {
            *slot = Some(sub);
        }
        cx.notify();
    }

    /// Move the materialised window to `[want_lo, want_hi)`: chunks entering
    /// it are re-measured as real content, chunks leaving it release their
    /// `TextView` and fall back to a lightweight placeholder.
    fn ensure_window(&mut self, want_lo: usize, want_hi: usize, cx: &mut Context<Self>) {
        let count = self.sources.borrow().len();
        if count == 0 {
            return;
        }
        let want_lo = want_lo.min(count - 1);
        let want_hi = want_hi.max(want_lo + 1).min(count);
        let (cur_lo, cur_hi) = self.window.get();
        if cur_lo == want_lo && cur_hi == want_hi {
            return;
        }
        let mut changed: Option<(usize, usize)> = None;
        let grow = |lo: usize, hi: usize, acc: &mut Option<(usize, usize)>| {
            if lo >= hi {
                return;
            }
            *acc = Some(match *acc {
                Some((a, b)) => (a.min(lo), b.max(hi)),
                None => (lo, hi),
            });
        };

        // Entering the window: they were placeholders measured with the rough
        // hint height, so ask the list to measure them again once real.
        for ix in want_lo..want_hi {
            if ix < cur_lo || ix >= cur_hi {
                grow(ix, ix + 1, &mut changed);
            }
        }
        // Leaving the window: drop the parsed state to free memory.
        for ix in cur_lo..cur_hi {
            if ix < want_lo || ix >= want_hi {
                let had_state = self.states.borrow()[ix].is_some();
                self.subs[ix] = None;
                self.states.borrow_mut()[ix] = None;
                self.ready.borrow_mut()[ix] = false;
                if had_state {
                    grow(ix, ix + 1, &mut changed);
                }
            }
        }
        self.window.set((want_lo, want_hi));
        if let Some((lo, hi)) = changed {
            self.list.remeasure_items(lo..hi);
        }
        cx.notify();
    }

    /// Replace the preview content, reusing untouched chunks (common prefix
    /// and suffix). Only changed chunks are reset; they are parsed lazily when
    /// the window reaches them, and the scroll position survives typing.
    pub fn set_content(
        &mut self,
        format: PreviewFormat,
        base_dir: PathBuf,
        chunks: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let format_changed = format != self.format;
        let base_changed = base_dir != self.base_dir;
        self.format = format;
        self.base_dir = base_dir;

        let old_sources = self.sources.borrow().clone();
        let old_len = old_sources.len();
        let full_reset = format_changed || base_changed || old_len == 0;

        let (prefix, suffix) = if full_reset {
            (0usize, 0usize)
        } else {
            let mut prefix = 0usize;
            while prefix < old_len
                && prefix < chunks.len()
                && old_sources[prefix] == chunks[prefix]
            {
                prefix += 1;
            }
            let mut suffix = 0usize;
            while suffix < old_len - prefix
                && suffix < chunks.len() - prefix
                && old_sources[old_len - 1 - suffix] == chunks[chunks.len() - 1 - suffix]
            {
                suffix += 1;
            }
            (prefix, suffix)
        };
        let old_end = old_len - suffix;
        let new_end = chunks.len() - suffix;

        // Take ownership of the old slot vectors; prefix / suffix entries are
        // moved into the new vectors, the rest are dropped (detaching their
        // observers through the dropped subscriptions).
        let mut old_states = std::mem::take(&mut *self.states.borrow_mut());
        let old_ready = std::mem::take(&mut *self.ready.borrow_mut());
        let mut old_subs = std::mem::take(&mut self.subs);

        *self.sources.borrow_mut() = chunks;
        let new_count = self.sources.borrow().len();
        let mut slots: Vec<StateSlot> = Vec::with_capacity(new_count);
        let mut ready: Vec<bool> = Vec::with_capacity(new_count);
        let mut subs: Vec<Option<Subscription>> = Vec::with_capacity(new_count);

        for ix in 0..prefix {
            slots.push(old_states[ix].take());
            ready.push(old_ready[ix]);
            subs.push(old_subs[ix].take());
        }
        // Changed middle: no state yet, created when the window reaches it.
        for _ in prefix..new_end {
            slots.push(None);
            ready.push(false);
            subs.push(None);
        }
        for ix in old_end..old_len {
            slots.push(old_states[ix].take());
            ready.push(old_ready[ix]);
            subs.push(old_subs[ix].take());
        }

        *self.states.borrow_mut() = slots;
        *self.ready.borrow_mut() = ready;
        self.subs = subs;

        // Roughly 0.28 px of vertical extent per source byte fits both wrapped
        // prose and table rows; real heights replace it when chunks render.
        let hint = (self
            .sources
            .borrow()
            .iter()
            .map(|c| c.len())
            .sum::<usize>() as f32
            / new_count.max(1) as f32
            * 0.28)
            .clamp(240.0, 12000.0);
        self.hint = hint;

        if old_len == 0 || full_reset {
            // Initial content or a full replacement: reset the list, start
            // with the opening chunks materialised and placeholders beyond.
            let initial = if hint >= 2400.0 { 2 } else { 4 };
            self.window.set((0, new_count.min(initial)));
            self.list.reset_with_uniform_height(new_count, px(hint));
        } else {
            let inserted = new_end.saturating_sub(prefix);
            self.list.splice(prefix..old_end, inserted);
            if inserted > 0 {
                self.list.remeasure_items(prefix..new_end);
            }
            // Keep the window around the current scroll position after the
            // chunk indices shifted.
            let (cur_lo, _) = self.window.get();
            let top = cur_lo.min(new_count.saturating_sub(1));
            self.window
                .set((top, new_count.min(top + PRELOAD_CHUNKS_AHEAD + 2)));
        }
        cx.notify();
    }

    /// Settings that affect typography changed: re-measure every chunk.
    pub fn on_style_changed(&mut self, cx: &mut Context<Self>) {
        if !self.sources.borrow().is_empty() {
            self.list.remeasure();
        }
        cx.notify();
    }

    /// Build the scrollable preview element.
    pub fn render_view(&self, font_size: f32) -> AnyElement {
        let sources = self.sources.clone();
        let states = self.states.clone();
        let ready = self.ready.clone();
        let window = self.window.clone();
        let weak = self.weak.clone();
        let format = self.format;
        let base = self.base_dir.clone();
        let hint = self.hint;
        let list_state = self.list.clone();
        let items = list(list_state.clone(), move |ix, window_handle, cx| {
            let (lo, hi) = window.get();
            if ix < lo || ix >= hi {
                // Outside the materialised window: a cheap placeholder that
                // keeps the scrollbar and layout size plausible. If it becomes
                // visible, move the window to cover it on the next effect.
                let weak = weak.clone();
                window_handle.defer(cx, move |_window, cx| {
                    if let Some(model) = weak.upgrade() {
                        let _ = model.update(cx, |model, cx| {
                            // Grow the window to include this chunk without
                            // dropping anything already materialised.
                            let (lo, hi) = model.window.get();
                            model.ensure_window(
                                lo.min(ix.saturating_sub(1)),
                                hi.max(ix + PRELOAD_CHUNKS_AHEAD + 1),
                                cx,
                            );
                        });
                    }
                });
                return div()
                    .w_full()
                    .px(px(26.))
                    .pb(px(10.))
                    .h(px(hint))
                    .into_any_element();
            }

            let existing = states.borrow().get(ix).cloned().flatten();
            let state = match existing {
                Some(state) => state,
                None => {
                    let Some(src) = sources.borrow().get(ix).cloned() else {
                        return div().into_any_element();
                    };
                    // First time the window reaches this chunk: create its
                    // TextView now and parse in the background if large.
                    let state = cx.new(|cx| {
                        let state = match format {
                            PreviewFormat::Markdown => TextViewState::markdown(&src, cx),
                            PreviewFormat::Html => TextViewState::html(&src, cx),
                        };
                        state.selectable(true)
                    });
                    if let Some(cell) = states.borrow_mut().get_mut(ix) {
                        *cell = Some(state.clone());
                    }
                    if let Some(flag) = ready.borrow_mut().get_mut(ix) {
                        *flag = src.len() <= SYNC_PARSE_BYTES || src.trim().is_empty();
                    }
                    if let Some(model) = weak.upgrade() {
                        let state_for_model = state.clone();
                        let _ = model.update(cx, |model, cx| {
                            model.attach_chunk(ix, state_for_model, cx);
                        });
                    }
                    state
                }
            };
            let base = base.clone();
            div()
                .w_full()
                .px(px(26.))
                .pb(px(10.))
                .child(
                    TextView::new(&state)
                        .selectable(true)
                        .scrollable(false)
                        .text_size(px(font_size))
                        .image_source(move |uri| resolve_image(uri, &base)),
                )
                .into_any_element()
        })
        .size_full()
        .pt(px(10.));

        div()
            .relative()
            .size_full()
            .child(items)
            .child(
                div().absolute().inset(px(0.)).child(
                    Scrollbar::vertical(&list_state)
                        .id("preview-scrollbar")
                        .viewport_from_layout(),
                ),
            )
            .into_any_element()
    }
}
