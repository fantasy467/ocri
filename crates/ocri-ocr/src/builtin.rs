use crate::OcrService;
use async_trait::async_trait;
use base64::Engine;
use ocri_net::{HttpClient, NetError};
use serde_json::{json, Value};
use std::time::Duration;

fn s(config: &Value, key: &str, default: &str) -> String {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn b64(image: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(image)
}

fn lang2(lang: &str) -> &'static str {
    match lang {
        "zh_cn" | "zh-cn" | "zh" | "yue" => "zh",
        "zh_tw" | "zh-tw" | "zh_hk" => "zh-tw",
        "en" | "en_us" | "en_gb" => "en",
        "ja" => "ja",
        "ko" => "ko",
        "fr" => "fr",
        "de" => "de",
        "es" => "es",
        "ru" => "ru",
        "pt" | "pt_br" | "pt_pt" => "pt",
        "it" => "it",
        _ => "auto",
    }
}

async fn post_raw(
    client: &HttpClient,
    url: &str,
    headers: &[(&str, String)],
    body: reqwest::Body,
    timeout: u64,
) -> Result<ocri_net::HttpResponse, NetError> {
    client
        .send(
            reqwest::Method::POST,
            url,
            headers,
            &[],
            Some(body),
            Some(Duration::from_secs(timeout)),
        )
        .await
}

pub fn make(name: &str) -> Option<Box<dyn OcrService>> {
    match name {
        "system" => Some(Box::new(SystemOcr)),
        "tesseract" => Some(Box::new(TesseractOcr)),
        "rapidocr" => Some(Box::new(crate::rapidocr::RapidOcrService)),
        "ocr_space" => Some(Box::new(OcrSpace)),
        "baidu" => Some(Box::new(BaiduOcr { accurate: false })),
        "baidu_accurate" => Some(Box::new(BaiduOcr { accurate: true })),
        "azure_vision" => Some(Box::new(AzureVision)),
        "google_vision" => Some(Box::new(GoogleVision)),
        "tencent_accurate" => Some(Box::new(TencentAccurateOcr)),
        "custom_openai_vision" => Some(Box::new(CustomOpenAiVision)),
        "custom_http_ocr" => Some(Box::new(CustomHttpOcr)),
        _ => None,
    }
}

// ---------------- Windows 系统 OCR ----------------
pub struct SystemOcr;

#[async_trait]
impl OcrService for SystemOcr {
    fn name(&self) -> &'static str {
        "system"
    }
    async fn recognize(
        &self,
        _client: &HttpClient,
        image: &[u8],
        _mime: &str,
        lang: &str,
        _config: &Value,
    ) -> Result<String, String> {
        system_ocr(image, lang)
    }
}

pub(crate) fn preprocess_ocr_png(image: &[u8]) -> Result<Vec<u8>, String> {
    use image::{ImageFormat, Rgba, RgbaImage};
    let img = image::load_from_memory_with_format(image, ImageFormat::Png)
        .map_err(|e| format!("选区图片解码失败：{}", e))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let (w, h) = (w.max(1), h.max(1));
    // Windows OCR 对 40 像素以下的小图/小字容易直接返回空；小选区先放大再补白边。
    // 同时 OcrEngine.MaxImageDimension 为 2600，大选区先等比缩到 2200 以内避免超限失败。
    let scale = if w > 2200 || h > 2200 {
        (2200.0 / w.max(h) as f32).min(1.0)
    } else if w < 900 || h < 240 {
        (900.0 / w as f32).max(240.0 / h as f32).clamp(1.0, 4.0)
    } else {
        1.0
    };
    let (nw, nh) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    let resized = if scale > 1.001 {
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Lanczos3)
    } else {
        rgba
    };
    let pad = 28u32;
    let mut canvas = RgbaImage::from_pixel(nw + pad * 2, nh + pad * 2, Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut canvas, &resized, pad as i64, pad as i64);
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    image::DynamicImage::ImageRgba8(canvas)
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|e| format!("选区图片编码失败：{}", e))?;
    Ok(out)
}

