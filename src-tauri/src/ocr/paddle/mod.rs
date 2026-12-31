//! Dual-model PaddleOCR ONNX text-line recognizer powered by `ort` (ONNX Runtime).
//!
//! - Zero Python, zero WinRT OCR, zero system language-pack dependency, zero temp image files.
//! - Primary engine: Official Apache-2.0 `ch_PP-OCRv5_rec_mobile.onnx` (~15.86 MiB, 18,383-char dict).
//! - Secondary engine: Official Apache-2.0 `ch_PP-OCRv4_rec_mobile.onnx` (~10.35 MiB, 6,623-char dict)
//!   used automatically for low-confidence or unmatched slot cross-verification.
//! - Resolution order:
//!   1. Bundled app resources (`<app>/resources/models/`) — offline zero-download out of the box.
//!   2. Local user cache (`%APPDATA%\LeagueKit\models\`).
//!   3. Verified multi-mirror download with SHA-256 integrity checks.

mod session;
mod store;
use session::{body_batches, PrioritySession};
pub use store::{
    candidate_model_dirs, models_dir, set_resource_dir, sha256_hex, DICT_V4_FILENAME,
    DICT_V4_SHA256_VALID, DICT_V5_FILENAME, DICT_V5_SHA256_VALID, MODEL_V4_FILENAME,
    MODEL_V4_SHA256, MODEL_V4_SHA256_VALID, MODEL_V5_FILENAME, MODEL_V5_SHA256,
    MODEL_V5_SHA256_VALID,
};
use store::{resolve_or_download_model, ModelSpec, SPEC_V4, SPEC_V5};
#[cfg(test)]
use store::find_local_verified_pair;

use super::BgraImage;
use ort::environment::{Environment, GlobalThreadPoolOptions, ThreadManager};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock, RwLock};

/// Fixed input height expected by PP-OCRv4/v5 mobile recognition models.
pub const REC_IMG_H: usize = 48;
/// Default max padded width for single-line titles (fits 16+ CJK chars without squeezing).
pub const REC_TITLE_MAX_W: usize = 320;
/// Extended max padded width for longer card-body bonus lines.
pub const REC_BONUS_MAX_W: usize = 512;


pub struct PaddleRecEngine {
    session: PrioritySession<Session>,
    dict: Vec<String>,
    tag: &'static str,
}

pub struct DualPaddleEngine {
    pub v5: Option<Arc<PaddleRecEngine>>,
    pub v4: Option<Arc<PaddleRecEngine>>,
}

impl DualPaddleEngine {
    pub fn primary(&self) -> Option<&Arc<PaddleRecEngine>> {
        self.v5.as_ref().or(self.v4.as_ref())
    }

    pub fn secondary(&self) -> Option<&Arc<PaddleRecEngine>> {
        if self.v5.is_some() {
            self.v4.as_ref()
        } else {
            None
        }
    }

    pub fn source_label(&self) -> &'static str {
        match (self.v5.is_some(), self.v4.is_some()) {
            (true, true) => "paddle-v5+v4",
            (true, false) => "paddle-v5",
            (false, true) => "paddle-v4",
            (false, false) => "paddle-unready",
        }
    }

    pub fn recognize_primary_batch(
        &self,
        imgs: &[BgraImage],
        max_w: usize,
    ) -> Result<Vec<(String, f32)>, String> {
        self.primary()
            .ok_or_else(|| "PaddleOCR 引擎尚未就绪".to_string())?
            .recognize_bgra_batch(imgs, max_w)
    }

    pub(super) fn recognize_bonus_batch(
        &self,
        imgs: &[BgraImage],
        max_w: usize,
        cancelled: &AtomicBool,
    ) -> Result<Vec<(String, f32)>, String> {
        let engine = self.primary().ok_or("PaddleOCR 引擎尚未就绪")?;
        // Bound one uninterrupted body run to at most 512 scaled columns.
        let limit = if max_w <= 256 { 2 } else { 1 };
        body_batches(imgs, limit, cancelled, |batch| {
            engine.run_batch(batch, max_w, Some(cancelled))
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrEngineStatus {
    pub engine: String,
    pub paddle_ready: bool,
    #[serde(default)]
    pub v5_ready: bool,
    #[serde(default)]
    pub v4_ready: bool,
    #[serde(default)]
    pub bundled: bool,
    pub downloading: bool,
    pub model_path: String,
    pub icon_templates_count: usize,
    pub last_error: Option<String>,
}

#[derive(Default)]
struct GlobalPaddleState {
    engine: Option<Arc<DualPaddleEngine>>,
    bundled: bool,
    active_model_path: Option<PathBuf>,
    downloading: bool,
    last_error: Option<String>,
}

static ORT_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
static GLOBAL_PADDLE: OnceLock<RwLock<GlobalPaddleState>> = OnceLock::new();

struct OcrOrtThreadManager;

impl ThreadManager for OcrOrtThreadManager {
    type Thread = std::thread::JoinHandle<()>;

    fn create(&self, work: impl FnOnce() + Send + 'static) -> ort::Result<Self::Thread> {
        std::thread::Builder::new()
            .name("lk-ort-worker".to_string())
            .spawn(move || {
                let _prio_guard = super::OcrThreadPriorityGuard::enter();
                work();
            })
            .map_err(|e| ort::Error::new(format!("创建 ORT 后台线程失败: {e}")))
    }

    fn join(thread: Self::Thread) -> ort::Result<()> {
        let _ = thread.join();
        Ok(())
    }
}

fn ort_intra_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 4))
        .unwrap_or(4)
}

