//! 可选离线 OCR 引擎包：清单、下载校验、解压安装与删除。
//!
//! 精简版不携带离线引擎，用户在「设置 → OCR 识别 → 离线 OCR 引擎包」按需下载；
//! 完整版安装器已把两个离线包预置到同一目录，无需再下载。
//! 包文件放在配置目录旁的 `ocr/` 下，全部经过 SHA-256 校验。

use ocri_net::HttpClient;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const TESSERACT_PACK_ID: &str = "tesseract";
pub const RAPIDOCR_PACK_ID: &str = "rapidocr";

#[derive(Clone, Copy, Debug)]
pub struct OcrPackSpec {
    pub id: &'static str,
    /// 对应的 OCR 服务 key（与 OCR_CHOICES / builtin_names 一致）。
    pub service: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub download_size: u64,
    pub install_size: u64,
    pub url: &'static str,
    pub sha256: &'static str,
    pub required_files: &'static [&'static str],
}

pub const OCR_PACKS: &[OcrPackSpec] = &[
    OcrPackSpec {
        id: TESSERACT_PACK_ID,
        service: "tesseract",
        name: "Tesseract 轻量版",
        description: "MSVC 精简引擎 + 简体中文/英文 fast 模型，体积小，适合离线基础识别。",
        download_size: 6_137_774,
        install_size: 15_079_243,
        url: "https://github.com/fantasy467/ocri/releases/download/ocr-packs-v1/ocri-ocr-tesseract-v1.zip",
        sha256: "ce646b6e32dfc5ad85fbe399ff9b187e7b4ed2e7351523244990e5cb3cd7d9e3",
        required_files: &[
            "tesseract.exe",
            "tesseract55.dll",
            "leptonica-1.87.0.dll",
            "tessdata/chi_sim.traineddata",
            "tessdata/eng.traineddata",
        ],
    },
    OcrPackSpec {
        id: RAPIDOCR_PACK_ID,
        service: "rapidocr",
        name: "RapidOCR 增强版",
        description: "PP-OCRv5 mobile + ONNX Runtime，中英混排、小字与多字体截图识别效果最好。",
        download_size: 22_028_027,
        install_size: 35_729_774,
        url: "https://github.com/fantasy467/ocri/releases/download/ocr-packs-v1/ocri-ocr-rapidocr-v1.zip",
        sha256: "2c67a80196275f80438ccc95249a395c82ac961c9206c0fbd3deb9c27427029c",
        required_files: &[
            "onnxruntime.dll",
            "models/ch_PP-OCRv5_det_mobile.onnx",
            "models/ch_PP-OCRv5_rec_mobile.onnx",
            "models/ppocrv5_dict.txt",
        ],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OcrPackState {
    NotInstalled,
    Installed,
    PendingDelete,
}

#[derive(Clone, Debug)]
pub enum OcrPackProgress {
    Downloading { received: u64, total: Option<u64> },
    Installing,
}

impl fmt::Display for OcrPackProgress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OcrPackProgress::Downloading { received, total } => match total {
                Some(total) if *total > 0 => {
                    write!(f, "下载中 {}%", (received * 100 / total).min(100))
                }
                _ => write!(f, "下载中 {}KB", received / 1024),
            },
            OcrPackProgress::Installing => write!(f, "校验并解压中…"),
        }
    }
}

pub fn pack_spec(id: &str) -> Option<&'static OcrPackSpec> {
    OCR_PACKS.iter().find(|spec| spec.id == id)
}

pub fn pack_for_service(service: &str) -> Option<&'static OcrPackSpec> {
    OCR_PACKS.iter().find(|spec| spec.service == service)
}

/// 可选引擎包根目录：默认位于 `%APPDATA%/Ocri/ocr`（或配置目录旁的 `ocr/`）。
pub fn ocr_root() -> PathBuf {
    if let Ok(dir) = std::env::var("OCRI_OCR_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    ocri_core::config::config_path()
        .parent()
        .map(|p| p.join("ocr"))
        .unwrap_or_else(|| PathBuf::from("ocri-ocr"))
}

pub fn pack_dir(spec: &OcrPackSpec) -> PathBuf {
    ocr_root().join(spec.id)
}

fn pending_delete_marker_at(root: &Path, spec: &OcrPackSpec) -> PathBuf {
    root.join(format!(".delete-{}", spec.id))
}

fn required_present_at(dir: &Path, spec: &OcrPackSpec) -> bool {
    spec.required_files
        .iter()
        .all(|rel| dir.join(rel).is_file())
}

pub fn pack_state(spec: &OcrPackSpec) -> OcrPackState {
    let root = ocr_root();
    if pending_delete_marker_at(&root, spec).is_file() {
        return OcrPackState::PendingDelete;
    }
    if required_present_at(&root.join(spec.id), spec) {
        OcrPackState::Installed
    } else {
        OcrPackState::NotInstalled
    }
}

pub fn pack_installed(spec: &OcrPackSpec) -> bool {
    pack_state(spec) == OcrPackState::Installed
}

pub fn pack_pending_delete(spec: &OcrPackSpec) -> bool {
    pack_state(spec) == OcrPackState::PendingDelete
}

pub fn tesseract_exe_path() -> Option<PathBuf> {
    let spec = pack_spec(TESSERACT_PACK_ID)?;
    if !pack_installed(spec) {
        return None;
    }
    Some(pack_dir(spec).join("tesseract.exe"))
}

pub fn rapidocr_dir() -> Option<PathBuf> {
    let spec = pack_spec(RAPIDOCR_PACK_ID)?;
    if !pack_installed(spec) {
        return None;
    }
    Some(pack_dir(spec))
}

fn temp_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

fn verify_sha256(bytes: &[u8], expected: &str) -> bool {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize()).eq_ignore_ascii_case(expected)
}

