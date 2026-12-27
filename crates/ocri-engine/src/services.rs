//! 翻译编排：服务卡片元数据与单个服务实例调用，不依赖任何 UI 类型。

use crate::client::HttpClient;
use ocri_core::{Config, TranslateData, TranslateRequest};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceCardMeta {
    pub instance_key: String,
    pub display: String,
}

/// 服务实例展示名：优先使用配置里的 instanceName，否则取目录默认名。
pub fn service_display(config: &Config, instance_key: &str) -> String {
    let cfg = config.service_config(instance_key);
    cfg.get("instanceName")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            ocri_core::config::default_display_name(ocri_core::config::service_name(instance_key))
                .to_string()
        })
}

/// 当前启用的翻译服务卡片（按配置顺序）。
pub fn idle_cards(config: &Config) -> Vec<ServiceCardMeta> {
    config
        .translate_services()
        .into_iter()
        .map(|key| ServiceCardMeta {
            display: service_display(config, &key),
            instance_key: key,
        })
        .collect()
}

/// 调用一个翻译服务实例，返回可展示的数据（文本或词典）。
pub async fn translate_one(
    client: &HttpClient,
    config: &Config,
    instance_key: &str,
    text: &str,
    from: &str,
    to: &str,
) -> Result<TranslateData, String> {
    let service_cfg = config.service_config(instance_key);
    let req = TranslateRequest {
        text: text.to_string(),
        from: from.to_string(),
        to: to.to_string(),
    };
    ocri_services::translate_instance(client, instance_key, &req, &service_cfg)
        .await
        .map(|r| r.data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[tokio::test]
    async fn custom_openai_instance_routes_to_chat_completions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let lower = req.to_ascii_lowercase();
            assert!(req.starts_with("POST /v1/chat/completions"));
            assert!(lower.contains("authorization: bearer sk-test"));
            assert!(req.contains("\"model\":\"gpt-4o-mini\""));
            let body = r#"{"choices":[{"message":{"content":"自定义服务成功"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let path = std::env::temp_dir().join(format!(
            "ocri-engine-custom-openai-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Config::load_from(path);
        config.set("translate_service_list", serde_json::json!(["openai@mock"]));
        config.set(
            "openai@mock",
            serde_json::json!({
                "instanceName": "自定义 OpenAI",
                "requestPath": format!("http://{}/v1", addr),
                "apiKey": "sk-test",
                "model": "gpt-4o-mini"
            }),
        );
        let client = crate::client_from_config(&config);
        let data = translate_one(&client, &config, "openai@mock", "hello", "en", "zh_cn")
            .await
            .unwrap();
        server.join().unwrap();
        match data {
            TranslateData::Text(text) => assert_eq!(text, "自定义服务成功"),
            _ => panic!("expected text translation"),
        }
    }
}
