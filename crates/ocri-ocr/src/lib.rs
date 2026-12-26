use async_trait::async_trait;
use ocri_net::HttpClient;
use serde_json::Value;

pub mod builtin;
pub mod packages;
pub mod rapidocr;

#[async_trait]
pub trait OcrService: Send + Sync {
    fn name(&self) -> &'static str;
    async fn recognize(
        &self,
        client: &HttpClient,
        image: &[u8],
        mime: &str,
        lang: &str,
        config: &Value,
    ) -> Result<String, String>;
}

pub fn builtin_names() -> &'static [&'static str] {
    &[
        "system",
        "tesseract",
        "rapidocr",
        "ocr_space",
        "baidu",
        "baidu_accurate",
        "azure_vision",
        "google_vision",
        "tencent_accurate",
        "custom_openai_vision",
        "custom_http_ocr",
    ]
}

pub fn get_builtin(name: &str) -> Option<Box<dyn OcrService>> {
    builtin::make(name)
}

pub async fn recognize_instance(
    client: &HttpClient,
    instance_key: &str,
    image: &[u8],
    mime: &str,
    lang: &str,
    config: &Value,
) -> Result<String, String> {
    let name = ocri_core::config::service_name(instance_key);
    let svc = get_builtin(name).ok_or_else(|| format!("OCR 服务暂未实现：{}", name))?;
    let text = svc.recognize(client, image, mime, lang, config).await?;
    let cleaned = text.trim().to_string();
    if cleaned.is_empty() {
        Err("OCR 未识别到文字".into())
    } else {
        Ok(cleaned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};

    #[test]
    fn config_defaults_to_system_ocr_and_names() {
        let c = ocri_core::Config::load_from(
            std::env::temp_dir().join(format!("ocri-ocr-none-{}.json", std::process::id())),
        );
        assert_eq!(c.ocr_services(), vec!["system"]);
        assert_eq!(
            c.ocr_service_config("ocr_space")["instanceName"],
            "OCR.space"
        );
        assert_eq!(
            c.ocr_service_config("custom_openai_vision")["instanceName"],
            "自定义视觉 OCR"
        );
        let ids: Vec<_> = ocri_core::catalog::ocr_providers()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert!(ids.contains(&"ocr_space"));
        assert!(ids.contains(&"baidu_accurate"));
        assert!(ids.contains(&"custom_http_ocr"));
        assert!(ocri_core::catalog::translate_providers()
            .iter()
            .any(|p| p.id == "bing" && p.billing == "no_key"));
    }

    #[tokio::test]
    async fn custom_http_ocr_parses_template_and_text_path() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.contains("POST /ocr"));
            assert!(!req.contains("{{image_base64}}"));
            let body = r#"{"result":{"text":"识别成功 OCR"}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let client = ocri_net::HttpClient::new().unwrap();
        let cfg = json!({
            "url": format!("http://127.0.0.1:{}/ocr", port),
            "bodyTemplate": "{\"image\":\"{{image_base64}}\",\"language\":\"{{language}}\"}",
            "textPath": "result.text"
        });
        let text = recognize_instance(
            &client,
            "custom_http_ocr",
            b"fake-png",
            "image/png",
            "zh_cn",
            &cfg,
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(text, "识别成功 OCR");
    }
}
