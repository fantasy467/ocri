//! 设置表单模型：把设置页的编辑值收敛成纯数据结构，统一负责校验、默认值与写回配置。
//! UI 只负责把控件值收集成 `SettingsForm`，不再直接拼接 Configuration JSON。

use ocri_core::Config;
use serde_json::json;

/// 设置页展示并可切换的 OCR 服务（顺序即回退链顺序）。
pub const OCR_CHOICES: &[(&str, &str)] = &[
    ("system", "Windows 系统 OCR"),
    ("tesseract", "Tesseract 本地 OCR"),
    ("rapidocr", "RapidOCR 增强识别"),
    ("ocr_space", "OCR.space"),
    ("baidu_accurate", "百度 OCR 高精度"),
    ("tencent_accurate", "腾讯云 OCR 高精度"),
    ("azure_vision", "Azure AI Vision"),
    ("google_vision", "Google Cloud Vision"),
    ("custom_openai_vision", "自定义视觉 OCR"),
    ("custom_http_ocr", "自定义 HTTP OCR"),
];

/// 设置页展示并可切换的翻译服务。
pub const TRANSLATE_CHOICES: &[(&str, &str)] = &[
    ("google", "谷歌翻译"),
    ("google2", "谷歌翻译 2"),
    ("google_cloud", "Google Cloud 翻译"),
    ("bing", "微软翻译"),
    ("lingva", "Lingva / 备用翻译"),
    ("ecdict", "ECDICT 英汉词典"),
    ("volcengine", "火山翻译"),
    ("tencent", "腾讯翻译君"),
    ("transmart", "腾讯交互翻译"),
    ("caiyun", "彩云小译"),
    ("chatglm", "智谱 AI"),
    ("geminipro", "Gemini"),
    ("openai", "OpenAI 兼容"),
    ("deepl", "DeepL"),
];

pub const DEFAULT_HOTKEY: &str = "Alt+Shift+O";
pub const DEFAULT_SCREENSHOT_HOTKEY: &str = "Alt+Shift+S";
pub const DEFAULT_PIN_HOTKEY: &str = "Alt+Shift+P";
pub const DEFAULT_INPUT_TRANSLATE_HOTKEY: &str = "Alt+Shift+T";
pub const DEFAULT_SELECTION_TRANSLATE_HOTKEY: &str = "Alt+Shift+D";

