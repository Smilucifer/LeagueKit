//! Built-in one-click self-updater backed by GitHub Releases + SHA256SUMS verification + silent NSIS `/S`.
//!
//! - Zero external signing key maintenance; works seamlessly both before and after SignPath Foundation signing.
//! - Strictly verifies the downloaded NSIS installer against `SHA256SUMS.txt` from the official release
//!   before executing anything, even when falling back to domestic GitHub mirrors for speed.
//! - Preserves all user data (`%APPDATA%\LeagueKit\` DB, PaddleOCR ONNX model, icon templates, layout config).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const GITHUB_OWNER: &str = "Smilucifer";
pub const GITHUB_REPO: &str = "LeagueKit";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const GITHUB_RELEASE_LATEST_API: &str =
    "https://api.github.com/repos/Smilucifer/LeagueKit/releases/latest";
const GITHUB_CHANGELOG_RAW_URL: &str =
    "https://raw.githubusercontent.com/Smilucifer/LeagueKit/main/src/data/changelog.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangelogEntry {
    pub version: String,
    pub date: String,
    pub highlights: Vec<String>,
}

/// Fetch the standalone concise `changelog.json` from GitHub (with CN mirror fallback)
/// so users upgrading to a newer version see its brief highlights before installing.
pub async fn fetch_remote_changelog(client: &reqwest::Client) -> Option<Vec<ChangelogEntry>> {
    let text = fetch_text_with_mirrors(client, GITHUB_CHANGELOG_RAW_URL)
        .await
        .ok()?;
    let entries: Vec<ChangelogEntry> = serde_json::from_str(&text).ok()?;
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}

/// Ordered download mirrors for release assets (direct GitHub first, then CN acceleration proxies).
/// Every downloaded file is strictly verified against the official SHA-256 hash before execution.
const ASSET_MIRROR_PREFIXES: &[&str] = &[
    "",
    "https://gh-proxy.com/",
    "https://ghfast.top/",
];

static UPDATE_INFLIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_tag: String,
    pub release_name: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub html_url: String,
    pub setup_asset_name: Option<String>,
    pub setup_download_url: Option<String>,
    pub setup_size_bytes: u64,
    pub expected_sha256: Option<String>,
    pub is_installed_mode: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parse semantic version triple `(major, minor, patch)`, ignoring leading `v`/`V` and pre-release suffixes.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns true iff `candidate` is strictly newer than `current` by semantic version.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(c), Some(n)) => n > c,
        _ => false,
    }
}

/// Parse standard `<64-hex-sha256>  <filename>` lines from `SHA256SUMS.txt` (tolerant of UTF-8 BOM & CRLF).
pub fn parse_sha256sums(content: &str, target_filename: &str) -> Option<String> {
    let clean = content.trim_start_matches('\u{feff}');
    for line in clean.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(fname) = parts.next() else { continue };
        let fname_clean = fname.trim_start_matches('*');
        if fname_clean.eq_ignore_ascii_case(target_filename)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Detect whether the currently running executable lives inside an NSIS-installed directory
/// (indicated by `uninstall.exe` beside `leaguekit.exe`).
pub fn detect_installed_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    if dir.join("uninstall.exe").exists() {
        Some(dir)
    } else {
        None
    }
}

fn mirror_url(prefix: &str, raw_url: &str) -> String {
    if prefix.is_empty() {
        raw_url.to_string()
    } else {
        format!("{prefix}{raw_url}")
    }
}

async fn fetch_text_with_mirrors(client: &reqwest::Client, raw_url: &str) -> Result<String, String> {
    let mut last_err = String::new();
    for prefix in ASSET_MIRROR_PREFIXES {
        let url = mirror_url(prefix, raw_url);
        match client
            .get(&url)
            .header("User-Agent", format!("LeagueKit/{CURRENT_VERSION}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.text().await {
                Ok(t) => return Ok(t),
                Err(e) => last_err = format!("读取响应失败 ({url}): {e}"),
            },
            Ok(resp) => last_err = format!("HTTP {} ({url})", resp.status()),
            Err(e) => last_err = format!("请求失败 ({url}): {e}"),
        }
    }
    Err(last_err)
}

