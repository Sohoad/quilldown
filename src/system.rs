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

/// A failed HTTP request. `status` is `Some` when a server answered with an
/// HTTP error, `None` for transport failures.
#[derive(Debug, Clone)]
pub struct HttpError {
    pub status: Option<u16>,
    pub message: String,
}

impl HttpError {
    fn transport(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
        }
    }
}

/// Minimal blocking HTTPS GET built on Windows' own WinHTTP stack.
///
/// Using the OS client keeps the portable executable small (no TLS stack or
/// async runtime is bundled), honours the system proxy, and follows redirects
/// such as GitHub's release-asset redirect to its CDN.
#[cfg(windows)]
fn winhttp_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout_secs: u32,
) -> Result<Vec<u8>, HttpError> {
    use std::ptr;
    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(HttpError::transport("仅支持 http/https 链接"));
    };
    let (host, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    if host.is_empty() {
        return Err(HttpError::transport("链接缺少主机名"));
    }

    unsafe {
        let agent = wide(&format!("Quilldown/{}", crate::VERSION));
        let mut session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            );
        }
        if session.is_null() {
            return Err(HttpError::transport("无法初始化系统网络组件"));
        }
        let _ = WinHttpSetTimeouts(session, timeout_secs as i32 * 1000, timeout_secs as i32 * 1000, timeout_secs as i32 * 1000, timeout_secs as i32 * 1000);

        struct Session(*mut core::ffi::c_void);
        impl Drop for Session {
            fn drop(&mut self) {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
        let session = Session(session);

        let host_w = wide(host);
        let connect = WinHttpConnect(session.0, host_w.as_ptr(), if secure { 443 } else { 80 }, 0);
        if connect.is_null() {
            return Err(HttpError::transport("无法连接服务器"));
        }
        struct Handle(*mut core::ffi::c_void);
        impl Drop for Handle {
            fn drop(&mut self) {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
        let connect = Handle(connect);

        let verb = wide("GET");
        let path_w = wide(&path);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        );
        if request.is_null() {
            return Err(HttpError::transport("无法创建网络请求"));
        }
        let request = Handle(request);

        // Follow redirects automatically, including across hosts.
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &policy as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let mut header_text = String::new();
        for (k, v) in headers {
            header_text.push_str(k);
            header_text.push_str(": ");
            header_text.push_str(v);
            header_text.push_str("\r\n");
        }
        let headers_w: Vec<u16> = header_text.encode_utf16().collect();
        let ok = WinHttpSendRequest(
            request.0,
            if headers_w.is_empty() { ptr::null() } else { headers_w.as_ptr() },
            headers_w.len() as u32,
            ptr::null(),
            0,
            0,
            0,
        );
        if ok == 0 {
            return Err(HttpError::transport(format!("发送请求失败（错误 {}）", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(HttpError::transport("接收响应失败，请检查网络或代理"));
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut core::ffi::c_void,
            &mut status_len,
            ptr::null_mut(),
        ) != 0
            && !(200..300).contains(&status)
        {
            // Read a little of the error body so callers can explain *why*
            // GitHub refused the request (rate limit, missing agent, ...).
            let mut snippet = Vec::new();
            loop {
                let mut available: u32 = 0;
                if WinHttpQueryDataAvailable(request.0, &mut available) == 0 || available == 0 {
                    break;
                }
                let want = available.min(2048) as usize;
                let start = snippet.len();
                snippet.resize(start + want, 0);
                let mut read: u32 = 0;
                if WinHttpReadData(
                    request.0,
                    snippet[start..].as_mut_ptr() as *mut core::ffi::c_void,
                    want as u32,
                    &mut read,
                ) == 0
                    || read == 0
                {
                    snippet.truncate(start);
                    break;
                }
                snippet.truncate(start + read as usize);
                if snippet.len() >= 2048 {
                    break;
                }
            }
            let detail: String = String::from_utf8_lossy(&snippet)
                .chars()
                .filter(|c| !c.is_control())
                .take(240)
                .collect();
            return Err(HttpError {
                status: Some(status as u16),
                message: if detail.is_empty() {
                    format!("HTTP {status}")
                } else {
                    format!("HTTP {status}: {detail}")
                },
            });
        }

        let mut body: Vec<u8> = Vec::new();
        loop {
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return Err(HttpError::transport("读取响应失败"));
            }
            if available == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr() as *mut core::ffi::c_void,
                available,
                &mut read,
            ) == 0
            {
                return Err(HttpError::transport("读取响应失败"));
            }
            body.truncate(start + read as usize);
            if read == 0 {
                break;
            }
            if body.len() > 128 * 1024 * 1024 {
                return Err(HttpError::transport("响应体积过大"));
            }
        }
        Ok(body)
    }
}

/// Fallback for networks where the WinHTTP egress is rate-limited (shared
/// proxy/IP) but Windows' bundled `curl.exe` goes through a different route.
/// `curl.exe` ships with Windows 10 1803+ and adds no bytes to our binary.
#[cfg(windows)]
fn curl_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout_secs: u32,
) -> Result<Vec<u8>, HttpError> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let curl = std::env::var_os("SystemRoot")
        .map(|root| std::path::PathBuf::from(root).join("System32").join("curl.exe"))
        .filter(|p| p.exists())
        .unwrap_or_else(|| std::path::PathBuf::from("curl.exe"));
    let mut cmd = std::process::Command::new(curl);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args(["-sS", "-L", "--max-time", &timeout_secs.to_string()]);
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("user-agent")) {
        cmd.args(["-A", &format!("Quilldown/{}", crate::VERSION)]);
    }
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.arg(url);
    let output = cmd.output().map_err(|e| HttpError::transport(format!("curl 不可用：{e}")))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        let code = output
            .status
            .code()
            .and_then(|c| if c == 22 { Some(403) } else { None });
        Err(HttpError {
            status: code,
            message: err.chars().filter(|c| !c.is_control()).take(200).collect(),
        })
    }
}

/// Blocking HTTPS GET. Uses Windows' WinHTTP first; if that path is refused
/// (typically a rate-limited shared egress IP), retries with bundled curl.exe.
#[cfg(windows)]
pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout_secs: u32,
) -> Result<Vec<u8>, HttpError> {
    match winhttp_get(url, headers, timeout_secs) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.status == Some(404) => Err(e),
        Err(win_err) => match curl_get(url, headers, timeout_secs) {
            Ok(bytes) => Ok(bytes),
            Err(_) => Err(win_err),
        },
    }
}

#[cfg(not(windows))]
pub fn http_get(
    _url: &str,
    _headers: &[(&str, &str)],
    _timeout_secs: u32,
) -> Result<Vec<u8>, HttpError> {
    Err(HttpError::transport("当前平台不支持内置网络请求"))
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
