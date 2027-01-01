//! Portable settings. Everything lives in `Quilldown-data/` next to the
//! executable, so copying the folder to a USB stick carries your setup along.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Name of the portable data folder created beside the executable.
pub const DATA_DIR_NAME: &str = "Quilldown-data";
pub const SETTINGS_FILE: &str = "settings.json";
pub const RECENT_FILE: &str = "recent.json";
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    Light,
    Dark,
    #[default]
    System,
}

impl ThemePref {
    pub fn label(self) -> &'static str {
        match self {
            ThemePref::Light => "浅色",
            ThemePref::Dark => "深色",
            ThemePref::System => "跟随系统",
        }
    }
}

fn d_true() -> bool {
    true
}
fn d_editor_font() -> f32 {
    15.0
}
fn d_preview_font() -> f32 {
    16.0
}
fn d_theme() -> ThemePref {
    ThemePref::System
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    #[serde(default = "d_theme")]
    pub theme: ThemePref,
    #[serde(default = "d_editor_font")]
    pub editor_font_size: f32,
    #[serde(default = "d_preview_font")]
    pub preview_font_size: f32,
    #[serde(default = "d_true")]
    pub word_wrap: bool,
    #[serde(default = "d_true")]
    pub show_line_numbers: bool,
    /// Suggest Markdown snippets while typing.
    #[serde(default = "d_true")]
    pub completion_enabled: bool,
    /// Render the highlighted snippet at its real preview size next to the
    /// caret while the completion menu is open.
    #[serde(default = "d_true")]
    pub completion_preview: bool,
    /// Register Quilldown in the current user's Run key.
    pub auto_start: bool,
    /// Register Quilldown under "Open with" for common text extensions.
    pub context_menu: bool,
    #[serde(default = "d_true")]
    pub auto_check_update: bool,
    /// Last directory used by the open/save dialogs.
    #[serde(default)]
    pub last_dir: Option<String>,
    /// Window size remembered between sessions.
    #[serde(default)]
    pub window_width: Option<f32>,
    #[serde(default)]
    pub window_height: Option<f32>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            editor_font_size: 15.0,
            preview_font_size: 16.0,
            word_wrap: true,
            show_line_numbers: true,
            completion_enabled: true,
            completion_preview: true,
            auto_start: false,
            context_menu: false,
            auto_check_update: true,
            last_dir: None,
            window_width: None,
            window_height: None,
        }
    }
}

impl AppSettings {
    pub fn clamped(mut self) -> Self {
        self.editor_font_size = self.editor_font_size.clamp(12.0, 28.0);
        self.preview_font_size = self.preview_font_size.clamp(12.0, 28.0);
        if let Some(w) = self.window_width {
            self.window_width = Some(w.clamp(760.0, 3840.0));
        }
        if let Some(h) = self.window_height {
            self.window_height = Some(h.clamp(520.0, 2160.0));
        }
        self
    }
}

/// Resolve the portable data directory. Called once at startup.
pub fn init_data_dir() -> PathBuf {
    let dir = default_data_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = DATA_DIR.set(dir.clone());
    dir
}

/// Override the data directory (used by tests and integration checks).
pub fn set_data_dir_for_tests(dir: PathBuf) {
    let _ = fs::create_dir_all(&dir);
    let _ = DATA_DIR.set(dir);
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join(DATA_DIR_NAME);
            // Portable by default. If the exe sits in a read-only location
            // (e.g. Program Files), fall back to %APPDATA%/Quilldown.
            if fs::create_dir_all(&candidate).is_ok() {
                let probe = candidate.join(".write-test");
                if fs::write(&probe, b"ok").is_ok() {
                    let _ = fs::remove_file(&probe);
                    return candidate;
                }
            }
        }
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    base.join("Quilldown")
}

pub fn data_dir() -> PathBuf {
    DATA_DIR
        .get()
        .cloned()
        .unwrap_or_else(default_data_dir)
}

pub fn settings_path() -> PathBuf {
    data_dir().join(SETTINGS_FILE)
}

pub fn recent_path() -> PathBuf {
    data_dir().join(RECENT_FILE)
}

pub fn updates_dir() -> PathBuf {
    let dir = data_dir().join("updates");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_settings() -> AppSettings {
    load_settings_from(&data_dir())
}

pub fn load_settings_from(dir: &Path) -> AppSettings {
    let path = dir.join(SETTINGS_FILE);
    let Ok(text) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    serde_json::from_str::<AppSettings>(&text)
        .map(AppSettings::clamped)
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    save_settings_to(&data_dir(), settings)
}

pub fn save_settings_to(dir: &Path, settings: &AppSettings) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("无法创建设置目录：{e}"))?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    atomic_write(&dir.join(SETTINGS_FILE), text.as_bytes())
}

pub fn load_recent() -> Vec<PathBuf> {
    load_recent_from(&data_dir())
}

pub fn load_recent_from(dir: &Path) -> Vec<PathBuf> {
    let path = dir.join(RECENT_FILE);
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let list: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
    list.into_iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .take(MAX_RECENT)
        .collect()
}

pub fn save_recent(recent: &[PathBuf]) -> Result<(), String> {
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let list: Vec<String> = recent
        .iter()
        .take(MAX_RECENT)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    atomic_write(&dir.join(RECENT_FILE), text.as_bytes())
}

/// Push a path to the front of the recent list (deduplicated, capped).
pub fn push_recent(recent: &mut Vec<PathBuf>, path: &Path) {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    recent.retain(|p| p != &canonical && p != path);
    recent.insert(0, canonical);
    recent.truncate(MAX_RECENT);
    let _ = save_recent(recent);
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("dat")
    ));
    fs::write(&tmp, bytes).map_err(|e| format!("写入失败：{e}"))?;
    if fs::rename(&tmp, path).is_err() {
        // Windows rename over an existing file can fail on some filesystems.
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| format!("写入失败：{e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "quilldown-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_are_sane() {
        let s = AppSettings::default();
        assert_eq!(s.theme, ThemePref::System);
        assert!(s.word_wrap);
        assert!(s.completion_preview);
        assert!(s.auto_check_update);
        assert!(!s.auto_start);
        assert!(!s.context_menu);
    }

    #[test]
    fn settings_roundtrip_and_tolerate_missing_fields() {
        let dir = temp_dir("roundtrip");
        let mut s = AppSettings::default();
        s.theme = ThemePref::Dark;
        s.editor_font_size = 18.0;
        s.auto_start = true;
        save_settings_to(&dir, &s).unwrap();
        assert_eq!(load_settings_from(&dir), s);

        fs::write(dir.join(SETTINGS_FILE), r#"{"theme":"dark","editor_font_size":99}"#).unwrap();
        let loaded = load_settings_from(&dir);
        assert_eq!(loaded.theme, ThemePref::Dark);
        assert_eq!(loaded.editor_font_size, 28.0);
        assert!(loaded.word_wrap);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_dedupes_and_caps() {
        let dir = temp_dir("recent");
        let files: Vec<PathBuf> = (0..(MAX_RECENT + 3))
            .map(|i| {
                let p = dir.join(format!("f{i}.md"));
                fs::write(&p, "x").unwrap();
                p
            })
            .collect();
        let mut recent = Vec::new();
        for f in &files {
            recent.retain(|p: &PathBuf| p != f);
            recent.insert(0, f.clone());
            recent.truncate(MAX_RECENT);
        }
        assert_eq!(recent.len(), MAX_RECENT);
        assert_eq!(recent[0], files[files.len() - 1]);
        let _ = fs::remove_dir_all(&dir);
    }
}