fn cfg_str(config: &Config, key: &str, field: &str, default: &str) -> String {
    config
        .get(key)
        .and_then(|v| v.get(field).and_then(|x| x.as_str()).map(|x| x.to_string()))
        .unwrap_or_else(|| default.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomTranslateForm {
    pub id: String,
    pub name: String,
    pub request_path: String,
    pub api_key: String,
    pub model: String,
}

impl CustomTranslateForm {
    pub fn key(&self) -> String {
        format!("openai@{}", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomOcrForm {
    pub id: String,
    pub template: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub body_template: String,
    pub text_path: String,
}

impl CustomOcrForm {
    pub fn key(&self) -> String {
        format!("{}@{}", self.template, self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsForm {
    pub auto_start: bool,
    pub proxy_enabled: bool,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub ocr_enabled: Vec<String>,
    pub translate_enabled: Vec<String>,
    pub ocr_space_key: String,
    pub baidu_id: String,
    pub baidu_secret: String,
    pub tencent_id: String,
    pub tencent_key: String,
    pub azure_endpoint: String,
    pub azure_key: String,
    pub google_vision_key: String,
    pub vision_base: String,
    pub vision_key: String,
    pub vision_model: String,
    pub tess_language: String,
    pub custom_http_url: String,
    pub custom_http_key: String,
    pub custom_http_body: String,
    pub custom_http_path: String,
    pub chatglm_key: String,
    pub chatglm_model: String,
    pub gemini_key: String,
    pub gemini_model: String,
    pub openai_base: String,
    pub openai_key: String,
    pub openai_model: String,
    pub deepl_key: String,
    pub google_cloud_key: String,
    pub custom_translate: Vec<CustomTranslateForm>,
    pub custom_ocr: Vec<CustomOcrForm>,
    pub hotkey: String,
    pub screenshot_enabled: bool,
    pub screenshot_hotkey: String,
    pub pin_hotkey: String,
    pub input_translate_hotkey: String,
    pub selection_translate_hotkey: String,
    pub screenshot_save_dir: String,
    pub screenshot_save_to_file: bool,
}

fn json_str(v: &serde_json::Value, key: &str, default: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|x| x.to_string())
        .unwrap_or_else(|| default.to_string())
}

fn load_custom_translate(config: &Config) -> Vec<CustomTranslateForm> {
    if let Some(arr) = config
        .get("custom_translate_services")
        .and_then(|v| v.as_array().cloned())
    {
        return arr
            .into_iter()
            .filter_map(|item| {
                let id = json_str(&item, "id", "");
                if id.is_empty() {
                    return None;
                }
                Some(CustomTranslateForm {
                    id,
                    name: json_str(&item, "name", "OpenAI 兼容"),
                    request_path: json_str(&item, "requestPath", "https://api.openai.com/v1"),
                    api_key: json_str(&item, "apiKey", ""),
                    model: json_str(&item, "model", "gpt-4o-mini"),
                })
            })
            .collect();
    }
    // 兼容旧配置中直接写在 translate_service_list 的 openai@xxx 实例。
    let mut out = Vec::new();
    for key in config.translate_services() {
        if !key.contains('@') || ocri_core::config::service_name(&key) != "openai" {
            continue;
        }
        let id = key
            .split_once('@')
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let cfg = config.service_config(&key);
        out.push(CustomTranslateForm {
            id,
            name: json_str(&cfg, "instanceName", "OpenAI 兼容"),
            request_path: json_str(&cfg, "requestPath", "https://api.openai.com/v1"),
            api_key: json_str(&cfg, "apiKey", ""),
            model: json_str(&cfg, "model", "gpt-4o-mini"),
        });
    }
    out
}

fn load_custom_ocr(config: &Config) -> Vec<CustomOcrForm> {
    config
        .get("custom_ocr_services")
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|item| {
                    let id = json_str(&item, "id", "");
                    if id.is_empty() {
                        return None;
                    }
                    let template = json_str(&item, "template", "custom_openai_vision");
                    let base = if template == "custom_http_ocr" {
                        json_str(&item, "url", &json_str(&item, "baseUrl", ""))
                    } else {
                        json_str(
                            &item,
                            "baseUrl",
                            &json_str(&item, "url", "https://api.openai.com/v1"),
                        )
                    };
                    let model_default = if template == "custom_http_ocr" {
                        ""
                    } else {
                        "gpt-4o-mini"
                    };
                    Some(CustomOcrForm {
                        id,
                        template,
                        name: json_str(&item, "name", "自定义视觉 OCR"),
                        base_url: base,
                        api_key: json_str(&item, "apiKey", ""),
                        model: json_str(&item, "model", model_default),
                        body_template: json_str(&item, "bodyTemplate", ""),
                        text_path: json_str(&item, "textPath", ""),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl SettingsForm {
    /// 从当前配置生成表单初值（空配置使用内置默认值，不读取旧 Ocri 配置）。
    pub fn from_config(config: &Config) -> Self {
        let port_val = config.u64("proxy_port", 0);
        Self {
            auto_start: config.bool("auto_start", true),
            proxy_enabled: config.bool("proxy_enabled", false),
            proxy_host: config.string("proxy_host", ""),
            proxy_port: if port_val == 0 {
                String::new()
            } else {
                port_val.to_string()
            },
            proxy_user: config.string("proxy_username", ""),
            proxy_pass: config.string("proxy_password", ""),
            ocr_enabled: config.ocr_services(),
            translate_enabled: config.translate_services(),
            ocr_space_key: cfg_str(config, "ocr_space", "apiKey", ""),
            baidu_id: cfg_str(config, "baidu_accurate", "client_id", ""),
            baidu_secret: cfg_str(config, "baidu_accurate", "client_secret", ""),
            tencent_id: cfg_str(config, "tencent_accurate", "secret_id", ""),
            tencent_key: cfg_str(config, "tencent_accurate", "secret_key", ""),
            azure_endpoint: cfg_str(config, "azure_vision", "endpoint", ""),
            azure_key: cfg_str(config, "azure_vision", "apiKey", ""),
            google_vision_key: cfg_str(config, "google_vision", "apiKey", ""),
            vision_base: cfg_str(
                config,
                "custom_openai_vision",
                "baseUrl",
                "https://api.openai.com/v1",
            ),
            vision_key: cfg_str(config, "custom_openai_vision", "apiKey", ""),
            vision_model: cfg_str(config, "custom_openai_vision", "model", ""),
            tess_language: cfg_str(config, "tesseract", "language", ""),
            custom_http_url: cfg_str(config, "custom_http_ocr", "url", ""),
            custom_http_key: cfg_str(config, "custom_http_ocr", "apiKey", ""),
            custom_http_body: cfg_str(config, "custom_http_ocr", "bodyTemplate", ""),
            custom_http_path: cfg_str(config, "custom_http_ocr", "textPath", ""),
            chatglm_key: cfg_str(config, "chatglm", "apiKey", ""),
            chatglm_model: cfg_str(config, "chatglm", "model", "glm-4.7-flash"),
            gemini_key: cfg_str(config, "geminipro", "apiKey", ""),
            gemini_model: cfg_str(config, "geminipro", "model", "gemini-3.5-flash-lite"),
            openai_base: cfg_str(config, "openai", "requestPath", "https://api.openai.com/v1"),
            openai_key: cfg_str(config, "openai", "apiKey", ""),
            openai_model: cfg_str(config, "openai", "model", "gpt-4o-mini"),
            deepl_key: {
                let auth = cfg_str(config, "deepl", "authKey", "");
                if auth.trim().is_empty() {
                    cfg_str(config, "deepl", "apiKey", "")
                } else {
                    auth
                }
            },
            google_cloud_key: cfg_str(config, "google_cloud", "apiKey", ""),
            custom_translate: load_custom_translate(config),
            custom_ocr: load_custom_ocr(config),
            hotkey: config.string("ocr_hotkey", DEFAULT_HOTKEY),
            screenshot_enabled: config.bool("screenshot_enabled", false),
            screenshot_hotkey: config.string("screenshot_hotkey", DEFAULT_SCREENSHOT_HOTKEY),
            pin_hotkey: config.string("pin_hotkey", DEFAULT_PIN_HOTKEY),
            input_translate_hotkey: config
                .string("input_translate_hotkey", DEFAULT_INPUT_TRANSLATE_HOTKEY),
            selection_translate_hotkey: config.string(
                "selection_translate_hotkey",
                DEFAULT_SELECTION_TRANSLATE_HOTKEY,
            ),
            screenshot_save_dir: config.string("screenshot_save_dir", ""),
            screenshot_save_to_file: config.bool("screenshot_save_to_file", false),
        }
    }

    pub fn proxy_port_number(&self) -> u64 {
        self.proxy_port.trim().parse().unwrap_or(0)
    }

    /// 写回配置并返回校验报告。无有效 OCR/翻译服务时回退到默认免费服务。
    pub fn apply(&self, config: &Config) -> SaveReport {
        config.set("auto_start", json!(self.auto_start));
        config.set("proxy_enabled", json!(self.proxy_enabled));
        config.set("proxy_host", json!(self.proxy_host.trim()));
        config.set("proxy_port", json!(self.proxy_port_number()));
        config.set("proxy_username", json!(self.proxy_user));
        config.set("proxy_password", json!(self.proxy_pass));

        // OCR 只能单选：始终只写入第一个选中的 OCR，空列表回退到系统 OCR。
        let ocr_key = self
            .ocr_enabled
            .first()
            .cloned()
            .unwrap_or_else(|| "system".to_string());
        config.set("ocr_service_list", json!([ocr_key]));
        config.set(
            "ocr_space",
            json!({ "instanceName": "OCR.space", "apiKey": self.ocr_space_key }),
        );
        let baidu_cfg = json!({
            "client_id": self.baidu_id,
            "client_secret": self.baidu_secret,
        });
        let mut b1 = baidu_cfg.clone();
        b1["instanceName"] = json!("百度 OCR 高精度");
        config.set("baidu_accurate", b1);
        let mut b2 = baidu_cfg;
        b2["instanceName"] = json!("百度 OCR 通用版");
        config.set("baidu", b2);
        config.set(
            "tencent_accurate",
            json!({
                "instanceName": "腾讯云 OCR 高精度",
                "secret_id": self.tencent_id.trim(),
                "secret_key": self.tencent_key.trim(),
            }),
        );
        config.set(
            "tesseract",
            json!({
                "instanceName": "Tesseract 本地 OCR",
                "language": self.tess_language.trim(),
            }),
        );
        config.set(
            "azure_vision",
            json!({
                "instanceName": "Azure AI Vision",
                "endpoint": self.azure_endpoint.trim(),
                "apiKey": self.azure_key,
            }),
        );
        config.set(
            "google_vision",
            json!({
                "instanceName": "Google Cloud Vision",
                "apiKey": self.google_vision_key,
            }),
        );
        config.set(
            "custom_openai_vision",
            json!({
                "instanceName": "自定义视觉 OCR",
                "baseUrl": self.vision_base.trim(),
                "apiKey": self.vision_key,
                "model": self.vision_model.trim(),
            }),
        );
        config.set(
            "custom_http_ocr",
            json!({
                "instanceName": "自定义 HTTP OCR",
                "url": self.custom_http_url.trim(),
                "apiKey": self.custom_http_key,
                "bodyTemplate": self.custom_http_body,
                "textPath": self.custom_http_path.trim(),
            }),
        );

        // 保留已有的自定义卡片顺序：先按当前配置顺序过滤仍启用的服务，
        // 再把本次新启用的服务追加到末尾；只有全部关闭时才回退到默认谷歌翻译。
        // 设置页的开关列表是固定顺序，如果直接写回 self.translate_enabled 会覆盖用户拖动后的顺序。
        let previous_order = config.translate_services();
        let requested = &self.translate_enabled;
        let mut tr_list: Vec<String> = previous_order
            .into_iter()
            .filter(|key| requested.iter().any(|k| k == key))
            .collect();
        for key in requested {
            if !tr_list.contains(key) {
                tr_list.push(key.clone());
            }
        }
        if tr_list.is_empty() {
            tr_list.push("google".to_string());
        }
        config.set("translate_service_list", json!(tr_list));
        config.set(
            "chatglm",
            json!({
                "instanceName": "智谱 AI",
                "apiKey": self.chatglm_key,
                "model": self.chatglm_model.trim(),
            }),
        );
        config.set(
            "geminipro",
            json!({
                "instanceName": "Gemini",
                "apiKey": self.gemini_key,
                "model": self.gemini_model.trim(),
            }),
        );
        config.set(
            "openai",
            json!({
                "instanceName": "OpenAI 兼容",
                "requestPath": self.openai_base.trim(),
                "apiKey": self.openai_key,
                "model": self.openai_model.trim(),
            }),
        );
        config.set(
            "deepl",
            json!({
                "instanceName": "DeepL",
                // 统一走官方 API：适配器同时兼容旧配置里的 authKey / apiKey。
                "type": "api",
                "apiKey": self.deepl_key.trim(),
                "authKey": self.deepl_key.trim(),
            }),
        );
        config.set(
            "google_cloud",
            json!({
                "instanceName": "Google Cloud 翻译",
                "apiKey": self.google_cloud_key.trim(),
            }),
        );
        let custom_tr_json: Vec<serde_json::Value> = self
            .custom_translate
            .iter()
            .map(|item| {
                json!({
                    "id": item.id,
                    "name": item.name,
                    "requestPath": item.request_path.trim(),
                    "apiKey": item.api_key,
                    "model": item.model.trim(),
                })
            })
            .collect();
        config.set("custom_translate_services", json!(custom_tr_json));
        for item in &self.custom_translate {
            let key = item.key();
            config.set(
                &key,
                json!({
                    "instanceName": item.name.trim(),
                    "requestPath": item.request_path.trim(),
                    "apiKey": item.api_key,
                    "model": item.model.trim(),
                }),
            );
        }
        let custom_ocr_json: Vec<serde_json::Value> = self
            .custom_ocr
            .iter()
            .map(|item| {
                if item.template == "custom_http_ocr" {
                    json!({
                        "id": item.id,
                        "template": item.template,
                        "name": item.name,
                        "url": item.base_url.trim(),
                        "apiKey": item.api_key,
                        "model": item.model.trim(),
                        "bodyTemplate": item.body_template,
                        "textPath": item.text_path.trim(),
                    })
                } else {
                    json!({
                        "id": item.id,
                        "template": item.template,
                        "name": item.name,
                        "baseUrl": item.base_url.trim(),
                        "apiKey": item.api_key,
                        "model": item.model.trim(),
                    })
                }
            })
            .collect();
        config.set("custom_ocr_services", json!(custom_ocr_json));
        for item in &self.custom_ocr {
            let key = item.key();
            if item.template == "custom_http_ocr" {
                config.set(
                    &key,
                    json!({
                        "instanceName": item.name.trim(),
                        "url": item.base_url.trim(),
                        "apiKey": item.api_key,
                        "bodyTemplate": item.body_template,
                        "textPath": item.text_path.trim(),
                    }),
                );
            } else {
                config.set(
                    &key,
                    json!({
                        "instanceName": item.name.trim(),
                        "baseUrl": item.base_url.trim(),
                        "apiKey": item.api_key,
                        "model": item.model.trim(),
                    }),
                );
            }
        }
        let hotkey = self.hotkey.trim();
        let hotkey = if hotkey.is_empty() {
            DEFAULT_HOTKEY
        } else {
            hotkey
        };
        config.set("ocr_hotkey", json!(hotkey));
        let screenshot_hotkey = self.screenshot_hotkey.trim();
        let screenshot_hotkey = if screenshot_hotkey.is_empty() {
            DEFAULT_SCREENSHOT_HOTKEY
        } else {
            screenshot_hotkey
        };
        config.set("screenshot_hotkey", json!(screenshot_hotkey));
        let pin_hotkey = self.pin_hotkey.trim();
        let pin_hotkey = if pin_hotkey.is_empty() {
            DEFAULT_PIN_HOTKEY
        } else {
            pin_hotkey
        };
        config.set("pin_hotkey", json!(pin_hotkey));
        let input_translate_hotkey = self.input_translate_hotkey.trim();
        let input_translate_hotkey = if input_translate_hotkey.is_empty() {
            DEFAULT_INPUT_TRANSLATE_HOTKEY
        } else {
            input_translate_hotkey
        };
        config.set("input_translate_hotkey", json!(input_translate_hotkey));
        let selection_translate_hotkey = self.selection_translate_hotkey.trim();
        let selection_translate_hotkey = if selection_translate_hotkey.is_empty() {
            DEFAULT_SELECTION_TRANSLATE_HOTKEY
        } else {
            selection_translate_hotkey
        };
        config.set(
            "selection_translate_hotkey",
            json!(selection_translate_hotkey),
        );
        config.set("screenshot_enabled", json!(self.screenshot_enabled));
        config.set(
            "screenshot_save_dir",
            json!(self.screenshot_save_dir.trim()),
        );
        config.set(
            "screenshot_save_to_file",
            json!(self.screenshot_save_to_file),
        );

        SaveReport {
            proxy_error: self.proxy_enabled && config.proxy_config().is_none(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveReport {
    pub proxy_error: bool,
}

impl SaveReport {
    pub fn status_message(&self) -> &'static str {
        if self.proxy_error {
            "已保存，但代理配置无效：请填写代理地址和 1-65535 端口，填好后再点保存"
        } else {
            "已保存并生效（快捷键修改需重启应用）"
        }
    }
}

/// 根据目录生成开关状态列表，供设置页渲染与收集。
pub fn toggle_states(choices: &[(&str, &str)], enabled: &[String]) -> Vec<(String, bool)> {
    choices
        .iter()
        .map(|(id, _)| (id.to_string(), enabled.iter().any(|x| x == id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(tag: &str) -> Config {
        let path = std::env::temp_dir().join(format!(
            "ocri-engine-settings-{}-{}.json",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        Config::load_from(path)
    }

    #[test]
    fn form_defaults_and_apply_roundtrip() {
        let config = temp_config("roundtrip");
        let mut form = SettingsForm::from_config(&config);
        assert_eq!(form.proxy_port, "");
        assert_eq!(form.hotkey, DEFAULT_HOTKEY);
        assert_eq!(form.ocr_enabled, vec!["system"]);
        assert!(form.auto_start);
        assert!(form.translate_enabled.contains(&"google".to_string()));
        form.ocr_enabled = vec!["tencent_accurate".into()];
        form.auto_start = false;
        form.tencent_id = "AKID".into();
        form.tencent_key = "SKEY".into();
        form.tess_language = "chi_sim+eng".into();
        form.custom_http_url = "https://example.com/ocr".into();
        form.custom_http_body = "{\"image\":\"{{image_base64}}\"}".into();
        form.custom_http_path = "data.text".into();
        let report = form.apply(&config);
        assert!(!report.proxy_error);
        let loaded = SettingsForm::from_config(&config);
        assert_eq!(form, loaded);
        assert_eq!(config.ocr_services(), vec!["tencent_accurate"]);
        assert!(!config.bool("auto_start", true));
        assert_eq!(
            config.ocr_service_config("custom_http_ocr")["textPath"],
            "data.text"
        );
        assert_eq!(
            config.ocr_service_config("tencent_accurate")["secret_id"],
            "AKID"
        );
    }

    #[test]
    fn form_apply_sets_proxy_and_validates_port() {
        let config = temp_config("proxy");
        let mut form = SettingsForm::from_config(&config);
        form.proxy_enabled = true;
        form.proxy_host = "  socks5://127.0.0.1  ".into();
        form.proxy_port = "10808".into();
        let report = form.apply(&config);
        assert!(!report.proxy_error);
        assert_eq!(config.proxy_config().unwrap().0, "socks5://127.0.0.1:10808");

        form.proxy_port = "0".into();
        let report = form.apply(&config);
        assert!(report.proxy_error);
        assert!(config.proxy_config().is_none());
    }

    #[test]
    fn form_apply_keeps_only_first_ocr() {
        let config = temp_config("single-ocr");
        let mut form = SettingsForm::from_config(&config);
        form.ocr_enabled = vec!["system".into(), "ocr_space".into(), "tesseract".into()];
        form.apply(&config);
        assert_eq!(config.ocr_services(), vec!["system"]);
    }

    #[test]
    fn form_apply_fallbacks_and_hotkey() {
        let config = temp_config("fallback");
        let mut form = SettingsForm::from_config(&config);
        form.ocr_enabled.clear();
        form.translate_enabled.clear();
        form.hotkey = "   ".into();
        form.apply(&config);
        assert_eq!(config.ocr_services(), vec!["system"]);
        assert_eq!(config.translate_services(), vec!["google"]);
        assert_eq!(config.string("ocr_hotkey", ""), DEFAULT_HOTKEY);
        form.screenshot_hotkey = "  ".into();
        form.pin_hotkey = "  ".into();
        form.apply(&config);
        assert_eq!(
            config.string("screenshot_hotkey", ""),
            DEFAULT_SCREENSHOT_HOTKEY
        );
        assert_eq!(config.string("pin_hotkey", ""), DEFAULT_PIN_HOTKEY);
        form.input_translate_hotkey = " ".into();
        form.selection_translate_hotkey = " ".into();
        form.apply(&config);
        assert_eq!(
            config.string("input_translate_hotkey", ""),
            DEFAULT_INPUT_TRANSLATE_HOTKEY
        );
        assert_eq!(
            config.string("selection_translate_hotkey", ""),
            DEFAULT_SELECTION_TRANSLATE_HOTKEY
        );
    }

    #[test]
    fn screenshot_settings_roundtrip() {
        let config = temp_config("screenshot");
        let mut form = SettingsForm::from_config(&config);
        assert!(!form.screenshot_enabled);
        form.screenshot_enabled = true;
        form.screenshot_hotkey = "Alt+Shift+X".into();
        form.pin_hotkey = "Alt+Shift+V".into();
        form.screenshot_save_dir = "D:\\Shots".into();
        form.input_translate_hotkey = "Alt+Shift+I".into();
        form.selection_translate_hotkey = "Alt+Shift+K".into();
        form.screenshot_save_to_file = true;
        form.apply(&config);
        let loaded = SettingsForm::from_config(&config);
        assert_eq!(form, loaded);
        assert!(loaded.screenshot_enabled);
        assert!(loaded.screenshot_save_to_file);
        assert_eq!(loaded.screenshot_save_dir, "D:\\Shots");
        assert_eq!(loaded.input_translate_hotkey, "Alt+Shift+I");
        assert_eq!(loaded.selection_translate_hotkey, "Alt+Shift+K");
    }

    #[test]
    fn deepl_and_chatglm_form_roundtrip() {
        let config = temp_config("ai-services");
        let mut form = SettingsForm::from_config(&config);
        assert_eq!(form.chatglm_model, "glm-4.7-flash");
        form.deepl_key = "sk-deepl:fx".into();
        form.chatglm_key = "id123.secret456".into();
        form.chatglm_model = "glm-4.7-flash".into();
        form.gemini_key = "gem-key".into();
        form.gemini_model = "gemini-3.5-flash-lite".into();
        form.openai_base = "https://api.deepseek.com/v1".into();
        form.openai_key = "sk-openai".into();
        form.openai_model = "deepseek-chat".into();
        form.translate_enabled = vec![
            "chatglm".into(),
            "geminipro".into(),
            "openai".into(),
            "deepl".into(),
        ];
        form.apply(&config);
        let loaded = SettingsForm::from_config(&config);
        assert_eq!(form, loaded);
        let deepl = config.service_config("deepl");
        assert_eq!(deepl["type"], "api");
        assert_eq!(deepl["authKey"], "sk-deepl:fx");
        assert_eq!(deepl["apiKey"], "sk-deepl:fx");
        assert_eq!(config.service_config("chatglm")["model"], "glm-4.7-flash");
        assert_eq!(
            config.service_config("geminipro")["model"],
            "gemini-3.5-flash-lite"
        );
        assert_eq!(config.service_config("openai")["model"], "deepseek-chat");
    }

    #[test]
    fn apply_preserves_custom_translate_card_order() {
        let config = temp_config("card-order");
        let mut form = SettingsForm::from_config(&config);
        // 模拟设置页固定顺序收集出来的 translate_enabled：不能覆盖已有配置顺序。
        config.set(
            "translate_service_list",
            json!(["ecdict", "geminipro", "google"]),
        );
        form.translate_enabled = vec!["google".into(), "ecdict".into(), "geminipro".into()];
        form.apply(&config);
        assert_eq!(
            config.translate_services(),
            vec!["ecdict", "geminipro", "google"]
        );

        // 开关切换：停用 gemini 后保留 ecdict/google 的相对顺序。
        form.translate_enabled = vec!["google".into(), "ecdict".into()];
        form.apply(&config);
        assert_eq!(config.translate_services(), vec!["ecdict", "google"]);

        // 新启用的服务追加在末尾，不打乱已有顺序。
        form.translate_enabled = vec!["chatglm".into(), "google".into(), "ecdict".into()];
        form.apply(&config);
        assert_eq!(
            config.translate_services(),
            vec!["ecdict", "google", "chatglm"]
        );
        // 重新从磁盘加载配置（重启软件）后顺序仍然保留。
        let reloaded = Config::load_from(config.path().clone());
        assert_eq!(
            reloaded.translate_services(),
            vec!["ecdict", "google", "chatglm"]
        );
    }

    #[test]
    fn custom_translate_and_ocr_instances_roundtrip() {
        let config = temp_config("custom-services");
        let mut form = SettingsForm::from_config(&config);
        form.custom_translate.push(CustomTranslateForm {
            id: "abc123".into(),
            name: "我的 OpenAI".into(),
            request_path: "https://example.com/v1".into(),
            api_key: "sk-test".into(),
            model: "gpt-4o-mini".into(),
        });
        form.translate_enabled = vec!["bing".into(), "openai@abc123".into()];
        form.custom_ocr.push(CustomOcrForm {
            id: "ocr1".into(),
            template: "custom_openai_vision".into(),
            name: "我的视觉 OCR".into(),
            base_url: "https://example.com/v1".into(),
            api_key: "sk-vision".into(),
            model: "qwen-vl-plus".into(),
            body_template: String::new(),
            text_path: String::new(),
        });
        form.ocr_enabled = vec!["custom_openai_vision@ocr1".into()];
        let report = form.apply(&config);
        assert!(!report.proxy_error);
        assert!(config
            .translate_services()
            .contains(&"openai@abc123".to_string()));
        assert_eq!(
            config.service_config("openai@abc123")["instanceName"],
            "我的 OpenAI"
        );
        assert_eq!(
            config.ocr_service_config("custom_openai_vision@ocr1")["model"],
            "qwen-vl-plus"
        );
        let loaded = SettingsForm::from_config(&config);
        assert_eq!(loaded.custom_translate, form.custom_translate);
        assert_eq!(loaded.custom_ocr, form.custom_ocr);
        assert_eq!(loaded.ocr_enabled, vec!["custom_openai_vision@ocr1"]);
    }
}
