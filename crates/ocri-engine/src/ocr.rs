//! OCR 回退链：严格按设置里启用的 OCR 顺序依次尝试，第一个识别出文字的生效。
//! 任何单个服务失败或返回空文本都会继续尝试下一个，全部失败时聚合错误返回。

use crate::client::HttpClient;
use ocri_core::Config;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrOutcome {
    pub service: String,
    pub text: String,
}

pub async fn recognize_chain(
    client: &HttpClient,
    config: &Config,
    png: &[u8],
    lang: &str,
) -> Result<OcrOutcome, String> {
    let services = config.ocr_services();
    let mut errors: Vec<String> = Vec::new();
    for key in services {
        let cfg = config.ocr_service_config(&key);
        let name = crate::services::service_display(config, &key);
        match ocri_ocr::recognize_instance(client, &key, png, "image/png", lang, &cfg).await {
            Ok(text) => {
                return Ok(OcrOutcome {
                    service: name,
                    text,
                })
            }
            Err(e) => errors.push(format!("{}：{}", name, e)),
        }
    }
    Err(if errors.is_empty() {
        "未配置 OCR 服务，请在设置中启用".into()
    } else {
        errors.join("；")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[tokio::test]
    async fn chain_falls_back_to_next_service() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let _ = stream.read(&mut buf);
            let body = "{\"data\":{\"text\":\"回退成功 OCR\"}}";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        let path =
            std::env::temp_dir().join(format!("ocri-engine-ocr-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let config = Config::load_from(path);
        config.set(
            "ocr_service_list",
            serde_json::json!(["tesseract", "custom_http_ocr"]),
        );
        config.set(
            "custom_http_ocr",
            serde_json::json!({
                "instanceName": "自定义 HTTP OCR",
                "url": format!("http://{}/ocr", addr),
                "textPath": "data.text"
            }),
        );
        let client = crate::client_from_config(&config);
        let outcome = recognize_chain(&client, &config, b"not-a-real-png", "zh_cn")
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(outcome.service, "自定义 HTTP OCR");
        assert_eq!(outcome.text, "回退成功 OCR");
    }
    #[tokio::test]
    async fn custom_ocr_instance_key_uses_template_service() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 12288];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.starts_with("POST /v1/chat/completions"));
            let body = r#"{"choices":[{"message":{"content":"自定义视觉 OCR 成功"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let path = std::env::temp_dir().join(format!(
            "ocri-engine-custom-vision-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Config::load_from(path);
        config.set(
            "ocr_service_list",
            serde_json::json!(["custom_openai_vision@vision1"]),
        );
        config.set(
            "custom_openai_vision@vision1",
            serde_json::json!({
                "instanceName": "我的视觉 OCR",
                "baseUrl": format!("http://{}/v1", addr),
                "apiKey": "sk-test",
                "model": "qwen-vl-plus"
            }),
        );
        let client = crate::client_from_config(&config);
        let outcome = recognize_chain(&client, &config, b"fake-png", "zh_cn")
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(outcome.service, "我的视觉 OCR");
        assert_eq!(outcome.text, "自定义视觉 OCR 成功");
    }
}
