use async_trait::async_trait;
use ocri_core::{TranslateRequest, TranslateResult};
use ocri_net::HttpClient;
use serde_json::Value;

pub mod builtin;

#[derive(Debug, Clone)]
pub struct TranslateContext {
    pub config: Value,
    pub detect: Option<String>,
}

#[async_trait]
pub trait TranslateService: Send + Sync {
    fn name(&self) -> &'static str;
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String>;
}

pub fn builtin_names() -> &'static [&'static str] {
    &[
        "google",
        "google2",
        "google_cloud",
        "geminipro",
        "openai",
        "chatglm",
        "ollama",
        "deepl",
        "lingva",
        "baidu",
        "bing",
        "ecdict",
        "yandex",
        "niutrans",
        "caiyun",
        "alibaba",
        "tencent",
        "transmart",
        "volcengine",
        "youdao",
        "baidu_field",
        "bing_dict",
        "cambridge_dict",
    ]
}

pub fn get_builtin(name: &str) -> Option<Box<dyn TranslateService>> {
    builtin::make(name)
}

/// Translate one instance (e.g. "google" or "openai@ab12cd") using the saved Ocri config.
pub async fn translate_instance(
    client: &HttpClient,
    instance_key: &str,
    req: &TranslateRequest,
    config: &Value,
) -> Result<TranslateResult, String> {
    let name = ocri_core::config::service_name(instance_key);
    let service = get_builtin(name).ok_or_else(|| format!("服务暂未移植：{}", name))?;
    let ctx = TranslateContext {
        config: config.clone(),
        detect: config
            .get("detect")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    };
    service
        .translate(client, &req.text, &req.from, &req.to, &ctx)
        .await
}