fn ort_environment() -> Result<Environment, String> {
    ORT_ENV
        .get_or_init(|| {
            let pool = GlobalThreadPoolOptions::default()
                .with_intra_threads(ort_intra_threads())
                .map_err(|e| format!("设定 ORT 全局 intra 线程数失败: {e}"))?
                .with_inter_threads(1)
                .map_err(|e| format!("设定 ORT 全局 inter 线程数失败: {e}"))?
                .with_spin_control(true)
                .map_err(|e| format!("设定 ORT 全局自旋失败: {e}"))?
                .with_thread_manager(OcrOrtThreadManager)
                .map_err(|e| format!("注册 ORT 推理线程管理器失败: {e}"))?;
            ort::init()
                .with_name("leaguekit-ocr")
                .with_global_thread_pool(pool)
                .build()
                .map_err(|e| format!("初始化 ONNX Runtime 环境失败: {e}"))
        })
        .clone()
}

fn global_state() -> &'static RwLock<GlobalPaddleState> {
    GLOBAL_PADDLE.get_or_init(|| RwLock::new(GlobalPaddleState::default()))
}


pub fn global_engine() -> Option<Arc<DualPaddleEngine>> {
    global_state().read().ok().and_then(|g| g.engine.clone())
}

pub fn is_ready() -> bool {
    global_engine()
        .map(|e| e.primary().is_some())
        .unwrap_or(false)
}

pub fn is_fully_ready() -> bool {
    global_engine()
        .map(|e| e.v5.is_some() && e.v4.is_some())
        .unwrap_or(false)
}

pub fn status_snapshot(icon_templates_count: usize) -> OcrEngineStatus {
    let fallback_path = models_dir()
        .join(MODEL_V5_FILENAME)
        .to_string_lossy()
        .to_string();
    if let Ok(g) = global_state().read() {
        let v5_ready = g.engine.as_ref().is_some_and(|e| e.v5.is_some());
        let v4_ready = g.engine.as_ref().is_some_and(|e| e.v4.is_some());
        let ready = v5_ready || v4_ready;
        let engine = if let Some(ref eng) = g.engine {
            eng.source_label().to_string()
        } else if g.downloading {
            "paddle-loading".to_string()
        } else {
            "paddle-unready".to_string()
        };
        let model_path = g
            .active_model_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(fallback_path);
        OcrEngineStatus {
            engine,
            paddle_ready: ready,
            v5_ready,
            v4_ready,
            bundled: g.bundled,
            downloading: g.downloading,
            model_path,
            icon_templates_count,
            last_error: g.last_error.clone(),
        }
    } else {
        OcrEngineStatus {
            engine: "paddle-unready".to_string(),
            paddle_ready: false,
            v5_ready: false,
            v4_ready: false,
            bundled: false,
            downloading: false,
            model_path: fallback_path,
            icon_templates_count,
            last_error: Some("OCR 引擎状态锁不可用".to_string()),
        }
    }
}

fn parse_dict_str(content: &str) -> Vec<String> {
    let mut chars = Vec::with_capacity(content.lines().count() + 2);
    chars.push(String::new()); // 0 = CTC blank
    for line in content.lines() {
        chars.push(line.to_string());
    }
    // PaddleOCR appends a trailing space token when `use_space_char=True`
    chars.push(" ".to_string());
    chars
}