#[cfg(target_os = "windows")]
fn system_ocr(image: &[u8], lang: &str) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};

    let processed = preprocess_ocr_png(image)?;
    let path = std::env::temp_dir().join(format!("ocri-ocr-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&path, &processed).map_err(|e| format!("写入临时图片失败：{}", e))?;
    let result = (|| -> Result<String, String> {
        let path_w = HSTRING::from(path.to_string_lossy().as_ref());
        let file = StorageFile::GetFileFromPathAsync(&path_w)
            .map_err(|e| format!("打开临时图片失败：{}", e))?
            .get()
            .map_err(|e| format!("读取临时图片失败：{}", e))?;
        let stream = file
            .OpenAsync(FileAccessMode::Read)
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;
        let decoder = BitmapDecoder::CreateWithIdAsync(
            BitmapDecoder::PngDecoderId().map_err(|e| e.to_string())?,
            &stream,
        )
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
        let bitmap = decoder
            .GetSoftwareBitmapAsync()
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;
        let recognize = |engine: &OcrEngine| -> Option<String> {
            let r = engine.RecognizeAsync(&bitmap).ok()?.get().ok()?;
            let text = r.Text().ok()?.to_string_lossy();
            Some(text)
        };
        fn consider(best: &mut String, text: Option<String>) {
            if let Some(t) = text {
                let new_score = t.chars().filter(|c| !c.is_whitespace()).count();
                let old_score = best.chars().filter(|c| !c.is_whitespace()).count();
                if new_score > old_score {
                    *best = t;
                }
            }
        }
        let mut best = String::new();

        let wlang = match lang2(lang) {
            "zh" => "zh-Hans-CN",
            "zh-tw" => "zh-Hant-TW",
            "en" => "en-US",
            "ja" => "ja-JP",
            "ko" => "ko-KR",
            "fr" => "fr-FR",
            "de" => "de-DE",
            "es" => "es-ES",
            "ru" => "ru-RU",
            "pt" => "pt-BR",
            "it" => "it-IT",
            _ => "auto",
        };
        let mut init_error: Option<String> = None;
        let want_specific = wlang != "auto";
        if want_specific {
            match Language::CreateLanguage(&HSTRING::from(wlang))
                .map_err(|e| format!("OCR 语言无效：{}", e))
                .and_then(|l| {
                    OcrEngine::TryCreateFromLanguage(&l)
                        .map_err(|e| format!("Windows OCR 语言包不可用（{}）：{}", wlang, e))
                }) {
                Ok(engine) => consider(&mut best, recognize(&engine)),
                Err(e) => init_error = Some(e),
            }
        }
        // auto 或指定语言包未命中/结果为空时：尝试用户配置语言与系统已安装的全部 OCR 语言，取识别字数最多者。
        if !want_specific || best.trim().is_empty() {
            if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
                consider(&mut best, recognize(&engine));
            } else if init_error.is_none() {
                init_error = Some("无法从用户配置语言创建 Windows OCR（请安装 OCR 语言包）".into());
            }
            if let Ok(languages) = OcrEngine::AvailableRecognizerLanguages() {
                let count = languages.Size().unwrap_or(0);
                for i in 0..count {
                    if let Ok(lang) = languages.GetAt(i) {
                        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                            consider(&mut best, recognize(&engine));
                        }
                    }
                }
            }
        }
        if best.trim().is_empty() {
            return Err(match init_error {
                Some(e) => format!(
                    "Windows 系统 OCR 不可用：{}；如语言包缺失请在「设置 → 时间和语言 → 语言和区域」添加对应语言的 OCR 功能",
                    e
                ),
                None => "OCR 未识别到文字（已自动放大选区；请尽量框住完整文字行并确认系统已安装对应 OCR 语言包）"
                    .into(),
            });
        }
        Ok(best)
    })();
    let _ = std::fs::remove_file(&path);
    result
}

#[cfg(not(target_os = "windows"))]
fn system_ocr(_image: &[u8], _lang: &str) -> Result<String, String> {
    Err("Windows 系统 OCR 仅支持 Windows；其他平台请使用 Tesseract 或在线 OCR".into())
}

// ---------------- Tesseract 本地 OCR ----------------
pub struct TesseractOcr;

