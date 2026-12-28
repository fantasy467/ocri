use crate::{TranslateContext, TranslateService};
use async_trait::async_trait;
use ocri_core::{TranslateData, TranslateResult};
use ocri_net::{HttpClient, NetError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

fn translate_result_text(r: &TranslateResult) -> String {
    match &r.data {
        TranslateData::Text(t) => t.clone(),
        TranslateData::Dictionary { explanations, .. } => explanations
            .iter()
            .map(|e| format!("{} {}", e.trait_name, e.explains.join("；")))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn cfg_str(cfg: &Value, key: &str, default: &str) -> String {
    cfg.get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

fn cfg_bool(cfg: &Value, key: &str, default: bool) -> bool {
    cfg.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn schema_of(service: &str, key: &str) -> String {
    match key {
        "auto" => "auto".into(),
        "zh_cn" => match service {
            "google" | "deepl" | "geminipro" | "openai" | "chatglm" | "ollama" | "yandex" => {
                if service == "google" {
                    "zh-CN".into()
                } else {
                    "zh-CN".into()
                }
            }
            _ => "zh".into(),
        },
        "zh_tw" => "zh-TW".into(),
        "pt_pt" => "pt".into(),
        "pt_br" => "pt".into(),
        "nb_no" | "nn_no" => "no".into(),
        other => other.into(),
    }
}

/// DeepL 官方 API 的语言编码与 Google 通用编码不同：目标语言要求区域码
/// （如 EN-US / PT-PT / ZH-HANS），源语言需要通用大写码（EN / ZH / JA ...）。
fn deepl_lang(key: &str, target: bool) -> String {
    match key {
        "zh_cn" => {
            if target {
                "ZH-HANS".into()
            } else {
                "ZH".into()
            }
        }
        "zh_tw" => {
            if target {
                "ZH-HANT".into()
            } else {
                "ZH".into()
            }
        }
        "en" => {
            if target {
                "EN-US".into()
            } else {
                "EN".into()
            }
        }
        "pt_pt" | "pt" => "PT-PT".into(),
        "pt_br" => "PT-BR".into(),
        "nb_no" | "nn_no" => "NB".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn deepl_endpoint(key: &str) -> &'static str {
    if key.trim().ends_with(":fx") {
        "https://api-free.deepl.com/v2/translate"
    } else {
        "https://api.deepl.com/v2/translate"
    }
}

fn deepl_api_settings(cfg: &Value) -> (String, String) {
    let auth_key = cfg_str(cfg, "authKey", "").trim().to_string();
    let api_key = if auth_key.is_empty() {
        cfg_str(cfg, "apiKey", "").trim().to_string()
    } else {
        auth_key
    };
    let configured_type = cfg_str(cfg, "type", "").trim().to_ascii_lowercase();
    let kind = if configured_type.is_empty() {
        if api_key.is_empty() {
            "free".to_string()
        } else {
            "api".to_string()
        }
    } else {
        configured_type
    };
    (api_key, kind)
}

fn replace_placeholders(v: &mut Value, text: &str, from: &str, to: &str, detect: &str) {
    match v {
        Value::String(s) => {
            *s = s
                .replace("$text", text)
                .replace("$from", from)
                .replace("$to", to)
                .replace("$detect", detect);
        }
        Value::Array(arr) => {
            for x in arr {
                replace_placeholders(x, text, from, to, detect);
            }
        }
        Value::Object(map) => {
            for x in map.values_mut() {
                replace_placeholders(x, text, from, to, detect);
            }
        }
        _ => {}
    }
}

fn default_openai_prompts() -> Value {
    json!([
        {"role":"system","content":"You are a professional translation engine, please translate the text into a colloquial, professional, elegant and fluent content, without the style of machine translation. You must only translate the text content, never interpret it."},
        {"role":"user","content":"Translate into $to:\n\"\"\"\n$text\n\"\"\""}
    ])
}

fn default_chatglm_prompts() -> Value {
    json!([
        {"role":"user","content":"You are a professional translation engine, please translate the text into a colloquial, professional, elegant and fluent content, without the style of machine translation. You must only translate the text content, never interpret it."},
        {"role":"assistant","content":"Ok, I will only translate the text content, never interpret it."},
        {"role":"user","content":"Translate into Chinese\n\"\"\"\nhello\n\"\"\""},
        {"role":"assistant","content":"你好"},
        {"role":"user","content":"Translate into $to:\n\"\"\"\n$text\n\"\"\""}
    ])
}

fn default_gemini_prompts() -> Value {
    json!([
        {"role":"user","parts":[{"text":"You are a professional translation engine, please translate the text into a colloquial, professional, elegant and fluent content, without the style of machine translation. You must only translate the text content, never interpret it."}]},
        {"role":"model","parts":[{"text":"Ok, I will only translate the text content, never interpret it."}]},
        {"role":"user","parts":[{"text":"Translate into Chinese\n\"\"\"\nhello\n\"\"\""}]},
        {"role":"model","parts":[{"text":"你好"}]},
        {"role":"user","parts":[{"text":"Translate into $to:\n\"\"\"\n$text\n\"\"\""}]}
    ])
}

fn strip_quotes(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    t.trim().to_string()
}

// ---------- Google ----------
pub struct Google;
const GOOGLE_SINGLE_PATH: &str =
    "/translate_a/single?dt=at&dt=bd&dt=ex&dt=ld&dt=md&dt=qca&dt=rw&dt=rm&dt=ss&dt=t";

#[async_trait]
impl TranslateService for Google {
    fn name(&self) -> &'static str {
        "google"
    }

    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let fl = schema_of("google", from);
        let tl = schema_of("google", to);
        let headers = vec![
            ("accept", "*/*".to_string()),
            ("accept-language", "zh-CN,zh;q=0.9,en;q=0.8".to_string()),
        ];
        let custom = normalize_base(&cfg_str(
            &ctx.config,
            "custom_url",
            "https://translate.google.com",
        ));
        let mut bases = vec![custom];
        for b in [
            "https://translate.googleapis.com",
            "https://translate.google.com",
        ] {
            if !bases.iter().any(|x| x == b) {
                bases.push(b.to_string());
            }
        }
        // 并行探测 GTX 单端点（自定义镜像 + translate.googleapis.com + translate.google.com），避免串行超时把总等待拉长到几十秒。
        use futures::stream::{FuturesUnordered, StreamExt};
        let mut tasks: FuturesUnordered<
            futures::future::BoxFuture<'_, Result<TranslateData, NetError>>,
        > = FuturesUnordered::new();
        for base in bases {
            let headers = headers.clone();
            let fl = fl.clone();
            let tl = tl.clone();
            let text = text.to_string();
            tasks.push(Box::pin(async move {
                let url = format!("{}{}", base, GOOGLE_SINGLE_PATH);
                let query = vec![
                    ("client", "gtx".to_string()),
                    ("sl", fl),
                    ("tl", tl.clone()),
                    ("hl", tl),
                    ("ie", "UTF-8".to_string()),
                    ("oe", "UTF-8".to_string()),
                    ("otf", "1".to_string()),
                    ("ssel", "0".to_string()),
                    ("tsel", "0".to_string()),
                    ("kc", "7".to_string()),
                    ("q", text),
                ];
                let resp = client
                    .send(
                        reqwest::Method::GET,
                        &url,
                        &headers,
                        &query,
                        None,
                        Some(std::time::Duration::from_secs(10)),
                    )
                    .await?;
                if resp.status.is_success() {
                    if let Ok(val) = serde_json::from_str::<Value>(&resp.text) {
                        if let Some(parsed) = parse_google_single(&val) {
                            return Ok(parsed);
                        }
                    }
                }
                Err(NetError::Http {
                    status: resp.status.as_u16(),
                    body: resp.text,
                })
            }));
        }
        let mut first_err: Option<NetError> = None;
        while let Some(result) = tasks.next().await {
            match result {
                Ok(data) => {
                    return Ok(TranslateResult {
                        service: "google".into(),
                        data,
                        raw: Value::Null,
                    })
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
        Err(first_err
            .map(|e| e.friendly("google"))
            .unwrap_or_else(|| "Google 翻译请求失败，请检查网络或代理设置".into()))
    }
}

// ---------- Google 翻译 2：新版网页 RPC（batchexecute MkEWBc，免 Key） ----------
pub struct Google2;

fn extract_html_token(html: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\":\"");
    let start = html.find(&key)? + key.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let v = rest[..end]
        .replace("\\x2d", "-")
        .replace("\\u002d", "-")
        .replace("\\/", "/");
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

fn parse_google_rpc_response(raw: &str) -> Option<Value> {
    let start = raw.find('[')?;
    let mut de = serde_json::Deserializer::from_str(&raw[start..]);
    let outer = Value::deserialize(&mut de).ok()?;
    let envs = outer.as_array()?;
    for env in envs {
        let Some(arr) = env.as_array() else {
            continue;
        };
        if arr.first().and_then(|x| x.as_str()) == Some("wrb.fr")
            && arr.get(1).and_then(|x| x.as_str()) == Some("MkEWBc")
        {
            if let Some(inner) = arr.get(2).and_then(|x| x.as_str()) {
                if let Ok(v) = serde_json::from_str::<Value>(inner) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn extract_google_rpc_text(v: &Value) -> Option<String> {
    // 与 GTranslate GoogleTranslator2 一致：v[1][0][0] 为译文块；
    // 有分块时取 [5][*][0] 用空格拼接，否则取 [0]。
    let seg = v.get(1)?.get(0)?.get(0)?;
    let out = if seg.as_array().map(|a| a.len()).unwrap_or(0) > 5
        && seg.get(5).map(|x| x.is_array()).unwrap_or(false)
    {
        seg.get(5)?
            .as_array()?
            .iter()
            .filter_map(|x| x.get(0).and_then(|y| y.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        seg.get(0)?.as_str()?.to_string()
    };
    let out = out.trim().to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[async_trait]
impl TranslateService for Google2 {
    fn name(&self) -> &'static str {
        "google2"
    }

    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let fl = schema_of("google", from);
        let tl = schema_of("google", to);
        let base = normalize_base(&cfg_str(
            &ctx.config,
            "custom_url",
            "https://translate.google.com",
        ));
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/133.0.0.0 Safari/537.36";
        let headers = vec![
            ("accept", "*/*".to_string()),
            ("accept-language", "zh-CN,zh;q=0.9,en;q=0.8".to_string()),
            ("user-agent", ua.to_string()),
        ];
        // 先尝试取页面里的 FdrFJe（f.sid）与 cfb2h（bl）；取不到也继续请求。
        let mut sid: Option<String> = None;
        let mut bl: Option<String> = None;
        if let Ok(resp) = client
            .send(
                reqwest::Method::GET,
                &format!("{base}/"),
                &headers,
                &[],
                None,
                Some(std::time::Duration::from_secs(8)),
            )
            .await
        {
            if resp.status.is_success() {
                sid = extract_html_token(&resp.text, "FdrFJe");
                bl = extract_html_token(&resp.text, "cfb2h");
            }
        }
        let payload = json!([[text, fl, tl, 1], []]);
        let payload_str = payload.to_string();
        let request = json!([[["MkEWBc", payload_str, Value::Null, "generic"]]]);
        let freq = request.to_string();
        let mut query = vec![("rpcids", "MkEWBc".to_string())];
        if let Some(s) = sid {
            query.push(("f.sid", s));
        }
        if let Some(b) = bl {
            query.push(("bl", b));
        }
        query.push(("hl", "zh-CN".to_string()));
        query.push(("soc-app", "1".to_string()));
        query.push(("soc-platform", "1".to_string()));
        query.push(("soc-device", "1".to_string()));
        query.push(("_reqid", format!("{}", 100000 + (now_millis() % 900000))));
        query.push(("rt", "c".to_string()));
        let post_headers = vec![
            (
                "content-type",
                "application/x-www-form-urlencoded;charset=UTF-8".to_string(),
            ),
            ("accept", "*/*".to_string()),
            ("accept-language", "zh-CN,zh;q=0.9,en;q=0.8".to_string()),
            ("user-agent", ua.to_string()),
            ("origin", base.clone()),
            ("referer", format!("{base}/")),
        ];
        let body = format!("f.req={}", urlencoding::encode(&freq));
        let resp = client
            .send(
                reqwest::Method::POST,
                &format!("{base}/_/TranslateWebserverUi/data/batchexecute"),
                &post_headers,
                &query,
                Some(reqwest::Body::from(body)),
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("google2"))?;
        if !resp.status.is_success() {
            return Err(format!(
                "Google 翻译 2 请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                truncate(&resp.text, 160)
            ));
        }
        let Some(inner) = parse_google_rpc_response(&resp.text) else {
            return Err(format!(
                "Google 翻译 2 返回异常：{}",
                truncate(&resp.text, 160)
            ));
        };
        let Some(text_out) = extract_google_rpc_text(&inner) else {
            return Err(format!(
                "Google 翻译 2 未解析到译文：{}",
                truncate(&inner.to_string(), 160)
            ));
        };
        Ok(TranslateResult::text("google2", text_out))
    }
}

fn normalize_base(s: &str) -> String {
    let mut b = s.trim().to_string();
    if b.is_empty() {
        b = "https://translate.google.com".into();
    }
    if !b.starts_with("http") {
        b = format!("https://{}", b);
    }
    b.trim_end_matches('/').to_string()
}

fn parse_google_single(v: &Value) -> Option<TranslateData> {
    let arr = v.as_array()?;
    // dictionary mode: arr[1] array
    if let Some(dict) = arr.get(1).and_then(|x| x.as_array()) {
        let mut explanations = Vec::new();
        for item in dict {
            let trait_name = item
                .get(0)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let explains = item
                .get(2)
                .and_then(|x| x.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.get(0).and_then(|y| y.as_str()).map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            explanations.push(ocri_core::model::Explanation {
                trait_name,
                explains,
            });
        }
        let mut pronunciations = Vec::new();
        if let Some(sym) = arr
            .get(0)
            .and_then(|x| x.get(1))
            .and_then(|x| x.get(3))
            .and_then(|x| x.as_str())
        {
            pronunciations.push(ocri_core::model::Pronunciation {
                symbol: sym.to_string(),
                voice: String::new(),
            });
        }
        return Some(TranslateData::Dictionary {
            pronunciations,
            explanations,
            associations: vec![],
            sentence: vec![],
        });
    }
    let mut target = String::new();
    if let Some(parts) = arr.get(0).and_then(|x| x.as_array()) {
        for p in parts {
            if let Some(s) = p.get(0).and_then(|x| x.as_str()) {
                target.push_str(s);
            }
        }
    }
    let target = target.trim();
    if target.is_empty() {
        None
    } else {
        Some(TranslateData::Text(target.to_string()))
    }
}

// ---------- Gemini ----------
const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";
const DEFAULT_GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

fn gemini_endpoint(base: &str, model: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.ends_with(":generateContent") {
        return base.to_string();
    }
    let model = model.trim().trim_matches('/');
    let model = if model.is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        model
    };
    let model_path = if model.starts_with("models/") {
        model.to_string()
    } else {
        format!("models/{model}")
    };
    format!("{base}/{model_path}:generateContent")
}

pub struct Gemini;

#[async_trait]
impl TranslateService for Gemini {
    fn name(&self) -> &'static str {
        "geminipro"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let api_key = cfg_str(&ctx.config, "apiKey", "").trim().to_string();
        if api_key.is_empty() {
            return Err("请先在服务配置中填写 Gemini API Key".into());
        }
        let mut base = cfg_str(&ctx.config, "requestPath", DEFAULT_GEMINI_BASE);
        if !base.starts_with("http") {
            base = format!("https://{}", base);
        }
        let model = cfg_str(&ctx.config, "model", DEFAULT_GEMINI_MODEL)
            .trim()
            .to_string();
        let endpoint = gemini_endpoint(&base, &model);
        let url = format!("{}?key={}", endpoint, urlencoding::encode(&api_key));
        let mut prompts = ctx
            .config
            .get("promptList")
            .cloned()
            .unwrap_or_else(default_gemini_prompts);
        replace_placeholders(
            &mut prompts,
            text,
            from,
            to,
            ctx.detect.as_deref().unwrap_or("auto"),
        );
        let body = json!({
            "contents": prompts,
            "safetySettings": [
                {"category":"HARM_CATEGORY_HARASSMENT","threshold":"BLOCK_NONE"},
                {"category":"HARM_CATEGORY_HATE_SPEECH","threshold":"BLOCK_NONE"},
                {"category":"HARM_CATEGORY_SEXUALLY_EXPLICIT","threshold":"BLOCK_NONE"},
                {"category":"HARM_CATEGORY_DANGEROUS_CONTENT","threshold":"BLOCK_NONE"}
            ]
        });
        let headers = vec![("content-type", "application/json".to_string())];
        let val = client
            .send(
                reqwest::Method::POST,
                &url,
                &headers,
                &[],
                Some(reqwest::Body::from(body.to_string())),
                None,
            )
            .await
            .map_err(|e| e.friendly("geminipro"))?
            .json()
            .map_err(|e| e.friendly("geminipro"))?;
        let target = val
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|x| x.as_str())
            .map(strip_quotes);
        match target {
            Some(t) if !t.is_empty() => Ok(TranslateResult {
                service: "geminipro".into(),
                data: TranslateData::Text(t),
                raw: val,
            }),
            _ => Err(format!("请求失败：{}", truncate(&val.to_string(), 160))),
        }
    }
}

// ---------- OpenAI compatible ----------
const DEFAULT_OPENAI_MODEL: &str = "gpt-4o-mini";
const DEFAULT_CHATGLM_MODEL: &str = "glm-4.7-flash";

fn chatglm_auth_header(api_key: &str) -> String {
    format!("Bearer {}", api_key.trim())
}

pub struct OpenAiLike {
    pub name: &'static str,
    pub style: &'static str,
}

#[async_trait]
impl TranslateService for OpenAiLike {
    fn name(&self) -> &'static str {
        self.name
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        match self.style {
            "chatglm" => chatglm_translate(client, text, from, to, ctx).await,
            "ollama" => ollama_translate(client, text, from, to, ctx).await,
            _ => openai_translate(client, text, from, to, ctx).await,
        }
    }
}

/// OpenAI 兼容 Base URL 归一化：既可填到 /v1 的 Base URL，也可直接填完整
/// /chat/completions 地址，避免出现 /v1/v1/chat/completions 这类重复路径。
pub fn normalize_openai_chat_url(path: &str) -> Result<url::Url, String> {
    let mut url = url::Url::parse(path).map_err(|e| format!("请求地址无效：{}", e))?;
    let current = url.path().trim_end_matches('/').to_string();
    if !current.ends_with("/chat/completions") {
        let next = if current.is_empty() {
            "/v1/chat/completions".to_string()
        } else {
            format!("{}/chat/completions", current)
        };
        url.set_path(&next);
    }
    Ok(url)
}

async fn openai_translate(
    client: &HttpClient,
    text: &str,
    from: &str,
    to: &str,
    ctx: &TranslateContext,
) -> Result<TranslateResult, String> {
    let service = cfg_str(&ctx.config, "service", "openai");
    let api_key = cfg_str(&ctx.config, "apiKey", "").trim().to_string();
    let model = cfg_str(&ctx.config, "model", DEFAULT_OPENAI_MODEL)
        .trim()
        .to_string();
    let mut path = cfg_str(
        &ctx.config,
        "requestPath",
        "https://api.openai.com/v1/chat/completions",
    )
    .trim()
    .to_string();
    if !path.starts_with("http") {
        path = format!("https://{}", path);
    }
    let url = if service == "openai" {
        normalize_openai_chat_url(&path)?
    } else {
        url::Url::parse(&path).map_err(|e| format!("请求地址无效：{}", e))?
    };
    let mut prompts = ctx
        .config
        .get("promptList")
        .cloned()
        .unwrap_or_else(default_openai_prompts);
    replace_placeholders(
        &mut prompts,
        text,
        from,
        to,
        ctx.detect.as_deref().unwrap_or("auto"),
    );
    let mut body = serde_json::Map::new();
    if let Some(args) = ctx.config.get("requestArguments").and_then(|v| v.as_str()) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(args) {
            body.extend(map);
        }
    }
    body.insert("stream".into(), json!(false));
    body.insert("messages".into(), prompts);
    if service == "openai" {
        body.insert("model".into(), json!(model));
    }
    let headers = if service == "openai" {
        vec![
            ("content-type", "application/json".to_string()),
            ("authorization", format!("Bearer {}", api_key)),
        ]
    } else {
        vec![
            ("content-type", "application/json".to_string()),
            ("api-key", api_key),
        ]
    };
    let val = client
        .send(
            reqwest::Method::POST,
            url.as_str(),
            &headers,
            &[],
            Some(reqwest::Body::from(Value::Object(body).to_string())),
            None,
        )
        .await
        .map_err(|e| e.friendly("openai"))?
        .json()
        .map_err(|e| e.friendly("openai"))?;
    let target = val
        .pointer("/choices/0/message/content")
        .and_then(|x| x.as_str())
        .map(strip_quotes);
    match target {
        Some(t) if !t.is_empty() => Ok(TranslateResult {
            service: "openai".into(),
            data: TranslateData::Text(t),
            raw: val,
        }),
        _ => Err(format!("请求失败：{}", truncate(&val.to_string(), 160))),
    }
}

async fn chatglm_translate(
    client: &HttpClient,
    text: &str,
    from: &str,
    to: &str,
    ctx: &TranslateContext,
) -> Result<TranslateResult, String> {
    let api_key = cfg_str(&ctx.config, "apiKey", "").trim().to_string();
    if !api_key.contains('.') {
        return Err("API Key 格式无效（智谱 AI 需要 id.secret）".into());
    }
    let model = cfg_str(&ctx.config, "model", DEFAULT_CHATGLM_MODEL)
        .trim()
        .to_string();
    let mut prompts = ctx
        .config
        .get("promptList")
        .cloned()
        .unwrap_or_else(default_chatglm_prompts);
    replace_placeholders(
        &mut prompts,
        text,
        from,
        to,
        ctx.detect.as_deref().unwrap_or("auto"),
    );
    let body = json!({
        "model": model,
        "messages": prompts,
        "stream": false,
        "thinking": {"type": "disabled"}
    });
    // 智谱开放平台当前标准鉴权为直接使用 API Key 作为 Bearer Token；
    // 不再自行签发 JWT（旧实现的 exp/秒级时间戳和缺少 Bearer 前缀都会导致 401）。
    let headers = vec![
        ("content-type", "application/json".to_string()),
        ("authorization", chatglm_auth_header(&api_key)),
    ];
    let val = client
        .send(
            reqwest::Method::POST,
            "https://open.bigmodel.cn/api/paas/v4/chat/completions",
            &headers,
            &[],
            Some(reqwest::Body::from(body.to_string())),
            None,
        )
        .await
        .map_err(|e| e.friendly("chatglm"))?
        .json()
        .map_err(|e| e.friendly("chatglm"))?;
    let target = val
        .pointer("/choices/0/message/content")
        .and_then(|x| x.as_str())
        .map(strip_quotes);
    match target {
        Some(t) if !t.is_empty() => Ok(TranslateResult {
            service: "chatglm".into(),
            data: TranslateData::Text(t),
            raw: val,
        }),
        _ => Err(format!("请求失败：{}", truncate(&val.to_string(), 160))),
    }
}

async fn ollama_translate(
    client: &HttpClient,
    text: &str,
    from: &str,
    to: &str,
    ctx: &TranslateContext,
) -> Result<TranslateResult, String> {
    let model = cfg_str(&ctx.config, "model", "gemma:2b");
    let mut base = cfg_str(&ctx.config, "requestPath", "http://localhost:11434");
    if !base.starts_with("http") {
        base = format!("https://{}", base);
    }
    let url = format!("{}/api/chat", base.trim_end_matches('/'));
    let mut prompts = ctx
        .config
        .get("promptList")
        .cloned()
        .unwrap_or_else(default_openai_prompts);
    replace_placeholders(
        &mut prompts,
        text,
        from,
        to,
        ctx.detect.as_deref().unwrap_or("auto"),
    );
    let body = json!({"model": model, "messages": prompts, "stream": false});
    let val = client
        .post_json(&url, &[], &body)
        .await
        .map_err(|e| e.friendly("ollama"))?;
    let target = val
        .pointer("/message/content")
        .and_then(|x| x.as_str())
        .map(strip_quotes);
    match target {
        Some(t) if !t.is_empty() => Ok(TranslateResult {
            service: "ollama".into(),
            data: TranslateData::Text(t),
            raw: val,
        }),
        _ => Err(format!("请求失败：{}", truncate(&val.to_string(), 160))),
    }
}

// ---------- DeepL ----------
pub struct DeepL;
#[async_trait]
impl TranslateService for DeepL {
    fn name(&self) -> &'static str {
        "deepl"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let (key, kind) = deepl_api_settings(&ctx.config);
        match kind.as_str() {
            "api" => {
                if key.is_empty() {
                    return Err("请先填写 DeepL API Key（Authentication Key）".into());
                }
                let url = deepl_endpoint(&key);
                let mut body = json!({"text":[text], "target_lang": deepl_lang(to, true)});
                if from != "auto" {
                    body["source_lang"] = json!(deepl_lang(from, false));
                }
                let headers = vec![
                    ("content-type", "application/json".to_string()),
                    ("authorization", format!("DeepL-Auth-Key {}", key)),
                ];
                let val = client
                    .send(
                        reqwest::Method::POST,
                        url,
                        &headers,
                        &[],
                        Some(reqwest::Body::from(body.to_string())),
                        None,
                    )
                    .await
                    .map_err(|e| e.friendly("deepl"))?
                    .json()
                    .map_err(|e| e.friendly("deepl"))?;
                if let Some(t) = val.pointer("/translations/0/text").and_then(|x| x.as_str()) {
                    return Ok(TranslateResult::text("deepl", t.trim()));
                }
                Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
            }
            "deeplx" => {
                let url = cfg_str(&ctx.config, "customUrl", "");
                if url.is_empty() {
                    return Err("请先填写 DeepLX 地址".into());
                }
                let body = json!({"source_lang": schema_of("deepl", from), "target_lang": schema_of("deepl", to), "text": text});
                let val = client
                    .post_json(&url, &[], &body)
                    .await
                    .map_err(|e| e.friendly("deepl"))?;
                if let Some(t) = val.get("data").and_then(|x| x.as_str()) {
                    return Ok(TranslateResult::text("deepl", t.trim()));
                }
                Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
            }
            _ => {
                // free web JSON-RPC
                let id = 100000u64 + (now_millis() % 800000);
                let target = deepl_lang(to, true).chars().take(2).collect::<String>();
                let source = if from == "auto" {
                    "auto".to_string()
                } else {
                    deepl_lang(from, false).chars().take(2).collect::<String>()
                };
                let ts = now_millis();
                let body = json!({
                    "jsonrpc":"2.0","method":"LMT_handle_texts",
                    "params":{"splitting":"newlines","lang":{"source_lang_user_selected":source,"target_lang":target},"texts":[{"text":text,"requestAlternatives":3}],"timestamp":ts},
                    "id":id
                });
                let mut body_str = body.to_string();
                let needle = "\"method\":\"";
                let repl = if (id + 5) % 29 == 0 || (id + 3) % 13 == 0 {
                    "\"method\" : \""
                } else {
                    "\"method\": \""
                };
                body_str = body_str.replacen(needle, repl, 1);
                let headers = vec![("content-type", "application/json".to_string())];
                let resp = client
                    .send(
                        reqwest::Method::POST,
                        "https://www2.deepl.com/jsonrpc",
                        &headers,
                        &[],
                        Some(reqwest::Body::from(body_str)),
                        None,
                    )
                    .await
                    .map_err(|e| e.friendly("deepl"))?;
                let val = serde_json::from_str::<Value>(&resp.text).unwrap_or(Value::Null);
                if let Some(t) = val.pointer("/result/texts/0/text").and_then(|x| x.as_str()) {
                    return Ok(TranslateResult::text("deepl", t.trim()));
                }
                if let Some(msg) = val.pointer("/error/message").and_then(|x| x.as_str()) {
                    return Err(format!("Status Code: {}\n{}", resp.status.as_u16(), msg));
                }
                Err(NetError::Http {
                    status: resp.status.as_u16(),
                    body: resp.text,
                }
                .friendly("deepl"))
            }
        }
    }
}
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------- Lingva / ECDICT / Baidu / Bing ----------
pub struct Lingva;
#[async_trait]
impl TranslateService for Lingva {
    fn name(&self) -> &'static str {
        "lingva"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        // Lingva 公共实例近一年大量下线/被 Cloudflare 拦截；先试自定义实例（若有），
        // 不可用时自动回退到免 Key 的 Google 网页接口与微软 Edge 接口，保证备用卡片可用。
        let plain = text.replace('/', "@@");
        let custom = cfg_str(&ctx.config, "custom_url", "");
        let mut bases: Vec<String> = Vec::new();
        if !custom.trim().is_empty() {
            bases.push(normalize_base(custom.trim()));
        }
        bases.push("https://lingva.ml".to_string());
        for base in bases {
            let url = format!(
                "{}/api/v1/{}/{}/{}",
                base.trim_end_matches('/'),
                from,
                to,
                urlencoding::encode(&plain)
            );
            if let Ok(resp) = client
                .send(
                    reqwest::Method::GET,
                    &url,
                    &[("accept", "application/json".to_string())],
                    &[],
                    None,
                    Some(std::time::Duration::from_secs(5)),
                )
                .await
            {
                if resp.status.is_success() {
                    if let Ok(val) = serde_json::from_str::<Value>(&resp.text) {
                        if let Some(t) = val.get("translation").and_then(|x| x.as_str()) {
                            if !t.trim().is_empty() {
                                return Ok(TranslateResult::text("lingva", t.replace("@@", "/")));
                            }
                        }
                    }
                }
            }
        }
        if let Ok(r) = Google.translate(client, text, from, to, ctx).await {
            return Ok(TranslateResult::text("lingva", translate_result_text(&r)));
        }
        if let Ok(r) = Bing.translate(client, text, from, to, ctx).await {
            return Ok(TranslateResult::text("lingva", translate_result_text(&r)));
        }
        Err(
            "备用翻译暂不可用：Lingva 公共实例与免 Key 备用端点均不可达，可改用 Google / 微软翻译"
                .into(),
        )
    }
}

pub struct Ecdict;
#[async_trait]
impl TranslateService for Ecdict {
    fn name(&self) -> &'static str {
        "ecdict"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        // 原 ocri-app.com/api/dict 已下线；改为免 Key 的有道 suggest 英汉词典，
        // 查不到词条时回退到免 Key 翻译接口，保证任何输入都有可用结果。
        let query = vec![
            ("num", "1".to_string()),
            ("doctype", "json".to_string()),
            ("le", "en".to_string()),
            ("q", text.to_string()),
        ];
        if let Ok(resp) = client
            .send(
                reqwest::Method::GET,
                "https://dict.youdao.com/suggest",
                &[
                    (
                        "user-agent",
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/133 Safari/537.36"
                            .to_string(),
                    ),
                    ("accept", "application/json".to_string()),
                ],
                &query,
                None,
                Some(std::time::Duration::from_secs(8)),
            )
            .await
        {
            if resp.status.is_success() {
                if let Ok(val) = serde_json::from_str::<Value>(&resp.text) {
                    if let Some(explain) = val
                        .pointer("/data/entries/0/explain")
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.trim().is_empty())
                    {
                        return Ok(TranslateResult::text("ecdict", explain.trim()));
                    }
                }
            }
        }
        if let Ok(r) = Google.translate(client, text, from, to, ctx).await {
            return Ok(TranslateResult::text("ecdict", translate_result_text(&r)));
        }
        if let Ok(r) = Bing.translate(client, text, from, to, ctx).await {
            return Ok(TranslateResult::text("ecdict", translate_result_text(&r)));
        }
        Err("词典查询失败：有道词典与免 Key 备用翻译接口均不可达".into())
    }
}

pub struct Baidu;
#[async_trait]
impl TranslateService for Baidu {
    fn name(&self) -> &'static str {
        "baidu"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let appid = cfg_str(&ctx.config, "appid", "");
        let secret = cfg_str(&ctx.config, "secret", "");
        if appid.is_empty() || secret.is_empty() {
            return Err("请先配置百度翻译 appid 和 secret".into());
        }
        let salt = format!("ocri{}", now_millis());
        let sign_src = format!("{}{}{}{}", appid, text, salt, secret);
        let sign = format!("{:x}", md5::compute(sign_src.as_bytes()));
        let query = vec![
            ("q", text.to_string()),
            (
                "from",
                if from == "auto" {
                    "auto".into()
                } else {
                    schema_of("baidu", from)
                },
            ),
            ("to", schema_of("baidu", to)),
            ("appid", appid),
            ("salt", salt),
            ("sign", sign),
        ];
        let val = client
            .get_json(
                "https://fanyi-api.baidu.com/api/trans/vip/translate",
                &[],
                &query,
            )
            .await
            .map_err(|e| e.friendly("baidu"))?;
        if let Some(arr) = val.get("trans_result").and_then(|x| x.as_array()) {
            let s = arr
                .iter()
                .filter_map(|x| x.get("dst").and_then(|y| y.as_str()))
                .collect::<Vec<_>>()
                .join("\n");
            if !s.trim().is_empty() {
                return Ok(TranslateResult::text("baidu", s.trim()));
            }
        }
        Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
    }
}

pub struct Bing;
#[async_trait]
impl TranslateService for Bing {
    fn name(&self) -> &'static str {
        "bing"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        _ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        // 微软已于 2026-08 下线旧免费令牌接口 edge.microsoft.com/translate/auth（固定 404）；
        // 改用 Edge 内置翻译端点 edge.microsoft.com/translate/translatetext，无需鉴权。
        let mut query: Vec<(&str, String)> = vec![("to", schema_of("bing", to))];
        if from != "auto" {
            query.push(("from", schema_of("bing", from)));
        }
        query.push(("isEnterpriseClient", "false".to_string()));
        let headers = vec![
            (
                "user-agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0"
                    .to_string(),
            ),
            ("content-type", "application/json".to_string()),
            ("accept", "application/json".to_string()),
        ];
        let body = json!([text]);
        let resp = client
            .send(
                reqwest::Method::POST,
                "https://edge.microsoft.com/translate/translatetext",
                &headers,
                &query,
                Some(reqwest::Body::from(body.to_string())),
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("bing"))?;
        let val: Value = serde_json::from_str(&resp.text).unwrap_or_else(|_| json!({}));
        if !resp.status.is_success() {
            return Err(format!(
                "微软翻译请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                truncate(&resp.text, 140)
            ));
        }
        if let Some(t) = val
            .pointer("/0/translations/0/text")
            .and_then(|x| x.as_str())
            .filter(|t| !t.trim().is_empty())
        {
            return Ok(TranslateResult::text("bing", t.trim()));
        }
        Err(format!(
            "微软翻译返回异常：{}",
            truncate(&val.to_string(), 160)
        ))
    }
}

pub struct Yandex;
#[async_trait]
impl TranslateService for Yandex {
    fn name(&self) -> &'static str {
        "yandex"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        _ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let id = format!("{}-0-0", uuid::Uuid::new_v4().to_string().replace('-', ""));
        let query = vec![("id", id), ("srv", "android".to_string())];
        let headers = vec![(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )];
        let body = format!(
            "source_lang={}&target_lang={}&text={}",
            urlencoding::encode(from),
            urlencoding::encode(to),
            urlencoding::encode(text)
        );
        let val = client
            .send(
                reqwest::Method::POST,
                "https://translate.yandex.net/api/v1/tr.json/translate",
                &headers,
                &query,
                Some(reqwest::Body::from(body)),
                None,
            )
            .await
            .map_err(|e| e.friendly("yandex"))?
            .json()
            .map_err(|e| e.friendly("yandex"))?;
        if let Some(t) = val.pointer("/text/0").and_then(|x| x.as_str()) {
            return Ok(TranslateResult::text("yandex", t.trim()));
        }
        Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
    }
}

pub struct NiuTrans;
#[async_trait]
impl TranslateService for NiuTrans {
    fn name(&self) -> &'static str {
        "niutrans"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let apikey = cfg_str(&ctx.config, "apikey", "");
        if apikey.is_empty() {
            return Err("请先配置小牛翻译 apikey".into());
        }
        let https = cfg_bool(&ctx.config, "https", true);
        let url = format!(
            "{}://api.niutrans.com/NiuTransServer/translation",
            if https { "https" } else { "http" }
        );
        let body = json!({"from": from, "to": to, "apikey": apikey, "src_text": text});
        let val = client
            .post_json(&url, &[], &body)
            .await
            .map_err(|e| e.friendly("niutrans"))?;
        if let Some(t) = val.get("tgt_text").and_then(|x| x.as_str()) {
            return Ok(TranslateResult::text("niutrans", t.trim()));
        }
        Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
    }
}