fn extract_zip_to_dir(bytes: &[u8], dest: &Path, required_files: &[&str]) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("离线包不是有效的 zip 压缩包：{}", e))?;
    std::fs::create_dir_all(dest).map_err(|e| format!("创建离线包目录失败：{}", e))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("读取离线包条目失败：{}", e))?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err("离线包包含不安全的路径，已拒绝安装".into());
        };
        if entry.is_dir() {
            std::fs::create_dir_all(dest.join(&rel))
                .map_err(|e| format!("创建离线包子目录失败：{}", e))?;
            continue;
        }
        let out_path = dest.join(&rel);
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建离线包子目录失败：{}", e))?;
        }
        let mut out = std::fs::File::create(&out_path)
            .map_err(|e| format!("写入离线包文件失败（{}）：{}", rel.display(), e))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("解压离线包文件失败（{}）：{}", rel.display(), e))?;
    }
    for rel in required_files {
        if !dest.join(rel).is_file() {
            return Err(format!("离线包缺少必要文件：{}", rel));
        }
    }
    Ok(())
}

/// 下载并安装指定离线包。`on_progress` 在后台线程中回调。
pub async fn install_pack<F>(
    client: &HttpClient,
    id: &str,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(OcrPackProgress),
{
    let spec = pack_spec(id).ok_or_else(|| "未知的离线 OCR 引擎包".to_string())?;
    let root = ocr_root();
    std::fs::create_dir_all(&root).map_err(|e| format!("创建 OCR 离线包目录失败：{}", e))?;
    if pending_delete_marker_at(&root, spec).is_file() {
        return Err("旧版引擎包将在重启 Ocri 后清理，请重启后再下载".into());
    }
    let bytes = client
        .get_bytes_with_progress(
            spec.url,
            Some(Duration::from_secs(600)),
            |received, total| {
                on_progress(OcrPackProgress::Downloading { received, total });
            },
        )
        .await
        .map_err(|e| format!("下载失败：{}", e))?;
    if !verify_sha256(&bytes, spec.sha256) {
        return Err("离线包 SHA-256 校验失败，文件可能不完整，请重试".into());
    }
    on_progress(OcrPackProgress::Installing);
    let staging = root.join(format!(".staging-{}-{}", spec.id, temp_token()));
    if let Err(e) = extract_zip_to_dir(&bytes, &staging, spec.required_files) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let target = root.join(spec.id);
    if target.exists() {
        if let Err(e) = std::fs::remove_dir_all(&target) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!(
                "替换旧版离线包失败（{}），请关闭正在使用它的任务后重试，或重启 Ocri 后再试",
                e
            ));
        }
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("安装离线包失败：{}", e));
    }
    let marker = pending_delete_marker_at(&root, spec);
    if marker.exists() {
        let _ = std::fs::remove_file(marker);
    }
    Ok(())
}