#[async_trait]
impl OcrService for TesseractOcr {
    fn name(&self) -> &'static str {
        "tesseract"
    }
    async fn recognize(
        &self,
        _client: &HttpClient,
        image: &[u8],
        _mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let path = std::env::temp_dir().join(format!("ocri-tess-{}.png", uuid::Uuid::new_v4()));
        // Tesseract 对小字号/小选区同样不友好：复用放大补白预处理后再识别。
        let processed = preprocess_ocr_png(image).unwrap_or_else(|_| image.to_vec());
        std::fs::write(&path, &processed).map_err(|e| format!("写入临时图片失败：{}", e))?;
        // 兼容旧版便携目录与自定义 OCRI_TESSERACT_EXE，也支持用户自行安装并加入 PATH 的 Tesseract。
        let mut tesseract_program = std::path::PathBuf::from("tesseract");
        let mut tessdata_dir: Option<std::path::PathBuf> = None;
        let mut downloaded_pack = false;
        if let Ok(env_exe) = std::env::var("OCRI_TESSERACT_EXE") {
            if !env_exe.trim().is_empty() {
                let p = std::path::PathBuf::from(env_exe);
                let td = p
                    .parent()
                    .map(|d| d.join("tessdata"))
                    .filter(|d| d.exists());
                tesseract_program = p;
                tessdata_dir = td;
            }
        } else if let Some(pack_exe) = crate::packages::tesseract_exe_path() {
            // 优先使用用户在设置页下载的 Tesseract 轻量离线包。
            let td = pack_exe
                .parent()
                .map(|d| d.join("tessdata"))
                .filter(|d| d.exists());
            tesseract_program = pack_exe;
            tessdata_dir = td;
            downloaded_pack = true;
        } else if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for rel in ["tesseract/tesseract.exe", "tesseract-ocr/tesseract.exe"] {
                    let cand = dir.join(rel);
                    if cand.exists() {
                        let td = cand
                            .parent()
                            .map(|d| d.join("tessdata"))
                            .filter(|d| d.exists());
                        tesseract_program = cand;
                        tessdata_dir = td;
                        break;
                    }
                }
            }
        }
        let mapped = match lang2(lang) {
            "zh" => "chi_sim+eng",
            "zh-tw" => "chi_tra+eng",
            "en" => "eng",
            "ja" => "jpn+eng",
            "ko" => "kor+eng",
            "fr" => "fra+eng",
            "de" => "deu+eng",
            "es" => "spa+eng",
            "ru" => "rus+eng",
            _ => "chi_sim+eng",
        };
        let explicit_language = config
            .get("language")
            .and_then(|v| v.as_str())
            .map(|x| !x.trim().is_empty())
            .unwrap_or(false);
        // 轻量离线包只带 chi_sim 与 eng；未手动指定语言时避免请求缺失的模型。
        let custom = if downloaded_pack && !explicit_language {
            if lang2(lang) == "en" {
                "eng".to_string()
            } else {
                "chi_sim+eng".to_string()
            }
        } else {
            s(config, "language", mapped)
        };
        let run_psm = |psm: &str| -> std::io::Result<std::process::Output> {
            let mut cmd = std::process::Command::new(&tesseract_program);
            if let Some(td) = &tessdata_dir {
                cmd.env("TESSDATA_PREFIX", td);
                cmd.arg("--tessdata-dir").arg(td);
            }
            cmd.arg(&path)
                .arg("stdout")
                .arg("-l")
                .arg(&custom)
                .arg("--psm")
                .arg(psm);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            cmd.output()
        };
        let mut text_out: Option<String> = None;
        let mut last_err: Option<String> = None;
        match run_psm("6") {
            Ok(o) if o.status.success() => {
                let t = String::from_utf8_lossy(&o.stdout).to_string();
                if !t.trim().is_empty() {
                    text_out = Some(t);
                }
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).to_string();
                last_err = Some(format!(
                    "Tesseract 识别失败：{}（请确认内置 tessdata 语言包完整，或改用系统 OCR / OCR.space）",
                    err.trim()
                ));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Err(format!(
                    "未找到 Tesseract（{}）。可在「设置 → OCR 识别 → 离线 OCR 引擎包」下载 Tesseract 轻量版，或改用 Windows 系统 OCR、自行安装 Tesseract 并加入 PATH",
                    e
                ));
            }
        }
        // 小选区多为单行文字：psm 6 没识别出内容时再用 psm 7 单行模式重试一次。
        if text_out.is_none() && last_err.is_none() {
            match run_psm("7") {
                Ok(o) if o.status.success() => {
                    let t = String::from_utf8_lossy(&o.stdout).to_string();
                    if !t.trim().is_empty() {
                        text_out = Some(t);
                    }
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).to_string();
                    last_err = Some(format!("Tesseract 识别失败：{}", err.trim()));
                }
                Err(e) => last_err = Some(format!("运行 Tesseract 失败：{}", e)),
            }
        }
        let _ = std::fs::remove_file(&path);
        if let Some(t) = text_out {
            Ok(t)
        } else if let Some(err) = last_err {
            Err(err)
        } else {
            Err("Tesseract 未识别到文字（已自动放大选区；请框住完整文字行或换用系统 OCR / OCR.space）".into())
        }
    }
}