pub struct Caiyun;
fn caiyun_lang(key: &str) -> String {
    match key {
        "auto" => "auto".into(),
        "zh_cn" | "zh_tw" => "zh".into(),
        "pt_pt" | "pt_br" | "pt" => "pt".into(),
        "nb_no" | "nn_no" => "no".into(),
        other => other.into(),
    }
}

#[async_trait]
impl TranslateService for Caiyun {
    fn name(&self) -> &'static str {
        "caiyun"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let token = cfg_str(&ctx.config, "token", "");
        let src = caiyun_lang(from);
        let tgt = caiyun_lang(to);
        let trans_type = format!("{}2{}", src, tgt);
        let body = if token.is_empty() {
            // 免 Key 免费通道：沿用彩云小译 iOS 客户端公开接口。
            json!({
                "source": text,
                "detect": from == "auto",
                "os_type": "ios",
                "device_id": "F1F902F7-1780-4C88-848D-71F35D88A602",
                "trans_type": trans_type,
                "media": "text",
                "request_id": now_millis() % 1000000000,
                "user_id": "",
                "dict": true
            })
        } else {
            json!({
                "source": [text],
                "trans_type": trans_type,
                "request_id": "demo",
                "detect": from == "auto"
            })
        };
        let (url, headers) = if token.is_empty() {
            (
                "https://interpreter.cyapi.cn/v1/translator",
                vec![
                    ("content-type", "application/json".to_string()),
                    ("accept", "application/json".to_string()),
                    ("x-authorization", "token ssdj273ksdiwi923bsd9".to_string()),
                    (
                        "user-agent",
                        "caiyunInterpreter/5 CFNetwork/1404.0.5 Darwin/22.3.0".to_string(),
                    ),
                ],
            )
        } else {
            (
                "https://api.interpreter.caiyunai.com/v1/translator",
                vec![
                    ("content-type", "application/json".to_string()),
                    ("accept", "application/json".to_string()),
                    ("x-authorization", format!("token {}", token)),
                ],
            )
        };
        let resp = client
            .send(
                reqwest::Method::POST,
                url,
                &headers,
                &[],
                Some(reqwest::Body::from(body.to_string())),
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("caiyun"))?;
        let val: Value = serde_json::from_str(&resp.text).unwrap_or_else(|_| json!({}));
        if !resp.status.is_success() {
            return Err(format!(
                "彩云小译请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                truncate(&val.to_string(), 140)
            ));
        }
        let t = val
            .get("target")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.get(0).and_then(|x| x.as_str()).map(|s| s.to_string()))
            })
            .unwrap_or_default();
        if !t.trim().is_empty() {
            return Ok(TranslateResult::text("caiyun", t.trim()));
        }
        Err(format!(
            "彩云小译返回异常：{}",
            truncate(&val.to_string(), 160)
        ))
    }
}