/// Check GitHub Releases for a newer version of LeagueKit and fetch its official `SHA256SUMS.txt`.
pub async fn check_for_updates(client: &reqwest::Client) -> UpdateCheckResult {
    let installed_mode = detect_installed_dir().is_some();
    let default_html = format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases");

    let resp = match client
        .get(GITHUB_RELEASE_LATEST_API)
        .header("User-Agent", format!("LeagueKit/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return UpdateCheckResult {
                current_version: CURRENT_VERSION.to_string(),
                latest_version: CURRENT_VERSION.to_string(),
                update_available: false,
                release_tag: format!("v{CURRENT_VERSION}"),
                release_name: String::new(),
                release_notes: String::new(),
                published_at: None,
                html_url: default_html,
                setup_asset_name: None,
                setup_download_url: None,
                setup_size_bytes: 0,
                expected_sha256: None,
                is_installed_mode: installed_mode,
                error: Some(format!("连接 GitHub Releases 失败：{e}")),
            };
        }
    };

    if !resp.status().is_success() {
        return UpdateCheckResult {
            current_version: CURRENT_VERSION.to_string(),
            latest_version: CURRENT_VERSION.to_string(),
            update_available: false,
            release_tag: format!("v{CURRENT_VERSION}"),
            release_name: String::new(),
            release_notes: String::new(),
            published_at: None,
            html_url: default_html,
            setup_asset_name: None,
            setup_download_url: None,
            setup_size_bytes: 0,
            expected_sha256: None,
            is_installed_mode: installed_mode,
            error: Some(format!("GitHub Releases 返回 HTTP {}", resp.status())),
        };
    }

    let release: GhRelease = match resp.json().await {
        Ok(r) => r,
        Err(e) => {
            return UpdateCheckResult {
                current_version: CURRENT_VERSION.to_string(),
                latest_version: CURRENT_VERSION.to_string(),
                update_available: false,
                release_tag: format!("v{CURRENT_VERSION}"),
                release_name: String::new(),
                release_notes: String::new(),
                published_at: None,
                html_url: default_html,
                setup_asset_name: None,
                setup_download_url: None,
                setup_size_bytes: 0,
                expected_sha256: None,
                is_installed_mode: installed_mode,
                error: Some(format!("解析版本元数据失败：{e}")),
            };
        }
    };

    let latest_ver = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(CURRENT_VERSION, &latest_ver);

    let setup_asset = release.assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with("-setup.exe") && lower.contains("leaguekit")
    });
    let sha_asset = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    let mut expected_sha256 = None;
    let mut sha_error = None;
    if update_available {
        if let (Some(setup), Some(sha)) = (setup_asset, sha_asset) {
            match fetch_text_with_mirrors(client, &sha.browser_download_url).await {
                Ok(text) => {
                    expected_sha256 = parse_sha256sums(&text, &setup.name);
                    if expected_sha256.is_none() {
                        sha_error = Some(format!(
                            "SHA256SUMS.txt 中未找到 {} 的校验值",
                            setup.name
                        ));
                    }
                }
                Err(e) => {
                    sha_error = Some(format!("获取 SHA256SUMS.txt 失败：{e}"));
                }
            }
        }
    }

    UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest_ver,
        update_available,
        release_tag: release.tag_name,
        release_name: release.name.unwrap_or_default(),
        release_notes: release.body.unwrap_or_default(),
        published_at: release.published_at,
        html_url: release.html_url.unwrap_or(default_html),
        setup_asset_name: setup_asset.map(|a| a.name.clone()),
        setup_download_url: setup_asset.map(|a| a.browser_download_url.clone()),
        setup_size_bytes: setup_asset.map(|a| a.size).unwrap_or(0),
        expected_sha256,
        is_installed_mode: installed_mode,
        error: sha_error,
    }
}

fn emit_progress(
    app: &AppHandle,
    stage: &str,
    downloaded: u64,
    total: u64,
    message: impl Into<String>,
) {
    let pct = downloaded
        .saturating_mul(100)
        .checked_div(total)
        .map(|v| v.min(100) as u8)
        .unwrap_or(0);
    let _ = app.emit(
        "updater:progress",
        UpdateProgressEvent {
            stage: stage.to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: pct,
            message: message.into(),
        },
    );
}