// ---------------- OCR.space ----------------
pub struct OcrSpace;

#[async_trait]
impl OcrService for OcrSpace {
    fn name(&self) -> &'static str {
        "ocr_space"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let key = s(config, "apiKey", "");
        if key.is_empty() {
            return Err(
                "请先填写 OCR.space API Key（可在 https://ocr.space/ocrapi/freekey 免费领取）"
                    .into(),
            );
        }
        let lang_code = match lang2(lang) {
            "zh" => "chs",
            "zh-tw" => "cht",
            "en" => "eng",
            "ja" => "jpn",
            "ko" => "kor",
            "fr" => "fre",
            "de" => "ger",
            "es" => "spa",
            "ru" => "rus",
            _ => "chs",
        };
        let lang_code = s(config, "language", lang_code);
        let endpoint = s(config, "endpoint", "https://api.ocr.space/parse/image");
        let data_uri = format!("data:{};base64,{}", mime, b64(image));
        let form = format!(
            "apikey={}&language={}&isOverlayRequired=false&scale=true&OCREngine=2&base64Image={}",
            urlencoding::encode(&key),
            urlencoding::encode(&lang_code),
            urlencoding::encode(&data_uri)
        );
        let resp = post_raw(
            client,
            &endpoint,
            &[(
                "content-type",
                "application/x-www-form-urlencoded".to_string(),
            )],
            reqwest::Body::from(form),
            45,
        )
        .await
        .map_err(|e| e.friendly("OCR.space"))?;
        let val: Value = serde_json::from_str(&resp.text).map_err(|_| {
            if resp.status.is_success() {
                "OCR.space 返回内容无法解析".to_string()
            } else {
                format!("OCR.space 请求失败（HTTP {}）", resp.status.as_u16())
            }
        })?;
        if val.get("IsErroredOnProcessing").and_then(|v| v.as_bool()) == Some(true) {
            let msg = val
                .get("ErrorMessage")
                .map(|m| m.to_string())
                .unwrap_or_else(|| "OCR.space 处理失败".into());
            return Err(format!("OCR.space：{}", msg));
        }
        if let Some(text) = val
            .pointer("/ParsedResults/0/ParsedText")
            .and_then(|v| v.as_str())
        {
            return Ok(text.to_string());
        }
        Err(format!(
            "OCR.space 返回异常：{}",
            val.to_string().chars().take(180).collect::<String>()
        ))
    }
}

// ---------------- 百度 OCR ----------------
pub struct BaiduOcr {
    accurate: bool,
}

