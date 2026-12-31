//! GitHub Releases based update detection.
//!
//! The check is deliberately read-only and transparent: it asks the public
//! Releases API for the newest tag, compares it with the running version, and
//! surfaces the release notes plus a download link. Nothing is installed
//! silently.

use crate::{REPO_NAME, REPO_OWNER, VERSION};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    /// The running build is current.
    UpToDate { latest: String },
    /// A newer release exists.
    Available(ReleaseInfo),
    /// The repository has no published release yet.
    NoRelease,
}

#[derive(Debug, Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Debug, Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

pub fn latest_release_url(owner: &str, repo: &str) -> String {
    format!("https://api.github.com/repos/{owner}/{repo}/releases/latest")
}

pub fn releases_page_url(owner: &str, repo: &str) -> String {
    format!("https://github.com/{owner}/{repo}/releases")
}

fn normalize_version(tag: &str) -> &str {
    tag.trim().trim_start_matches(['v', 'V'])
}

/// True when `candidate` is a strictly newer semantic version than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let c = normalize_version(candidate);
    let cur = normalize_version(current);
    match (
        semver::Version::parse(c),
        semver::Version::parse(cur),
    ) {
        (Ok(c), Ok(cur)) => c > cur,
        _ => !c.is_empty() && c != cur,
    }
}

fn choose_asset(assets: &[ApiAsset]) -> Option<&ApiAsset> {
    let lower = |a: &&ApiAsset| a.name.to_ascii_lowercase();
    // 1. portable zip (the main deliverable)
    assets
        .iter()
        .find(|a| {
            let n = lower(a);
            n.ends_with(".zip") && n.contains("portable")
        })
        // 2. any zip
        .or_else(|| assets.iter().find(|a| lower(a).ends_with(".zip")))
        // 3. a bare Windows executable
        .or_else(|| assets.iter().find(|a| lower(a).ends_with(".exe")))
        // 4. anything at all
        .or_else(|| assets.first())
}

