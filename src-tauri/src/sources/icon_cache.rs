//! Local disk-cached icon proxy for Tauri's `lkicon://` custom URI scheme protocol.
//!
//! Eliminates t=0..15s remote CDN icon storms (`ddragon.leagueoflegends.com` / `game.gtimg.cn`)
//! across transparent WebView2 overlays: after first download, icons are served directly from
//! `%APPDATA%\LeagueKit\cache\icons\` in <0.2ms with immutable HTTP caching and zero network I/O.

use crate::sources::atomic_write_bytes;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::OnceLock;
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