#[async_trait]
impl OcrService for BaiduOcr {
    fn name(&self) -> &'static str {
        if self.accurate {
            "baidu_accurate"
        } else {
            "baidu"
        }
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        _mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let client_id = s(config, "client_id", "");
        let client_secret = s(config, "client_secret", "");
        if client_id.is_empty() || client_secret.is_empty() {
            return Err(
                "请先填写百度 OCR 的 API Key（client_id）和 Secret Key（client_secret）".into(),
            );
        }
        let token_url = format!(
            "https://aip.baidubce.com/oauth/2.0/token?grant_type=client_credentials&client_id={}&client_secret={}",
            urlencoding::encode(&client_id),
            urlencoding::encode(&client_secret)
        );
        let token_resp = client
            .send(
                reqwest::Method::POST,
                &token_url,
                &[("accept", "application/json".into())],
                &[],
                None,
                Some(Duration::from_secs(20)),
            )
            .await
            .map_err(|e| e.friendly("百度 OCR"))?;
        let token_val: Value = token_resp
            .json()
            .map_err(|e| e.friendly("百度 OCR 获取 token"))?;
        let token = token_val
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                format!(
                    "百度 OCR 获取 access_token 失败：{}",
                    token_val.to_string().chars().take(160).collect::<String>()
                )
            })?;
        let lang_type = match lang2(lang) {
            "zh" | "auto" => "CHN_ENG",
            "zh-tw" => "CHT_ENG",
            "en" => "ENG",
            "ja" => "JAP",
            "ko" => "KOR",
            "fr" => "FRE",
            "de" => "GER",
            "es" => "SPA",
            "ru" => "RUS",
            "pt" => "POR",
            "it" => "ITA",
            _ => "CHN_ENG",
        };
        let lang_type = s(config, "language_type", lang_type);
        let endpoint = if self.accurate {
            "https://aip.baidubce.com/rest/2.0/ocr/v1/accurate_basic"
        } else {
            "https://aip.baidubce.com/rest/2.0/ocr/v1/general_basic"
        };
        let form = format!(
            "image={}&language_type={}&detect_direction=false",
            urlencoding::encode(&b64(image)),
            urlencoding::encode(&lang_type)
        );
        let url = format!("{}?access_token={}", endpoint, urlencoding::encode(token));
        let resp = post_raw(
            client,
            &url,
            &[(
                "content-type",
                "application/x-www-form-urlencoded".to_string(),
            )],
            reqwest::Body::from(form),
            45,
        )
        .await
        .map_err(|e| e.friendly("百度 OCR"))?;
        let val: Value = serde_json::from_str(&resp.text)
            .map_err(|_| format!("百度 OCR 返回异常（HTTP {}）", resp.status.as_u16()))?;
        if let Some(arr) = val.get("words_result").and_then(|v| v.as_array()) {
            let text = arr
                .iter()
                .filter_map(|x| x.get("words").and_then(|w| w.as_str()))
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(text);
        }
        let msg = val
            .get("error_msg")
            .and_then(|v| v.as_str())
            .unwrap_or("请检查 API Key 与免费额度");
        Err(format!(
            "百度 OCR 失败：{}（{}）",
            msg,
            val.to_string().chars().take(120).collect::<String>()
        ))
    }
}

// ---------------- Azure AI Vision Read ----------------
pub struct AzureVision;

#[async_trait]
impl OcrService for AzureVision {
    fn name(&self) -> &'static str {
        "azure_vision"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let endpoint = s(config, "endpoint", "").trim_end_matches('/').to_string();
        let key = s(config, "apiKey", "");
        if endpoint.is_empty() || key.is_empty() {
            return Err("请先填写 Azure AI Vision 的 Endpoint 和 API Key（可在 https://portal.azure.com/ 创建 Computer Vision 资源，F0 免费层每月 5000 次）".into());
        }
        let lang_q = match lang2(lang) {
            "zh" => "zh-Hans",
            "zh-tw" => "zh-Hant",
            "en" => "en",
            "ja" => "ja",
            "ko" => "ko",
            "fr" => "fr",
            "de" => "de",
            "es" => "es",
            "ru" => "ru",
            "pt" => "pt",
            "it" => "it",
            _ => "zh-Hans",
        };
        let mut url = format!(
            "{}/computervision/imageanalysis:analyze?api-version=2024-02-01&features=read",
            endpoint
        );
        if lang_q != "auto" {
            url.push_str(&format!("&language={}", urlencoding::encode(lang_q)));
        }
        let resp = post_raw(
            client,
            &url,
            &[
                ("content-type", mime.to_string()),
                ("ocp-apim-subscription-key", key),
            ],
            reqwest::Body::from(image.to_vec()),
            45,
        )
        .await
        .map_err(|e| e.friendly("Azure Vision"))?;
        if !resp.status.is_success() {
            return Err(format!(
                "Azure AI Vision 请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                resp.text.chars().take(180).collect::<String>()
            ));
        }
        let val: Value = serde_json::from_str(&resp.text)
            .map_err(|_| "Azure AI Vision 返回无法解析".to_string())?;
        if let Some(text) = val.pointer("/readResult/content").and_then(|v| v.as_str()) {
            return Ok(text.to_string());
        }
        Err(format!(
            "Azure AI Vision 返回异常：{}",
            val.to_string().chars().take(180).collect::<String>()
        ))
    }
}

// ---------------- Google Cloud Vision ----------------
pub struct GoogleVision;

