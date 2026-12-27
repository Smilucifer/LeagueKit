//! PaddleOCR model specifications, bundled/cache directory resolution, SHA-256 verification,
//! and verified multi-mirror download.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

pub const MODEL_V5_FILENAME: &str = "ch_PP-OCRv5_rec_mobile.onnx";
pub const MODEL_V5_SHA256: &str =
    "5825fc7ebf84ae7a412be049820b4d86d77620f204a041697b0494669b1742c5";
pub const MODEL_V5_SHA256_VALID: &[&str] = &[
    // RapidOCR ModelScope v3.10.0 / v3.4.0 export
    MODEL_V5_SHA256,
    // Official PaddlePaddle HuggingFace PP-OCRv5_mobile_rec_onnx export
    "da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092",
];
pub const DICT_V5_FILENAME: &str = "ppocrv5_dict.txt";
pub const DICT_V5_SHA256_VALID: &[&str] =
    &["d1979e9f794c464c0d2e0b70a7fe14dd978e9dc644c0e71f14158cdf8342af1b"];
pub(super) const DICT_V5_EXPECTED_LINES: usize = 18_383;

const MODEL_V5_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile.onnx",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.4.0/onnx/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile_infer.onnx",
    "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx/resolve/main/inference.onnx",
];
const DICT_V5_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile/ppocrv5_dict.txt",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.4.0/paddle/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile_infer/ppocrv5_dict.txt",
    "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/dict/ppocrv5_dict.txt",
];

pub const MODEL_V4_FILENAME: &str = "ch_PP-OCRv4_rec_mobile.onnx";
pub const MODEL_V4_SHA256: &str =
    "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b";
pub const MODEL_V4_SHA256_VALID: &[&str] = &[MODEL_V4_SHA256];
pub const DICT_V4_FILENAME: &str = "ppocr_keys_v1.txt";
pub const DICT_V4_SHA256_VALID: &[&str] = &[
    // RapidOCR / ModelScope canonical copy (no trailing blank line)
    "28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7",
    // PaddleOCR GitHub raw canonical copy (with trailing LF)
    "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492",
];
const DICT_V4_EXPECTED_LINES: usize = 6_623;

const MODEL_V4_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer.onnx",
    "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
];
const DICT_V4_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile/ppocr_keys_v1.txt",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer/ppocr_keys_v1.txt",
    "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt",
];


#[derive(Clone, Copy)]
pub(super) struct ModelSpec {
    pub(super) tag: &'static str,
    model_file: &'static str,
    model_sha256: &'static [&'static str],
    model_urls: &'static [&'static str],
    model_min_bytes: usize,
    dict_file: &'static str,
    dict_sha256: &'static [&'static str],
    dict_urls: &'static [&'static str],
    dict_expected_lines: usize,
    dict_min_bytes: usize,
}

pub(super) const SPEC_V5: ModelSpec = ModelSpec {
    tag: "paddle-v5",
    model_file: MODEL_V5_FILENAME,
    model_sha256: MODEL_V5_SHA256_VALID,
    model_urls: MODEL_V5_URLS,
    model_min_bytes: 10_000_000,
    dict_file: DICT_V5_FILENAME,
    dict_sha256: DICT_V5_SHA256_VALID,
    dict_urls: DICT_V5_URLS,
    dict_expected_lines: DICT_V5_EXPECTED_LINES,
    dict_min_bytes: 50_000,
};

pub(super) const SPEC_V4: ModelSpec = ModelSpec {
    tag: "paddle-v4",
    model_file: MODEL_V4_FILENAME,
    model_sha256: MODEL_V4_SHA256_VALID,
    model_urls: MODEL_V4_URLS,
    model_min_bytes: 5_000_000,
    dict_file: DICT_V4_FILENAME,
    dict_sha256: DICT_V4_SHA256_VALID,
    dict_urls: DICT_V4_URLS,
    dict_expected_lines: DICT_V4_EXPECTED_LINES,
    dict_min_bytes: 20_000,
};

static RESOURCE_DIR: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

fn resource_dir_lock() -> &'static RwLock<Option<PathBuf>> {
    RESOURCE_DIR.get_or_init(|| RwLock::new(None))
}

/// Register Tauri's resolved resource directory so bundled OCR models are discovered first.
pub fn set_resource_dir(dir: Option<PathBuf>) {
    if let Ok(mut g) = resource_dir_lock().write() {
        *g = dir;
    }
}

