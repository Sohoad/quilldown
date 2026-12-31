//! Windows integration that does not need administrator rights:
//! per-user auto-start, "Open with" registration, and shell helpers.
//!
//! Everything is written under HKCU, which keeps Quilldown portable and
//! removable: switching a toggle off removes exactly what switching it on
//! created.

use std::path::Path;

pub const RUN_VALUE_NAME: &str = "Quilldown";
pub const PROG_ID: &str = "Quilldown.Markdown";
/// Extensions offered in the "Open with" menu.
pub const OPEN_WITH_EXTS: &[&str] = &[
    ".md", ".markdown", ".mdown", ".mkd", ".mdx", ".txt", ".text",
];

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::*;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const CLASSES: &str = r"Software\Classes";

    fn hkcu() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    pub fn executable() -> Result<std::path::PathBuf, String> {
        let exe = std::env::current_exe().map_err(|e| format!("无法定位程序路径：{e}"))?;
        Ok(std::fs::canonicalize(&exe).unwrap_or(exe))
    }

    pub fn set_auto_start(enabled: bool) -> Result<(), String> {
        let hkcu = hkcu();
        if enabled {
            let exe = executable()?;
            let (key, _) = hkcu
                .create_subkey(RUN_KEY)
                .map_err(|e| format!("无法写入开机启动项：{e}"))?;
            let command = format!("\"{}\" --autostart", exe.display());
            key.set_value(RUN_VALUE_NAME, &command)
                .map_err(|e| format!("无法写入开机启动项：{e}"))?;
        } else {
            if let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
                let _ = key.delete_value(RUN_VALUE_NAME);
            }
        }
        Ok(())
    }

    pub fn is_auto_start() -> bool {
        hkcu()
            .open_subkey(RUN_KEY)
            .and_then(|k| k.get_value::<String, _>(RUN_VALUE_NAME))
            .is_ok()
    }

    pub fn set_context_menu(enabled: bool) -> Result<(), String> {
        let hkcu = hkcu();
        if enabled {
            let exe = executable()?;
            let exe_s = exe.display().to_string();

            // ProgID: what a Markdown file looks like when Quilldown owns it.
            let (prog, _) = hkcu
                .create_subkey(format!(r"{CLASSES}\{PROG_ID}"))
                .map_err(|e| format!("无法注册文件类型：{e}"))?;
            prog.set_value("", &"Quilldown Markdown 文档")
                .map_err(|e| e.to_string())?;
            let (icon, _) = hkcu
                .create_subkey(format!(r"{CLASSES}\{PROG_ID}\DefaultIcon"))
                .map_err(|e| e.to_string())?;
            icon.set_value("", &format!("\"{exe_s}\",0"))
                .map_err(|e| e.to_string())?;
            let (cmd, _) = hkcu
                .create_subkey(format!(r"{CLASSES}\{PROG_ID}\shell\open\command"))
                .map_err(|e| e.to_string())?;
            cmd.set_value("", &format!("\"{exe_s}\" \"%1\""))
                .map_err(|e| e.to_string())?;

            // Application registration makes Quilldown visible in the
            // "Open with" picker even before it has been chosen once.
            let (app, _) = hkcu
                .create_subkey(format!(
                    r"{CLASSES}\Applications\quilldown.exe"
                ))
                .map_err(|e| e.to_string())?;
            app.set_value("FriendlyAppName", &"Quilldown")
                .map_err(|e| e.to_string())?;
            let (app_cmd, _) = hkcu
                .create_subkey(format!(
                    r"{CLASSES}\Applications\quilldown.exe\shell\open\command"
                ))
                .map_err(|e| e.to_string())?;
            app_cmd
                .set_value("", &format!("\"{exe_s}\" \"%1\""))
                .map_err(|e| e.to_string())?;
            let (supported, _) = hkcu
                .create_subkey(format!(
                    r"{CLASSES}\Applications\quilldown.exe\SupportedTypes"
                ))
                .map_err(|e| e.to_string())?;
            for ext in OPEN_WITH_EXTS {
                supported.set_value(ext, &"").map_err(|e| e.to_string())?;
            }

            // Add the ProgID to each extension's OpenWithProgids list. We
            // never touch the extension's default value or its UserChoice.
            for ext in OPEN_WITH_EXTS {
                let (key, _) = hkcu
                    .create_subkey(format!(r"{CLASSES}\{ext}\OpenWithProgids"))
                    .map_err(|e| format!("无法注册 {ext} 的打开方式：{e}"))?;
                key.set_value(PROG_ID, &"").map_err(|e| e.to_string())?;
            }
        } else {
            // Remove values we added, then our own ProgID / Applications keys.
            for ext in OPEN_WITH_EXTS {
                if let Ok(key) = hkcu.open_subkey_with_flags(
                    format!(r"{CLASSES}\{ext}\OpenWithProgids"),
                    KEY_SET_VALUE,
                ) {
                    let _ = key.delete_value(PROG_ID);
                }
            }
            let _ = hkcu.delete_subkey_all(format!(r"{CLASSES}\{PROG_ID}"));
            let _ = hkcu.delete_subkey_all(format!(r"{CLASSES}\Applications\quilldown.exe"));
        }
        Ok(())
    }

    pub fn is_context_menu() -> bool {
        hkcu()
            .open_subkey(format!(r"{CLASSES}\.md\OpenWithProgids"))
            .and_then(|k| k.get_value::<String, _>(PROG_ID))
            .is_ok()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn executable() -> Result<std::path::PathBuf, String> {
        std::env::current_exe().map_err(|e| e.to_string())
    }
    pub fn set_auto_start(_enabled: bool) -> Result<(), String> {
        Err("开机自启目前仅支持 Windows".into())
    }
    pub fn is_auto_start() -> bool {
        false
    }
    pub fn set_context_menu(_enabled: bool) -> Result<(), String> {
        Err("右键“打开方式”注册目前仅支持 Windows".into())
    }
    pub fn is_context_menu() -> bool {
        false
    }
}