#[async_trait]
impl OcrService for GoogleVision {
    fn name(&self) -> &'static str {
        "google_vision"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        _mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let key = s(config, "apiKey", "");
        if key.is_empty() {
            return Err("请先填写 Google Cloud Vision API Key（需在 Google Cloud 开启结算并启用 Vision API，前 1000 单元/月免费）".into());
        }
        let mut req_item = json!({
            "image": { "content": b64(image) },
            "features": [{ "type": "DOCUMENT_TEXT_DETECTION" }]
        });
        let hint = match lang2(lang) {
            "zh" => "zh-Hans",
            "zh-tw" => "zh-Hant",
            "en" => "en",
            "ja" => "ja",
            "ko" => "ko",
            "fr" => "fr",
            "de" => "de",
            "es" => "es",
            "ru" => "ru",
            "pt" => "pt",
            "it" => "it",
            _ => "",
        };
        if !hint.is_empty() {
            req_item["imageContext"] = json!({ "languageHints": [hint] });
        }
        let body = json!({ "requests": [req_item] });
        let url = format!(
            "https://vision.googleapis.com/v1/images:annotate?key={}",
            urlencoding::encode(&key)
        );
        let resp = post_raw(
            client,
            &url,
            &[("content-type", "application/json".to_string())],
            reqwest::Body::from(body.to_string()),
            45,
        )
        .await
        .map_err(|e| e.friendly("Google Vision"))?;
        let val: Value = serde_json::from_str(&resp.text)
            .map_err(|_| format!("Google Vision 返回异常（HTTP {}）", resp.status.as_u16()))?;
        if let Some(text) = val
            .pointer("/responses/0/fullTextAnnotation/text")
            .and_then(|v| v.as_str())
        {
            return Ok(text.to_string());
        }
        if let Some(err) = val.pointer("/error/message").and_then(|v| v.as_str()) {
            return Err(format!("Google Vision：{}", err));
        }
        Err(format!(
            "Google Vision 返回异常：{}",
            val.to_string().chars().take(180).collect::<String>()
        ))
    }
}

// ---------------- 腾讯云 OCR 高精度版（TC3-HMAC-SHA256） ----------------
pub struct TencentAccurateOcr;

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).expect("hmac key");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// 构造腾讯云 TC3-HMAC-SHA256 Authorization 头；独立函数便于单元测试。
pub(crate) fn tc3_authorization(
    secret_id: &str,
    secret_key: &str,
    host: &str,
    service: &str,
    payload: &str,
    timestamp: i64,
) -> String {
    use sha2::{Digest, Sha256};
    let date = chrono::DateTime::from_timestamp(timestamp, 0)
        .unwrap_or_else(chrono::Utc::now)
        .format("%Y-%m-%d")
        .to_string();
    let sha256_hex = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
    let content_type = "application/json; charset=utf-8";
    let canonical_headers = format!("content-type:{}\nhost:{}\n", content_type, host);
    let signed_headers = "content-type;host";
    let canonical_request = format!(
        "POST\n/\n\n{}\n{}\n{}",
        canonical_headers,
        signed_headers,
        sha256_hex(payload.as_bytes())
    );
    let credential_scope = format!("{}/{}/tc3_request", date, service);
    let string_to_sign = format!(
        "TC3-HMAC-SHA256\n{}\n{}\n{}",
        timestamp,
        credential_scope,
        sha256_hex(canonical_request.as_bytes())
    );
    let secret_date = hmac_sha256(format!("TC3{}", secret_key).as_bytes(), date.as_bytes());
    let secret_service = hmac_sha256(&secret_date, service.as_bytes());
    let secret_signing = hmac_sha256(&secret_service, b"tc3_request");
    let signature = hex::encode(hmac_sha256(&secret_signing, string_to_sign.as_bytes()));
    format!(
        "TC3-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
        secret_id, credential_scope, signed_headers, signature
    )
}

