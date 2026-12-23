//! Pure Rust PaddleOCR v4 ONNX text-line recognizer powered by `tract-onnx`.
//!
//! - 100% pure Rust (zero Python, zero `onnxruntime.dll`, zero subprocesses).
//! - Downloads official Apache-2.0 `ch_PP-OCRv4_rec_mobile.onnx` (~10.35 MiB) and
//!   `ppocr_keys_v1.txt` (~26 KiB) on demand into `%APPDATA%\LeagueKit\models\`
//!   with SHA-256 integrity verification and automatic multi-mirror fallback.
//! - While downloading or offline, callers seamlessly fall back to WinRT OCR.

use super::BgraImage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use tract_onnx::prelude::*;

pub const MODEL_FILENAME: &str = "ch_PP-OCRv4_rec_mobile.onnx";
pub const MODEL_SHA256: &str = "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b";

pub const DICT_FILENAME: &str = "ppocr_keys_v1.txt";
pub const DICT_SHA256_VALID: &[&str] = &[
    // RapidOCR / ModelScope canonical copy (no trailing blank line)
    "28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7",
    // PaddleOCR GitHub raw canonical copy (with trailing LF)
    "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492",
];

const MODEL_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer.onnx",
    "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
];

const DICT_URLS: &[&str] = &[
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile/ppocr_keys_v1.txt",
    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer/ppocr_keys_v1.txt",
    "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt",
];

/// Fixed input height expected by PP-OCRv4 mobile recognition model.
pub const REC_IMG_H: usize = 48;
/// Fixed padded input width (40 CTC timesteps -> cleanly fits 16+ CJK characters without squeezing).
pub const REC_IMG_W: usize = 320;

type TractPlan = Arc<TypedRunnableModel>;

pub struct PaddleRecEngine {
    plan: TractPlan,
    dict: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrEngineStatus {
    pub engine: String,
    pub paddle_ready: bool,
    pub downloading: bool,
    pub model_path: String,
    pub icon_templates_count: usize,
    pub last_error: Option<String>,
}

#[derive(Default)]
struct GlobalPaddleState {
    engine: Option<Arc<PaddleRecEngine>>,
    downloading: bool,
    last_error: Option<String>,
}

static GLOBAL_PADDLE: OnceLock<RwLock<GlobalPaddleState>> = OnceLock::new();

fn global_state() -> &'static RwLock<GlobalPaddleState> {
    GLOBAL_PADDLE.get_or_init(|| RwLock::new(GlobalPaddleState::default()))
}

pub fn models_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("LeagueKit").join("models")
}

pub fn model_file_path() -> PathBuf {
    models_dir().join(MODEL_FILENAME)
}

pub fn dict_file_path() -> PathBuf {
    models_dir().join(DICT_FILENAME)
}

pub fn global_engine() -> Option<Arc<PaddleRecEngine>> {
    global_state().read().ok().and_then(|g| g.engine.clone())
}

pub fn is_ready() -> bool {
    global_engine().is_some()
}