/// Compute aspect-preserving target width scaled to `h = 48`, clamped to `[1, max_w]`.
fn resized_width_for(img: &BgraImage, max_w: usize) -> usize {
    if img.width == 0 || img.height == 0 {
        return 1;
    }
    let ratio = img.width as f32 / img.height as f32;
    ((REC_IMG_H as f32 * ratio).ceil() as usize).clamp(1, max_w.max(32))
}

/// Write a single BGRA crop into a `[3, REC_IMG_H, batch_w]` BGR float slice (zero-padded right).
pub fn write_bgra_into_paddle_plane(img: &BgraImage, dst: &mut [f32], batch_w: usize) {
    let plane = REC_IMG_H * batch_w;
    if img.width == 0
        || img.height == 0
        || img.data.len() < img.width * img.height * 4
        || dst.len() < 3 * plane
    {
        return;
    }
    let resized_w = resized_width_for(img, batch_w);
    let src_w = img.width;
    let src_h = img.height;
    let scale_x = src_w as f32 / resized_w as f32;
    let scale_y = src_h as f32 / REC_IMG_H as f32;

    for dy in 0..REC_IMG_H {
        let fy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        let row_dst = dy * batch_w;

        for dx in 0..resized_w {
            let fx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;

            let i00 = (y0 * src_w + x0) * 4;
            let i10 = (y0 * src_w + x1) * 4;
            let i01 = (y1 * src_w + x0) * 4;
            let i11 = (y1 * src_w + x1) * 4;

            // BGRA byte layout matches PaddleOCR BGR channel order (0=B, 1=G, 2=R)
            for c in 0..3 {
                let top = img.data[i00 + c] as f32 * (1.0 - wx) + img.data[i10 + c] as f32 * wx;
                let bot = img.data[i01 + c] as f32 * (1.0 - wx) + img.data[i11 + c] as f32 * wx;
                let px = top * (1.0 - wy) + bot * wy;
                dst[c * plane + row_dst + dx] = (px / 255.0 - 0.5) / 0.5;
            }
        }
    }
}

/// Build a `[N, 3, 48, batch_w]` BGR float batch buffer for ONNX Runtime inference.
pub fn bgra_batch_to_paddle_vec(imgs: &[BgraImage], max_w: usize) -> (Vec<f32>, usize) {
    let max_cap = max_w.max(64);
    let raw_w = imgs
        .iter()
        .map(|img| resized_width_for(img, max_cap))
        .max()
        .unwrap_or(64);
    // Align width up to a multiple of 32 (minimum 64) for optimal CNN / SVTR stride alignment
    let batch_w = (raw_w.div_ceil(32) * 32).clamp(64, max_cap);
    let per_img = 3 * REC_IMG_H * batch_w;
    let mut data = vec![0.0f32; imgs.len() * per_img];
    for (idx, img) in imgs.iter().enumerate() {
        let start = idx * per_img;
        write_bgra_into_paddle_plane(img, &mut data[start..start + per_img], batch_w);
    }
    (data, batch_w)
}