fn sha256_hex_from_hasher(hasher: Sha256) -> String {
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Download the verified NSIS installer to `%TEMP%\LeagueKit-Update\`, verify its SHA-256 strictly,
/// and spawn a hidden PowerShell handoff script that waits for our PID to exit, runs NSIS `/S`,
/// and relaunches the updated `leaguekit.exe --relaunch`.
pub async fn download_and_prepare_update(
    app: &AppHandle,
    client: &reqwest::Client,
    info: &UpdateCheckResult,
) -> Result<(), String> {
    if !info.update_available {
        return Err("当前已是最新版本".to_string());
    }
    let Some(asset_name) = info.setup_asset_name.as_deref() else {
        return Err("最新 Release 缺少 Windows 安装包（*-setup.exe）".to_string());
    };
    let Some(raw_url) = info.setup_download_url.as_deref() else {
        return Err("最新 Release 缺少安装包下载链接".to_string());
    };
    let Some(expected_sha) = info.expected_sha256.as_deref() else {
        return Err(
            "该版本缺少 SHA256SUMS.txt 校验文件，出于安全原因拒绝自动安装，请前往 GitHub Release 手动下载"
                .to_string(),
        );
    };

    if UPDATE_INFLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("更新任务正在进行中，请稍候".to_string());
    }

    struct InflightGuard;
    impl Drop for InflightGuard {
        fn drop(&mut self) {
            UPDATE_INFLIGHT.store(false, Ordering::Release);
        }
    }
    let _guard = InflightGuard;

    let temp_dir = std::env::temp_dir().join("LeagueKit-Update");
    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("创建临时更新目录失败：{e}"))?;

    // Sanitize asset filename to prevent path traversal
    let safe_name = Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "非法安装包文件名".to_string())?;
    let final_path = temp_dir.join(safe_name);
    let part_path = temp_dir.join(format!("{safe_name}.part"));

    let mut last_err = String::new();
    let mut verified_ok = false;

    for (idx, prefix) in ASSET_MIRROR_PREFIXES.iter().enumerate() {
        let url = mirror_url(prefix, raw_url);
        let mirror_label = if prefix.is_empty() {
            "GitHub 直连"
        } else if idx == 1 {
            "加速镜像 1"
        } else {
            "加速镜像 2"
        };
        emit_progress(
            app,
            "downloading",
            0,
            info.setup_size_bytes,
            format!("正在连接 {mirror_label} 下载 v{}…", info.latest_version),
        );

        let resp = match client
            .get(&url)
            .header("User-Agent", format!("LeagueKit/{CURRENT_VERSION}"))
            .timeout(Duration::from_secs(180))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = format!("{mirror_label} 返回 HTTP {}", r.status());
                continue;
            }
            Err(e) => {
                last_err = format!("{mirror_label} 连接失败：{e}");
                continue;
            }
        };

        let total = resp.content_length().unwrap_or(info.setup_size_bytes);
        let mut file = match std::fs::File::create(&part_path) {
            Ok(f) => f,
            Err(e) => {
                last_err = format!("创建临时下载文件失败：{e}");
                continue;
            }
        };

        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut last_emit = Instant::now();
        let mut resp = resp;
        let mut stream_err = None;

        while let Some(chunk_res) = resp.chunk().await.transpose() {
            match chunk_res {
                Ok(chunk) => {
                    if let Err(e) = file.write_all(&chunk) {
                        stream_err = Some(format!("写入安装包失败：{e}"));
                        break;
                    }
                    hasher.update(&chunk);
                    downloaded = downloaded.saturating_add(chunk.len() as u64);
                    if last_emit.elapsed() >= Duration::from_millis(160) || (total > 0 && downloaded >= total) {
                        let mb_done = downloaded as f64 / 1_048_576.0;
                        let mb_tot = total.max(downloaded) as f64 / 1_048_576.0;
                        emit_progress(
                            app,
                            "downloading",
                            downloaded,
                            total.max(downloaded),
                            format!("正在下载 v{} ({mb_done:.1} / {mb_tot:.1} MiB · {mirror_label})", info.latest_version),
                        );
                        last_emit = Instant::now();
                    }
                }
                Err(e) => {
                    stream_err = Some(format!("{mirror_label} 下载中断：{e}"));
                    break;
                }
            }
        }
        drop(file);

        if let Some(err) = stream_err {
            let _ = std::fs::remove_file(&part_path);
            last_err = err;
            continue;
        }

        emit_progress(
            app,
            "verifying",
            downloaded,
            downloaded,
            "正在校验安装包 SHA-256 完整性…",
        );
        let actual_sha = sha256_hex_from_hasher(hasher);
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            let _ = std::fs::remove_file(&part_path);
            last_err = format!("{mirror_label} SHA-256 校验失败（已丢弃损坏文件）");
            continue;
        }

        if final_path.exists() {
            let _ = std::fs::remove_file(&final_path);
        }
        std::fs::rename(&part_path, &final_path)
            .map_err(|e| format!("保存已校验安装包失败：{e}"))?;
        verified_ok = true;
        break;
    }

    if !verified_ok {
        emit_progress(app, "error", 0, 0, format!("更新失败：{last_err}"));
        return Err(if last_err.is_empty() {
            "下载或校验安装包失败".to_string()
        } else {
            last_err
        });
    }

    emit_progress(
        app,
        "installing",
        info.setup_size_bytes,
        info.setup_size_bytes,
        format!("校验通过，正在静默安装 v{} 并自动重启…", info.latest_version),
    );

    spawn_silent_update_handoff(&final_path)?;
    Ok(())
}

#[cfg(windows)]
fn spawn_silent_update_handoff(installer_path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let current_pid = std::process::id();
    let installed_dir = detect_installed_dir();
    let script_path = installer_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("apply-update.ps1");

    // Escape single quotes for PowerShell single-quoted literals
    let ps_quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let installer_lit = ps_quote(installer_path);
    let install_dir_lit = installed_dir
        .as_deref()
        .map(ps_quote)
        .unwrap_or_default();
    let preferred_exe_lit = installed_dir
        .as_deref()
        .map(|d| ps_quote(&d.join("leaguekit.exe")))
        .unwrap_or_default();

    let ps_script = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$oldPid = {current_pid}
$installer = '{installer_lit}'
$installDir = '{install_dir_lit}'
$preferredExe = '{preferred_exe_lit}'

# Wait up to 20s for the previous LeagueKit process to release file locks & mutex
for ($i = 0; $i -lt 100; $i++) {{
    if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 200
}}
Start-Sleep -Milliseconds 300

# Run NSIS installer silently (/D= must be last and unquoted per NSIS spec)
if ($installDir -ne '') {{
    $proc = Start-Process -FilePath $installer -ArgumentList "/S /D=$installDir" -Wait -PassThru -WindowStyle Hidden
}} else {{
    $proc = Start-Process -FilePath $installer -ArgumentList "/S" -Wait -PassThru -WindowStyle Hidden
}}
Start-Sleep -Milliseconds 600

# Locate installed leaguekit.exe and relaunch cleanly with --relaunch
$candidates = @()
if ($preferredExe -ne '') {{ $candidates += $preferredExe }}
try {{
    $regCu = (Get-ItemProperty -Path 'HKCU:\Software\LeagueKit' -ErrorAction SilentlyContinue).'(default)'
    if ($regCu) {{ $candidates += (Join-Path $regCu 'leaguekit.exe') }}
}} catch {{}}
try {{
    $regLm = (Get-ItemProperty -Path 'HKLM:\Software\LeagueKit' -ErrorAction SilentlyContinue).'(default)'
    if ($regLm) {{ $candidates += (Join-Path $regLm 'leaguekit.exe') }}
}} catch {{}}
$candidates += (Join-Path $env:LOCALAPPDATA 'LeagueKit\leaguekit.exe')
$candidates += (Join-Path $env:LOCALAPPDATA 'Programs\LeagueKit\leaguekit.exe')
$candidates += 'C:\Program Files\LeagueKit\leaguekit.exe'

foreach ($exe in $candidates) {{
    if ($exe -and (Test-Path -LiteralPath $exe)) {{
        Start-Process -FilePath $exe -ArgumentList '--relaunch'
        break
    }}
}}

# Cleanup temp installer file
Start-Sleep -Seconds 2
Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue
"#
    );

    // Write UTF-8 with BOM so Windows PowerShell 5.1 reads any non-ASCII path cleanly
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(ps_script.as_bytes());
    std::fs::write(&script_path, bytes)
        .map_err(|e| format!("写入更新安装脚本失败：{e}"))?;

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("拉起静默更新进程失败：{e}"))?;

    Ok(())
}

#[cfg(not(windows))]
fn spawn_silent_update_handoff(_installer_path: &Path) -> Result<(), String> {
    Err("自动静默更新仅支持 Windows 平台".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_multi_digit_and_prefixes() {
        assert!(is_newer_version("1.9.0", "v1.10.0"));
        assert!(!is_newer_version("1.10.0", "v1.9.0"));
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("v1.0.2", "v1.0.10"));
        assert!(is_newer_version("1.0.9", "1.1.0"));
        assert!(!is_newer_version("1.1.0", "1.0.9"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(is_newer_version("1.0.0", "v1.1.0-beta.1"));
    }

    #[test]
    fn parse_sha256sums_handles_bom_crlf_and_matching_filename() {
        let content = "\u{feff}48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b  LeagueKit_1.1.0_x64-setup.exe\r\n\
                       28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7 *LeagueKit_1.1.0_x64-portable.exe\r\n";
        assert_eq!(
            parse_sha256sums(content, "LeagueKit_1.1.0_x64-setup.exe").as_deref(),
            Some("48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b")
        );
        assert_eq!(
            parse_sha256sums(content, "LeagueKit_1.1.0_x64-portable.exe").as_deref(),
            Some("28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7")
        );
        assert!(parse_sha256sums(content, "missing.exe").is_none());
    }
}
