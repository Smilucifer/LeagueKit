//! Local disk-cached icon proxy for Tauri's `lkicon://` custom URI scheme protocol.
//!
//! Eliminates t=0..15s remote CDN icon storms (`ddragon.leagueoflegends.com` / `game.gtimg.cn`)
//! across transparent WebView2 overlays: after first download, icons are served directly from
//! `%APPDATA%\LeagueKit\cache\icons\` in <0.2ms with immutable HTTP caching and zero network I/O.

use crate::sources::atomic_write_bytes;
use base64::Engine;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const ALLOWED_PREFIXES: &[&str] = &[
    "https://ddragon.leagueoflegends.com/",
    "https://game.gtimg.cn/",
];

pub fn is_allowed_icon_url(url: &str) -> bool {
    ALLOWED_PREFIXES.iter().any(|p| url.starts_with(p))
}

fn cache_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("LeagueKit").join("cache").join("icons"))
}

fn icon_http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(8)
            .user_agent("LeagueKit/1.4")
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

fn guess_ext_and_mime(url: &str) -> (&'static str, &'static str) {
    let lower = url.to_ascii_lowercase();
    let path_only = lower.split('?').next().unwrap_or(&lower);
    if path_only.ends_with(".jpg") || path_only.ends_with(".jpeg") {
        ("jpg", "image/jpeg")
    } else if path_only.ends_with(".webp") {
        ("webp", "image/webp")
    } else if path_only.ends_with(".svg") {
        ("svg", "image/svg+xml")
    } else {
        ("png", "image/png")
    }
}

fn cache_file_path(url: &str, ext: &str) -> Option<PathBuf> {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    cache_dir().map(|dir| dir.join(format!("{hex}.{ext}")))
}

/// Extract `u=<percent-encoded-url>` query parameter from a `lkicon://` request URI.
pub fn extract_target_url(uri: &str) -> Option<String> {
    let query = uri.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "u" {
                return percent_decode_utf8(v);
            }
        }
    }
    None
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = from_hex(bytes[i + 1])?;
                let lo = from_hex(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Fetch icon bytes from local disk cache (fast path, <0.2ms) or remote CDN (and persist atomically).
pub async fn load_or_fetch_icon(url: &str) -> Result<(Vec<u8>, &'static str), (u16, String)> {
    if !is_allowed_icon_url(url) {
        return Err((403, "Forbidden icon host".to_string()));
    }
    let (ext, mime) = guess_ext_and_mime(url);
    let path_opt = cache_file_path(url, ext);

    if let Some(ref p) = path_opt {
        let p_clone = p.clone();
        if let Ok(Some(bytes)) = tokio::task::spawn_blocking(move || {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            std::fs::read(&p_clone).ok().filter(|b| b.len() >= 32)
        })
        .await
        {
            return Ok((bytes, mime));
        }
    }

    let resp = icon_http_client()
        .get(url)
        .send()
        .await
        .map_err(|e| (502, format!("icon fetch failed: {e}")))?;

    if !resp.status().is_success() {
        return Err((resp.status().as_u16(), format!("upstream {}", resp.status())));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| (502, format!("icon body read failed: {e}")))?
        .to_vec();
    if bytes.len() < 32 {
        return Err((502, "icon payload too small".to_string()));
    }

    if let Some(p) = path_opt {
        let b_write = bytes.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                let _ = atomic_write_bytes(&p, &b_write);
            })
            .await;
        });
    }

    Ok((bytes, mime))
}

/// Fast synchronous disk presence check (intended for `spawn_blocking`).
pub fn is_icon_cached_on_disk(url: &str) -> bool {
    if !is_allowed_icon_url(url) {
        return true;
    }
    let (ext, _) = guess_ext_and_mime(url);
    cache_file_path(url, ext)
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len() >= 32)
        .unwrap_or(false)
}

/// Persist already-downloaded icon bytes (e.g. from `ocr::icon_match`) into the shared disk cache
/// so augment icons are never downloaded twice.
pub fn persist_icon_bytes_if_missing(url: &str, bytes: &[u8]) {
    if bytes.len() < 32 || !is_allowed_icon_url(url) {
        return;
    }
    let (ext, _) = guess_ext_and_mime(url);
    let Some(path) = cache_file_path(url, ext) else {
        return;
    };
    if std::fs::metadata(&path).map(|m| m.len() >= 32).unwrap_or(false) {
        return;
    }
    let _ = atomic_write_bytes(&path, bytes);
}