/// CTC greedy decode for PaddleOCR output `[T, C]` (already softmax probabilities).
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
    pub fn load_from_paths(
        model_path: &Path,
        dict_path: &Path,
        tag: &'static str,
    ) -> Result<Self, String> {
        let dict_content = std::fs::read_to_string(dict_path)
            .map_err(|e| format!("读取字典失败 ({}): {e}", dict_path.display()))?;
        let dict = parse_dict_str(&dict_content);
        if dict.len() < 1000 {
            return Err(format!("字典条目异常（仅 {} 条）", dict.len()));
        }

        let env = ort_environment()?;
        let session = Session::builder(&env)
            .map_err(|e| format!("创建 ORT SessionBuilder 失败: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| format!("设定 ORT 优化级别失败: {e}"))?
            .with_parallel_execution(false)
            .map_err(|e| format!("设定 ORT 串行执行失败: {e}"))?
            .with_intra_op_spinning(true)
            .map_err(|e| format!("开启 ORT intra 自旋失败: {e}"))?
            .with_inter_op_spinning(false)
            .map_err(|e| format!("关闭 ORT inter 自旋失败: {e}"))?
            .with_memory_pattern(false)
            .map_err(|e| format!("关闭 ORT 动态形状内存模式失败: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| format!("加载 ONNX 模型失败 ({}): {e}", model_path.display()))?;

        Ok(Self {
            session: PrioritySession::new(session),
            dict,
            tag,
        })
    }

    pub fn tag(&self) -> &'static str {
        self.tag
    }

    pub fn recognize_bgra(&self, img: &BgraImage, max_w: usize) -> Result<(String, f32), String> {
        if img.width == 0 || img.height == 0 {
            return Ok((String::new(), 0.0));
        }
        let mut batch = self.recognize_bgra_batch(std::slice::from_ref(img), max_w)?;
        batch.pop().ok_or_else(|| "PaddleOCR 未返回识别结果".to_string())
    }

    pub fn recognize_bgra_batch(
        &self,
        imgs: &[BgraImage],
        max_w: usize,
    ) -> Result<Vec<(String, f32)>, String> {
        self.run_batch(imgs, max_w, None)
    }

    fn run_batch(
        &self,
        imgs: &[BgraImage],
        max_w: usize,
        body_cancelled: Option<&AtomicBool>,
    ) -> Result<Vec<(String, f32)>, String> {
        if imgs.is_empty() {
            return Ok(Vec::new());
        }
        let n = imgs.len();
        let (data, batch_w) = bgra_batch_to_paddle_vec(imgs, max_w);
        let tensor = Tensor::from_array(([n, 3, REC_IMG_H, batch_w], data))
            .map_err(|e| format!("构造 ORT 输入张量失败: {e}"))?;

        let mut session = match body_cancelled {
            Some(cancelled) => self.session.lock_body(cancelled)?,
            None => self.session.lock_title()?,
        };
        let outputs = session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("ORT 推理失败 ({}): {e}", self.tag))?;
        if outputs.len() == 0 {
            return Err(format!("ORT 未返回输出张量 ({})", self.tag));
        }
        let (shape, slice) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("读取 ORT 输出张量失败: {e}"))?;

        if shape.len() != 3 {
            return Err(format!("ORT 输出维度异常: {shape:?}"));
        }
        let batch_out = shape[0].max(0) as usize;
        let t_steps = shape[1].max(0) as usize;
        let num_classes = shape[2].max(0) as usize;
        let stride = t_steps.saturating_mul(num_classes);
        if batch_out != n || stride == 0 || slice.len() != n.saturating_mul(stride) {
            return Err(format!(
                "ORT 输出尺寸不足: shape={shape:?}, len={}",
                slice.len()
            ));
        }

        let mut out = Vec::with_capacity(n);
        for b in 0..n {
            if imgs[b].width == 0 || imgs[b].height == 0 {
                out.push((String::new(), 0.0));
            } else {
                let row = &slice[b * stride..(b + 1) * stride];
                out.push(ctc_greedy_decode(row, t_steps, num_classes, &self.dict));
            }
        }
        Ok(out)
    }
}

async fn load_single_engine(
    client: &reqwest::Client,
    spec: ModelSpec,
) -> Result<(Arc<PaddleRecEngine>, PathBuf, bool), String> {
    let (mp, dp, is_bundled) = resolve_or_download_model(client, spec).await?;
    let mp_c = mp.clone();
    let dp_c = dp.clone();
    let tag = spec.tag;
    let loaded = tokio::task::spawn_blocking(move || {
        let _prio_guard = super::BgThreadPriorityGuard::enter();
        PaddleRecEngine::load_from_paths(&mp_c, &dp_c, tag)
    })
    .await
    .map_err(|e| format!("{} 加载任务失败: {e}", spec.tag))??;
    Ok((Arc::new(loaded), mp, is_bundled))
}

/// RAII guard ensuring `global_state().downloading` is ALWAYS cleared even if the async init
/// task is cancelled or panics mid-flight.
struct DownloadingGuard {
    armed: bool,
}

impl DownloadingGuard {
    fn new() -> Self {
        Self { armed: true }
    }

    /// Disarm while holding the same `global_state().write()` lock that clears `downloading`,
    /// eliminating any double-write race against a newly started concurrent init.
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for DownloadingGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut g) = global_state().write() {
            g.downloading = false;
        }
    }
}

/// Exclusive in-flight initialization permit acquired synchronously before spawning background init.
pub struct InitPermit {
    existing_v5: Option<Arc<PaddleRecEngine>>,
    existing_v4: Option<Arc<PaddleRecEngine>>,
    guard: DownloadingGuard,
}