pub struct Transmart;
#[async_trait]
impl TranslateService for Transmart {
    fn name(&self) -> &'static str {
        "transmart"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let user = cfg_str(&ctx.config, "username", "");
        let token = cfg_str(&ctx.config, "token", "");
        let mut header = serde_json::Map::new();
        header.insert("fn".into(), json!("auto_translation"));
        if !user.is_empty() && !token.is_empty() {
            header.insert("user".into(), json!(user));
            header.insert("token".into(), json!(token));
        }
        let body = json!({
            "header": header,
            "type": "plain",
            "source": {"lang": from, "text_list": [text]},
            "target": {"lang": to}
        });
        let val = client
            .post_json("https://transmart.qq.com/api/imt", &[], &body)
            .await
            .map_err(|e| e.friendly("transmart"))?;
        if let Some(arr) = val.get("auto_translation").and_then(|x| x.as_array()) {
            let s = arr
                .iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !s.trim().is_empty() {
                return Ok(TranslateResult::text("transmart", s.trim()));
            }
        }
        Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
    }
}

pub struct BaiduField;
#[async_trait]
impl TranslateService for BaiduField {
    fn name(&self) -> &'static str {
        "baidu_field"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let appid = cfg_str(&ctx.config, "appid", "");
        let secret = cfg_str(&ctx.config, "secret", "");
        let field = cfg_str(&ctx.config, "field", "it");
        if appid.is_empty() || secret.is_empty() {
            return Err("请先配置百度翻译 appid 和 secret".into());
        }
        let salt = format!("ocri{}", now_millis());
        let sign_src = format!("{}{}{}{}{}", appid, text, salt, field, secret);
        let sign = format!("{:x}", md5::compute(sign_src.as_bytes()));
        let query = vec![
            ("q", text.to_string()),
            ("from", from.to_string()),
            ("to", to.to_string()),
            ("appid", appid),
            ("salt", salt),
            ("sign", sign),
            ("domain", field),
        ];
        let val = client
            .get_json(
                "https://fanyi-api.baidu.com/api/trans/vip/fieldtranslate",
                &[],
                &query,
            )
            .await
            .map_err(|e| e.friendly("baidu_field"))?;
        if let Some(arr) = val.get("trans_result").and_then(|x| x.as_array()) {
            let s = arr
                .iter()
                .filter_map(|x| x.get("dst").and_then(|y| y.as_str()))
                .collect::<Vec<_>>()
                .join("\n");
            if !s.trim().is_empty() {
                return Ok(TranslateResult::text("baidu_field", s.trim()));
            }
        }
        Err(format!("请求失败：{}", truncate(&val.to_string(), 160)))
    }
}

