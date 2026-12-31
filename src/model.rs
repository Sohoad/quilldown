//! Shared application state: settings, recent files, and update status.

use gpui_kit::*;
use quilldown::settings::{self, AppSettings};
use quilldown::system;
use quilldown::updater::{self, CheckOutcome, ReleaseInfo};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate { latest: String, checked_at: String },
    Available(ReleaseInfo),
    NoRelease,
    Error(String),
    Downloading(ReleaseInfo),
    Downloaded { info: ReleaseInfo, path: PathBuf },
    DownloadError { info: ReleaseInfo, error: String },
}

pub struct AppModel {
    pub settings: AppSettings,
    pub recent: Vec<PathBuf>,
    pub update: UpdateState,
    pub settings_undo: Vec<AppSettings>,
    auto_checked: bool,
}

fn now_label() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

impl AppModel {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        let settings = settings::load_settings();
        let recent = settings::load_recent();
        system::refresh_registrations(settings.auto_start, settings.context_menu);
        Self {
            settings,
            recent,
            update: UpdateState::Idle,
            settings_undo: Vec::new(),
            auto_checked: false,
        }
    }

    pub fn remember_file(&mut self, path: &std::path::Path) {
        settings::push_recent(&mut self.recent, path);
    }

    pub fn can_undo_settings(&self) -> bool {
        !self.settings_undo.is_empty()
    }

    /// Apply a settings change, persist it, and remember the previous value so
    /// the settings sheet can undo it. Registry changes roll back on failure.
    pub fn change_settings(
        &mut self,
        next: AppSettings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let old = self.settings.clone();
        let next = next.clamped();
        if next == old {
            return Ok(());
        }
        let mut auto_changed = false;
        if next.auto_start != old.auto_start {
            system::set_auto_start(next.auto_start)?;
            auto_changed = true;
        }
        if next.context_menu != old.context_menu {
            if let Err(e) = system::set_context_menu(next.context_menu) {
                if auto_changed {
                    let _ = system::set_auto_start(old.auto_start);
                }
                return Err(e);
            }
        }
        self.settings_undo.push(old);
        if self.settings_undo.len() > 24 {
            self.settings_undo.remove(0);
        }
        self.settings = next;
        if let Err(e) = settings::save_settings(&self.settings) {
            return Err(e);
        }
        cx.notify();
        Ok(())
    }

    pub fn undo_settings(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(prev) = self.settings_undo.pop() else {
            return Ok(());
        };
        let current = self.settings.clone();
        if prev.auto_start != current.auto_start {
            system::set_auto_start(prev.auto_start)?;
        }
        if prev.context_menu != current.context_menu {
            system::set_context_menu(prev.context_menu)?;
        }
        self.settings = prev.clamped();
        settings::save_settings(&self.settings)?;
        cx.notify();
        Ok(())
    }

    pub fn reset_settings(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let defaults = AppSettings {
            last_dir: self.settings.last_dir.clone(),
            window_width: self.settings.window_width,
            window_height: self.settings.window_height,
            ..AppSettings::default()
        };
        self.change_settings(defaults, cx)
    }

    pub fn maybe_auto_check(&mut self, cx: &mut Context<Self>) {
        if self.auto_checked {
            return;
        }
        self.auto_checked = true;
        if self.settings.auto_check_update {
            self.check_updates(cx);
        }
    }

    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading(_)) {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(18))
                .build()
                .map_err(|e| format!("无法初始化网络请求：{e}"))
                .and_then(|client| updater::check_official_blocking(&client));
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            loop {
                match rx.try_recv() {
                    Ok(outcome) => {
                        this.update(cx, |model, cx| {
                            model.update = match outcome {
                                Ok(CheckOutcome::UpToDate { latest }) => UpdateState::UpToDate {
                                    latest,
                                    checked_at: now_label(),
                                },
                                Ok(CheckOutcome::Available(info)) => UpdateState::Available(info),
                                Ok(CheckOutcome::NoRelease) => UpdateState::NoRelease,
                                Err(e) => UpdateState::Error(e),
                            };
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor().timer(Duration::from_millis(60)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        this.update(cx, |model, cx| {
                            model.update = UpdateState::Error("更新检查意外中断".into());
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                }
            }
        })
        .detach();
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let info = match &self.update {
            UpdateState::Available(info) => info.clone(),
            _ => return,
        };
        self.update = UpdateState::Downloading(info.clone());
        cx.notify();
        let (tx, rx) = std::sync::mpsc::channel();
        let info_for_thread = info.clone();
        let dir = settings::updates_dir();
        std::thread::spawn(move || {
            let result = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(300))
                .build()
                .map_err(|e| format!("无法初始化网络请求：{e}"))
                .and_then(|client| updater::download_update_blocking(&client, &info_for_thread, &dir));
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            loop {
                match rx.try_recv() {
                    Ok(result) => {
                        this.update(cx, |model, cx| {
                            model.update = match result {
                                Ok(path) => UpdateState::Downloaded { info, path },
                                Err(error) => UpdateState::DownloadError { info, error },
                            };
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor().timer(Duration::from_millis(80)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        this.update(cx, |model, cx| {
                            model.update = UpdateState::DownloadError {
                                info,
                                error: "下载意外中断".into(),
                            };
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// Called after a fresh check fails because the network is offline.
    pub fn note_update_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.update = UpdateState::Error(message);
        cx.notify();
    }
}