/// Synchronously claim initialization ownership and flip `downloading = true` before spawning
/// background work so immediate `status_snapshot()` calls never flash a stale error state.
pub fn try_begin_init() -> Option<InitPermit> {
    let Ok(mut g) = global_state().write() else {
        return None;
    };
    if g.downloading {
        return None;
    }
    let v5 = g.engine.as_ref().and_then(|e| e.v5.clone());
    let v4 = g.engine.as_ref().and_then(|e| e.v4.clone());
    if v5.is_some() && v4.is_some() {
        return None;
    }
    g.downloading = true;
    g.last_error = None;
    Some(InitPermit {
        existing_v5: v5,
        existing_v4: v4,
        guard: DownloadingGuard::new(),
    })
}

/// Run initialization under an acquired `InitPermit`, publishing `v5` immediately once ready
/// (before waiting on secondary `v4`) and invoking `on_progress` after each milestone.
pub async fn run_init_with_permit<F>(
    permit: InitPermit,
    client: reqwest::Client,
    mut on_progress: F,
) where
    F: FnMut(),
{
    let InitPermit {
        existing_v5,
        existing_v4,
        mut guard,
    } = permit;

    let mut last_errors: Vec<String> = Vec::new();
    let mut bundled_any = false;
    let mut primary_path: Option<PathBuf> = None;
    let had_existing_v5 = existing_v5.is_some();

    let v5 = if let Some(e) = existing_v5 {
        Some(e)
    } else {
        match load_single_engine(&client, SPEC_V5).await {
            Ok((eng, path, is_bundled)) => {
                tracing::info!(
                    "PP-OCRv5 ONNX engine ready ({}{})",
                    path.display(),
                    if is_bundled { ", bundled" } else { "" }
                );
                bundled_any |= is_bundled;
                primary_path = Some(path.clone());
                // Publish v5 immediately so OCR is usable without waiting for secondary v4 download!
                if let Ok(mut g) = global_state().write() {
                    let cur_v4 = existing_v4
                        .clone()
                        .or_else(|| g.engine.as_ref().and_then(|e| e.v4.clone()));
                    g.engine = Some(Arc::new(DualPaddleEngine {
                        v5: Some(Arc::clone(&eng)),
                        v4: cur_v4,
                    }));
                    g.bundled = g.bundled || is_bundled;
                    g.active_model_path = Some(path);
                }
                on_progress();
                Some(eng)
            }
            Err(e) => {
                tracing::warn!("PP-OCRv5 ONNX init failed: {e}");
                last_errors.push(format!("v5: {e}"));
                None
            }
        }
    };

    let v4 = if let Some(e) = existing_v4 {
        Some(e)
    } else {
        match load_single_engine(&client, SPEC_V4).await {
            Ok((eng, path, is_bundled)) => {
                tracing::info!(
                    "PP-OCRv4 ONNX engine ready ({}{})",
                    path.display(),
                    if is_bundled { ", bundled" } else { "" }
                );
                bundled_any |= is_bundled;
                if !had_existing_v5 && primary_path.is_none() {
                    primary_path = Some(path);
                }
                Some(eng)
            }
            Err(e) => {
                tracing::warn!("PP-OCRv4 ONNX init failed: {e}");
                last_errors.push(format!("v4: {e}"));
                None
            }
        }
    };

    if let Ok(mut g) = global_state().write() {
        g.downloading = false;
        guard.disarm();
        if v5.is_some() || v4.is_some() {
            g.engine = Some(Arc::new(DualPaddleEngine { v5, v4 }));
            g.bundled = g.bundled || bundled_any;
            if let Some(p) = primary_path {
                g.active_model_path = Some(p);
            }
            g.last_error = if last_errors.is_empty() {
                None
            } else {
                Some(last_errors.join("；"))
            };
        } else {
            g.last_error = Some(if last_errors.is_empty() {
                "PaddleOCR 模型初始化失败".to_string()
            } else {
                last_errors.join("；")
            });
        }
    }
    drop(guard);
    on_progress();
}

/// Non-blocking startup initializer with progress notifications (fires once v5 is ready, and again on finish).
pub async fn ensure_initialized_with_callback<F>(client: reqwest::Client, on_progress: F)
where
    F: FnMut(),
{
    if is_fully_ready() {
        return;
    }
    let Some(permit) = try_begin_init() else {
        return;
    };
    run_init_with_permit(permit, client, on_progress).await;
}