#[async_trait]
impl OcrService for TencentAccurateOcr {
    fn name(&self) -> &'static str {
        "tencent_accurate"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        _mime: &str,
        _lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let secret_id = s(config, "secret_id", "");
        let secret_key = s(config, "secret_key", "");
        if secret_id.is_empty() || secret_key.is_empty() {
            return Err(
                "请填写腾讯云 OCR 的 SecretId 和 SecretKey（在腾讯云访问管理创建密钥）".into(),
            );
        }
        let region = s(config, "region", "ap-guangzhou");
        let host = "ocr.tencentcloudapi.com";
        let service = "ocr";
        let action = "GeneralAccurateOCR";
        let version = "2018-11-19";
        let payload = json!({ "ImageBase64": b64(image) }).to_string();
        let timestamp = chrono::Utc::now().timestamp();
        let auth = tc3_authorization(&secret_id, &secret_key, host, service, &payload, timestamp);
        let headers: Vec<(&str, String)> = vec![
            ("content-type", "application/json; charset=utf-8".into()),
            ("host", host.into()),
            ("authorization", auth),
            ("x-tc-action", action.into()),
            ("x-tc-timestamp", timestamp.to_string()),
            ("x-tc-version", version.into()),
            ("x-tc-region", region),
        ];
        let resp = client
            .send(
                reqwest::Method::POST,
                &format!("https://{}", host),
                &headers,
                &[],
                Some(reqwest::Body::from(payload)),
                Some(Duration::from_secs(60)),
            )
            .await
            .map_err(|e| e.friendly("腾讯云 OCR"))?;
        let val: Value = serde_json::from_str(&resp.text)
            .map_err(|_| format!("腾讯云 OCR 返回异常（HTTP {}）", resp.status.as_u16()))?;
        if !resp.status.is_success() {
            return Err(format!(
                "腾讯云 OCR 请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                val.to_string().chars().take(160).collect::<String>()
            ));
        }
        if let Some(err) = val.pointer("/Response/Error") {
            let code = err.get("Code").and_then(|v| v.as_str()).unwrap_or("");
            let msg = err
                .get("Message")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误");
            let hint = if code.contains("AuthFailure") || code.contains("Unauthorized") {
                "（请检查 SecretId/SecretKey 以及是否已开通文字识别服务）"
            } else {
                ""
            };
            return Err(format!("腾讯云 OCR：{}（{}）{}", msg, code, hint));
        }
        let text = val
            .pointer("/Response/TextDetections")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.get("DetectedText").and_then(|t| t.as_str()))
                    .map(|t| t.trim())
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if text.trim().is_empty() {
            return Err("腾讯云 OCR 未识别到文字".into());
        }
        Ok(text)
    }
}

// ---------------- 自定义 OpenAI 兼容视觉 OCR ----------------
pub struct CustomOpenAiVision;

#[async_trait]
impl OcrService for CustomOpenAiVision {
    fn name(&self) -> &'static str {
        "custom_openai_vision"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let base = s(config, "baseUrl", "https://api.openai.com/v1");
        let key = s(config, "apiKey", "");
        let model = s(config, "model", "");
        if key.is_empty() || model.is_empty() {
            return Err("请填写自定义视觉 OCR 的 Base URL、API Key 和模型名".into());
        }
        let url = if base.ends_with("/chat/completions") {
            base
        } else {
            format!("{}/chat/completions", base.trim_end_matches('/'))
        };
        let prompt = s(
            config,
            "prompt",
            "请识别图片中的全部文字，按原始阅读顺序输出纯文本，不要添加解释、标题或 Markdown 代码块。",
        );
        let lang_hint = match lang2(lang) {
            "auto" => "",
            x => x,
        };
        let system_prompt = if lang_hint.is_empty() {
            prompt
        } else {
            format!("{}\n识别语言优先：{}", prompt, lang_hint)
        };
        let body = json!({
            "model": model,
            "temperature": 0,
            "stream": false,
            "messages": [
                { "role": "system", "content": system_prompt },
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "请识别这张图片里的文字。" },
                        { "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", mime, b64(image)) } }
                    ]
                }
            ]
        });
        let resp = post_raw(
            client,
            &url,
            &[
                ("content-type", "application/json".to_string()),
                ("authorization", format!("Bearer {}", key)),
            ],
            reqwest::Body::from(body.to_string()),
            90,
        )
        .await
        .map_err(|e| e.friendly("自定义视觉 OCR"))?;
        let val: Value = serde_json::from_str(&resp.text)
            .map_err(|_| format!("视觉 OCR 返回异常（HTTP {}）", resp.status.as_u16()))?;
        if !resp.status.is_success() {
            let msg = val
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .map(|x| x.to_string())
                .unwrap_or_else(|| val.to_string().chars().take(160).collect());
            return Err(format!(
                "视觉 OCR 请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                msg
            ));
        }
        let content = val.pointer("/choices/0/message/content");
        let text = match content {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        };
        if text.trim().is_empty() {
            return Err("视觉 OCR 未返回文字内容".into());
        }
        Ok(text)
    }
}

