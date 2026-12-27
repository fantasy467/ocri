//! 设置页「测试服务」：用固定样例真实调用一次 OCR / 翻译服务，
//! 验证当前参数能否连通并拿到非空结果，而不写入剪贴板或改动主界面结果卡。

use crate::client::HttpClient;
use crate::services::translate_one;
use ocri_core::{Config, TranslateData};

/// 1200×320、白底黑字 `OCRI TEST 2026` 的 1-bit 小图（约 1.9KB），
/// 足够让系统 OCR、Tesseract、RapidOCR 与远程 OCR 都稳定识别。
const OCR_SELF_TEST_PNG: &[u8] = include_bytes!("../assets/ocr-self-test.png");

pub async fn test_ocr_service(
    client: &HttpClient,
    config: &Config,
    instance_key: &str,
) -> Result<String, String> {
    let cfg = config.ocr_service_config(instance_key);
    let text = ocri_ocr::recognize_instance(
        client,
        instance_key,
        OCR_SELF_TEST_PNG,
        "image/png",
        "auto",
        &cfg,
    )
    .await?;
    let text = text.trim();
    if text.is_empty() {
        Err("OCR 返回了空结果".into())
    } else {
        Ok(text.to_string())
    }
}

pub async fn test_translate_service(
    client: &HttpClient,
    config: &Config,
    instance_key: &str,
) -> Result<String, String> {
    // 用所有翻译服务都能处理的最短英文测试词，目标语言固定为简体中文。
    let data = translate_one(client, config, instance_key, "hello", "en", "zh_cn").await?;
    let text = match data {
        TranslateData::Text(text) => text,
        TranslateData::Dictionary { explanations, .. } => explanations
            .into_iter()
            .flat_map(|e| e.explains)
            .collect::<Vec<_>>()
            .join("；"),
    };
    let text = text.trim();
    if text.is_empty() {
        Err("翻译服务返回了空结果".into())
    } else {
        Ok(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn ocr_fixture_is_png() {
        assert!(OCR_SELF_TEST_PNG.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[tokio::test]
    async fn ocr_self_test_calls_selected_custom_service() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 16384];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.contains("iVBORw0KGgo"));
            let body = r#"{"data":{"text":"OCRI TEST 2026"}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let path = std::env::temp_dir().join(format!(
            "ocri-engine-ocr-selftest-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Config::load_from(path);
        config.set(
            "custom_http_ocr",
            serde_json::json!({
                "instanceName": "测试 HTTP OCR",
                "url": format!("http://{}/ocr", addr),
                "bodyTemplate": "{\"image\":\"{{image_base64}}\"}",
                "textPath": "data.text"
            }),
        );
        let client = crate::client_from_config(&config);
        let text = test_ocr_service(&client, &config, "custom_http_ocr")
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(text, "OCRI TEST 2026");
    }

    #[tokio::test]
    async fn translate_self_test_returns_non_empty_preview() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 16384];
            let _ = stream.read(&mut buf);
            let body = r#"{"choices":[{"message":{"content":"你好"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let path = std::env::temp_dir().join(format!(
            "ocri-engine-translate-selftest-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Config::load_from(path);
        config.set(
            "openai@test",
            serde_json::json!({
                "instanceName": "测试 OpenAI",
                "requestPath": format!("http://{}/v1", addr),
                "apiKey": "sk-test",
                "model": "gpt-4o-mini"
            }),
        );
        let client = crate::client_from_config(&config);
        let text = test_translate_service(&client, &config, "openai@test")
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(text, "你好");
    }
}
