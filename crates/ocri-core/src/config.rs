use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Ocri JSON 配置（纯 Rust 版本自有格式）。
/// 位置：Windows 下为 `%APPDATA%/Ocri/config.json`，测试/便携模式可用 `$OCRI_CONFIG_DIR/config.json` 覆盖。
#[derive(Clone)]
pub struct Config {
    path: PathBuf,
    values: Arc<RwLock<serde_json::Map<String, Value>>>,
}

impl Config {
    pub fn load() -> Self {
        migrate_legacy_config();
        let path = config_path();
        let values = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Self {
            path,
            values: Arc::new(RwLock::new(values)),
        }
    }

    pub fn load_from(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let values = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Self {
            path,
            values: Arc::new(RwLock::new(values)),
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.values.read().ok().and_then(|v| v.get(key).cloned())
    }

    pub fn get_or(&self, key: &str, default: Value) -> Value {
        self.get(key).unwrap_or(default)
    }

    pub fn set(&self, key: &str, value: Value) {
        if let Ok(mut v) = self.values.write() {
            v.insert(key.to_string(), value);
        }
        self.save();
    }

    pub fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(values) = self.values.read() else {
            return;
        };
        let Ok(text) = serde_json::to_string_pretty(&*values) else {
            return;
        };
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    pub fn string(&self, key: &str, default: &str) -> String {
        self.get(key)
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| default.to_string())
    }

    pub fn bool(&self, key: &str, default: bool) -> bool {
        self.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
    }

    pub fn u64(&self, key: &str, default: u64) -> u64 {
        self.get(key).and_then(|v| v.as_u64()).unwrap_or(default)
    }