/// Parse the JSON returned by `GET /repos/{owner}/{repo}/releases/latest`.
pub fn parse_release(json: &str, current: &str) -> Result<CheckOutcome, String> {
    let release: ApiRelease =
        serde_json::from_str(json).map_err(|e| format!("更新信息解析失败：{e}"))?;
    let version = normalize_version(&release.tag_name).to_owned();
    if version.is_empty() {
        return Err("发布信息缺少版本号".into());
    }
    if !is_newer(&version, current) {
        return Ok(CheckOutcome::UpToDate { latest: version });
    }
    let asset = choose_asset(&release.assets);
    Ok(CheckOutcome::Available(ReleaseInfo {
        tag: release.tag_name,
        version,
        name: release.name.unwrap_or_default(),
        notes: release.body.unwrap_or_default(),
        html_url: release.html_url,
        published_at: release.published_at.unwrap_or_default(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.and_then(|a| a.size),
    }))
}

/// Query GitHub for the latest release and compare it with `current`.
pub async fn check_for_update(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    current: &str,
) -> Result<CheckOutcome, String> {
    let url = latest_release_url(owner, repo);
    let response = client
        .get(&url)
        .header("User-Agent", format!("Quilldown/{current}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("无法连接 GitHub：{e}"))?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(CheckOutcome::NoRelease);
    }
    if status.as_u16() == 403 || status.as_u16() == 429 {
        return Err("GitHub API 请求过于频繁，请稍后再试".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub 返回了错误状态：HTTP {}", status.as_u16()));
    }
    let body = response.text().await.map_err(|e| e.to_string())?;
    parse_release(&body, current)
}

/// Download the chosen asset into `updates_dir`, returning the saved path.
pub async fn download_update(
    client: &reqwest::Client,
    release: &ReleaseInfo,
    updates_dir: &Path,
) -> Result<PathBuf, String> {
    let url = release
        .asset_url
        .as_ref()
        .ok_or_else(|| "该版本没有可下载的安装包".to_string())?;
    let name = release
        .asset_name
        .as_deref()
        .unwrap_or("Quilldown-update.zip");
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' })
        .collect();
    let response = client
        .get(url)
        .header("User-Agent", format!("Quilldown/{VERSION}"))
        .send()
        .await
        .map_err(|e| format!("下载失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("下载失败：HTTP {}", response.status().as_u16()));
    }
    let bytes = response.bytes().await.map_err(|e| format!("下载中断：{e}"))?;
    std::fs::create_dir_all(updates_dir).map_err(|e| e.to_string())?;
    let path = updates_dir.join(safe);
    std::fs::write(&path, &bytes).map_err(|e| format!("保存更新包失败：{e}"))?;
    Ok(path)
}

/// Convenience wrapper used by the app: check the official repository.
pub async fn check_official(client: &reqwest::Client) -> Result<CheckOutcome, String> {
    check_for_update(client, REPO_OWNER, REPO_NAME, VERSION).await
}

// ---------------------------------------------------------------------------
// Blocking variants. The desktop shell runs these on a plain OS thread so the
// UI thread never owns a network runtime.
// ---------------------------------------------------------------------------

pub fn check_for_update_blocking(
    client: &reqwest::blocking::Client,
    owner: &str,
    repo: &str,
    current: &str,
) -> Result<CheckOutcome, String> {
    let url = latest_release_url(owner, repo);
    let response = client
        .get(&url)
        .header("User-Agent", format!("Quilldown/{current}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .map_err(|e| format!("无法连接 GitHub：{e}"))?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(CheckOutcome::NoRelease);
    }
    if status.as_u16() == 403 || status.as_u16() == 429 {
        return Err("GitHub API 请求过于频繁，请稍后再试".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub 返回了错误状态：HTTP {}", status.as_u16()));
    }
    let body = response.text().map_err(|e| e.to_string())?;
    parse_release(&body, current)
}

pub fn check_official_blocking(client: &reqwest::blocking::Client) -> Result<CheckOutcome, String> {
    check_for_update_blocking(client, REPO_OWNER, REPO_NAME, VERSION)
}

pub fn download_update_blocking(
    client: &reqwest::blocking::Client,
    release: &ReleaseInfo,
    updates_dir: &Path,
) -> Result<PathBuf, String> {
    let url = release
        .asset_url
        .as_ref()
        .ok_or_else(|| "该版本没有可下载的安装包".to_string())?;
    let name = release
        .asset_name
        .as_deref()
        .unwrap_or("Quilldown-update.zip");
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' })
        .collect();
    let mut response = client
        .get(url)
        .header("User-Agent", format!("Quilldown/{VERSION}"))
        .send()
        .map_err(|e| format!("下载失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("下载失败：HTTP {}", response.status().as_u16()));
    }
    std::fs::create_dir_all(updates_dir).map_err(|e| e.to_string())?;
    let path = updates_dir.join(safe);
    let mut file = std::fs::File::create(&path).map_err(|e| format!("保存更新包失败：{e}"))?;
    std::io::copy(&mut response, &mut file).map_err(|e| format!("下载中断：{e}"))?;
    Ok(path)
}

pub fn latest_release_page() -> String {
    format!("{}/latest", releases_page_url(REPO_OWNER, REPO_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
    }

    fn sample_json(tag: &str) -> String {
        format!(
            r###"{{
              "tag_name": "{tag}",
              "name": "Quilldown {tag}",
              "body": "## 新功能\n- 更快的大文件预览",
              "html_url": "https://github.com/Sohoad/quilldown/releases/tag/{tag}",
              "published_at": "2026-12-31T00:00:00Z",
              "assets": [
                {{"name": "Quilldown-{tag}-windows-x64-portable.zip", "browser_download_url": "https://example.com/portable.zip", "size": 12345}},
                {{"name": "Quilldown-{tag}-windows-x64.exe", "browser_download_url": "https://example.com/app.exe", "size": 54321}}
              ]
            }}"###
        )
    }

    #[test]
    fn reports_available_update_and_prefers_portable_zip() {
        let out = parse_release(&sample_json("v9.9.9"), "0.1.0").unwrap();
        match out {
            CheckOutcome::Available(info) => {
                assert_eq!(info.version, "9.9.9");
                assert_eq!(info.asset_name.as_deref(), Some("Quilldown-v9.9.9-windows-x64-portable.zip"));
                assert!(info.notes.contains("新功能"));
            }
            other => panic!("expected update, got {other:?}"),
        }
    }

    #[test]
    fn reports_up_to_date() {
        let out = parse_release(&sample_json("v0.1.0"), "0.1.0").unwrap();
        assert_eq!(out, CheckOutcome::UpToDate { latest: "0.1.0".into() });
    }

    #[test]
    fn prefers_exe_when_no_zip() {
        let json = r#"{
          "tag_name": "v2.0.0",
          "html_url": "https://example.com",
          "assets": [{"name": "Quilldown.exe", "browser_download_url": "https://example.com/q.exe"}]
        }"#;
        match parse_release(json, "0.1.0").unwrap() {
            CheckOutcome::Available(info) => {
                assert_eq!(info.asset_name.as_deref(), Some("Quilldown.exe"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// Hits the real GitHub API; run after publishing a release:
    /// `cargo test --lib live_github_check -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_github_check() {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap();
        match check_official_blocking(&client) {
            Ok(CheckOutcome::UpToDate { latest }) => println!("up to date, latest={latest}"),
            Ok(CheckOutcome::Available(info)) => println!("update available: {}", info.version),
            Ok(CheckOutcome::NoRelease) => println!("no release published yet"),
            Err(e) => panic!("check failed: {e}"),
        }
    }
}