/// Lobby-idle low-priority icon pre-warmer:
/// - Skips any URL already present on disk (<2ms on subsequent launches, 0 network requests).
/// - Downloads only missing allowlisted CDN icons at gentle concurrency 4 under EcoQoS.
/// - Automatically pauses whenever `in_progress_active` is `true` so gameplay bandwidth & CPU stay untouched.
pub async fn prewarm_icons_when_idle(urls: Vec<String>, in_progress_active: Arc<AtomicBool>) {
    if urls.is_empty() {
        return;
    }
    let mut unique: Vec<String> = Vec::with_capacity(urls.len());
    let mut seen = HashSet::new();
    for u in urls {
        let trimmed = u.trim();
        if !trimmed.is_empty() && is_allowed_icon_url(trimmed) && seen.insert(trimmed.to_string()) {
            unique.push(trimmed.to_string());
        }
    }
    if unique.is_empty() {
        return;
    }

    let missing: Vec<String> = tokio::task::spawn_blocking(move || {
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        unique
            .into_iter()
            .filter(|u| !is_icon_cached_on_disk(u))
            .collect()
    })
    .await
    .unwrap_or_default();

    if missing.is_empty() {
        return;
    }

    tracing::info!(
        "Pre-warming {} missing CDN icons during lobby idle (concurrency=4, pauses on InProgress)...",
        missing.len()
    );
    let sem = Arc::new(tokio::sync::Semaphore::new(4));
    let mut join_set = tokio::task::JoinSet::new();
    let mut warmed = 0usize;

    for url in missing {
        // Drain already-completed tasks eagerly so JoinSet stays O(concurrency) instead of O(N)
        while let Some(res) = join_set.try_join_next() {
            if matches!(res, Ok(true)) {
                warmed += 1;
            }
        }
        // Pause cleanly whenever the player is actively in a match; re-check after acquiring
        // a semaphore permit so URLs are paused instead of silently dropped on match-entry boundary.
        let permit = loop {
            while in_progress_active.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            let Ok(p) = Arc::clone(&sem).acquire_owned().await else {
                break None;
            };
            if in_progress_active.load(Ordering::Acquire) {
                drop(p);
                continue;
            }
            break Some(p);
        };
        let Some(permit) = permit else {
            break;
        };
        let ip_flag = Arc::clone(&in_progress_active);
        join_set.spawn(async move {
            let _permit = permit;
            if ip_flag.load(Ordering::Acquire) {
                return false;
            }
            let Ok(resp) = icon_http_client().get(&url).send().await else {
                return false;
            };
            if !resp.status().is_success() {
                return false;
            }
            let Ok(bytes) = resp.bytes().await else {
                return false;
            };
            if bytes.len() < 32 {
                return false;
            }
            let _ = tokio::task::spawn_blocking(move || {
                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                persist_icon_bytes_if_missing(&url, &bytes);
            })
            .await;
            true
        });
    }

    while let Some(res) = join_set.join_next().await {
        if matches!(res, Ok(true)) {
            warmed += 1;
        }
    }
    if warmed > 0 {
        tracing::info!("Lobby-idle icon cache pre-warm completed (+{warmed} icons cached)");
    }
}

/// Fetch an allowlisted icon/splash image (via local disk cache) and encode as a `data:` URI
/// so WebView2 Canvas export never hits CORS taint or custom-scheme failures.
pub async fn fetch_image_as_data_uri(url: &str) -> Result<String, String> {
    let (bytes, mime) = load_or_fetch_icon(url)
        .await
        .map_err(|(status, msg)| format!("图标加载失败 ({status}): {msg}"))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_and_query_decode_reject_non_cdn_hosts() {
        assert!(is_allowed_icon_url(
            "https://ddragon.leagueoflegends.com/cdn/16.1.1/img/item/3089.png"
        ));
        assert!(is_allowed_icon_url(
            "https://game.gtimg.cn/images/lol/act/img/tft/hex/101.png"
        ));
        assert!(!is_allowed_icon_url("https://example.com/evil.png"));
        assert!(!is_allowed_icon_url("file:///C:/Windows/win.ini"));

        let uri = "http://lkicon.localhost/img?u=https%3A%2F%2Fddragon.leagueoflegends.com%2Fcdn%2F16.1%2Fimg%2Fitem%2F3089.png";
        assert_eq!(
            extract_target_url(uri).as_deref(),
            Some("https://ddragon.leagueoflegends.com/cdn/16.1/img/item/3089.png")
        );
    }
}
