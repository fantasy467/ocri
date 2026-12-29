//! ocri-engine：无 UI 的应用服务层。
//! 负责翻译调度辅助、OCR 回退链、设置表单校验与写回、代理/HTTP 客户端重建；
//! 不依赖 GPUI、Win32 窗口或任何 UI 框架，可直接被独立前端或测试复用。

mod client;
mod ocr;
mod selftest;
mod services;
mod settings;

pub use client::{client_from_config, try_client_from_config, HttpClient};
pub use ocr::{recognize_chain, OcrOutcome};
pub use ocri_ocr::packages as ocr_packs;
pub use ocri_ocr::rapidocr::idle_tick as rapidocr_idle_tick;
pub use selftest::{test_ocr_service, test_translate_service};
pub use services::{idle_cards, service_display, translate_one, ServiceCardMeta};
pub use settings::{
    toggle_states, CustomOcrForm, CustomTranslateForm, SaveReport, SettingsForm, DEFAULT_HOTKEY,
    DEFAULT_INPUT_TRANSLATE_HOTKEY, DEFAULT_PIN_HOTKEY, DEFAULT_SCREENSHOT_HOTKEY,
    DEFAULT_SELECTION_TRANSLATE_HOTKEY, OCR_CHOICES, TRANSLATE_CHOICES,
};
