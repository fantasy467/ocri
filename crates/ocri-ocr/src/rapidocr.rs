//! RapidOCR（PP-OCRv5 mobile + 动态加载 ONNX Runtime）本地 OCR 服务。
//!
//! 引擎与模型来自用户在设置页下载的「RapidOCR 增强版」离线包；ONNX Runtime
//! 动态库无法在进程内卸载，因此空闲 40 秒后释放会话，删除离线包时标记为重启后清理。

use crate::OcrService;
use async_trait::async_trait;
use ocri_net::HttpClient;
use rapidocr_core::config::{InferenceOptions, PipelineConfig};
use rapidocr_core::model::{ModelCache, PPOCRV5_CH_MOBILE};
use rapidocr_core::{OcrRuntime, RapidOcr};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const IDLE_UNLOAD: Duration = Duration::from_secs(40);

struct LoadedRapid {
    ocr: RapidOcr,
    dir: PathBuf,
    last_used: Instant,
}

static CACHE: OnceLock<Mutex<Option<LoadedRapid>>> = OnceLock::new();
static HAS_LOADED: AtomicBool = AtomicBool::new(false);

fn cache() -> &'static Mutex<Option<LoadedRapid>> {
    CACHE.get_or_init(|| Mutex::new(None))
}

/// 由 UI 轮询循环调用：空闲超过 40 秒释放 ONNX 会话与工作内存（动态库句柄保留到进程结束）。
pub fn idle_tick() {
    if !HAS_LOADED.load(Ordering::Relaxed) {
        return;
    }
    // 绝不能用阻塞 lock()：识别期间后台线程正持有 CACHE 锁，本函数由 UI 轮询循环调用，
    // 阻塞等待会把 UI 线程冻结到整次 OCR 结束（窗口无法移动、无法重绘）。
    // 拿不到锁说明 OCR 正在运行，跳过本次空闲检查即可。
    if let Ok(mut guard) = cache().try_lock() {
        let should_drop = guard
            .as_ref()
            .map(|loaded| loaded.last_used.elapsed() >= IDLE_UNLOAD)
            .unwrap_or(true);
        if should_drop {
            *guard = None;
            HAS_LOADED.store(false, Ordering::Relaxed);
        }
    }
}

fn build_pipeline(dir: &Path) -> Result<RapidOcr, String> {
    let models = ModelCache::new(dir.join("models"));
    let config = models
        .config_for(&PPOCRV5_CH_MOBILE)
        .with_pipeline(PipelineConfig::without_cls())
        .with_inference_options(
            InferenceOptions::new()
                .with_intra_threads(2)
                .with_inter_threads(1)
                .with_parallel_execution(false)
                .with_cpu_mem_arena(false),
        );
    let runtime = OcrRuntime::load_from(dir.join("onnxruntime.dll"))
        .map_err(|e| format!("加载 ONNX Runtime 失败：{}", e))?;
    RapidOcr::new_with_runtime(config, &runtime)
        .map_err(|e| format!("加载 RapidOCR 模型失败：{}", e))
}

fn run_rapidocr_blocking(image: &[u8]) -> Result<String, String> {
    let dir = crate::packages::rapidocr_dir().ok_or_else(|| {
        "尚未安装 RapidOCR 增强包，请到「设置 → OCR 识别 → 离线 OCR 引擎包」下载".to_string()
    })?;
    let processed = crate::builtin::preprocess_ocr_png(image).unwrap_or_else(|_| image.to_vec());
    let rgb = image::load_from_memory_with_format(&processed, image::ImageFormat::Png)
        .map_err(|e| format!("解析截图失败：{}", e))?
        .to_rgb8();

    let mut guard = cache()
        .lock()
        .map_err(|_| "RapidOCR 引擎状态异常，请重试".to_string())?;
    let need_rebuild = guard
        .as_ref()
        .map(|loaded| loaded.dir != dir)
        .unwrap_or(true);
    if need_rebuild {
        *guard = None;
        HAS_LOADED.store(false, Ordering::Relaxed);
    }
    if guard.is_none() {
        let ocr = build_pipeline(&dir)?;
        *guard = Some(LoadedRapid {
            ocr,
            dir,
            last_used: Instant::now(),
        });
        HAS_LOADED.store(true, Ordering::Relaxed);
    }
    let loaded = guard.as_mut().expect("RapidOCR cache initialized");
    let output = loaded
        .ocr
        .run_image(&rgb)
        .map_err(|e| format!("RapidOCR 识别失败：{}", e))?;
    loaded.last_used = Instant::now();
    let text = output
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        Err("未识别到文字".to_string())
    } else {
        Ok(text)
    }
}

pub struct RapidOcrService;

#[async_trait]
impl OcrService for RapidOcrService {
    fn name(&self) -> &'static str {
        "rapidocr"
    }

    async fn recognize(
        &self,
        _client: &HttpClient,
        image: &[u8],
        _mime: &str,
        _lang: &str,
        _config: &Value,
    ) -> Result<String, String> {
        // 推理是 CPU 密集同步调用；调用方本来就在后台线程里执行 recognize。
        run_rapidocr_blocking(image)
    }
}

/// 供本地/CI 冒烟测试直接调用（不经过 trait）。
#[doc(hidden)]
pub fn smoke_recognize_png(image: &[u8]) -> Result<String, String> {
    run_rapidocr_blocking(image)
}

#[cfg(test)]
mod idle_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn idle_tick_does_not_block_while_recognition_holds_cache() {
        // 模拟后台识别正持有 CACHE 锁：UI 线程的 idle_tick 必须立即返回。
        let guard = cache().lock().unwrap();
        HAS_LOADED.store(true, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let started = Instant::now();
            idle_tick();
            let _ = tx.send(started.elapsed());
        });
        let elapsed = rx
            .recv_timeout(Duration::from_millis(250))
            .expect("idle_tick blocked on cache lock");
        worker.join().unwrap();
        assert!(elapsed < Duration::from_millis(250));
        drop(guard);
        HAS_LOADED.store(false, Ordering::Relaxed);
    }
}
