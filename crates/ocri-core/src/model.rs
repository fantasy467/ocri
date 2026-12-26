use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Language {
    pub code: String,
}

impl Language {
    pub fn new(code: impl Into<String>) -> Self {
        Self { code: code.into() }
    }
    pub fn auto() -> Self {
        Self::new("auto")
    }
    pub fn as_str(&self) -> &str {
        &self.code
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub text: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TranslateData {
    Text(String),
    Dictionary {
        pronunciations: Vec<Pronunciation>,
        explanations: Vec<Explanation>,
        associations: Vec<Association>,
        sentence: Vec<Sentence>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pronunciation {
    pub symbol: String,
    #[serde(default)]
    pub voice: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Explanation {
    pub trait_name: String,
    pub explains: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Association {
    #[serde(default)]
    pub word: String,
    #[serde(default)]
    pub explains: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sentence {
    pub source: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateResult {
    pub service: String,
    pub data: TranslateData,
    #[serde(default)]
    pub raw: serde_json::Value,
}

impl TranslateResult {
    pub fn text(service: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            data: TranslateData::Text(text.into()),
            raw: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServiceInstance {
    pub key: String,
    pub name: String,
    pub display: String,
    #[serde(flatten)]
    pub config: HashMap<String, serde_json::Value>,
}