// Remaining services registered with explicit "not yet ported" error so UI shows clean status.
// ---------- Google Cloud Translation (official v2 API) ----------
pub struct GoogleCloud;
#[async_trait]
impl TranslateService for GoogleCloud {
    fn name(&self) -> &'static str {
        "google_cloud"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let key = cfg_str(&ctx.config, "apiKey", "");
        if key.trim().is_empty() {
            return Err("请先配置 Google Cloud Translation API Key".into());
        }
        let target = schema_of("google", to);
        let mut body = serde_json::Map::new();
        body.insert("q".into(), json!(text));
        body.insert("target".into(), json!(target));
        body.insert("format".into(), json!("text"));
        if from != "auto" {
            body.insert("source".into(), json!(schema_of("google", from)));
        }
        let headers = vec![
            ("content-type", "application/json".to_string()),
            ("accept", "application/json".to_string()),
        ];
        let query = vec![("key", key.trim().to_string())];
        let resp = client
            .send(
                reqwest::Method::POST,
                "https://translation.googleapis.com/language/translate/v2",
                &headers,
                &query,
                Some(reqwest::Body::from(Value::Object(body).to_string())),
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("google_cloud"))?;
        let val: Value = serde_json::from_str(&resp.text).unwrap_or_else(|_| json!({}));
        if !resp.status.is_success() {
            let msg = val
                .pointer("/error/message")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| truncate(&val.to_string(), 160));
            return Err(format!(
                "Google Cloud 翻译请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                msg
            ));
        }
        if let Some(t) = val
            .pointer("/data/translations/0/translatedText")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(TranslateResult::text("google_cloud", t.trim()));
        }
        Err(format!(
            "Google Cloud 翻译返回异常：{}",
            truncate(&val.to_string(), 160)
        ))
    }
}