pub fn status_snapshot(icon_templates_count: usize) -> OcrEngineStatus {
    let model_path = model_file_path().to_string_lossy().to_string();
    if let Ok(g) = global_state().read() {
        let ready = g.engine.is_some();
        OcrEngineStatus {
            engine: if ready {
                "paddle-onnx".to_string()
            } else {
                "winrt-ocr".to_string()
            },
            paddle_ready: ready,
            downloading: g.downloading,
            model_path,
            icon_templates_count,
            last_error: g.last_error.clone(),
        }
    } else {
        OcrEngineStatus {
            engine: "winrt-ocr".to_string(),
            paddle_ready: false,
            downloading: false,
            model_path,
            icon_templates_count,
            last_error: Some("OCR 引擎状态锁不可用".to_string()),
        }
    }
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

fn verify_dict_file(path: &Path) -> bool {
    if verify_file_sha256(path, DICT_SHA256_VALID) {
        return true;
    }
    // Also accept valid UTF-8 PP-OCRv4 dict with exact 6623 non-empty entries (e.g. CRLF vs LF)
    if let Ok(txt) = std::fs::read_to_string(path) {
        let count = txt.lines().filter(|l| !l.is_empty()).count();
        return count == 6623;
    }
    false
}

fn parse_dict_str(content: &str) -> Vec<String> {
    let mut chars = Vec::with_capacity(6626);
    chars.push(String::new()); // 0 = CTC blank
    for line in content.lines() {
        chars.push(line.to_string());
    }
    // PaddleOCR appends a trailing space token when `use_space_char=True`
    chars.push(" ".to_string());
    chars
}

/// Convert raw BGRA pixels directly into PaddleOCR `[1, 3, 48, 320]` BGR float tensor.
/// Keeps exact aspect ratio scaled to `h = 48` (clamped at `w = 320`) and zero-pads right.
pub fn bgra_to_paddle_tensor(img: &BgraImage) -> Tensor {
    let mut data = vec![0.0f32; 3 * REC_IMG_H * REC_IMG_W];
    if img.width == 0 || img.height == 0 || img.data.len() < img.width * img.height * 4 {
        return tract_ndarray::Array4::from_shape_vec((1, 3, REC_IMG_H, REC_IMG_W), data)
            .expect("fixed tensor shape")
            .into();
    }

    let ratio = img.width as f32 / img.height as f32;
    let resized_w = ((REC_IMG_H as f32 * ratio).ceil() as usize).clamp(1, REC_IMG_W);
    let plane = REC_IMG_H * REC_IMG_W;

    let src_w = img.width;
    let src_h = img.height;
    let scale_x = src_w as f32 / resized_w as f32;
    let scale_y = src_h as f32 / REC_IMG_H as f32;

    for dy in 0..REC_IMG_H {
        let fy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        let row_dst = dy * REC_IMG_W;

        for dx in 0..resized_w {
            let fx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;

            let i00 = (y0 * src_w + x0) * 4;
            let i10 = (y0 * src_w + x1) * 4;
            let i01 = (y1 * src_w + x0) * 4;
            let i11 = (y1 * src_w + x1) * 4;

            // BGRA byte layout already matches PaddleOCR's BGR channel order (0=B, 1=G, 2=R)!
            for c in 0..3 {
                let top = img.data[i00 + c] as f32 * (1.0 - wx) + img.data[i10 + c] as f32 * wx;
                let bot = img.data[i01 + c] as f32 * (1.0 - wx) + img.data[i11 + c] as f32 * wx;
                let px = top * (1.0 - wy) + bot * wy;
                data[c * plane + row_dst + dx] = (px / 255.0 - 0.5) / 0.5;
            }
        }
    }

    tract_ndarray::Array4::from_shape_vec((1, 3, REC_IMG_H, REC_IMG_W), data)
        .expect("fixed tensor shape")
        .into()
}

/// CTC greedy decode for PaddleOCR output `[1, T, C]` (already softmax probabilities).
pub fn ctc_greedy_decode(
    probs: &[f32],
    t_steps: usize,
    num_classes: usize,
    dict: &[String],
) -> (String, f32) {
    if t_steps == 0 || num_classes == 0 || probs.len() < t_steps * num_classes {
        return (String::new(), 0.0);
    }
    let mut out = String::new();
    let mut prev_idx: usize = 0;
    let mut score_sum = 0.0f32;
    let mut score_cnt = 0usize;

    for t in 0..t_steps {
        let row = &probs[t * num_classes..(t + 1) * num_classes];
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in row.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        if best_idx != 0 && best_idx != prev_idx {
            if let Some(ch) = dict.get(best_idx) {
                out.push_str(ch);
            }
            score_sum += best_val;
            score_cnt += 1;
        }
        prev_idx = best_idx;
    }

    let avg = if score_cnt > 0 {
        score_sum / score_cnt as f32
    } else {
        0.0
    };
    (out.trim().to_string(), avg)
}

impl PaddleRecEngine {
    pub fn load_from_paths(model_path: &Path, dict_path: &Path) -> Result<Self, String> {
        let dict_content = std::fs::read_to_string(dict_path)
            .map_err(|e| format!("读取字典失败 ({}): {e}", dict_path.display()))?;
        let dict = parse_dict_str(&dict_content);
        if dict.len() < 1000 {
            return Err(format!("字典条目异常（仅 {} 条）", dict.len()));
        }

        let plan = tract_onnx::onnx()
            .model_for_path(model_path)
            .map_err(|e| format!("加载 ONNX 模型失败: {e}"))?
            .with_input_fact(
                0,
                InferenceFact::dt_shape(
                    f32::datum_type(),
                    tvec!(1, 3, REC_IMG_H as i64, REC_IMG_W as i64),
                ),
            )
            .map_err(|e| format!("设定 ONNX 输入张量失败: {e}"))?
            .into_optimized()
            .map_err(|e| format!("优化 ONNX 计算图失败: {e}"))?
            .into_runnable()
            .map_err(|e| format!("构建 ONNX 执行计划失败: {e}"))?;

        Ok(Self { plan, dict })
    }

    pub fn recognize_bgra(&self, img: &BgraImage) -> Result<(String, f32), String> {
        if img.width == 0 || img.height == 0 {
            return Ok((String::new(), 0.0));
        }
        let tensor = bgra_to_paddle_tensor(img);
        let outputs = self
            .plan
            .run(tvec!(tensor.into()))
            .map_err(|e| format!("ONNX 推理失败: {e}"))?;
        let arr = outputs[0]
            .to_plain_array_view::<f32>()
            .map_err(|e| format!("ONNX 输出张量读取失败: {e}"))?;
        let shape = arr.shape();
        if shape.len() != 3 {
            return Err(format!("ONNX 输出维度异常: {shape:?}"));
        }
        let owned;
        let slice = match arr.as_slice() {
            Some(s) => s,
            None => {
                owned = arr.iter().copied().collect::<Vec<f32>>();
                &owned
            }
        };
        Ok(ctc_greedy_decode(slice, shape[1], shape[2], &self.dict))
    }

    /// Recognize a batch of card crops concurrently across a persistent 2-worker EcoQoS thread pool
    /// (plus the caller thread), avoiding per-scan OS thread spawn/teardown jitter while keeping
    /// all inference strictly on BELOW_NORMAL + EcoQoS (E-Core preferred on hybrid CPUs).
    pub fn recognize_bgra_batch_arc(self: &Arc<Self>, imgs: &[BgraImage]) -> Vec<(String, f32)> {
        if imgs.len() <= 1 {
            return imgs
                .iter()
                .map(|img| self.recognize_bgra(img).unwrap_or_default())
                .collect();
        }
        let pool = ocr_worker_pool();
        let mut out = vec![(String::new(), 0.0f32); imgs.len()];
        let (done_tx, done_rx) = std::sync::mpsc::channel::<(usize, (String, f32))>();

        // Dispatch up to 2 crops to the persistent EcoQoS workers and run remaining crops on caller thread
        // (which is already under BgThreadPriorityGuard).
        let worker_count = (imgs.len() - 1).min(2);
        for (idx, img) in imgs.iter().enumerate().take(worker_count) {
            let job = OcrBatchJob {
                engine: Arc::clone(self),
                idx,
                img: img.clone(),
                reply: done_tx.clone(),
            };
            if pool.tx.send(job).is_err() {
                out[idx] = self.recognize_bgra(img).unwrap_or_default();
            }
        }
        drop(done_tx);

        for (idx, img) in imgs.iter().enumerate().skip(worker_count) {
            out[idx] = self.recognize_bgra(img).unwrap_or_default();
        }
        for (idx, res) in done_rx {
            if idx < out.len() {
                out[idx] = res;
            }
        }
        out
    }

    /// Recognize a batch of card crops concurrently across worker threads (typically 3-4 cards in ~30ms).
    #[cfg(test)]
    pub fn recognize_bgra_batch(&self, imgs: &[BgraImage]) -> Vec<(String, f32)> {
        if imgs.len() <= 1 {
            return imgs
                .iter()
                .map(|img| self.recognize_bgra(img).unwrap_or_default())
                .collect();
        }
        std::thread::scope(|s| {
            let handles: Vec<_> = imgs
                .iter()
                .map(|img| {
                    s.spawn(move || {
                        let _prio_guard = super::BgThreadPriorityGuard::enter();
                        self.recognize_bgra(img).unwrap_or_default()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        })
    }
}

struct OcrBatchJob {
    engine: Arc<PaddleRecEngine>,
    idx: usize,
    img: BgraImage,
    reply: std::sync::mpsc::Sender<(usize, (String, f32))>,
}

struct OcrWorkerPool {
    tx: std::sync::mpsc::Sender<OcrBatchJob>,
}

fn ocr_worker_pool() -> &'static OcrWorkerPool {
    static POOL: OnceLock<OcrWorkerPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<OcrBatchJob>();
        let shared_rx = Arc::new(std::sync::Mutex::new(rx));
        for worker_idx in 0..2 {
            let rx_c = Arc::clone(&shared_rx);
            let _ = std::thread::Builder::new()
                .name(format!("leaguekit-ocr-{worker_idx}"))
                .spawn(move || {
                    // Permanently pin this worker thread to BELOW_NORMAL + EcoQoS for its entire lifetime
                    let _prio_guard = super::BgThreadPriorityGuard::enter();
                    loop {
                        let job = {
                            let Ok(guard) = rx_c.lock() else {
                                break;
                            };
                            guard.recv()
                        };
                        let Ok(job) = job else {
                            break;
                        };
                        let res = job.engine.recognize_bgra(&job.img).unwrap_or_default();
                        let _ = job.reply.send((job.idx, res));
                    }
                });
        }
        OcrWorkerPool { tx }
    })
}

async fn download_verified_file(
    client: &reqwest::Client,
    urls: &[&str],
    dest: &Path,
    valid_hashes: Option<&[&str]>,
    expected_min_bytes: usize,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建模型目录失败 ({}): {e}", parent.display()))?;
    }

    let tmp = dest.with_extension("tmp");
    let mut last_err = String::new();
    for url in urls {
        match client
            .get(*url)
            .timeout(std::time::Duration::from_secs(90))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(bytes) => {
                    if bytes.len() < expected_min_bytes {
                        last_err = format!("{} 文件过小 ({} bytes)", url, bytes.len());
                        continue;
                    }
                    if let Some(hashes) = valid_hashes {
                        let actual = sha256_hex(&bytes);
                        if !hashes.iter().any(|h| h.eq_ignore_ascii_case(&actual)) {
                            last_err = format!("{} SHA-256 校验不匹配 ({actual})", url);
                            continue;
                        }
                    }
                    if let Err(e) = std::fs::write(&tmp, &bytes) {
                        last_err = format!("写入临时模型文件失败: {e}");
                        continue;
                    }
                    if dest.exists() {
                        let _ = std::fs::remove_file(dest);
                    }
                    if let Err(e) = std::fs::rename(&tmp, dest) {
                        let _ = std::fs::remove_file(&tmp);
                        last_err = format!("落盘模型文件失败: {e}");
                        continue;
                    }
                    return Ok(());
                }
                Err(e) => {
                    last_err = format!("读取响应体失败 ({url}): {e}");
                }
            },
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

/// Non-blocking startup initializer: verifies or downloads official PP-OCRv4 ONNX model + dictionary,
/// then compiles the pure-Rust `tract-onnx` session on a blocking thread pool.
pub async fn ensure_initialized(client: reqwest::Client) {
    if is_ready() {
        return;
    }
    {
        if let Ok(mut g) = global_state().write() {
            if g.downloading || g.engine.is_some() {
                return;
            }
            g.downloading = true;
            g.last_error = None;
        }
    }

    let model_path = model_file_path();
    let dict_path = dict_file_path();

    let model_ok = verify_file_sha256(&model_path, &[MODEL_SHA256]);
    let dict_ok = verify_dict_file(&dict_path);

    if !dict_ok {
        if let Err(e) = download_verified_file(
            &client,
            DICT_URLS,
            &dict_path,
            None,
            20_000,
        )
        .await
        {
            tracing::warn!("PaddleOCR dictionary download failed (falling back to WinRT): {e}");
            if let Ok(mut g) = global_state().write() {
                g.downloading = false;
                g.last_error = Some(format!("字典下载失败：{e}"));
            }
            return;
        }
        if !verify_dict_file(&dict_path) {
            let _ = std::fs::remove_file(&dict_path);
            if let Ok(mut g) = global_state().write() {
                g.downloading = false;
                g.last_error = Some("下载的字典文件校验失败".to_string());
            }
            return;
        }
    }

    if !model_ok {
        tracing::info!("Downloading official Apache-2.0 PP-OCRv4 ONNX recognition model...");
        if let Err(e) = download_verified_file(
            &client,
            MODEL_URLS,
            &model_path,
            Some(&[MODEL_SHA256]),
            5_000_000,
        )
        .await
        {
            tracing::warn!("PaddleOCR ONNX model download failed (falling back to WinRT): {e}");
            if let Ok(mut g) = global_state().write() {
                g.downloading = false;
                g.last_error = Some(format!("模型下载失败：{e}"));
            }
            return;
        }
    }

    let mp = model_path.clone();
    let dp = dict_path.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        let _prio_guard = super::BgThreadPriorityGuard::enter();
        PaddleRecEngine::load_from_paths(&mp, &dp)
    })
    .await;
    match loaded {
        Ok(Ok(engine)) => {
            tracing::info!(
                "PaddleOCR v4 ONNX engine ready ({})",
                model_path.display()
            );
            if let Ok(mut g) = global_state().write() {
                g.engine = Some(Arc::new(engine));
                g.downloading = false;
                g.last_error = None;
            }
        }
        Ok(Err(e)) => {
            tracing::warn!("PaddleOCR ONNX load failed (falling back to WinRT): {e}");
            if let Ok(mut g) = global_state().write() {
                g.downloading = false;
                g.last_error = Some(e);
            }
        }
        Err(e) => {
            tracing::warn!("PaddleOCR ONNX init task failed: {e}");
            if let Ok(mut g) = global_state().write() {
                g.downloading = false;
                g.last_error = Some(e.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_decode_collapses_blanks_and_repeats() {
        let dict = vec![
            "".to_string(),
            "逃".to_string(),
            "跑".to_string(),
            "计".to_string(),
            "划".to_string(),
        ];
        // Sequence: [1, 1, 0, 2, 0, 3, 3, 4] -> "逃跑计划"
        let seq = [1usize, 1, 0, 2, 0, 3, 3, 4];
        let c = dict.len();
        let mut probs = vec![0.01f32; seq.len() * c];
        for (t, &idx) in seq.iter().enumerate() {
            probs[t * c + idx] = 0.96;
        }
        let (text, conf) = ctc_greedy_decode(&probs, seq.len(), c, &dict);
        assert_eq!(text, "逃跑计划");
        assert!((conf - 0.96).abs() < 1e-4);
    }

    #[test]
    fn bgra_tensor_shape_and_normalization_match_bgr() {
        // 4x2 solid pixel (B=255, G=128, R=0, A=255)
        let mut data = Vec::with_capacity(4 * 2 * 4);
        for _ in 0..8 {
            data.extend_from_slice(&[255, 128, 0, 255]);
        }
        let img = BgraImage {
            width: 4,
            height: 2,
            data,
        };
        let t = bgra_to_paddle_tensor(&img);
        let arr = t.to_plain_array_view::<f32>().expect("f32 tensor");
        assert_eq!(arr.shape(), &[1, 3, REC_IMG_H, REC_IMG_W]);
        // At (0, 0): B -> +1.0, G -> ~0.0, R -> -1.0
        assert!((arr[[0, 0, 0, 0]] - 1.0).abs() < 0.02);
        assert!(arr[[0, 1, 0, 0]].abs() < 0.02);
        assert!((arr[[0, 2, 0, 0]] + 1.0).abs() < 0.02);
        // Right padding beyond resized_w (96) must be 0.0
        assert_eq!(arr[[0, 0, 0, 200]], 0.0);
    }

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    #[ignore = "local real-screenshot accuracy benchmark; run with --release -- --ignored --nocapture"]
    fn real_screenshots_paddle_ocr_accuracy_probe() {
        use crate::ocr::extract_adaptive_title_crop;
        use std::time::Instant;

        let engine = PaddleRecEngine::load_from_paths(&model_file_path(), &dict_file_path())
            .expect("load local PP-OCRv4 model");

        let to_bgra = |img: &image::DynamicImage, x: f64, y: f64, w: f64, h: f64| -> BgraImage {
            let iw = img.width() as f64;
            let ih = img.height() as f64;
            let crop = img
                .crop_imm(
                    (x * iw).round() as u32,
                    (y * ih).round() as u32,
                    (w * iw).round().max(1.0) as u32,
                    (h * ih).round().max(1.0) as u32,
                )
                .to_rgba8();
            let (cw, ch) = crop.dimensions();
            let mut data = Vec::with_capacity((cw * ch * 4) as usize);
            for p in crop.pixels() {
                data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
            BgraImage {
                width: cw as usize,
                height: ch as usize,
                data,
            }
        };

        let base = Path::new(
            r"C:\Users\InBlu\.gemini\antigravity-cli\brain\501c5179-ab99-4999-ba60-c32cb8376211\.user_uploaded",
        );
        let img1 = image::open(base.join("uploaded_media_1796542381151.jpg")).expect("img1");
        let img2 = image::open(base.join("uploaded_media_1796543354689.jpg")).expect("img2");
        let img3 = image::open(base.join("uploaded_media_1796544117150.jpg")).expect("img3");
        let img4 = image::open(base.join("uploaded_media_1796540712032.jpg")).expect("img4");

        let batch1: Vec<BgraImage> = [0.09, 0.40, 0.71]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img1, x, 0.465, 0.20, 0.055)))
            .collect();
        let t1 = Instant::now();
        let res1 = engine.recognize_bgra_batch(&batch1);
        let dt1 = t1.elapsed().as_secs_f64() * 1000.0;

        let batch2: Vec<BgraImage> = [0.08, 0.40, 0.72]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img2, x, 0.445, 0.20, 0.050)))
            .collect();
        let t2 = Instant::now();
        let res2 = engine.recognize_bgra_batch(&batch2);
        let dt2 = t2.elapsed().as_secs_f64() * 1000.0;

        let batch3: Vec<BgraImage> = [0.268, 0.436, 0.605]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img3, x, 0.573, 0.128, 0.048)))
            .collect();
        let t3 = Instant::now();
        let res3 = engine.recognize_bgra_batch(&batch3);
        let dt3 = t3.elapsed().as_secs_f64() * 1000.0;

        let batch4: Vec<BgraImage> = [0.352, 0.520]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img4, x, 0.573, 0.128, 0.048)))
            .collect();
        let t4 = Instant::now();
        let res4 = engine.recognize_bgra_batch(&batch4);
        let dt4 = t4.elapsed().as_secs_f64() * 1000.0;

        println!("Augments #1 ({dt1:.1} ms parallel 3 cards): {res1:?}");
        println!("Augments #2 ({dt2:.1} ms parallel 3 cards): {res2:?}");
        println!("Champ 3-card ({dt3:.1} ms parallel 3 cards): {res3:?}");
        println!("Champ 2-card ({dt4:.1} ms parallel 2 cards): {res4:?}");

        let expected: Vec<&str> = vec![
            "超凡邪恶", "星界躯体", "王冠之重",
            "转得我眩晕了", "逃跑计划", "坚不可破",
            "酒桶", "光辉女郎", "炼金术士",
            "远古巫灵", "刀锋之影",
        ];
        let actual: Vec<String> = res1
            .into_iter()
            .chain(res2)
            .chain(res3)
            .chain(res4)
            .map(|(t, _)| t)
            .collect();
        assert_eq!(actual, expected);
    }
}