    pub fn translate_services(&self) -> Vec<String> {
        self.get("translate_service_list")
            .and_then(|v| v.as_array().cloned())
            .map(|a| {
                a.into_iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| {
                vec![
                    "google".into(),
                    "bing".into(),
                    "lingva".into(),
                    "ecdict".into(),
                ]
            })
    }

    /// 新版 OCR 服务列表（独立配置）；默认启用 Windows 系统 OCR。
    pub fn ocr_services(&self) -> Vec<String> {
        self.get("ocr_service_list")
            .and_then(|v| v.as_array().cloned())
            .map(|a| {
                a.into_iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec!["system".into()])
    }

    pub fn ocr_service_config(&self, instance_key: &str) -> Value {
        let name = service_name(instance_key);
        let mut map = self
            .get(instance_key)
            .and_then(|v| v.as_object().cloned())
            .or_else(|| self.get(name).and_then(|v| v.as_object().cloned()))
            .unwrap_or_default();
        if !map.contains_key("instanceName") {
            map.insert("instanceName".into(), json!(default_display_name(name)));
        }
        Value::Object(map)
    }

    /// Service instance config stored under its service key, e.g. "google" or "openai@ab12cd".
    pub fn service_config(&self, instance_key: &str) -> Value {
        let name = service_name(instance_key);
        let mut map = self
            .get(instance_key)
            .and_then(|v| v.as_object().cloned())
            .or_else(|| self.get(name).and_then(|v| v.as_object().cloned()))
            .unwrap_or_default();
        if !map.contains_key("instanceName") {
            map.insert("instanceName".into(), json!(default_display_name(name)));
        }
        Value::Object(map)
    }

    /// 纯 Rust 版自有内置代理配置。开启后所有网络请求固定走此代理，未开启则强制直连。
    pub fn proxy_config(&self) -> Option<(String, Option<String>, Option<String>)> {
        if !self.bool("proxy_enabled", false) {
            return None;
        }
        let host = self.string("proxy_host", "");
        let port = self.u64("proxy_port", 0);
        if host.trim().is_empty() || port == 0 || port > 65535 {
            return None;
        }
        let raw = host.trim().trim_end_matches('/');
        let (scheme, rest) = match raw.split_once("://") {
            Some((s, r)) if !s.is_empty() => (format!("{}://", s), r),
            _ => ("http://".to_string(), raw),
        };
        let rest = rest.trim_start_matches('/').trim_end_matches('/');
        if rest.is_empty() {
            return None;
        }
        // 如果地址里已经手写了端口（如 127.0.0.1:7890 或 [::1]:7890），不再重复追加端口。
        let authority = rest.split('/').next().unwrap_or(rest);
        let has_port = if let Some(after) = authority.rsplit_once(']').map(|(_, x)| x) {
            after.starts_with(':')
        } else {
            authority.contains(':')
        };
        let url = if has_port {
            format!("{}{}", scheme, rest)
        } else {
            format!("{}{}:{}", scheme, rest, port)
        };
        let user = self.string("proxy_username", "");
        let pass = self.string("proxy_password", "");
        Some((
            url,
            if user.is_empty() { None } else { Some(user) },
            if pass.is_empty() { None } else { Some(pass) },
        ))
    }

    pub fn print_debug(&self) -> String {
        let values = self
            .values
            .read()
            .map(|v| Value::Object(v.clone()))
            .unwrap_or(Value::Null);
        serde_json::to_string_pretty(&values).unwrap_or_default()
    }
}

pub fn service_name(instance_key: &str) -> &str {
    instance_key.split('@').next().unwrap_or(instance_key)
}

pub fn config_path() -> PathBuf {
    if let Ok(dir) = std::env::var("OCRI_CONFIG_DIR") {
        return PathBuf::from(dir).join("config.json");
    }
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Ocri").join("config.json")
}

/// 首次启动 Ocri 时，把旧版 `%APPDATA%/pot-rs` 下的配置和已下载离线包复制到 `%APPDATA%/Ocri`。
/// 旧目录保留作备份；若新配置已存在或设置了 `OCRI_CONFIG_DIR` 则跳过。
fn migrate_legacy_config() {
    if std::env::var_os("OCRI_CONFIG_DIR").is_some() {
        return;
    }
    let Some(base) = dirs::config_dir() else {
        return;
    };
    let new_dir = base.join("Ocri");
    let old_dir = base.join("pot-rs");
    if new_dir.join("config.json").exists() || !old_dir.join("config.json").is_file() {
        return;
    }
    let _ = copy_dir_recursive(&old_dir, &new_dir);
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if path.is_file() && !target.exists() {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

pub fn default_display_name(name: &str) -> &str {
    match name {
        "google" => "谷歌翻译",
        "geminipro" => "Gemini Pro",
        "openai" => "OpenAI",
        "chatglm" => "智谱 AI",
        "ollama" => "Ollama",
        "deepl" => "DeepL",
        "baidu" => "百度翻译",
        "baidu_field" => "百度词典",
        "bing" => "微软翻译",
        "bing_dict" => "Bing 词典",
        "alibaba" => "阿里翻译",
        "tencent" => "腾讯翻译君",
        "transmart" => "腾讯交互翻译",
        "volcengine" => "火山翻译",
        "niutrans" => "小牛翻译",
        "caiyun" => "彩云小译",
        "youdao" => "有道翻译",
        "cambridge_dict" => "剑桥词典",
        "yandex" => "Yandex",
        "lingva" => "Lingva / 备用翻译",
        "ecdict" => "ECDICT 英汉词典",
        "system" => "Windows 系统 OCR",
        "tesseract" => "Tesseract",
        "rapidocr" => "RapidOCR 增强识别",
        "ocr_space" => "OCR.space",
        "baidu_accurate" => "百度 OCR 高精度",
        "azure_vision" => "Azure AI Vision",
        "google_vision" => "Google Cloud Vision",
        "custom_openai_vision" => "自定义视觉 OCR",
        "custom_http_ocr" => "自定义 HTTP OCR",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_service_list_and_config() {
        let dir = std::env::temp_dir().join(format!("ocri-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("config.json");
        std::fs::write(
            &p,
            r#"{"translate_service_list":["google","openai@abc"],"google":{"custom_url":"x"}}"#,
        )
        .unwrap();
        let c = Config::load_from(&p);
        assert_eq!(c.translate_services(), vec!["google", "openai@abc"]);
        assert_eq!(c.service_config("openai@abc")["instanceName"], "OpenAI");
        assert_eq!(c.service_config("google")["custom_url"], "x");
    }
}

#[cfg(test)]
mod proxy_tests {
    use super::*;

    #[test]
    fn proxy_config_builds_url() {
        let dir = std::env::temp_dir().join(format!("ocri-core-proxy-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let c = Config::load_from(dir);
        c.set("proxy_enabled", serde_json::json!(true));
        c.set("proxy_host", serde_json::json!("127.0.0.1"));
        c.set("proxy_port", serde_json::json!(7890));
        assert_eq!(c.proxy_config().unwrap().0, "http://127.0.0.1:7890");
        c.set("proxy_host", serde_json::json!("socks5://127.0.0.1"));
        c.set("proxy_port", serde_json::json!(10808));
        assert_eq!(c.proxy_config().unwrap().0, "socks5://127.0.0.1:10808");
        c.set("proxy_host", serde_json::json!("http://127.0.0.1:8080"));
        c.set("proxy_port", serde_json::json!(7890));
        assert_eq!(c.proxy_config().unwrap().0, "http://127.0.0.1:8080");
        c.set("proxy_host", serde_json::json!("[::1]"));
        c.set("proxy_port", serde_json::json!(7890));
        assert_eq!(c.proxy_config().unwrap().0, "http://[::1]:7890");
        c.set("proxy_enabled", serde_json::json!(false));
        assert!(c.proxy_config().is_none());
    }
}