pub fn models_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("LeagueKit").join("models")
}

pub fn candidate_model_dirs() -> Vec<(PathBuf, bool)> {
    let mut dirs_out: Vec<(PathBuf, bool)> = Vec::new();
    let mut push_unique = |p: PathBuf, is_bundled: bool| {
        if !dirs_out.iter().any(|(existing, _)| existing == &p) {
            dirs_out.push((p, is_bundled));
        }
    };

    // 1. Tauri resource dir (NSIS installed app: `<install>/resources/models`)
    if let Some(res) = resource_dir_lock().read().ok().and_then(|g| g.clone()) {
        push_unique(res.join("resources").join("models"), true);
        push_unique(res.join("models"), true);
    }

    // 2. Executable sibling resource dirs (portable / unpacked builds)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            push_unique(exe_dir.join("resources").join("models"), true);
            push_unique(exe_dir.join("models"), true);
        }
    }

    // 3. Dev / test workspace bundled dir (`src-tauri/resources/models`)
    #[cfg(any(debug_assertions, test))]
    {
        let manifest_models = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("models");
        push_unique(manifest_models, true);
    }

    // 4. User AppData cache (`%APPDATA%\LeagueKit\models`)
    push_unique(models_dir(), false);

    dirs_out
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn verify_file_sha256(path: &Path, valid_hashes: &[&str]) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let actual = sha256_hex(&bytes);
    valid_hashes.iter().any(|h| h.eq_ignore_ascii_case(&actual))
}

pub(super) fn verify_dict_bytes(bytes: &[u8], valid_hashes: &[&str], expected_lines: usize) -> Result<(), String> {
    let actual = sha256_hex(bytes);
    if !valid_hashes.is_empty() {
        if valid_hashes.iter().any(|h| h.eq_ignore_ascii_case(&actual)) {
            return Ok(());
        }
        return Err(format!("字典 SHA-256 校验不匹配 ({actual})"));
    }
    let txt = std::str::from_utf8(bytes)
        .map_err(|_| format!("字典非合法 UTF-8 且 SHA-256 不匹配 ({actual})"))?;
    let count = txt.lines().filter(|l| !l.is_empty()).count();
    if count == expected_lines {
        Ok(())
    } else {
        Err(format!(
            "字典行数异常（实际 {count} 行，期望 {expected_lines} 行，SHA-256={actual}）"
        ))
    }
}

fn verify_dict_file(path: &Path, valid_hashes: &[&str], expected_lines: usize) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    verify_dict_bytes(&bytes, valid_hashes, expected_lines).is_ok()
}

const MAX_MODEL_DOWNLOAD_BYTES: usize = 32 * 1024 * 1024;
const MAX_DICT_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;

