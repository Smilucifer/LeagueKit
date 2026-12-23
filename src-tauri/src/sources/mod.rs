pub mod aramkit;
pub mod ddragon;
pub mod hex101;
pub mod icon_cache;
pub mod kiwi_guides;
pub mod patch_notes;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Atomically write UTF-8 text to `path` using a process- and call-unique temporary sibling file.
/// Avoids Windows sharing violations when concurrent tasks refresh the same cache key, and never
/// leaves a truncated target file if the process terminates mid-write.
pub(crate) fn atomic_write_str(path: &Path, content: &str) -> std::io::Result<()> {
    atomic_write_bytes(path, content.as_bytes())
}

pub(crate) fn atomic_write_bytes(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let pid = std::process::id();
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cache");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{pid}.{seq}"));
    if let Err(e) = std::fs::write(&tmp_path, content) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}