// ---------- 火山翻译（免 Key） ----------
pub struct Volcengine;
fn volc_lang(key: &str) -> String {
    match key {
        "auto" => "detect".into(),
        "zh_cn" | "zh_tw" => "zh".into(),
        "pt_pt" | "pt_br" | "pt" => "pt".into(),
        "nb_no" | "nn_no" => "no".into(),
        other => other.into(),
    }
}

#[async_trait]
impl TranslateService for Volcengine {
    fn name(&self) -> &'static str {
        "volcengine"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        _ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let body = json!({
            "source_language": volc_lang(from),
            "target_language": volc_lang(to),
            "text": text
        });
        let headers = vec![
            ("content-type", "application/json".to_string()),
            ("accept", "application/json".to_string()),
            ("origin", "https://translate.volcengine.com".to_string()),
            ("referer", "https://translate.volcengine.com/".to_string()),
            (
                "user-agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/133.0.0.0 Safari/537.36"
                    .to_string(),
            ),
        ];
        let resp = client
            .send(
                reqwest::Method::POST,
                "https://translate.volcengine.com/crx/translate/v1/",
                &headers,
                &[],
                Some(reqwest::Body::from(body.to_string())),
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("volcengine"))?;
        let val: Value = serde_json::from_str(&resp.text).unwrap_or_else(|_| json!({}));
        if !resp.status.is_success() {
            return Err(format!(
                "火山翻译请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                truncate(&val.to_string(), 140)
            ));
        }
        if let Some(t) = val
            .get("translation")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(TranslateResult::text("volcengine", t.trim()));
        }
        let msg = val
            .pointer("/base_resp/status_message")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        Err(format!(
            "火山翻译返回异常{}：{}",
            if msg.is_empty() {
                String::new()
            } else {
                format!("：{msg}")
            },
            truncate(&val.to_string(), 140)
        ))
    }
}