// ---------------- 自定义 HTTP OCR ----------------
pub struct CustomHttpOcr;

fn json_path<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = val;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        if let Ok(idx) = part.parse::<usize>() {
            cur = cur.get(idx)?;
        } else {
            cur = cur.get(part)?;
        }
    }
    Some(cur)
}

#[async_trait]
impl OcrService for CustomHttpOcr {
    fn name(&self) -> &'static str {
        "custom_http_ocr"
    }
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String> {
        let url = s(config, "url", "");
        if url.is_empty() {
            return Err("请填写自定义 HTTP OCR 的接口地址".into());
        }
        let api_key = s(config, "apiKey", "");
        let raw_b64 = b64(image);
        let data_uri = format!("data:{};base64,{}", mime, raw_b64);
        let template = s(
            config,
            "bodyTemplate",
            "{\"image\":\"{{image_base64}}\",\"language\":\"{{language}}\"}",
        );
        let body_text = template
            .replace("{{image_base64}}", &data_uri)
            .replace("{{image_base64_raw}}", &raw_b64)
            .replace("{{api_key}}", &api_key)
            .replace("{{language}}", lang);
        let method = s(config, "method", "POST").to_uppercase();
        let method =
            reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::POST);
        let mut headers: Vec<(String, String)> =
            vec![("content-type".into(), "application/json".into())];
        if !api_key.is_empty() && !template.contains("{{api_key}}") {
            headers.push(("authorization".into(), format!("Bearer {}", api_key)));
        }
        if let Some(h) = config.get("headers") {
            match h {
                Value::Object(map) => {
                    for (k, v) in map {
                        if let Some(vs) = v.as_str() {
                            headers.push((k.clone(), vs.to_string()));
                        }
                    }
                }
                Value::String(raw) => {
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
                        for (k, v) in map {
                            if let Some(vs) = v.as_str() {
                                headers.push((k, vs.to_string()));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let hdr: Vec<(&str, String)> = headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let resp = client
            .send(
                method,
                &url,
                &hdr,
                &[],
                Some(reqwest::Body::from(body_text)),
                Some(Duration::from_secs(60)),
            )
            .await
            .map_err(|e| e.friendly("自定义 OCR"))?;
        if !resp.status.is_success() {
            return Err(format!(
                "自定义 OCR 请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                resp.text.chars().take(180).collect::<String>()
            ));
        }
        let text_path = s(config, "textPath", "");
        if !text_path.is_empty() {
            if let Ok(val) = serde_json::from_str::<Value>(&resp.text) {
                if let Some(v) = json_path(&val, &text_path) {
                    return match v {
                        Value::String(t) => Ok(t.clone()),
                        Value::Array(arr) => Ok(arr
                            .iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect::<Vec<_>>()
                            .join("\n")),
                        other => Ok(other.to_string()),
                    };
                }
            }
            return Err(format!("自定义 OCR 响应中找不到路径 {} 的文本", text_path));
        }
        Ok(resp.text)
    }
}

#[cfg(test)]
mod tc3_tests {
    use super::tc3_authorization;

    #[test]
    fn tc3_authorization_is_deterministic_and_scoped() {
        let auth = tc3_authorization(
            "AKIDEXAMPLE",
            "SECRETEXAMPLE",
            "ocr.tencentcloudapi.com",
            "ocr",
            "{\"ImageBase64\":\"AAAA\"}",
            1_700_000_000,
        );
        assert!(auth.starts_with(
            "TC3-HMAC-SHA256 Credential=AKIDEXAMPLE/2023-11-14/ocr/tc3_request, SignedHeaders=content-type;host, Signature="
        ));
        let sig = auth.rsplit("Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        let auth2 = tc3_authorization(
            "AKIDEXAMPLE",
            "SECRETEXAMPLE",
            "ocr.tencentcloudapi.com",
            "ocr",
            "{\"ImageBase64\":\"AAAA\"}",
            1_700_000_000,
        );
        assert_eq!(auth, auth2);
        let auth3 = tc3_authorization(
            "AKIDEXAMPLE",
            "SECRETEXAMPLE",
            "ocr.tencentcloudapi.com",
            "ocr",
            "{\"ImageBase64\":\"BBBB\"}",
            1_700_000_000,
        );
        assert_ne!(auth, auth3);
    }
}