pub use imp::{executable, is_auto_start, is_context_menu, set_auto_start, set_context_menu};

/// Re-apply enabled registrations so a moved portable folder keeps working.
pub fn refresh_registrations(auto_start: bool, context_menu: bool) {
    if auto_start {
        let _ = set_auto_start(true);
    }
    if context_menu {
        let _ = set_context_menu(true);
    }
}

/// Open a URL in the user's default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开链接：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("当前平台不支持直接打开链接".into())
    }
}

/// Show a file in Explorer, selecting it when it exists.
pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if path.is_file() {
            std::process::Command::new("explorer.exe")
                .arg(format!("/select,\"{}\"", path.display()))
                .spawn()
                .map_err(|e| format!("无法打开资源管理器：{e}"))?;
        } else {
            std::process::Command::new("explorer.exe")
                .arg(path)
                .spawn()
                .map_err(|e| format!("无法打开资源管理器：{e}"))?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("当前平台不支持打开资源管理器".into())
    }
}

/// Open the Windows "Default apps" settings page.
pub fn open_default_apps() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:defaultapps")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开系统设置：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("当前平台不支持".into())
    }
}

/// Launch a new instance with a file argument (used when the current
/// process is not the best owner for a detached window, kept for CLI use).
pub fn spawn_new_window(file: Option<&Path>) -> Result<(), String> {
    let exe = executable()?;
    let mut cmd = std::process::Command::new(exe);
    if let Some(file) = file {
        cmd.arg(file);
    }
    cmd.spawn().map_err(|e| format!("无法启动新窗口：{e}"))?;
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Touches HKCU and restores it; run explicitly with
    /// `cargo test --lib registry_roundtrip -- --ignored`.
    #[test]
    #[ignore]
    fn registry_roundtrip() {
        let _ = set_context_menu(false);
        let _ = set_auto_start(false);
        set_auto_start(true).expect("enable auto start");
        assert!(is_auto_start());
        set_context_menu(true).expect("enable open with");
        assert!(is_context_menu());
        set_context_menu(false).expect("disable open with");
        assert!(!is_context_menu());
        set_auto_start(false).expect("disable auto start");
        assert!(!is_auto_start());
    }
}