// ---------- 腾讯翻译君（免 Key） ----------
pub struct Tencent;
fn tencent_lang(key: &str) -> String {
    match key {
        "zh_cn" | "zh_tw" => "zh".into(),
        "pt_pt" | "pt_br" | "pt" => "pt".into(),
        "nb_no" | "nn_no" => "no".into(),
        other => other.into(),
    }
}

fn guess_source_lang(text: &str, target: &str) -> String {
    let has_kana = text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
    let has_hangul = text.chars().any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c));
    let has_cjk = text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let src = if has_kana {
        "ja"
    } else if has_hangul {
        "ko"
    } else if has_cjk {
        "zh"
    } else {
        "en"
    };
    if src == target {
        if target == "zh" {
            "en".into()
        } else {
            "zh".into()
        }
    } else {
        src.into()
    }
}

#[async_trait]
impl TranslateService for Tencent {
    fn name(&self) -> &'static str {
        "tencent"
    }
    async fn translate(
        &self,
        client: &HttpClient,
        text: &str,
        from: &str,
        to: &str,
        ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        let target = tencent_lang(to);
        let source = if from == "auto" {
            if let Some(d) = ctx
                .detect
                .as_deref()
                .filter(|d| !d.is_empty() && *d != "auto")
            {
                tencent_lang(d)
            } else {
                guess_source_lang(text, &target)
            }
        } else {
            tencent_lang(from)
        };
        let candidate = format!("{}|{}", source, target);
        let query = vec![
            ("source", "auto".to_string()),
            ("target", "auto".to_string()),
            ("sourceText", text.to_string()),
            ("platform", "WeChat_APP".to_string()),
            ("guid", "oqdgX0SIwhvM0TmqzTHghWBvfk22".to_string()),
            ("candidateLangs", candidate),
        ];
        let headers = vec![
            (
                "user-agent",
                "Mozilla/5.0 (iPhone; CPU iPhone OS 16_3_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.32(0x18002035) NetType/WIFI Language/zh_TW"
                    .to_string(),
            ),
            ("accept", "application/json".to_string()),
            (
                "referer",
                "https://servicewechat.com/wxb1070eabc6f9107e/117/page-frame.html".to_string(),
            ),
        ];
        let resp = client
            .send(
                reqwest::Method::GET,
                "https://wxapp.translator.qq.com/api/translate",
                &headers,
                &query,
                None,
                Some(std::time::Duration::from_secs(15)),
            )
            .await
            .map_err(|e| e.friendly("tencent"))?;
        let val: Value = serde_json::from_str(&resp.text).unwrap_or_else(|_| json!({}));
        if !resp.status.is_success() {
            return Err(format!(
                "腾讯翻译君请求失败（HTTP {}）：{}",
                resp.status.as_u16(),
                truncate(&val.to_string(), 140)
            ));
        }
        if let Some(t) = val
            .get("targetText")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(TranslateResult::text("tencent", t.trim()));
        }
        Err(format!(
            "腾讯翻译君返回异常：{}",
            truncate(&val.to_string(), 160)
        ))
    }
}