async fn download_verified_file<V>(
    client: &reqwest::Client,
    urls: &[&str],
    dest: &Path,
    expected_min_bytes: usize,
    expected_max_bytes: usize,
    validator: V,
) -> Result<(), String>
where
    V: Fn(&[u8]) -> Result<(), String> + Send + Sync + Copy + 'static,
{
    if let Some(parent) = dest.parent().map(Path::to_path_buf) {
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&parent)
                .map_err(|e| format!("创建模型目录失败 ({}): {e}", parent.display()))
        })
        .await
        .map_err(|e| format!("创建模型目录任务失败: {e}"))??;
    }

    let mut last_err = String::new();
    for url in urls {
        match client
            .get(*url)
            .timeout(std::time::Duration::from_secs(90))
            .send()
            .await
        {
            Ok(mut resp) if resp.status().is_success() => {
                if let Some(cl) = resp.content_length() {
                    if cl as usize > expected_max_bytes {
                        last_err = format!("{url} 响应体过大 ({cl} bytes > {expected_max_bytes})");
                        continue;
                    }
                }
                let mut bytes: Vec<u8> = Vec::with_capacity(
                    resp.content_length()
                        .map(|n| (n as usize).min(expected_max_bytes))
                        .unwrap_or(expected_min_bytes.min(expected_max_bytes)),
                );
                let mut read_err: Option<String> = None;
                while let Some(chunk_res) = match resp.chunk().await {
                    Ok(opt) => opt.map(Ok),
                    Err(e) => Some(Err(e)),
                } {
                    match chunk_res {
                        Ok(chunk) => {
                            if bytes.len().saturating_add(chunk.len()) > expected_max_bytes {
                                read_err = Some(format!(
                                    "{url} 响应体超过上限 ({expected_max_bytes} bytes)"
                                ));
                                break;
                            }
                            bytes.extend_from_slice(&chunk);
                        }
                        Err(e) => {
                            read_err = Some(format!("读取响应体失败 ({url}): {e}"));
                            break;
                        }
                    }
                }
                if let Some(err) = read_err {
                    last_err = err;
                    continue;
                }
                if bytes.len() < expected_min_bytes {
                    last_err = format!("{} 文件过小 ({} bytes)", url, bytes.len());
                    continue;
                }
                {
                    let dest_c = dest.to_path_buf();
                    let url_owned = (*url).to_string();
                    let write_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
                        validator(&bytes).map_err(|e| format!("{url_owned} 校验失败: {e}"))?;
                        let tmp = dest_c.with_extension("tmp");
                        std::fs::write(&tmp, &bytes)
                            .map_err(|e| format!("写入临时模型文件失败: {e}"))?;
                        if dest_c.exists() {
                            let _ = std::fs::remove_file(&dest_c);
                        }
                        if let Err(e) = std::fs::rename(&tmp, &dest_c) {
                            let _ = std::fs::remove_file(&tmp);
                            return Err(format!("落盘模型文件失败: {e}"));
                        }
                        Ok(())
                    })
                    .await
                    .map_err(|e| format!("校验落盘任务失败: {e}"))?;
                    match write_res {
                        Ok(()) => return Ok(()),
                        Err(e) => {
                            last_err = e;
                            continue;
                        }
                    }
                }
            }
            Ok(resp) => {
                last_err = format!("HTTP {} ({url})", resp.status());
            }
            Err(e) => {
                last_err = format!("请求失败 ({url}): {e}");
            }
        }
    }
    Err(if last_err.is_empty() {
        "所有模型镜像均不可达".to_string()
    } else {
        last_err
    })
}

pub(super) fn find_local_verified_pair(spec: &ModelSpec) -> Option<(PathBuf, PathBuf, bool)> {
    for (dir, is_bundled) in candidate_model_dirs() {
        let mp = dir.join(spec.model_file);
        let dp = dir.join(spec.dict_file);
        if verify_file_sha256(&mp, spec.model_sha256)
            && verify_dict_file(&dp, spec.dict_sha256, spec.dict_expected_lines)
        {
            return Some((mp, dp, is_bundled));
        }
    }
    None
}

pub(super) async fn resolve_or_download_model(
    client: &reqwest::Client,
    spec: ModelSpec,
) -> Result<(PathBuf, PathBuf, bool), String> {
    if let Some(found) = tokio::task::spawn_blocking(move || find_local_verified_pair(&spec))
        .await
        .map_err(|e| format!("{} 本地模型校验任务失败: {e}", spec.tag))?
    {
        return Ok(found);
    }

    let dir = models_dir();
    let mp = dir.join(spec.model_file);
    let dp = dir.join(spec.dict_file);

    let dp_check = dp.clone();
    let dict_ok = tokio::task::spawn_blocking(move || {
        verify_dict_file(&dp_check, spec.dict_sha256, spec.dict_expected_lines)
    })
    .await
    .map_err(|e| format!("{} 字典检查任务失败: {e}", spec.tag))?;

    if !dict_ok {
        download_verified_file(
            client,
            spec.dict_urls,
            &dp,
            spec.dict_min_bytes,
            MAX_DICT_DOWNLOAD_BYTES,
            move |bytes| verify_dict_bytes(bytes, spec.dict_sha256, spec.dict_expected_lines),
        )
        .await?;
    }

    let mp_check = mp.clone();
    let model_ok =
        tokio::task::spawn_blocking(move || verify_file_sha256(&mp_check, spec.model_sha256))
            .await
            .map_err(|e| format!("{} 模型检查任务失败: {e}", spec.tag))?;

    if !model_ok {
        tracing::info!("Downloading official Apache-2.0 {} ONNX model...", spec.tag);
        download_verified_file(
            client,
            spec.model_urls,
            &mp,
            spec.model_min_bytes,
            MAX_MODEL_DOWNLOAD_BYTES,
            move |bytes| {
                let actual = sha256_hex(bytes);
                if spec
                    .model_sha256
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&actual))
                {
                    Ok(())
                } else {
                    Err(format!("SHA-256 校验不匹配 ({actual})"))
                }
            },
        )
        .await?;
    }

    Ok((mp, dp, false))
}
