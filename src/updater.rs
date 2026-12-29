//! Self-updater checking GitHub Releases for newer versions of this app.

use std::io::Read;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_GITHUB_REPO: &str = "MikuNoPro/Miku-D4-Filter";
const USER_AGENT: &str = "d4-loot-filter-builder-updater";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdaterConfig {
    /// GitHub repository in `owner/repo` format (e.g. `myname/d4-loot-filter-builder`).
    pub github_repo: String,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            github_repo: DEFAULT_GITHUB_REPO.to_string(),
        }
    }
}

impl UpdaterConfig {
    fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("updater_config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&raw) {
                if !cfg.github_repo.trim().is_empty() {
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Lỗi tuần tự hóa cấu hình updater: {e}"))?;
        std::fs::write(&path, json)
            .map_err(|e| format!("Không lưu được {}: {e}", path.display()))
    }
}

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub notes: String,
    pub exe_download_url: Option<String>,
    pub is_newer: bool,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Parse a semver string like `"v0.2.1"` or `"0.2.1"` into `(major, minor, patch)`.
pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_version_newer(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => latest_tag.trim().trim_start_matches(['v', 'V']) != current.trim(),
    }
}

/// Query GitHub Releases API for the latest release of `owner/repo`.
pub fn check_latest_release(repo: &str) -> Result<ReleaseInfo, (String, String)> {
    let repo = repo.trim().trim_matches('/');
    if !repo.contains('/') {
        return Err((
            "ERR-UPD-CFG".to_string(),
            "GitHub repo không hợp lệ (cần dạng `ten-user/ten-repo`).".to_string(),
        ));
    }

    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| {
            (
                "ERR-UPD-HTTP".to_string(),
                format!("Không thể kết nối GitHub Releases ({url}): {e}"),
            )
        })?;

    let text = resp.into_string().map_err(|e| {
        (
            "ERR-UPD-READ".to_string(),
            format!("Lỗi đọc dữ liệu từ GitHub API: {e}"),
        )
    })?;

    let rel: GhRelease = serde_json::from_str(&text).map_err(|e| {
        (
            "ERR-UPD-JSON".to_string(),
            format!("Phản hồi GitHub Release không hợp lệ: {e}"),
        )
    })?;

    let exe_download_url = rel
        .assets
        .into_iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        .map(|a| a.browser_download_url);

    let is_newer = is_version_newer(&rel.tag_name, CURRENT_VERSION);

    Ok(ReleaseInfo {
        tag_name: rel.tag_name,
        html_url: rel.html_url,
        notes: rel.body,
        exe_download_url,
        is_newer,
    })
}

/// Download the new `.exe` next to the current binary and launch a small Windows `.cmd` helper
/// that replaces the running `.exe` once this app exits and restarts it.
pub fn download_and_schedule_replace(download_url: &str) -> Result<PathBuf, (String, String)> {
    let current_exe = std::env::current_exe().map_err(|e| {
        (
            "ERR-UPD-PATH".to_string(),
            format!("Không xác định được đường dẫn file .exe hiện tại: {e}"),
        )
    })?;
    let dir = current_exe
        .parent()
        .ok_or_else(|| ("ERR-UPD-PATH".to_string(), "Đường dẫn thư mục không hợp lệ.".to_string()))?;

    let staged_exe = dir.join("d4-loot-filter-builder.new.exe");

    let resp = ureq::get(download_url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| {
            (
                "ERR-UPD-DL".to_string(),
                format!("Lỗi tải bản cập nhật ({download_url}): {e}"),
            )
        })?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| ("ERR-UPD-DL".to_string(), format!("Lỗi đọc file tải về: {e}")))?;

    if bytes.len() < 64_000 {
        return Err((
            "ERR-UPD-SIZE".to_string(),
            format!("File tải về quá nhỏ ({} bytes), hủy cập nhật để đảm bảo an toàn.", bytes.len()),
        ));
    }

    std::fs::write(&staged_exe, &bytes).map_err(|e| {
        (
            "ERR-UPD-WRITE".to_string(),
            format!("Không ghi được file tạm {}: {e}", staged_exe.display()),
        )
    })?;

    // Create a tiny batch script to swap the exe after this process closes, then relaunch.
    let bat_path = dir.join("_apply_update.cmd");
    let script = format!(
        "@echo off\r\n\
         timeout /t 2 /nobreak >nul\r\n\
         move /y \"{}\" \"{}\" >nul\r\n\
         start \"\" \"{}\"\r\n\
         del \"%~f0\"\r\n",
        staged_exe.display(),
        current_exe.display(),
        current_exe.display()
    );
    std::fs::write(&bat_path, script).map_err(|e| {
        (
            "ERR-UPD-BAT".to_string(),
            format!("Không tạo được script cập nhật: {e}"),
        )
    })?;

    std::process::Command::new("cmd")
        .args(["/C", "start", "", "/min", &bat_path.to_string_lossy()])
        .spawn()
        .map_err(|e| {
            (
                "ERR-UPD-RUN".to_string(),
                format!("Không khởi chạy được tiến trình thay thế file: {e}"),
            )
        })?;

    Ok(staged_exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_version_newer("v0.2.0", "0.1.0"));
        assert!(is_version_newer("1.0.0", "0.9.9"));
        assert!(!is_version_newer("v0.1.0", "0.1.0"));
        assert!(!is_version_newer("v0.0.9", "0.1.0"));
    }
}