pub struct NotImplemented(pub &'static str);
#[async_trait]
impl TranslateService for NotImplemented {
    fn name(&self) -> &'static str {
        self.0
    }
    async fn translate(
        &self,
        _client: &HttpClient,
        _text: &str,
        _from: &str,
        _to: &str,
        _ctx: &TranslateContext,
    ) -> Result<TranslateResult, String> {
        Err(format!("该服务将在后续批次移植到纯 Rust：{}", self.0))
    }
}

pub fn make(name: &str) -> Option<Box<dyn TranslateService>> {
    match name {
        "google" => Some(Box::new(Google)),
        "google2" => Some(Box::new(Google2)),
        "google_cloud" => Some(Box::new(GoogleCloud)),
        "geminipro" => Some(Box::new(Gemini)),
        "openai" => Some(Box::new(OpenAiLike {
            name: "openai",
            style: "openai",
        })),
        "chatglm" => Some(Box::new(OpenAiLike {
            name: "chatglm",
            style: "chatglm",
        })),
        "ollama" => Some(Box::new(OpenAiLike {
            name: "ollama",
            style: "ollama",
        })),
        "deepl" => Some(Box::new(DeepL)),
        "lingva" => Some(Box::new(Lingva)),
        "ecdict" => Some(Box::new(Ecdict)),
        "baidu" => Some(Box::new(Baidu)),
        "bing" => Some(Box::new(Bing)),
        "yandex" => Some(Box::new(Yandex)),
        "niutrans" => Some(Box::new(NiuTrans)),
        "caiyun" => Some(Box::new(Caiyun)),
        "transmart" => Some(Box::new(Transmart)),
        "volcengine" => Some(Box::new(Volcengine)),
        "tencent" => Some(Box::new(Tencent)),
        "baidu_field" => Some(Box::new(BaiduField)),
        other if crate::builtin_names().contains(&other) => {
            Some(Box::new(NotImplemented(leak_name(other))))
        }
        _ => None,
    }
}