/// 删除离线包。返回 `Ok(true)` 表示已立即删除；`Ok(false)` 表示当前进程仍占用
/// ONNX Runtime DLL，已标记为重启后清理。
pub fn remove_pack(id: &str) -> Result<bool, String> {
    let spec = pack_spec(id).ok_or_else(|| "未知的离线 OCR 引擎包".to_string())?;
    let root = ocr_root();
    let marker = pending_delete_marker_at(&root, spec);
    let dir = root.join(spec.id);
    if !dir.exists() {
        if marker.exists() {
            let _ = std::fs::remove_file(&marker);
        }
        return Ok(true);
    }
    std::fs::create_dir_all(&root).map_err(|e| format!("写入离线包标记失败：{}", e))?;
    std::fs::write(&marker, b"pending-delete")
        .map_err(|e| format!("写入离线包删除标记失败：{}", e))?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {
            let _ = std::fs::remove_file(&marker);
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// 启动时清理上次标记删除的引擎包（包括后台常驻占用已释放的目录）和残留临时目录。
pub fn cleanup_pending_deletions() {
    let root = ocr_root();
    if !root.exists() {
        return;
    }
    for spec in OCR_PACKS {
        let marker = pending_delete_marker_at(&root, spec);
        if !marker.is_file() {
            continue;
        }
        let dir = root.join(spec.id);
        let _ = std::fs::remove_dir_all(&dir);
        if !dir.exists() {
            let _ = std::fs::remove_file(&marker);
        }
    }
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".staging-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// 供单元测试使用：在指定根目录检查包状态。
#[cfg(test)]
fn required_present_in_root(root: &Path, spec: &OcrPackSpec) -> bool {
    required_present_at(&root.join(spec.id), spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn manifest_has_both_packs_with_checksums() {
        let tess = pack_spec(TESSERACT_PACK_ID).unwrap();
        let rapid = pack_spec(RAPIDOCR_PACK_ID).unwrap();
        assert_eq!(pack_for_service("tesseract").unwrap().id, "tesseract");
        assert_eq!(pack_for_service("rapidocr").unwrap().id, "rapidocr");
        assert_eq!(tess.sha256.len(), 64);
        assert_eq!(rapid.sha256.len(), 64);
        assert!(tess.url.starts_with("https://"));
        assert!(rapid.url.starts_with("https://"));
    }

    #[test]
    fn zip_extract_rejects_missing_required_and_traversal() {
        let dir = std::env::temp_dir().join(format!("ocri-pack-test-{}", temp_token()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut bytes = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut bytes);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("models/a.txt", opts).unwrap();
            writer.write_all(b"hello").unwrap();
            writer.finish().unwrap();
        }
        let bytes = bytes.into_inner();
        let dest = dir.join("ok");
        extract_zip_to_dir(&bytes, &dest, &["models/a.txt"]).unwrap();
        assert_eq!(
            std::fs::read_to_string(dest.join("models/a.txt")).unwrap(),
            "hello"
        );
        assert!(extract_zip_to_dir(&bytes, &dir.join("missing"), &["models/b.txt"]).is_err());

        let mut bad = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut bad);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("../escape.txt", opts).unwrap();
            writer.write_all(b"bad").unwrap();
            writer.finish().unwrap();
        }
        let bad = bad.into_inner();
        assert!(extract_zip_to_dir(&bad, &dir.join("bad"), &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "需要 OCRI_TEST_PACK_ZIP 与 OCRI_TEST_PACK_ID 指向真实离线包"]
    fn extract_real_pack_zip_from_env() {
        let zip_path = std::env::var("OCRI_TEST_PACK_ZIP").expect("OCRI_TEST_PACK_ZIP");
        let pack_id = std::env::var("OCRI_TEST_PACK_ID").expect("OCRI_TEST_PACK_ID");
        let spec = pack_spec(&pack_id).unwrap();
        let bytes = std::fs::read(&zip_path).unwrap();
        let dest = std::env::temp_dir().join(format!("ocri-pack-real-{}", temp_token()));
        extract_zip_to_dir(&bytes, &dest, spec.required_files).unwrap();
        assert!(required_present_at(&dest, spec));
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[tokio::test]
    #[ignore = "需要外网下载 GitHub Release 离线包，设置 OCRI_TEST_HTTP_PACK_ID=tesseract|rapidocr"]
    async fn install_pack_via_http_from_env() {
        let pack_id = std::env::var("OCRI_TEST_HTTP_PACK_ID").expect("OCRI_TEST_HTTP_PACK_ID");
        let root = std::env::temp_dir().join(format!("ocri-pack-http-{}", temp_token()));
        std::env::set_var("OCRI_OCR_DIR", &root);
        let spec = pack_spec(&pack_id).unwrap();
        let client = HttpClient::new().expect("http client");
        let mut saw_download = false;
        let mut saw_install = false;
        install_pack(&client, &pack_id, |progress| match progress {
            OcrPackProgress::Downloading { .. } => saw_download = true,
            OcrPackProgress::Installing => saw_install = true,
        })
        .await
        .unwrap();
        assert!(saw_download && saw_install);
        assert_eq!(pack_state(spec), OcrPackState::Installed);
        assert!(remove_pack(&pack_id).unwrap());
        assert_eq!(pack_state(spec), OcrPackState::NotInstalled);
        cleanup_pending_deletions();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_required_file_detection() {
        let root = std::env::temp_dir().join(format!("ocri-pack-detect-{}", temp_token()));
        let spec = pack_spec(TESSERACT_PACK_ID).unwrap();
        assert!(!required_present_in_root(&root, spec));
        for rel in spec.required_files {
            let p = root.join(spec.id).join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        assert!(required_present_in_root(&root, spec));
        let _ = std::fs::remove_dir_all(&root);
    }
}