/// Non-blocking startup initializer: loads bundled (or downloads verified) PP-OCRv5 primary +
/// PP-OCRv4 secondary ONNX sessions into ONNX Runtime.
pub async fn ensure_initialized(client: reqwest::Client) {
    ensure_initialized_with_callback(client, || {}).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_model_is_an_error_not_a_successful_empty_batch() {
        let engine = DualPaddleEngine { v5: None, v4: None };
        let blank = BgraImage { width: 64, height: 24, data: vec![0; 64 * 24 * 4] };
        assert!(engine.recognize_primary_batch(&[blank], REC_TITLE_MAX_W).is_err());
    }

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
    fn bgra_batch_buffer_matches_bgr_normalization() {
        let mut data = Vec::with_capacity(4 * 2 * 4);
        for _ in 0..8 {
            data.extend_from_slice(&[255, 128, 0, 255]);
        }
        let img = BgraImage {
            width: 4,
            height: 2,
            data,
        };
        let (buf, batch_w) = bgra_batch_to_paddle_vec(&[img], REC_TITLE_MAX_W);
        assert_eq!(batch_w, 96);
        let plane = REC_IMG_H * batch_w;
        // At (0, 0): B -> +1.0, G -> ~0.0, R -> -1.0
        assert!((buf[0] - 1.0).abs() < 0.02);
        assert!(buf[plane].abs() < 0.02);
        assert!((buf[2 * plane] + 1.0).abs() < 0.02);
    }

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn verify_dict_bytes_rejects_html_error_page_and_accepts_expected_lines() {
        let html = b"<html><body>502 Bad Gateway</body></html>";
        assert!(store::verify_dict_bytes(html, DICT_V5_SHA256_VALID, store::DICT_V5_EXPECTED_LINES).is_err());

        let synthetic = (0..5).map(|i| format!("c{i}\n")).collect::<String>();
        // Non-empty hash allowlist enforces strict SHA-256 even when line count matches
        assert!(store::verify_dict_bytes(synthetic.as_bytes(), &["0000000000000000000000000000000000000000000000000000000000000000"], 5).is_err());
        let expected_hash = sha256_hex(synthetic.as_bytes());
        assert!(store::verify_dict_bytes(synthetic.as_bytes(), &[expected_hash.as_str()], 5).is_ok());
        // Empty allowlist falls back to exact line count verification
        assert!(store::verify_dict_bytes(synthetic.as_bytes(), &[], 5).is_ok());
        assert!(store::verify_dict_bytes(synthetic.as_bytes(), &[], 6).is_err());
    }

    #[test]
    fn downloading_guard_disarm_prevents_clearing_concurrent_init() {
        // Armed guard clears downloading on drop (simulating panic/cancellation)
        {
            let mut g = global_state().write().unwrap();
            g.downloading = true;
        }
        {
            let _guard = DownloadingGuard::new();
        }
        assert!(
            !global_state().read().unwrap().downloading,
            "armed guard must clear downloading on drop"
        );

        // Disarmed guard must NOT clobber a newly started concurrent init's downloading flag
        let mut guard = DownloadingGuard::new();
        guard.disarm();
        {
            let mut g = global_state().write().unwrap();
            g.downloading = true;
        }
        drop(guard);
        assert!(
            global_state().read().unwrap().downloading,
            "disarmed guard must not clear another task's downloading flag"
        );
        // Clean up global test state
        global_state().write().unwrap().downloading = false;
    }

    #[test]
    fn bundled_v5_and_v4_models_load_in_ort_when_present() {
        let Some((v5_m, v5_d, _)) = find_local_verified_pair(&SPEC_V5) else {
            return;
        };
        let eng_v5 = PaddleRecEngine::load_from_paths(&v5_m, &v5_d, SPEC_V5.tag)
            .expect("PP-OCRv5 must load cleanly in ort");
        let blank = BgraImage {
            width: 64,
            height: 24,
            data: vec![16u8; 64 * 24 * 4],
        };
        let res = eng_v5.recognize_bgra(&blank, REC_TITLE_MAX_W);
        assert!(res.is_ok(), "PP-OCRv5 inference should succeed: {res:?}");

        if let Some((v4_m, v4_d, _)) = find_local_verified_pair(&SPEC_V4) {
            let eng_v4 = PaddleRecEngine::load_from_paths(&v4_m, &v4_d, SPEC_V4.tag)
                .expect("PP-OCRv4 must load cleanly in ort");
            let res4 = eng_v4.recognize_bgra(&blank, REC_TITLE_MAX_W);
            assert!(res4.is_ok(), "PP-OCRv4 inference should succeed: {res4:?}");
        }
    }

    #[test]
    #[ignore = "local ORT latency benchmark; run with -- --ignored --nocapture"]
    fn paddle_inference_latency_bench() {
        use std::time::Instant;
        let models_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("models");
        let v5_m = models_dir.join(MODEL_V5_FILENAME);
        let v5_d = models_dir.join(DICT_V5_FILENAME);
        let eng_v5 = PaddleRecEngine::load_from_paths(&v5_m, &v5_d, SPEC_V5.tag).expect("load v5");
        let _prio = crate::ocr::OcrThreadPriorityGuard::enter();

        let mk_img = |w: usize, h: usize| -> BgraImage {
            let mut data = vec![20u8; w * h * 4];
            for y in (h / 4)..(h * 3 / 4) {
                for x in (w / 8)..(w * 7 / 8) {
                    if (x + y) % 5 == 0 {
                        let i = (y * w + x) * 4;
                        data[i] = 235;
                        data[i + 1] = 235;
                        data[i + 2] = 235;
                        data[i + 3] = 255;
                    }
                }
            }
            BgraImage { width: w, height: h, data }
        };

        let title_3 = vec![mk_img(220, 32), mk_img(220, 32), mk_img(220, 32)];
        let title_1 = vec![mk_img(120, 32)];
        let bonus_1 = vec![mk_img(360, 28)];

        // Warmup
        for _ in 0..2 {
            let _ = eng_v5.recognize_bgra_batch(&title_3, REC_TITLE_MAX_W).unwrap();
            let _ = eng_v5.recognize_bgra_batch(&title_1, REC_TITLE_MAX_W).unwrap();
            let _ = eng_v5.recognize_bgra_batch(&bonus_1, REC_BONUS_MAX_W).unwrap();
        }

        let bench = |name: &str, imgs: &[BgraImage], max_w: usize, iters: usize| {
            let mut samples = Vec::with_capacity(iters);
            for _ in 0..iters {
                let t0 = Instant::now();
                let _ = eng_v5.recognize_bgra_batch(imgs, max_w).unwrap();
                samples.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            samples.sort_by(f64::total_cmp);
            let p50 = samples[iters / 2];
            let p95 = samples[(iters * 95).div_ceil(100) - 1];
            let avg = samples.iter().sum::<f64>() / iters as f64;
            println!("[BENCH] {name}: avg={avg:.1}ms p50={p50:.1}ms p95={p95:.1}ms");
        };

        bench("v5_title_3x320", &title_3, REC_TITLE_MAX_W, 10);
        bench("v5_title_1x192", &title_1, REC_TITLE_MAX_W, 10);
        bench("v5_bonus_1x512", &bonus_1, REC_BONUS_MAX_W, 10);
    }

    #[test]
    #[ignore = "local real-screenshot accuracy benchmark; run with -- --ignored --nocapture"]
    fn real_screenshots_paddle_v5_v4_accuracy_probe() {
        use crate::ocr::extract_adaptive_title_crop;
        use crate::ocr::geometry::{CHAMP_CARD_CROP_NORM_2, CHAMP_CARD_CROP_NORM_3};
        use crate::ocr::pipeline::recognize_champion_layouts;
        use crate::sources::ddragon::{ChampionMeta, DDragonCatalog};
        use std::time::Instant;

        let (v5_m, v5_d, _) = find_local_verified_pair(&SPEC_V5).expect("v5 model present");
        let (v4_m, v4_d, _) = find_local_verified_pair(&SPEC_V4).expect("v4 model present");
        let eng_v5 =
            PaddleRecEngine::load_from_paths(&v5_m, &v5_d, SPEC_V5.tag).expect("load v5");
        let eng_v4 =
            PaddleRecEngine::load_from_paths(&v4_m, &v4_d, SPEC_V4.tag).expect("load v4");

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

        let base_dir = std::env::var("LEAGUEKIT_OCR_BENCH_DIR")
            .expect("Set LEAGUEKIT_OCR_BENCH_DIR to the folder containing the 4 real screenshots");
        let base = Path::new(&base_dir);
        let img1 = image::open(base.join("uploaded_media_1796542381151.jpg")).expect("img1");
        let img2 = image::open(base.join("uploaded_media_1796543354689.jpg")).expect("img2");
        let img3 = image::open(base.join("uploaded_media_1796544117150.jpg")).expect("img3");
        let img4 = image::open(base.join("uploaded_media_1796540712032.jpg")).expect("img4");

        let batch1: Vec<BgraImage> = [0.09, 0.40, 0.71]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img1, x, 0.465, 0.20, 0.055)))
            .collect();
        let batch2: Vec<BgraImage> = [0.08, 0.40, 0.72]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img2, x, 0.445, 0.20, 0.050)))
            .collect();
        let batch3: Vec<BgraImage> = [0.268, 0.436, 0.605]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img3, x, 0.573, 0.128, 0.048)))
            .collect();
        let batch4: Vec<BgraImage> = [0.352, 0.520]
            .iter()
            .map(|&x| extract_adaptive_title_crop(&to_bgra(&img4, x, 0.573, 0.128, 0.048)))
            .collect();

        for (label, eng) in [("v5", &eng_v5), ("v4", &eng_v4)] {
            let t1 = Instant::now();
            let r1 = eng.recognize_bgra_batch(&batch1, REC_TITLE_MAX_W).unwrap();
            let d1 = t1.elapsed().as_secs_f64() * 1000.0;
            let t2 = Instant::now();
            let r2 = eng.recognize_bgra_batch(&batch2, REC_TITLE_MAX_W).unwrap();
            let d2 = t2.elapsed().as_secs_f64() * 1000.0;
            let t3 = Instant::now();
            let r3 = eng.recognize_bgra_batch(&batch3, REC_TITLE_MAX_W).unwrap();
            let d3 = t3.elapsed().as_secs_f64() * 1000.0;
            let t4 = Instant::now();
            let r4 = eng.recognize_bgra_batch(&batch4, REC_TITLE_MAX_W).unwrap();
            let d4 = t4.elapsed().as_secs_f64() * 1000.0;
            println!("[{label}] Aug1 ({d1:.1}ms): {r1:?}");
            println!("[{label}] Aug2 ({d2:.1}ms): {r2:?}");
            println!("[{label}] Champ3 ({d3:.1}ms): {r3:?}");
            println!("[{label}] Champ2 ({d4:.1}ms): {r4:?}");

            let expected = vec![
                "超凡邪恶",
                "星界躯体",
                "王冠之重",
                "转得我眩晕了",
                "逃跑计划",
                "坚不可破",
                "酒桶",
                "光辉女郎",
                "炼金术士",
                "远古巫灵",
                "刀锋之影",
            ];
            let actual: Vec<String> = r1
                .into_iter()
                .chain(r2)
                .chain(r3)
                .chain(r4)
                .map(|(t, _)| t)
                .collect();
            assert_eq!(actual, expected, "{label} screenshot accuracy mismatch");
        }

        // Exercise the actual layout selector, same adaptive crops and both retry models.
        // Timings exclude decoding, capture and model loading. This fixture has five names.
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        let mut dd = DDragonCatalog::default();
        for (id, title) in [(79, "酒桶"), (99, "光辉女郎"), (27, "炼金术士"), (101, "远古巫灵"), (91, "刀锋之影")] {
            dd.champions.insert(id, ChampionMeta { id, title: title.into(), ..Default::default() });
        }
        let rounds = std::env::var("LEAGUEKIT_OCR_BENCH_ROUNDS")
            .ok().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1);
        for (img, expected) in [(&img3, vec![79, 99, 27]), (&img4, vec![101, 91])] {
            let two = CHAMP_CARD_CROP_NORM_2.map(|(x, y, w, h)| to_bgra(img, x, y, w, h));
            let three = CHAMP_CARD_CROP_NORM_3.map(|(x, y, w, h)| to_bgra(img, x, y, w, h));
            let mut samples = Vec::new();
            for i in 0..rounds + 3 {
                let mut calls = Vec::new();
                let start = Instant::now();
                let ids = recognize_champion_layouts(&two, &three, &dd, true, |crops, secondary| {
                    calls.push((crops.len(), secondary));
                    let model = if secondary { &eng_v4 } else { &eng_v5 };
                    model.recognize_bgra_batch(crops, REC_TITLE_MAX_W)
                }).expect("champion inference");
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(ids, expected);
                assert_eq!(calls, [(expected.len(), false)], "expected one correctly sized primary batch");
                if i >= 3 {
                    samples.push(ms);
                }
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "[layout] ids={expected:?} calls=1 n={rounds} P50={:.1}ms P95={:.1}ms",
                samples[(rounds - 1) / 2], samples[(rounds * 95).div_ceil(100) - 1]
            );
        }
    }
}