fn leak_name(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

fn truncate(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_google_text_and_dictionary() {
        let text_json: Value =
            serde_json::from_str(r#"[[["你好","hello",null,null,10]],null,"en"]"#).unwrap();
        match parse_google_single(&text_json).unwrap() {
            TranslateData::Text(s) => assert_eq!(s, "你好"),
            _ => panic!("expected text"),
        }
        let dict_json: Value = serde_json::from_str(r#"[[["hello",null,null,null]],[["int.", ["int."], [["你好"],["喂"]], "hello"]],null,null,null,null,null,null,null,null,null,null,null,[[["hello world","你好世界"]]]]"#).unwrap();
        match parse_google_single(&dict_json).unwrap() {
            TranslateData::Dictionary { explanations, .. } => {
                assert_eq!(explanations.len(), 1);
                assert_eq!(explanations[0].trait_name, "int.");
                assert_eq!(explanations[0].explains, vec!["你好", "喂"]);
            }
            _ => panic!("expected dictionary"),
        }
    }

    #[test]
    fn chatglm_uses_bearer_auth_and_current_default_model() {
        assert_eq!(
            chatglm_auth_header(" id123.secret456 "),
            "Bearer id123.secret456"
        );
        assert_eq!(DEFAULT_CHATGLM_MODEL, "glm-4.7-flash");
        assert_eq!(DEFAULT_OPENAI_MODEL, "gpt-4o-mini");
    }

    #[test]
    fn deepl_reads_saved_api_key_and_maps_language_codes() {
        let cfg = json!({ "apiKey": "sk-test:fx" });
        let (key, kind) = deepl_api_settings(&cfg);
        assert_eq!(key, "sk-test:fx");
        assert_eq!(kind, "api");
        let cfg = json!({ "authKey": "sk-old:fx", "type": "api" });
        let (key, kind) = deepl_api_settings(&cfg);
        assert_eq!(key, "sk-old:fx");
        assert_eq!(kind, "api");
        assert_eq!(deepl_lang("zh_cn", true), "ZH-HANS");
        assert_eq!(deepl_lang("zh_cn", false), "ZH");
        assert_eq!(deepl_lang("zh_tw", true), "ZH-HANT");
        assert_eq!(deepl_lang("en", true), "EN-US");
        assert_eq!(deepl_lang("en", false), "EN");
        assert_eq!(deepl_lang("pt_pt", true), "PT-PT");
        assert_eq!(deepl_lang("ja", true), "JA");
        assert_eq!(
            deepl_endpoint("sk-free:fx"),
            "https://api-free.deepl.com/v2/translate"
        );
        assert_eq!(
            deepl_endpoint("sk-pro"),
            "https://api.deepl.com/v2/translate"
        );
    }

    #[tokio::test]
    #[ignore = "需要外网，手动运行验证免 Key 服务真实端点"]
    async fn live_free_services() {
        let client = HttpClient::new().unwrap();
        let ctx = TranslateContext {
            config: json!({}),
            detect: None,
        };
        let services: Vec<Box<dyn TranslateService>> =
            vec![Box::new(Bing), Box::new(Ecdict), Box::new(Lingva)];
        for svc in services {
            let name = svc.name();
            match svc.translate(&client, "fantasy", "en", "zh_cn", &ctx).await {
                Ok(r) => println!("{} => {}", name, translate_result_text(&r)),
                Err(e) => println!("{} => ERROR {}", name, e),
            }
        }
    }

    #[test]
    fn language_mapping() {
        assert_eq!(schema_of("google", "zh_cn"), "zh-CN");
        assert_eq!(schema_of("google", "auto"), "auto");
        assert_eq!(schema_of("baidu", "zh_tw"), "zh-TW");
    }
    #[test]
    fn openai_chat_url_does_not_double_v1() {
        assert_eq!(
            normalize_openai_chat_url("https://api.openai.com/v1")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_openai_chat_url("https://api.deepseek.com/v1/")
                .unwrap()
                .as_str(),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_openai_chat_url("https://api.openai.com")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_openai_chat_url("https://example.com/v1/chat/completions")
                .unwrap()
                .as_str(),
            "https://example.com/v1/chat/completions"
        );
    }

    #[test]
    fn gemini_endpoint_uses_configured_model() {
        assert_eq!(
            gemini_endpoint("https://generativelanguage.googleapis.com/v1beta", "gemini-3.5-flash-lite"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent"
        );
        assert_eq!(
            gemini_endpoint("https://generativelanguage.googleapis.com/v1beta/", "models/gemini-3.5-flash-lite"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent"
        );
        assert_eq!(
            gemini_endpoint("https://proxy.example.com/v1beta", ""),
            "https://proxy.example.com/v1beta/models/gemini-3.5-flash-lite:generateContent"
        );
        assert_eq!(
            gemini_endpoint(
                "https://proxy.example.com/custom:generateContent",
                "ignored"
            ),
            "https://proxy.example.com/custom:generateContent"
        );
    }

    #[tokio::test]
    async fn gemini_sends_selected_model_in_request_url() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(
                req.starts_with(
                    "POST /v1beta/models/gemini-3.5-flash-lite:generateContent?key=test-key "
                ),
                "request line: {}",
                req.lines().next().unwrap_or("")
            );
            let body = r#"{"candidates":[{"content":{"parts":[{"text":"你好"}]}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let client = HttpClient::new().unwrap();
        let ctx = TranslateContext {
            config: json!({
                "apiKey": "test-key",
                "model": "gemini-3.5-flash-lite",
                "requestPath": format!("http://{}/v1beta", addr)
            }),
            detect: None,
        };
        let result = Gemini
            .translate(&client, "hello", "en", "zh_cn", &ctx)
            .await
            .unwrap();
        server.join().unwrap();
        match result.data {
            TranslateData::Text(text) => assert_eq!(text, "你好"),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn google_rpc_parses_translation_and_chunks() {
        let inner = json!([null, [[["你好世界"]]], "zh-CN"]);
        let outer = json!([[
            "wrb.fr",
            "MkEWBc",
            inner.to_string(),
            null,
            null,
            null,
            "generic"
        ]]);
        let raw = format!(")]}}'\n\n{}", outer);
        let parsed = parse_google_rpc_response(&raw).unwrap();
        assert_eq!(
            extract_google_rpc_text(&parsed).as_deref(),
            Some("你好世界")
        );

        let chunked = json!([
            null,
            [[[
                "",
                null,
                null,
                null,
                null,
                [["你好", null], ["，", null], ["世界", null]]
            ]]],
            "zh-CN"
        ]);
        assert_eq!(
            extract_google_rpc_text(&chunked).as_deref(),
            Some("你好 ， 世界")
        );
        assert_eq!(schema_of("google", "zh_cn"), "zh-CN");
    }
}
