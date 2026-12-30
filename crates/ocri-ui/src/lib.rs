pub mod components;
mod fonts;
mod gallery;
mod gpui_font;
pub mod theme;
mod update;
mod views;

use crate::components::lang_select::LangMenuFrame;
use crate::theme::animation::Spring;
use crate::theme::tokens::{motion, palette_by_id, ColorTokens, DEFAULT_PALETTE_ID};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use ocri_core::{Config, TranslateData};
use ocri_engine::{
    client_from_config, idle_cards, recognize_chain, translate_one, CustomOcrForm,
    CustomTranslateForm, HttpClient, SettingsForm, DEFAULT_HOTKEY, DEFAULT_INPUT_TRANSLATE_HOTKEY,
    DEFAULT_PIN_HOTKEY, DEFAULT_SCREENSHOT_HOTKEY, DEFAULT_SELECTION_TRANSLATE_HOTKEY,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct OcriAssets;

impl AssetSource for OcriAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "ocri/donate/alipay.png" => Ok(Some(Cow::Borrowed(
                &include_bytes!("../assets/donate/alipay.png")[..],
            ))),
            "ocri/donate/wechat.png" => Ok(Some(Cow::Borrowed(
                &include_bytes!("../assets/donate/wechat.png")[..],
            ))),
            _ => gpui_kit::assets::AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = gpui_kit::assets::AllAssets.list(path)?;
        for p in ["ocri/donate/alipay.png", "ocri/donate/wechat.png"] {
            if p.starts_with(path) {
                out.push(p.into());
            }
        }
        Ok(out)
    }
}

pub fn ui_runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        // 桌面应用后台并发很低：限制 Tokio 工作线程与阻塞线程上限，
        // 避免默认按 CPU 核数拉起十几条线程常驻后台。
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(8)
            .thread_name("ocri-async")
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

const MIN_WINDOW_WIDTH: f32 = 280.0;
const MIN_WINDOW_HEIGHT: f32 = 480.0;
const DEFAULT_WINDOW_WIDTH: f32 = 420.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 680.0;
const WINDOW_BOUNDS_KEY: &str = "window_bounds";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowBoundsRecord {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl WindowBoundsRecord {
    fn from_bounds(bounds: Bounds<Pixels>) -> Self {
        let width = bounds.size.width.as_f32().round();
        let height = bounds.size.height.as_f32().round();
        Self {
            x: bounds.origin.x.as_f32().round() as i32,
            y: bounds.origin.y.as_f32().round() as i32,
            width: width.clamp(MIN_WINDOW_WIDTH, 20000.0) as u32,
            height: height.clamp(MIN_WINDOW_HEIGHT, 20000.0) as u32,
        }
    }

    fn from_config(config: &Config) -> Option<Self> {
        let value = config.get(WINDOW_BOUNDS_KEY)?;
        let x = value.get("x")?.as_f64()?;
        let y = value.get("y")?.as_f64()?;
        let width = value.get("width")?.as_f64()?;
        let height = value.get("height")?.as_f64()?;
        if ![x, y, width, height].iter().all(|v| v.is_finite()) {
            return None;
        }
        Some(Self {
            x: x.round() as i32,
            y: y.round() as i32,
            width: width.round().clamp(MIN_WINDOW_WIDTH as f64, 20000.0) as u32,
            height: height.round().clamp(MIN_WINDOW_HEIGHT as f64, 20000.0) as u32,
        })
    }

    fn to_bounds(self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x as f32), px(self.y as f32)),
            size(px(self.width as f32), px(self.height as f32)),
        )
    }

    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "x": self.x,
            "y": self.y,
            "width": self.width,
            "height": self.height,
        })
    }
}

/// 恢复上次窗口位置和大小；中心落在哪块屏幕就指定在哪块屏幕创建（Windows 平台会按该
/// 屏幕校验 bounds，否则副屏坐标会被重置回主屏）；布局变化导致中心离开所有屏幕时，
/// 回退到主屏居中。
fn initial_window_bounds(config: &Config, cx: &App) -> (Bounds<Pixels>, Option<DisplayId>) {
    let default_bounds = Bounds::new(
        point(px(120.), px(80.)),
        size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
    );
    let primary = cx.primary_display();
    let default_display_id = primary.as_ref().map(|display| display.id());
    let Some(record) = WindowBoundsRecord::from_config(config) else {
        return (default_bounds, default_display_id);
    };
    let bounds = record.to_bounds();
    let displays: Vec<(DisplayId, Bounds<Pixels>)> = cx
        .displays()
        .iter()
        .map(|display| (display.id(), display.bounds()))
        .collect();
    if displays.is_empty() {
        return (bounds, None);
    }
    let center = bounds.center();
    let center_x = center.x.as_f32();
    let center_y = center.y.as_f32();
    if let Some((display_id, _)) = displays.iter().find(|(_, display)| {
        let dx0 = display.origin.x.as_f32();
        let dy0 = display.origin.y.as_f32();
        let dx1 = dx0 + display.size.width.as_f32();
        let dy1 = dy0 + display.size.height.as_f32();
        center_x >= dx0 && center_x < dx1 && center_y >= dy0 && center_y < dy1
    }) {
        return (bounds, Some(*display_id));
    }
    let (target_id, target) = primary
        .as_ref()
        .map(|display| (Some(display.id()), display.bounds()))
        .unwrap_or((Some(displays[0].0), displays[0].1));
    let center_x =
        target.origin.x.as_f32() + (target.size.width.as_f32() - bounds.size.width.as_f32()) / 2.0;
    let center_y = target.origin.y.as_f32()
        + (target.size.height.as_f32() - bounds.size.height.as_f32()) / 2.0;
    (
        Bounds::new(
            point(
                px(center_x.max(target.origin.x.as_f32())),
                px(center_y.max(target.origin.y.as_f32())),
            ),
            bounds.size,
        ),
        target_id,
    )
}

/// UI-owned placeholder registry. GPUI's built-in placeholder is cleared at creation; our
/// TextField/Textarea overlays hide it whenever text exists OR an IME composition is active.
fn placeholder_registry() -> &'static Mutex<HashMap<u64, SharedString>> {
    static REG: OnceLock<Mutex<HashMap<u64, SharedString>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn placeholder_for(state: &Entity<InputState>) -> Option<SharedString> {
    placeholder_registry()
        .lock()
        .ok()
        .and_then(|reg| reg.get(&state.entity_id().as_u64()).cloned())
}

fn register_placeholder(state: &Entity<InputState>, placeholder: &str) {
    if let Ok(mut reg) = placeholder_registry().lock() {
        reg.insert(
            state.entity_id().as_u64(),
            SharedString::from(placeholder.to_string()),
        );
    }
}

/// Loading -> Done content reveal (opacity 0->1 FAST_EFFECTS, y 6px->0 STANDARD_FAST_SPATIAL).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CardReveal {
    pub fade: Spring,
    pub y_offset: Spring,
}

impl CardReveal {
    fn enter(now: Instant) -> Self {
        Self {
            fade: Spring::new(0.0, 1.0, motion::effects::FAST_EFFECTS, now),
            y_offset: Spring::new(6.0, 0.0, motion::standard::FAST_SPATIAL, now),
        }
    }

    pub(crate) fn sample(&mut self, now: Instant) -> (f32, f32, bool) {
        let opacity = self.fade.sample(now);
        let y = self.y_offset.sample(now);
        (
            opacity.clamp(0.0, 1.0),
            y,
            self.fade.is_active(now) || self.y_offset.is_active(now),
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct CopyFeedback {
    clicked_at: Instant,
}

#[derive(Clone, Debug)]
pub(crate) struct CopyFeedbackFrame {
    pub key: String,
    pub copy_opacity: f32,
    pub check_opacity: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SectionReveal {
    pub opacity: Spring,
    pub y_offset: Spring,
}

impl SectionReveal {
    pub(crate) fn settled() -> Self {
        Self {
            opacity: Spring::settled(1.0, motion::effects::FAST_EFFECTS),
            y_offset: Spring::settled(0.0, motion::expressive::DEFAULT_SPATIAL),
        }
    }

    pub(crate) fn enter(now: Instant) -> Self {
        Self {
            opacity: Spring::new(0.0, 1.0, motion::effects::FAST_EFFECTS, now),
            y_offset: Spring::new(8.0, 0.0, motion::expressive::DEFAULT_SPATIAL, now),
        }
    }

    pub(crate) fn sample(&mut self, now: Instant) -> (f32, f32, bool) {
        let opacity = self.opacity.sample(now).clamp(0.0, 1.0);
        let y = self.y_offset.sample(now);
        (
            opacity,
            y,
            self.opacity.is_active(now) || self.y_offset.is_active(now),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TabTransition {
    pub fade: Spring,
    pub y_offset: Spring,
}

impl TabTransition {
    fn settled() -> Self {
        Self {
            fade: Spring::settled(1.0, motion::effects::FAST_EFFECTS),
            y_offset: Spring::settled(0.0, motion::standard::FAST_SPATIAL),
        }
    }

    fn start(now: Instant) -> Self {
        Self {
            fade: Spring::new(0.0, 1.0, motion::effects::FAST_EFFECTS, now),
            y_offset: Spring::new(8.0, 0.0, motion::standard::FAST_SPATIAL, now),
        }
    }

    pub(crate) fn sample(&mut self, now: Instant) -> (f32, f32, bool) {
        let fade = self.fade.sample(now).clamp(0.0, 1.0);
        let y = self.y_offset.sample(now);
        (
            fade,
            y,
            self.fade.is_active(now) || self.y_offset.is_active(now),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LangMenuAnim {
    pub scale_progress: Spring,
    pub y_progress: Spring,
    pub opacity: Spring,
    pub closing_at: Option<Instant>,
    pub opacity_at_close: f32,
}

impl LangMenuAnim {
    fn settled() -> Self {
        Self {
            scale_progress: Spring::settled(1.0, motion::standard::FAST_SPATIAL),
            y_progress: Spring::settled(1.0, motion::standard::FAST_SPATIAL),
            opacity: Spring::settled(1.0, motion::effects::FAST_EFFECTS),
            closing_at: None,
            opacity_at_close: 1.0,
        }
    }

    fn enter(now: Instant) -> Self {
        Self {
            scale_progress: Spring::new(0.0, 1.0, motion::standard::FAST_SPATIAL, now),
            y_progress: Spring::new(0.0, 1.0, motion::standard::FAST_SPATIAL, now),
            opacity: Spring::new(0.0, 1.0, motion::effects::FAST_EFFECTS, now),
            closing_at: None,
            opacity_at_close: 1.0,
        }
    }

    pub(crate) fn sample(&mut self, now: Instant) -> Option<LangMenuFrame> {
        if let Some(closed_at) = self.closing_at {
            // 收起：固定 100ms 淡出后再卸载。
            let secs = now.saturating_duration_since(closed_at).as_secs_f32();
            let total = motion::MENU_CLOSE_MS as f32 / 1000.0;
            if secs >= total {
                self.closing_at = None;
                return None;
            }
            let sp = self.scale_progress.sample(now);
            let yp = self.y_progress.sample(now);
            return Some(LangMenuFrame {
                scale: motion::MENU_SCALE_FROM
                    + (motion::MENU_SCALE_TO - motion::MENU_SCALE_FROM) * sp,
                y: motion::MENU_Y_FROM * (1.0 - yp),
                opacity: (self.opacity_at_close * (1.0 - secs / total)).clamp(0.0, 1.0),
                active: true,
            });
        }
        let sp = self.scale_progress.sample(now);
        let yp = self.y_progress.sample(now);
        let op = self.opacity.sample(now);
        Some(LangMenuFrame {
            scale: motion::MENU_SCALE_FROM + (motion::MENU_SCALE_TO - motion::MENU_SCALE_FROM) * sp,
            y: motion::MENU_Y_FROM * (1.0 - yp),
            opacity: op.clamp(0.0, 1.0),
            active: self.scale_progress.is_active(now)
                || self.y_progress.is_active(now)
                || self.opacity.is_active(now),
        })
    }
}

#[derive(Clone)]
struct LanguageOption {
    key: &'static str,
    label: &'static str,
}

pub(crate) const LANGUAGES: &[LanguageOption] = &[
    LanguageOption {
        key: "auto",
        label: "自动检测",
    },
    LanguageOption {
        key: "zh_cn",
        label: "简体中文",
    },
    LanguageOption {
        key: "zh_tw",
        label: "繁體中文",
    },
    LanguageOption {
        key: "en",
        label: "英语",
    },
    LanguageOption {
        key: "ja",
        label: "日本語",
    },
    LanguageOption {
        key: "ko",
        label: "한국어",
    },
    LanguageOption {
        key: "fr",
        label: "Français",
    },
    LanguageOption {
        key: "de",
        label: "Deutsch",
    },
    LanguageOption {
        key: "es",
        label: "Español",
    },
    LanguageOption {
        key: "ru",
        label: "Русский",
    },
    LanguageOption {
        key: "pt_pt",
        label: "Português",
    },
    LanguageOption {
        key: "it",
        label: "Italiano",
    },
    LanguageOption {
        key: "ar",
        label: "العربية",
    },
    LanguageOption {
        key: "vi",
        label: "Tiếng Việt",
    },
    LanguageOption {
        key: "th",
        label: "ไทย",
    },
    LanguageOption {
        key: "id",
        label: "Bahasa Indonesia",
    },
    LanguageOption {
        key: "ms",
        label: "Bahasa Melayu",
    },
    LanguageOption {
        key: "hi",
        label: "हिन्दी",
    },
    LanguageOption {
        key: "tr",
        label: "Türkçe",
    },
    LanguageOption {
        key: "nl",
        label: "Nederlands",
    },
    LanguageOption {
        key: "pl",
        label: "Polski",
    },
    LanguageOption {
        key: "uk",
        label: "Українська",
    },
];

pub(crate) fn lang_label(key: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|l| l.key == key)
        .map(|l| l.label)
        .unwrap_or("简体中文")
}

#[derive(Clone)]
pub(crate) enum CardStatus {
    Idle,
    Loading,
    Done(TranslateData),
    Error(String),
}

#[derive(Clone)]
struct TtsPlayback {
    key: String,
    generation: u64,
    display: String,
}

#[derive(Clone)]
pub(crate) struct ResultCard {
    pub(crate) instance_key: String,
    pub(crate) display: String,
    pub(crate) status: CardStatus,
    pub(crate) elapsed_ms: Option<u64>,
    pub(crate) reveal: Option<CardReveal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LangMenuSide {
    From,
    To,
}

pub(crate) enum HotkeyCapture {
    Ignore,
    Cancel,
    Set(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HotkeySlot {
    Ocr,
    Screenshot,
    Pin,
    SelectionTranslate,
    InputTranslate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CaptureOrigin {
    Ocr,
    Screenshot,
    PinSelect,
}

enum UiEvent {
    Capture {
        origin: CaptureOrigin,
        result: Result<ocri_platform::ScreenshotOutcome, String>,
    },
    InputTranslate,
    TranslateSelection(Result<String, String>),
}

fn hsla_to_rgb_u32(color: Hsla) -> u32 {
    let rgb = color.to_rgb();
    let r = (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

fn screenshot_accent_from_tokens(tokens: &ColorTokens) -> u32 {
    hsla_to_rgb_u32(tokens.primary)
}

fn build_screenshot_options(
    config: &Config,
    mode: ocri_platform::ScreenshotMode,
) -> ocri_platform::ScreenshotOptions {
    let dark = config.string("app_theme", "system") == "dark";
    let palette = config.string("app_palette", DEFAULT_PALETTE_ID);
    let tokens = ColorTokens::for_palette(&palette, dark);
    // 三种选区用不同颜色区分：OCR 识屏跟随主题主色，截图固定绿色，贴图固定橙色。
    let accent = match mode {
        ocri_platform::ScreenshotMode::Ocr => screenshot_accent_from_tokens(&tokens),
        ocri_platform::ScreenshotMode::Screenshot => 0x22C55E,
        ocri_platform::ScreenshotMode::Pin => 0xF59E0B,
    };
    ocri_platform::ScreenshotOptions {
        mode,
        save_dir: config.string("screenshot_save_dir", ""),
        save_to_file: config.bool("screenshot_save_to_file", false),
        accent,
    }
}

fn normalize_hotkey_key(lower: &str) -> Option<&'static str> {
    let fixed = match lower {
        "space" => Some("Space"),
        "tab" => Some("Tab"),
        "escape" | "esc" => Some("Esc"),
        "enter" | "return" => Some("Enter"),
        "backspace" => Some("Backspace"),
        "delete" | "del" => Some("Delete"),
        "insert" => Some("Insert"),
        "home" => Some("Home"),
        "end" => Some("End"),
        "pageup" | "page_up" => Some("PgUp"),
        "pagedown" | "page_down" => Some("PgDn"),
        "printscreen" | "print_screen" | "prtsc" => Some("PrintScreen"),
        "up" | "arrowup" => Some("Up"),
        "down" | "arrowdown" => Some("Down"),
        "left" | "arrowleft" => Some("Left"),
        "right" | "arrowright" => Some("Right"),
        _ => None,
    };
    fixed
}

/// 把 GPUI 的按键事件转换成平台热键格式（如 Alt+Shift+O）。
pub(crate) fn hotkey_from_key_event(event: &gpui::KeyDownEvent) -> HotkeyCapture {
    let raw = event.keystroke.key.trim();
    let lower = raw.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "alt"
            | "control"
            | "ctrl"
            | "shift"
            | "win"
            | "super"
            | "cmd"
            | "meta"
            | "platform"
            | "fn"
            | "function"
            | "capslock"
            | "caps_lock"
            | "numlock"
            | "num_lock"
            | "scrolllock"
            | "scroll_lock"
    ) {
        return HotkeyCapture::Ignore;
    }
    let m = event.keystroke.modifiers;
    if lower == "escape" && !m.modified() {
        return HotkeyCapture::Cancel;
    }
    let mut mods = Vec::new();
    if m.control {
        mods.push("Ctrl");
    }
    if m.alt {
        mods.push("Alt");
    }
    if m.shift {
        mods.push("Shift");
    }
    if m.platform {
        mods.push("Win");
    }
    let is_fkey = lower
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .map(|n| (1..=12).contains(&n))
        .unwrap_or(false);
    if mods.is_empty() && !is_fkey {
        return HotkeyCapture::Ignore;
    }
    let key = if is_fkey {
        lower.to_ascii_uppercase()
    } else if let Some(fixed) = normalize_hotkey_key(&lower) {
        fixed.to_string()
    } else if raw.chars().count() == 1 && raw.chars().all(|c| c.is_ascii_alphanumeric()) {
        raw.to_ascii_uppercase()
    } else {
        return HotkeyCapture::Ignore;
    };
    HotkeyCapture::Set(format!("{}+{}", mods.join("+"), key))
}

#[derive(Clone, Debug)]
pub(crate) struct TranslateEntry {
    pub key: String,
    pub label: String,
    pub custom_idx: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OcrPackPhase {
    Downloading,
    Installing,
}

#[derive(Clone, Debug)]
pub(crate) struct OcrPackDownloadUi {
    pub(crate) pack_id: String,
    pub(crate) received: u64,
    pub(crate) total: Option<u64>,
    pub(crate) phase: OcrPackPhase,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceTestState {
    Testing,
    Success { detail: String, elapsed_ms: u64 },
    Failed(String),
}

fn summarize_test_detail(text: &str, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max_chars {
        let mut short: String = flat.chars().take(max_chars).collect();
        short.push('…');
        short
    } else {
        flat
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OcrEntry {
    pub key: String,
    pub label: String,
    pub custom_idx: Option<usize>,
}

pub(crate) struct CustomTranslateEntry {
    pub id: String,
    pub key: String,
    pub name: Entity<InputState>,
    pub base: Entity<InputState>,
    pub api_key: Entity<InputState>,
    pub model: Entity<InputState>,
}

pub(crate) struct CustomOcrEntry {
    pub id: String,
    pub template: String,
    pub key: String,
    pub name: Entity<InputState>,
    pub base: Entity<InputState>,
    pub api_key: Entity<InputState>,
    pub model: Entity<InputState>,
    pub body: Entity<InputState>,
    pub text_path: Entity<InputState>,
}

fn next_instance_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}{:x}{:x}", prefix, ms, seq)
}

pub(crate) struct TranslateApp {
    config: Config,
    client: HttpClient,
    source_input: Entity<TextareaState>,
    source_text: String,
    from: String,
    to: String,
    cards: Vec<ResultCard>,
    seq: u64,
    pinned: bool,
    dark: bool,
    pub(crate) palette: String,
    /// 启动时解析一次并缓存的系统界面字体族；None 表示使用应用默认字体。
    system_ui_font: Option<SharedString>,
    /// 是否开启「跟随系统界面字体（兼容 noMeiryoUI）」（重启应用后生效）。
    #[cfg_attr(not(windows), allow(dead_code))]
    follow_system_font: bool,
    status_line: String,
    _subs: Vec<Subscription>,
    // 设置页
    show_settings: bool,
    settings_tab: usize,
    save_status: String,
    auto_start: bool,
    settings_dirty_seq: u64,
    proxy_enabled: bool,
    proxy_host: Entity<InputState>,
    proxy_port: Entity<InputState>,
    proxy_user: Entity<InputState>,
    proxy_pass: Entity<InputState>,
    ocr_selected: String,
    pub(crate) ocr_download: Option<OcrPackDownloadUi>,
    pub(crate) ocr_pack_error: Option<(String, String)>,
    pub(crate) ocr_entries: Vec<OcrEntry>,
    pub(crate) custom_ocr: Vec<CustomOcrEntry>,
    pub(crate) tr_entries: Vec<TranslateEntry>,
    pub(crate) tr_toggles: Vec<(String, bool)>,
    pub(crate) custom_translate: Vec<CustomTranslateEntry>,
    ocr_space_key: Entity<InputState>,
    baidu_id: Entity<InputState>,
    baidu_secret: Entity<InputState>,
    tencent_id: Entity<InputState>,
    tencent_key: Entity<InputState>,
    azure_endpoint: Entity<InputState>,
    azure_key: Entity<InputState>,
    google_vision_key: Entity<InputState>,
    vision_base: Entity<InputState>,
    vision_key: Entity<InputState>,
    vision_model: Entity<InputState>,
    tess_language: Entity<InputState>,
    custom_http_url: Entity<InputState>,
    custom_http_key: Entity<InputState>,
    custom_http_body: Entity<InputState>,
    custom_http_path: Entity<InputState>,
    chatglm_key: Entity<InputState>,
    chatglm_model: Entity<InputState>,
    gemini_key: Entity<InputState>,
    gemini_model: Entity<InputState>,
    openai_base: Entity<InputState>,
    openai_key: Entity<InputState>,
    openai_model: Entity<InputState>,
    deepl_key: Entity<InputState>,
    google_cloud_key: Entity<InputState>,
    hotkey_text: String,
    pub(crate) screenshot_hotkey_text: String,
    pub(crate) pin_hotkey_text: String,
    pub(crate) selection_translate_hotkey_text: String,
    pub(crate) input_translate_hotkey_text: String,
    pub(crate) hotkey_target: HotkeySlot,
    pub(crate) screenshot_enabled: bool,
    pub(crate) screenshot_save_to_file: bool,
    screenshot_save_dir_input: Entity<InputState>,
    pub(crate) open_lang_menu: Option<LangMenuSide>,
    pub(crate) menu_anim: LangMenuAnim,
    pub(crate) tab_transition: TabTransition,
    pub(crate) copy_feedback: HashMap<String, CopyFeedback>,
    pub(crate) ocr_param_reveal: SectionReveal,
    pub(crate) ocr_param_open: bool,
    pub(crate) param_reveals: HashMap<String, SectionReveal>,
    /// 当前展开参数卡片的翻译服务；与启用开关独立，停用状态下也可展开并测试。
    pub(crate) tr_param_open: HashSet<String>,
    /// 设置页各服务最近一次测试状态，键为 `ocr:<服务key>` / `tr:<服务key>`。
    pub(crate) service_tests: HashMap<String, ServiceTestState>,
    pub(crate) pressed_switch: Option<String>,
    pub(crate) donate_open: bool,
    pub(crate) donate_tab: usize,
    pub(crate) update_check: update::UpdateCheckState,
    pub(crate) about_open: bool,
    // OCR 流程
    ocr_busy: bool,
    recording_hotkey: bool,
    hotkey_suspended: bool,
    focus_handle: gpui::FocusHandle,
    capture_tx: Sender<UiEvent>,
    pending_ocr_text: Option<String>,
    focus_input_next_render: bool,
    /// 浮窗是否因点击窗口外部被用户收起（OCR 仍在进行时不重新弹窗打扰）。
    popup_dismissed: bool,
    // 结果朗读（Windows 内置 SAPI，本地离线、零语音包体积）
    tts_playing: Option<TtsPlayback>,
    tts_seq: u64,
    // 窗口位置/大小持久化
    window_bounds_record: Option<WindowBoundsRecord>,
    saved_window_bounds_record: Option<WindowBoundsRecord>,
    window_bounds_seq: u64,
    window_bounds_save_inflight: bool,
}

fn mk_input(
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
    initial: &str,
    placeholder: &str,
) -> Entity<InputState> {
    let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_string()));
    register_placeholder(&state, placeholder);
    // 关闭 GPUI 内置占位符，统一由 TextField 自管占位层，确保 IME 预编辑时不重叠。
    state.update(cx, |s, cx| {
        s.set_value(initial.to_string(), window, cx);
        s.set_placeholder("", window, cx);
    });
    state
}

pub(crate) fn card_text(data: &TranslateData) -> String {
    match data {
        TranslateData::Text(s) => s.clone(),
        TranslateData::Dictionary {
            pronunciations,
            explanations,
            sentence,
            ..
        } => {
            let mut lines = Vec::new();
            if let Some(p) = pronunciations.first() {
                if !p.symbol.is_empty() {
                    lines.push(format!("/{}/", p.symbol));
                }
            }
            for e in explanations {
                if e.explains.is_empty() {
                    lines.push(format!("{} {}", e.trait_name, e.explains.join("；")));
                } else {
                    lines.push(format!("{} {}", e.trait_name, e.explains.join("；")));
                }
            }
            for s in sentence {
                if !s.source.is_empty() {
                    lines.push(s.source.clone());
                }
            }
            if lines.is_empty() {
                "（词典模式暂无内容）".into()
            } else {
                lines.join("\n")
            }
        }
    }
}

pub(crate) fn build_idle_cards(config: &Config) -> Vec<ResultCard> {
    idle_cards(config)
        .into_iter()
        .map(|meta| ResultCard {
            instance_key: meta.instance_key,
            display: meta.display,
            status: CardStatus::Idle,
            elapsed_ms: None,
            reveal: None,
        })
        .collect()
}

fn spawn_capture_worker(
    tx: Sender<UiEvent>,
    origin: CaptureOrigin,
    mode: ocri_platform::ScreenshotMode,
    config: Config,
) {
    std::thread::spawn(move || {
        // OCR 识屏需要先隐藏主窗口；截图/贴图不隐藏也不改动主窗口：
        // 已隐藏的保持隐藏，已显示的保持显示并可直接框选 Ocri 窗口本身，截图结束后也不会弹回。
        if mode == ocri_platform::ScreenshotMode::Ocr {
            let visible = ocri_platform::main_window_is_visible();
            ocri_platform::minimize_main_window();
            if visible {
                std::thread::sleep(Duration::from_millis(180));
            }
        }
        let options = build_screenshot_options(&config, mode);
        let res = ocri_platform::capture_screenshot(options);
        let _ = tx.send(UiEvent::Capture {
            origin,
            result: res,
        });
    });
}

impl TranslateApp {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: Config,
        initial_system_ui_font: Option<String>,
    ) -> Self {
        // 系统标题栏关闭 / Alt+F4 也统一隐藏到右下角托盘，保持后台热键与 OCR 服务。
        #[cfg(windows)]
        window.on_window_should_close(cx, |_window, _cx| {
            ocri_platform::tts::stop();
            ocri_platform::hide_main_window();
            false
        });
        #[cfg(windows)]
        apply_windows_round_corners(window);
        #[cfg(windows)]
        apply_windows_popup_window_style(window);
        let source_input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8));
        let from = config.string("translate_source_language", "auto");
        let to = config.string("translate_target_language", "zh_cn");
        let dark = match config.string("app_theme", "system").as_str() {
            "dark" => true,
            _ => false,
        };
        let palette = palette_by_id(&config.string("app_palette", DEFAULT_PALETTE_ID))
            .id
            .to_string();
        let system_ui_font: Option<SharedString> = initial_system_ui_font
            .filter(|s| !s.is_empty())
            .map(Into::into);
        let follow_system_font = cfg!(windows) && config.bool("follow_system_font", false);
        let initial_bounds_record =
            WindowBoundsRecord::from_bounds(window.window_bounds().get_bounds());
        let saved_bounds_record = WindowBoundsRecord::from_config(&config);
        // OCR 只能单选：旧配置若同时启用了多个 OCR，启动时收敛为第一个。
        let ocr_list = config.ocr_services();
        let first_ocr = ocr_list
            .first()
            .cloned()
            .unwrap_or_else(|| "system".to_string());
        if ocr_list.len() != 1 {
            config.set("ocr_service_list", serde_json::json!([first_ocr.clone()]));
        }
        // 代理与设置初值统一来自无 UI 的 SettingsForm；UI 只负责把值绑定到控件。
        let form = SettingsForm::from_config(&config);
        let client = client_from_config(&config);
        let cards = build_idle_cards(&config);
        let service_count = cards.len();
        let ocr_selected = form
            .ocr_enabled
            .first()
            .cloned()
            .unwrap_or_else(|| "system".to_string());
        let auto_start = form.auto_start;
        let mut tr_entries: Vec<TranslateEntry> = ocri_engine::TRANSLATE_CHOICES
            .iter()
            .map(|(key, label)| TranslateEntry {
                key: key.to_string(),
                label: label.to_string(),
                custom_idx: None,
            })
            .collect();
        let mut tr_toggles: Vec<(String, bool)> = tr_entries
            .iter()
            .map(|entry| {
                (
                    entry.key.clone(),
                    form.translate_enabled.iter().any(|k| k == &entry.key),
                )
            })
            .collect();
        let mut ocr_entries: Vec<OcrEntry> = ocri_engine::OCR_CHOICES
            .iter()
            .map(|(key, label)| OcrEntry {
                key: key.to_string(),
                label: label.to_string(),
                custom_idx: None,
            })
            .collect();
        let mut custom_translate: Vec<CustomTranslateEntry> = Vec::new();
        for item in &form.custom_translate {
            let name = mk_input(window, cx, &item.name, "服务名称");
            let base = mk_input(window, cx, &item.request_path, "https://api.openai.com/v1");
            let api_key = mk_input(window, cx, &item.api_key, "API Key");
            let model = mk_input(window, cx, &item.model, "gpt-4o-mini");
            let idx = custom_translate.len();
            let key = item.key();
            custom_translate.push(CustomTranslateEntry {
                id: item.id.clone(),
                key: key.clone(),
                name,
                base,
                api_key,
                model,
            });
            let enabled = form.translate_enabled.iter().any(|k| k == &key);
            tr_toggles.push((key.clone(), enabled));
            tr_entries.push(TranslateEntry {
                key,
                label: String::new(),
                custom_idx: Some(idx),
            });
        }
        let mut custom_ocr: Vec<CustomOcrEntry> = Vec::new();
        for item in &form.custom_ocr {
            let name = mk_input(window, cx, &item.name, "服务名称");
            let is_http = item.template == "custom_http_ocr";
            let base = mk_input(
                window,
                cx,
                &item.base_url,
                if is_http {
                    "https://example.com/ocr"
                } else {
                    "https://api.openai.com/v1"
                },
            );
            let api_key = mk_input(window, cx, &item.api_key, "API Key");
            let model = mk_input(window, cx, &item.model, "如 gpt-4o-mini / qwen-vl-plus");
            let body = mk_input(
                window,
                cx,
                &item.body_template,
                "{\"image\":\"{{image_base64}}\",\"language\":\"{{language}}\"}",
            );
            let text_path = mk_input(window, cx, &item.text_path, "响应文本路径，如 data.text");
            let idx = custom_ocr.len();
            let key = item.key();
            custom_ocr.push(CustomOcrEntry {
                id: item.id.clone(),
                template: item.template.clone(),
                key: key.clone(),
                name,
                base,
                api_key,
                model,
                body,
                text_path,
            });
            ocr_entries.push(OcrEntry {
                key,
                label: String::new(),
                custom_idx: Some(idx),
            });
        }
        // 初次打开设置页时所有翻译服务参数默认折叠，用户点击服务名称后再展开。
        let tr_param_open: HashSet<String> = HashSet::new();
        let proxy_enabled = form.proxy_enabled;
        let proxy_host = mk_input(window, cx, &form.proxy_host, "127.0.0.1");
        let proxy_port = mk_input(window, cx, &form.proxy_port, "7890");
        let proxy_user = mk_input(window, cx, &form.proxy_user, "代理用户名（可选）");
        let proxy_pass = mk_input(window, cx, &form.proxy_pass, "代理密码（可选）");
        let ocr_space_key = mk_input(window, cx, &form.ocr_space_key, "OCR.space API Key");
        let baidu_id = mk_input(window, cx, &form.baidu_id, "百度 API Key (client_id)");
        let baidu_secret = mk_input(window, cx, &form.baidu_secret, "百度 Secret Key");
        let tencent_id = mk_input(window, cx, &form.tencent_id, "腾讯云 SecretId");
        let tencent_key = mk_input(window, cx, &form.tencent_key, "腾讯云 SecretKey");
        let azure_endpoint = mk_input(
            window,
            cx,
            &form.azure_endpoint,
            "https://xxx.cognitiveservices.azure.com",
        );
        let azure_key = mk_input(window, cx, &form.azure_key, "Azure API Key");
        let google_vision_key = mk_input(
            window,
            cx,
            &form.google_vision_key,
            "Google Cloud Vision API Key",
        );
        let vision_base = mk_input(window, cx, &form.vision_base, "Base URL");
        let vision_key = mk_input(window, cx, &form.vision_key, "API Key");
        let vision_model = mk_input(
            window,
            cx,
            &form.vision_model,
            "如 gpt-4o-mini / glm-4v-flash",
        );
        let tess_language = mk_input(window, cx, &form.tess_language, "默认 chi_sim+eng");
        let custom_http_url =
            mk_input(window, cx, &form.custom_http_url, "https://example.com/ocr");
        let custom_http_key = mk_input(
            window,
            cx,
            &form.custom_http_key,
            "API Key（可选，自动作为 Bearer Token）",
        );
        let custom_http_body = mk_input(
            window,
            cx,
            &form.custom_http_body,
            "{\"image\":\"{{image_base64}}\",\"language\":\"{{language}}\"}",
        );
        let custom_http_path = mk_input(
            window,
            cx,
            &form.custom_http_path,
            "响应文本路径，如 data.text",
        );
        let chatglm_key = mk_input(window, cx, &form.chatglm_key, "智谱 API Key（id.secret）");
        let chatglm_model = mk_input(window, cx, &form.chatglm_model, "glm-4.7-flash");
        let gemini_key = mk_input(window, cx, &form.gemini_key, "Gemini API Key");
        let gemini_model = mk_input(window, cx, &form.gemini_model, "gemini-3.5-flash-lite");
        let openai_base = mk_input(window, cx, &form.openai_base, "https://api.openai.com/v1");
        let openai_key = mk_input(window, cx, &form.openai_key, "API Key");
        let openai_model = mk_input(window, cx, &form.openai_model, "gpt-4o-mini");
        let deepl_key = mk_input(window, cx, &form.deepl_key, "DeepL API Key");
        let google_cloud_key = mk_input(
            window,
            cx,
            &form.google_cloud_key,
            "Google Cloud Translation API Key",
        );
        let default_save_dir = ocri_platform::default_screenshot_dir();
        let screenshot_save_dir_input = mk_input(
            window,
            cx,
            &form.screenshot_save_dir,
            &format!("留空使用默认目录：{default_save_dir}"),
        );
        let hotkey = form.hotkey.clone();
        let hotkey_text = hotkey.clone();
        let screenshot_hotkey_text = form.screenshot_hotkey.clone();
        let pin_hotkey_text = form.pin_hotkey.clone();
        let selection_translate_hotkey_text = form.selection_translate_hotkey.clone();
        let input_translate_hotkey_text = form.input_translate_hotkey.clone();
        let screenshot_enabled = form.screenshot_enabled;
        let screenshot_save_to_file = form.screenshot_save_to_file;
        let focus_handle = cx.focus_handle();
        let (tx, rx) = std::sync::mpsc::channel::<UiEvent>();
        let mut this = Self {
            pinned: config.bool("translate_always_on_top", false),
            config,
            client,
            source_input,
            source_text: String::new(),
            from,
            to,
            cards,
            seq: 0,
            dark,
            palette,
            system_ui_font,
            follow_system_font,
            status_line: String::new(),
            _subs: Vec::new(),
            show_settings: false,
            settings_tab: 0,
            save_status: String::new(),
            auto_start,
            settings_dirty_seq: 0,
            proxy_enabled,
            proxy_host,
            proxy_port,
            proxy_user,
            proxy_pass,
            ocr_selected,
            ocr_download: None,
            ocr_pack_error: None,
            ocr_entries,
            custom_ocr,
            tr_entries,
            tr_toggles,
            custom_translate,
            ocr_space_key,
            baidu_id,
            baidu_secret,
            tencent_id,
            tencent_key,
            azure_endpoint,
            azure_key,
            google_vision_key,
            vision_base,
            vision_key,
            vision_model,
            tess_language,
            custom_http_url,
            custom_http_key,
            custom_http_body,
            custom_http_path,
            chatglm_key,
            chatglm_model,
            gemini_key,
            gemini_model,
            openai_base,
            openai_key,
            openai_model,
            deepl_key,
            google_cloud_key,
            hotkey_text,
            screenshot_hotkey_text,
            pin_hotkey_text,
            selection_translate_hotkey_text,
            input_translate_hotkey_text,
            hotkey_target: HotkeySlot::Ocr,
            screenshot_enabled,
            screenshot_save_to_file,
            screenshot_save_dir_input: screenshot_save_dir_input.clone(),
            open_lang_menu: None,
            menu_anim: LangMenuAnim::settled(),
            tab_transition: TabTransition::settled(),
            copy_feedback: HashMap::new(),
            ocr_param_reveal: SectionReveal::settled(),
            ocr_param_open: false,
            param_reveals: HashMap::new(),
            tr_param_open,
            service_tests: HashMap::new(),
            pressed_switch: None,
            donate_open: false,
            donate_tab: 0,
            update_check: update::UpdateCheckState::Idle,
            about_open: false,
            ocr_busy: false,
            recording_hotkey: false,
            hotkey_suspended: false,
            focus_handle,
            capture_tx: tx.clone(),
            pending_ocr_text: None,
            focus_input_next_render: false,
            popup_dismissed: false,
            tts_playing: None,
            tts_seq: 0,
            window_bounds_record: Some(initial_bounds_record),
            saved_window_bounds_record: saved_bounds_record,
            window_bounds_seq: 0,
            window_bounds_save_inflight: false,
        };
        let input = this.source_input.clone();
        this._subs.push(cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let v = input.read(cx).value().to_string();
                    if v != this.source_text {
                        this.source_text = v;
                        this.schedule_translate(cx);
                    }
                }
            },
        ));
        // IME 预编辑（marked text）不会触发 InputEvent::Change，只会 notify InputState；
        // 观察输入态以便在组合输入开始/更新/取消时重绘，让占位符即时隐藏/恢复。
        let observed_input = this.source_input.clone();
        this._subs
            .push(cx.observe_in(&observed_input, window, |_, _, _, cx| {
                cx.notify();
            }));
        // 设置页所有文本输入框：停止输入约 450ms 后自动保存并应用，不需要「保存」按钮。
        let mut auto_inputs = vec![
            this.proxy_host.clone(),
            this.proxy_port.clone(),
            this.proxy_user.clone(),
            this.proxy_pass.clone(),
            this.ocr_space_key.clone(),
            this.baidu_id.clone(),
            this.baidu_secret.clone(),
            this.tencent_id.clone(),
            this.tencent_key.clone(),
            this.azure_endpoint.clone(),
            this.azure_key.clone(),
            this.google_vision_key.clone(),
            this.vision_base.clone(),
            this.vision_key.clone(),
            this.vision_model.clone(),
            this.tess_language.clone(),
            this.custom_http_url.clone(),
            this.custom_http_key.clone(),
            this.custom_http_body.clone(),
            this.custom_http_path.clone(),
            this.chatglm_key.clone(),
            this.chatglm_model.clone(),
            this.gemini_key.clone(),
            this.gemini_model.clone(),
            this.openai_base.clone(),
            this.openai_key.clone(),
            this.openai_model.clone(),
            this.deepl_key.clone(),
            this.google_cloud_key.clone(),
            this.screenshot_save_dir_input.clone(),
        ];
        for entry in &this.custom_translate {
            auto_inputs.extend([
                entry.name.clone(),
                entry.base.clone(),
                entry.api_key.clone(),
                entry.model.clone(),
            ]);
        }
        for entry in &this.custom_ocr {
            auto_inputs.extend([
                entry.name.clone(),
                entry.base.clone(),
                entry.api_key.clone(),
                entry.model.clone(),
                entry.body.clone(),
                entry.text_path.clone(),
            ]);
        }
        for input in auto_inputs {
            this._subs.push(cx.subscribe_in(
                &input,
                window,
                |this: &mut Self, _input, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.on_settings_input_changed(cx);
                    }
                },
            ));
        }
        // 开机自启动时以 --background 启动：窗口短暂创建后隐藏到托盘后台。
        if std::env::args().any(|a| a == "--background") {
            cx.spawn(async move |_this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                ocri_platform::hide_main_window();
            })
            .detach();
        }
        // 全局快捷键：OCR 识屏 / 截图 / 贴图 / 划词翻译 / 输入翻译五个独立快捷键，分别触发独立回调。
        let hotkey_tx_ocr = tx.clone();
        let hotkey_cfg_ocr = this.config.clone();
        let hotkey_tx_shot = tx.clone();
        let hotkey_cfg_shot = this.config.clone();
        let hotkey_tx_pin = tx.clone();
        let hotkey_cfg_pin = this.config.clone();
        let hotkey_tx_selection = tx.clone();
        let hotkey_tx_input = tx.clone();
        let (initial_shot_hotkey, initial_pin_hotkey) = if this.screenshot_enabled {
            (
                this.screenshot_hotkey_text.clone(),
                this.pin_hotkey_text.clone(),
            )
        } else {
            (String::new(), String::new())
        };
        if let Err(e) = ocri_platform::start_hotkey_listeners(
            &this.hotkey_text,
            move || {
                spawn_capture_worker(
                    hotkey_tx_ocr.clone(),
                    CaptureOrigin::Ocr,
                    ocri_platform::ScreenshotMode::Ocr,
                    hotkey_cfg_ocr.clone(),
                );
            },
            &initial_shot_hotkey,
            move || {
                if !hotkey_cfg_shot.bool("screenshot_enabled", false) {
                    return;
                }
                spawn_capture_worker(
                    hotkey_tx_shot.clone(),
                    CaptureOrigin::Screenshot,
                    ocri_platform::ScreenshotMode::Screenshot,
                    hotkey_cfg_shot.clone(),
                );
            },
            &initial_pin_hotkey,
            move || {
                if !hotkey_cfg_pin.bool("screenshot_enabled", false) {
                    return;
                }
                spawn_capture_worker(
                    hotkey_tx_pin.clone(),
                    CaptureOrigin::PinSelect,
                    ocri_platform::ScreenshotMode::Pin,
                    hotkey_cfg_pin.clone(),
                );
            },
            &this.selection_translate_hotkey_text,
            move || {
                let tx = hotkey_tx_selection.clone();
                std::thread::spawn(move || {
                    let result = ocri_platform::capture_selected_text();
                    let _ = tx.send(UiEvent::TranslateSelection(result));
                });
            },
            &this.input_translate_hotkey_text,
            move || {
                let _ = hotkey_tx_input.send(UiEvent::InputTranslate);
            },
        ) {
            log::warn!("全局快捷键未生效：{}", e);
            #[cfg(windows)]
            {
                this.status_line = "快捷键未生效".to_string();
            }
            #[cfg(not(windows))]
            {
                let _ = e;
            }
        }
        let _ = service_count;
        // 轮询截图结果、贴图结果与贴图右键 OCR 事件并交给应用处理。
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            // RapidOCR 会话空闲 40 秒后释放 ONNX 运行时占用，降低常驻内存。
            ocri_engine::rapidocr_idle_tick();
            while let Ok(event) = rx.try_recv() {
                let _ = this.update(cx, |app, cx| match event {
                    UiEvent::Capture { origin, result } => {
                        app.on_screenshot_event(origin, result, cx)
                    }
                    UiEvent::InputTranslate => app.show_input_translate(cx),
                    UiEvent::TranslateSelection(result) => app.on_selection_translate(result, cx),
                });
            }
        })
        .detach();
        // 翻译浮窗只在用户实际点击窗口外部时收起：通知弹出、其它程序抢占焦点、
        // 切换输入法等都不会导致隐藏。Windows 下由全局低层鼠标钩子记录主窗可见时的
        // 窗口外按键，这里每 100ms 取一次事件；隐藏到托盘后不跑 UI update 并放慢到 260ms，
        // 避免后台空转唤醒页面、推高内存与 CPU。
        let mut was_visible = ocri_platform::main_window_is_visible();
        cx.spawn(async move |this, cx| loop {
            let delay_ms = if was_visible { 100 } else { 260 };
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
            let visible = ocri_platform::main_window_is_visible();
            if !visible {
                if was_visible {
                    let _ = this.update(cx, |app, _| {
                        app.stop_tts_playback();
                    });
                }
                was_visible = false;
                continue;
            }
            was_visible = true;
            let should_hide = this
                .update(cx, |app, cx| {
                    if let Some(active) = app.tts_playing.as_ref() {
                        if ocri_platform::tts::finished_generation() >= active.generation {
                            let display = active.display.clone();
                            app.tts_playing = None;
                            if let Some(err) = ocri_platform::tts::take_last_error() {
                                app.status_line = format!("朗读失败：{err}");
                            } else if app.status_line.starts_with("正在朗读") {
                                app.status_line = format!("朗读完成：{display}");
                            }
                            cx.notify();
                        }
                    }
                    // 点击事件无论是否允许收起都要消费掉，避免设置页关闭后补收起。
                    if !ocri_platform::take_outside_click() {
                        return false;
                    }
                    // 设置页、快捷键录制、置顶固定时，点击窗口外也不收起。
                    if app.show_settings || app.recording_hotkey || app.pinned {
                        return false;
                    }
                    app.popup_dismissed = true;
                    app.stop_tts_playback();
                    app.open_lang_menu = None;
                    app.menu_anim = LangMenuAnim::settled();
                    app.pressed_switch = None;
                    app.focus_input_next_render = true;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if should_hide {
                ocri_platform::hide_main_window();
                was_visible = false;
            }
        })
        .detach();
        let input_focus = this.source_input.clone();
        input_focus.update(cx, |state, cx| state.focus(window, cx));
        // 仅 debug 构建：截图/验收可通过环境变量注入真实 IME 预编辑态（marked text）。
        #[cfg(debug_assertions)]
        if let Ok(preedit) = std::env::var("OCRI_UI_DEMO_PREEDIT") {
            if !preedit.is_empty() {
                this.source_input.update(cx, |state, cx| {
                    state.replace_and_mark_text_in_range(None, &preedit, None, window, cx);
                });
            }
        }
        this._subs
            .push(cx.observe_window_bounds(window, |this, window, cx| {
                this.on_window_bounds_changed(window, cx);
            }));
        this
    }

    fn on_window_bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let record = WindowBoundsRecord::from_bounds(window.window_bounds().get_bounds());
        if self.window_bounds_record == Some(record) {
            return;
        }
        self.window_bounds_record = Some(record);
        self.window_bounds_seq = self.window_bounds_seq.wrapping_add(1);
        if self.window_bounds_save_inflight {
            return;
        }
        self.window_bounds_save_inflight = true;
        let initial_seq = self.window_bounds_seq;
        cx.spawn(async move |this, cx| {
            let mut seen_seq = initial_seq;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(320))
                    .await;
                let outcome = this.update(cx, |app, _| {
                    if app.window_bounds_seq != seen_seq {
                        seen_seq = app.window_bounds_seq;
                        return false;
                    }
                    app.window_bounds_save_inflight = false;
                    if let Some(record) = app.window_bounds_record {
                        if app.saved_window_bounds_record != Some(record) {
                            app.config.set(WINDOW_BOUNDS_KEY, record.to_json());
                            app.saved_window_bounds_record = Some(record);
                        }
                    }
                    true
                });
                match outcome {
                    Ok(false) => continue,
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn start_ocr_capture(&mut self, cx: &mut Context<Self>) {
        if self.ocr_busy {
            return;
        }
        self.stop_tts_playback();
        self.ocr_busy = true;
        self.status_line = "正在选择截图区域…（Esc / 右键取消）".into();
        cx.notify();
        spawn_capture_worker(
            self.capture_tx.clone(),
            CaptureOrigin::Ocr,
            ocri_platform::ScreenshotMode::Ocr,
            self.config.clone(),
        );
    }

    /// OCR 触发后统一回到翻译页：退出设置页、结束快捷键录制并关闭语言菜单。
    fn return_to_translate_for_ocr(&mut self) {
        self.show_settings = false;
        self.cancel_hotkey_recording();
        self.open_lang_menu = None;
        self.menu_anim = LangMenuAnim::settled();
        self.pressed_switch = None;
        self.focus_input_next_render = true;
    }

    /// 显示并置前主窗口；GPUI Windows 的 activate 会模拟输入以可靠解除前台锁。
    fn present_main_window(&mut self, cx: &mut Context<Self>) {
        self.popup_dismissed = false;
        // focus_main_window 同时清掉唤起前残留的“点击外部”事件，避免刚弹出就误收起。
        ocri_platform::focus_main_window();
        if let Some(handle) = cx.windows().first().copied() {
            let _ = handle.update(cx, |_, window, _| {
                window.activate_window();
            });
        }
    }

    fn begin_ocr_png(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        // 选区完成立即退出设置页并显示翻译页，OCR 结果返回后填入输入框；
        // 无论触发前在设置页还是隐藏到托盘，都能弹出翻译窗口。
        self.return_to_translate_for_ocr();
        self.ocr_busy = true;
        self.status_line = "正在 OCR 识别…".into();
        self.present_main_window(cx);
        cx.notify();
        let client = self.client.clone();
        let config = self.config.clone();
        let lang = self.from.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    ui_runtime().block_on(async move {
                        recognize_chain(&client, &config, &png, &lang).await
                    })
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.ocr_busy = false;
                match res {
                    Ok(outcome) => {
                        // 每次 OCR 识别结果自动写入剪贴板，同时回填输入框并翻译。
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            outcome.text.clone(),
                        ));
                        app.pending_ocr_text = Some(outcome.text);
                        app.status_line =
                            format!("{} 识别完成，已复制到剪贴板并自动翻译", outcome.service);
                    }
                    Err(e) => {
                        app.status_line = format!("OCR 失败：{}", e);
                    }
                }
                app.focus_input_next_render = true;
                // 用户若已在识别期间点击空白处收起浮窗，结果回填但不要再次弹窗打扰。
                if !app.popup_dismissed {
                    app.present_main_window(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 清除某一项的全局快捷键：写回空串并立即生效；该功能仍保留，只是不再占用全局热键。
    pub(crate) fn clear_hotkey(&mut self, slot: HotkeySlot, cx: &mut Context<Self>) {
        if self.recording_hotkey {
            self.cancel_hotkey_recording();
        }
        match slot {
            HotkeySlot::Ocr => self.hotkey_text.clear(),
            HotkeySlot::Screenshot => self.screenshot_hotkey_text.clear(),
            HotkeySlot::Pin => self.pin_hotkey_text.clear(),
            HotkeySlot::SelectionTranslate => self.selection_translate_hotkey_text.clear(),
            HotkeySlot::InputTranslate => self.input_translate_hotkey_text.clear(),
        }
        self.apply_settings_now(cx);
        let (key, default, label) = match slot {
            HotkeySlot::Ocr => ("ocr_hotkey", DEFAULT_HOTKEY, "OCR 识屏"),
            HotkeySlot::Screenshot => ("screenshot_hotkey", DEFAULT_SCREENSHOT_HOTKEY, "截图"),
            HotkeySlot::Pin => ("pin_hotkey", DEFAULT_PIN_HOTKEY, "贴图"),
            HotkeySlot::SelectionTranslate => (
                "selection_translate_hotkey",
                DEFAULT_SELECTION_TRANSLATE_HOTKEY,
                "划词翻译",
            ),
            HotkeySlot::InputTranslate => (
                "input_translate_hotkey",
                DEFAULT_INPUT_TRANSLATE_HOTKEY,
                "输入翻译",
            ),
        };
        if self.config.string(key, default).is_empty() {
            self.save_status = format!("已清除{label}快捷键，可随时重新点击录制");
        }
        cx.notify();
    }

    /// 输入翻译快捷键：无论当前在设置页还是隐藏到托盘，都切回翻译页并聚焦输入框。
    fn show_input_translate(&mut self, cx: &mut Context<Self>) {
        self.stop_tts_playback();
        self.return_to_translate_for_ocr();
        self.present_main_window(cx);
        self.save_status.clear();
        self.status_line.clear();
        cx.notify();
    }

    /// 划词翻译快捷键返回：成功时把选中文字填入输入框并自动翻译，失败时弹出窗口说明原因。
    fn on_selection_translate(&mut self, result: Result<String, String>, cx: &mut Context<Self>) {
        self.stop_tts_playback();
        match result {
            Ok(text) if !text.trim().is_empty() => {
                self.return_to_translate_for_ocr();
                self.pending_ocr_text = Some(text.trim().to_string());
                self.status_line = "已读取选中文字并翻译".into();
                self.present_main_window(cx);
                cx.notify();
            }
            Ok(_) => {
                self.return_to_translate_for_ocr();
                self.status_line = "划词翻译：未读取到选中的文字，请先选中文本后重试".into();
                self.present_main_window(cx);
                cx.notify();
            }
            Err(e) => {
                self.return_to_translate_for_ocr();
                self.status_line = format!("划词翻译失败：{e}");
                self.present_main_window(cx);
                cx.notify();
            }
        }
    }

    fn on_screenshot_event(
        &mut self,
        origin: CaptureOrigin,
        result: Result<ocri_platform::ScreenshotOutcome, String>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(ocri_platform::ScreenshotOutcome::Ocr { png }) => {
                self.begin_ocr_png(png, cx);
            }
            Ok(ocri_platform::ScreenshotOutcome::Copied { ok, error }) => {
                if ok {
                    log::info!("截图已复制到剪贴板（未保存文件）");
                    self.status_line = "截图已复制到剪贴板".into();
                } else {
                    let detail = error.unwrap_or_default();
                    log::warn!("截图复制到剪贴板失败：{}", detail);
                    self.status_line = format!("截图已截取，但复制到剪贴板失败：{detail}");
                }
                // 与保存截图一致：保持静默，不弹出、不激活主窗口。
                cx.notify();
            }
            Ok(ocri_platform::ScreenshotOutcome::Saved { path, clipboard_ok }) => {
                log::info!("截图已保存：{}（剪贴板：{}）", path, clipboard_ok);
                self.status_line = if clipboard_ok {
                    format!("截图已保存并复制到剪贴板：{path}")
                } else {
                    format!("截图已保存，但复制到剪贴板失败：{path}")
                };
                // 截图后保持静默：不弹出、不激活、不恢复主窗口。
                cx.notify();
            }
            Ok(ocri_platform::ScreenshotOutcome::Pin { png, x, y }) => {
                match ocri_platform::create_pin_from_png(png, Some(x), Some(y)) {
                    Ok(()) => {
                        self.status_line = "已贴图".into();
                    }
                    Err(e) => {
                        log::warn!("贴图失败：{}", e);
                        self.status_line = format!("贴图失败：{e}");
                    }
                }
                cx.notify();
            }
            Ok(ocri_platform::ScreenshotOutcome::Cancelled) => {
                if origin == CaptureOrigin::Ocr {
                    self.ocr_busy = false;
                    self.status_line = "已取消识屏".into();
                    // 取消识屏后保持静默：不弹出、不激活主窗口。
                } else {
                    self.status_line = "已取消截图".into();
                }
                cx.notify();
            }
            Err(e) => {
                log::warn!("截图失败：{}", e);
                if origin == CaptureOrigin::Ocr {
                    self.ocr_busy = false;
                    self.status_line = format!("截图失败：{}", e);
                    self.focus_input_next_render = !self.show_settings;
                    self.present_main_window(cx);
                } else {
                    self.status_line = format!("截图失败：{}", e);
                }
                cx.notify();
            }
        }
    }

    fn collect_settings_form(&self, cx: &App) -> SettingsForm {
        let val = |e: &Entity<InputState>| e.read(cx).value().to_string();
        let mut form = SettingsForm::from_config(&self.config);
        form.auto_start = self.auto_start;
        form.proxy_enabled = self.proxy_enabled;
        form.proxy_host = val(&self.proxy_host);
        form.proxy_port = val(&self.proxy_port);
        form.proxy_user = val(&self.proxy_user);
        form.proxy_pass = val(&self.proxy_pass);
        form.ocr_enabled = vec![self.ocr_selected.clone()];
        form.translate_enabled = self
            .tr_toggles
            .iter()
            .filter(|(_, on)| *on)
            .map(|(k, _)| k.clone())
            .collect();
        form.ocr_space_key = val(&self.ocr_space_key);
        form.baidu_id = val(&self.baidu_id);
        form.baidu_secret = val(&self.baidu_secret);
        form.tencent_id = val(&self.tencent_id);
        form.tencent_key = val(&self.tencent_key);
        form.azure_endpoint = val(&self.azure_endpoint);
        form.azure_key = val(&self.azure_key);
        form.google_vision_key = val(&self.google_vision_key);
        form.vision_base = val(&self.vision_base);
        form.vision_key = val(&self.vision_key);
        form.vision_model = val(&self.vision_model);
        form.tess_language = val(&self.tess_language);
        form.custom_http_url = val(&self.custom_http_url);
        form.custom_http_key = val(&self.custom_http_key);
        form.custom_http_body = val(&self.custom_http_body);
        form.custom_http_path = val(&self.custom_http_path);
        form.chatglm_key = val(&self.chatglm_key);
        form.chatglm_model = val(&self.chatglm_model);
        form.gemini_key = val(&self.gemini_key);
        form.gemini_model = val(&self.gemini_model);
        form.openai_base = val(&self.openai_base);
        form.openai_key = val(&self.openai_key);
        form.openai_model = val(&self.openai_model);
        form.deepl_key = val(&self.deepl_key);
        form.google_cloud_key = val(&self.google_cloud_key);
        form.custom_translate = self
            .custom_translate
            .iter()
            .map(|entry| CustomTranslateForm {
                id: entry.id.clone(),
                name: val(&entry.name),
                request_path: val(&entry.base),
                api_key: val(&entry.api_key),
                model: val(&entry.model),
            })
            .collect();
        form.custom_ocr = self
            .custom_ocr
            .iter()
            .map(|entry| CustomOcrForm {
                id: entry.id.clone(),
                template: entry.template.clone(),
                name: val(&entry.name),
                base_url: val(&entry.base),
                api_key: val(&entry.api_key),
                model: val(&entry.model),
                body_template: val(&entry.body),
                text_path: val(&entry.text_path),
            })
            .collect();
        form.hotkey = self.hotkey_text.clone();
        form.screenshot_enabled = self.screenshot_enabled;
        form.screenshot_hotkey = self.screenshot_hotkey_text.clone();
        form.pin_hotkey = self.pin_hotkey_text.clone();
        form.selection_translate_hotkey = self.selection_translate_hotkey_text.clone();
        form.input_translate_hotkey = self.input_translate_hotkey_text.clone();
        form.screenshot_save_dir = val(&self.screenshot_save_dir_input);
        form.screenshot_save_to_file = self.screenshot_save_to_file;
        form
    }

    fn subscribe_auto_input(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._subs.push(cx.subscribe_in(
            input,
            window,
            |this: &mut Self, _input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_settings_input_changed(cx);
                }
            },
        ));
    }

    pub(crate) fn add_custom_translate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = next_instance_id("t");
        let key = format!("openai@{id}");
        let mut number = self.custom_translate.len() + 2;
        let make_name = |n: usize| format!("OpenAI 兼容 {n}");
        loop {
            let candidate = make_name(number);
            let exists = self
                .custom_translate
                .iter()
                .any(|e| e.name.read(cx).value() == candidate.as_str());
            if !exists {
                break;
            }
            number += 1;
        }
        let name_text = make_name(number);
        let name = mk_input(window, cx, &name_text, "服务名称");
        let base = mk_input(
            window,
            cx,
            "https://api.openai.com/v1",
            "https://api.openai.com/v1",
        );
        let api_key = mk_input(window, cx, "", "API Key");
        let model = mk_input(window, cx, "gpt-4o-mini", "gpt-4o-mini");
        for input in [&name, &base, &api_key, &model] {
            self.subscribe_auto_input(input, window, cx);
        }
        let idx = self.custom_translate.len();
        self.custom_translate.push(CustomTranslateEntry {
            id,
            key: key.clone(),
            name,
            base,
            api_key,
            model,
        });
        self.tr_entries.push(TranslateEntry {
            key: key.clone(),
            label: String::new(),
            custom_idx: Some(idx),
        });
        self.tr_toggles.push((key.clone(), true));
        self.tr_param_open.insert(key.clone());
        self.start_param_reveal(&key);
        self.apply_settings_now(cx);
        self.save_status = format!("已添加 {} 并立即生效", name_text);
        cx.notify();
    }

    pub(crate) fn remove_custom_translate(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pos) = self
            .custom_translate
            .iter()
            .position(|entry| entry.id == id)
        else {
            return;
        };
        let removed = self.custom_translate.remove(pos);
        self.tr_entries.retain(|entry| entry.key != removed.key);
        self.tr_toggles.retain(|(key, _)| key != &removed.key);
        self.param_reveals.remove(&removed.key);
        self.tr_param_open.remove(&removed.key);
        self.service_tests.remove(&format!("tr:{}", removed.key));
        self.apply_settings_now(cx);
        self.save_status = "已删除自定义翻译服务".to_string();
        cx.notify();
    }

    pub(crate) fn add_custom_ocr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = next_instance_id("o");
        let template = "custom_openai_vision".to_string();
        let key = format!("{template}@{id}");
        let mut number = self.custom_ocr.len() + 2;
        let make_name = |n: usize| format!("自定义视觉 OCR {n}");
        loop {
            let candidate = make_name(number);
            let exists = self
                .custom_ocr
                .iter()
                .any(|e| e.name.read(cx).value() == candidate.as_str());
            if !exists {
                break;
            }
            number += 1;
        }
        let name_text = make_name(number);
        let name = mk_input(window, cx, &name_text, "服务名称");
        let base = mk_input(
            window,
            cx,
            "https://api.openai.com/v1",
            "https://api.openai.com/v1",
        );
        let api_key = mk_input(window, cx, "", "API Key");
        let model = mk_input(window, cx, "gpt-4o-mini", "如 gpt-4o-mini / qwen-vl-plus");
        let body = mk_input(
            window,
            cx,
            "",
            "{\"image\":\"{{image_base64}}\",\"language\":\"{{language}}\"}",
        );
        let text_path = mk_input(window, cx, "", "响应文本路径，如 data.text");
        for input in [&name, &base, &api_key, &model, &body, &text_path] {
            self.subscribe_auto_input(input, window, cx);
        }
        let idx = self.custom_ocr.len();
        self.custom_ocr.push(CustomOcrEntry {
            id,
            template,
            key: key.clone(),
            name,
            base,
            api_key,
            model,
            body,
            text_path,
        });
        self.ocr_entries.push(OcrEntry {
            key: key.clone(),
            label: String::new(),
            custom_idx: Some(idx),
        });
        self.ocr_selected = key;
        self.ocr_param_open = true;
        self.start_ocr_param_reveal();
        self.apply_settings_now(cx);
        self.save_status = format!("已添加 {} 并立即生效", name_text);
        cx.notify();
    }

    pub(crate) fn remove_custom_ocr(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pos) = self.custom_ocr.iter().position(|entry| entry.id == id) else {
            return;
        };
        let removed = self.custom_ocr.remove(pos);
        self.ocr_entries.retain(|entry| entry.key != removed.key);
        self.service_tests.remove(&format!("ocr:{}", removed.key));
        if self.ocr_selected == removed.key {
            self.ocr_selected = "system".to_string();
        }
        self.ocr_param_open = false;
        self.apply_settings_now(cx);
        self.save_status = "已删除自定义 OCR 服务".to_string();
        cx.notify();
    }

    pub(crate) fn start_ocr_pack_download(&mut self, pack_id: &str, cx: &mut Context<Self>) {
        if self.ocr_download.is_some() {
            self.save_status = "已有离线引擎包正在下载，请等待完成".to_string();
            cx.notify();
            return;
        }
        let Some(spec) = ocri_engine::ocr_packs::pack_spec(pack_id) else {
            return;
        };
        if ocri_engine::ocr_packs::pack_pending_delete(spec) {
            self.ocr_pack_error = Some((
                spec.id.to_string(),
                "旧版离线包已标记删除，请重启 Ocri 后再下载".to_string(),
            ));
            self.save_status = "请先重启 Ocri 清理旧版离线引擎包".to_string();
            cx.notify();
            return;
        }
        let pack_id_owned = spec.id.to_string();
        let service_done = spec.service.to_string();
        let name = spec.name.to_string();
        let name_done = name.clone();
        let progress = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(spec.download_size));
        let installing = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        self.ocr_pack_error = None;
        self.ocr_download = Some(OcrPackDownloadUi {
            pack_id: pack_id_owned.clone(),
            received: 0,
            total: Some(spec.download_size),
            phase: OcrPackPhase::Downloading,
        });
        self.save_status = format!("正在下载 {}…", name);
        cx.notify();

        let client = self.client.clone();
        let progress_bg = progress.clone();
        let total_bg = total.clone();
        let installing_bg = installing.clone();
        let finished_bg = finished.clone();
        let id_for_task = pack_id_owned.clone();
        let id_for_finish = pack_id_owned.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    ui_runtime().block_on(ocri_engine::ocr_packs::install_pack(
                        &client,
                        &id_for_task,
                        move |event| match event {
                            ocri_engine::ocr_packs::OcrPackProgress::Downloading {
                                received,
                                total,
                            } => {
                                progress_bg.store(received, Ordering::Relaxed);
                                if let Some(t) = total {
                                    if t > 0 {
                                        total_bg.store(t, Ordering::Relaxed);
                                    }
                                }
                            }
                            ocri_engine::ocr_packs::OcrPackProgress::Installing => {
                                installing_bg.store(true, Ordering::Relaxed);
                            }
                        },
                    ))
                })
                .await;
            finished_bg.store(true, Ordering::Relaxed);
            let _ = this.update(cx, |app, cx| {
                app.ocr_download = None;
                match result {
                    Ok(()) => {
                        app.ocr_pack_error = None;
                        app.ocr_selected = service_done;
                        app.start_ocr_param_reveal();
                        app.apply_settings_now(cx);
                        app.save_status = format!("{} 已安装并切换为当前 OCR", name_done);
                    }
                    Err(err) => {
                        app.ocr_pack_error = Some((id_for_finish, err));
                        app.save_status = format!("{} 下载失败", name_done);
                    }
                }
                cx.notify();
            });
        })
        .detach();

        let progress_t = progress;
        let total_t = total;
        let installing_t = installing;
        let finished_t = finished;
        let pack_id_t = pack_id_owned;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let received = progress_t.load(Ordering::Relaxed);
            let total = total_t.load(Ordering::Relaxed);
            let phase = if installing_t.load(Ordering::Relaxed) {
                OcrPackPhase::Installing
            } else {
                OcrPackPhase::Downloading
            };
            let done = finished_t.load(Ordering::Relaxed);
            let _ = this.update(cx, |app, cx| {
                if let Some(download) = app.ocr_download.as_mut() {
                    if download.pack_id == pack_id_t {
                        download.received = received;
                        download.total = Some(total);
                        download.phase = phase;
                        cx.notify();
                    }
                }
            });
            if done {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn remove_ocr_pack(&mut self, pack_id: &str, cx: &mut Context<Self>) {
        if self
            .ocr_download
            .as_ref()
            .is_some_and(|download| download.pack_id == pack_id)
        {
            return;
        }
        let Some(spec) = ocri_engine::ocr_packs::pack_spec(pack_id) else {
            return;
        };
        let service = spec.service.to_string();
        let name = spec.name.to_string();
        let was_selected = self.ocr_selected == service;
        match ocri_engine::ocr_packs::remove_pack(pack_id) {
            Ok(immediate) => {
                self.ocr_pack_error = None;
                if was_selected {
                    self.ocr_selected = "system".to_string();
                    self.start_ocr_param_reveal();
                    self.apply_settings_now(cx);
                }
                self.save_status = if immediate {
                    if was_selected {
                        format!("{} 已删除，OCR 已切换为 Windows 系统 OCR", name)
                    } else {
                        format!("{} 已删除", name)
                    }
                } else if was_selected {
                    format!(
                        "{} 已标记删除，重启 Ocri 后自动清理；OCR 已切换为 Windows 系统 OCR",
                        name
                    )
                } else {
                    format!("{} 已标记删除，重启 Ocri 后自动清理", name)
                };
                cx.notify();
            }
            Err(err) => {
                self.ocr_pack_error = Some((pack_id.to_string(), err));
                self.save_status = format!("{} 删除失败", name);
                cx.notify();
            }
        }
    }

    /// 文本输入停止约 450ms 后自动应用；选择类控件直接调用 `apply_settings_now`。
    fn on_settings_input_changed(&mut self, cx: &mut Context<Self>) {
        self.service_tests.clear();
        self.settings_dirty_seq = self.settings_dirty_seq.wrapping_add(1);
        let seq = self.settings_dirty_seq;
        self.save_status = "正在自动应用修改…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.settings_dirty_seq == seq {
                    app.apply_settings_now(cx);
                }
            });
        })
        .detach();
    }

    fn apply_settings_now(&mut self, cx: &mut Context<Self>) {
        let old_hotkey = self.config.string("ocr_hotkey", DEFAULT_HOTKEY);
        let old_screenshot_hotkey = self
            .config
            .string("screenshot_hotkey", DEFAULT_SCREENSHOT_HOTKEY);
        let old_pin_hotkey = self.config.string("pin_hotkey", DEFAULT_PIN_HOTKEY);
        let old_selection_hotkey = self.config.string(
            "selection_translate_hotkey",
            DEFAULT_SELECTION_TRANSLATE_HOTKEY,
        );
        let old_input_hotkey = self
            .config
            .string("input_translate_hotkey", DEFAULT_INPUT_TRANSLATE_HOTKEY);
        let old_screenshot_enabled = self.config.bool("screenshot_enabled", false);
        let old_screenshot_save_to_file = self.config.bool("screenshot_save_to_file", false);
        let form = self.collect_settings_form(cx);
        let report = form.apply(&self.config);
        if let Err(e) = ocri_platform::set_auto_start(form.auto_start) {
            log::warn!("同步开机自启动设置失败：{}", e);
        }
        self.hotkey_suspended = false;
        #[cfg(windows)]
        let hotkey_res = {
            let ocr_key = self.config.string("ocr_hotkey", DEFAULT_HOTKEY);
            let shot_key = self
                .config
                .string("screenshot_hotkey", DEFAULT_SCREENSHOT_HOTKEY);
            let pin_key = self.config.string("pin_hotkey", DEFAULT_PIN_HOTKEY);
            let selection_key = self.config.string(
                "selection_translate_hotkey",
                DEFAULT_SELECTION_TRANSLATE_HOTKEY,
            );
            let input_key = self
                .config
                .string("input_translate_hotkey", DEFAULT_INPUT_TRANSLATE_HOTKEY);
            let enabled = self.config.bool("screenshot_enabled", false);
            ocri_platform::update_hotkeys(
                &ocr_key,
                if enabled { shot_key.as_str() } else { "" },
                if enabled { pin_key.as_str() } else { "" },
                &selection_key,
                &input_key,
            )
        };
        #[cfg(not(windows))]
        let hotkey_res: Result<(), String> = Ok(());
        if let Err(e) = hotkey_res {
            log::warn!("全局快捷键更新失败：{}", e);
            // 任意快捷键注册失败时整体回滚配置，运行中继续使用旧热键与旧总开关。
            self.config.set("ocr_hotkey", serde_json::json!(old_hotkey));
            self.config.set(
                "screenshot_hotkey",
                serde_json::json!(old_screenshot_hotkey),
            );
            self.config
                .set("pin_hotkey", serde_json::json!(old_pin_hotkey));
            self.config.set(
                "selection_translate_hotkey",
                serde_json::json!(old_selection_hotkey),
            );
            self.config.set(
                "input_translate_hotkey",
                serde_json::json!(old_input_hotkey),
            );
            self.config.set(
                "screenshot_enabled",
                serde_json::json!(old_screenshot_enabled),
            );
            self.config.set(
                "screenshot_save_to_file",
                serde_json::json!(old_screenshot_save_to_file),
            );
            self.hotkey_text = old_hotkey.clone();
            self.screenshot_hotkey_text = old_screenshot_hotkey;
            self.pin_hotkey_text = old_pin_hotkey;
            self.selection_translate_hotkey_text = old_selection_hotkey;
            self.input_translate_hotkey_text = old_input_hotkey;
            self.screenshot_enabled = old_screenshot_enabled;
            self.screenshot_save_to_file = old_screenshot_save_to_file;
            self.save_status = if report.proxy_error {
                format!("{}；{}", report.status_message(), e)
            } else {
                format!("{}；已保留原设置", e)
            };
        } else if report.proxy_error {
            self.save_status = report.status_message().to_string();
        } else {
            self.save_status = "已自动保存并立即生效".to_string();
        }
        self.client = client_from_config(&self.config);
        self.cards = build_idle_cards(&self.config);
        if !self.source_text.trim().is_empty() {
            self.schedule_translate(cx);
        } else {
            self.status_line.clear();
            cx.notify();
        }
    }

    fn stop_tts_playback(&mut self) {
        if self.tts_playing.take().is_some() {
            ocri_platform::tts::stop();
        }
    }

    pub(crate) fn toggle_tts(
        &mut self,
        key: String,
        text: String,
        display: String,
        cx: &mut Context<Self>,
    ) {
        let lang = self.to.clone();
        self.toggle_tts_with_lang(key, text, display, lang, cx);
    }

    /// 朗读输入框里的原文（OCR 识别结果或手动输入的文字）。
    pub(crate) fn toggle_source_tts(&mut self, cx: &mut Context<Self>) {
        let text = self.source_text.clone();
        if text.trim().is_empty() {
            return;
        }
        let lang = ocri_platform::tts::speech_lang_for_text(&text, &self.from);
        self.toggle_tts_with_lang("source".to_string(), text, "原文".to_string(), lang, cx);
    }

    fn toggle_tts_with_lang(
        &mut self,
        key: String,
        text: String,
        display: String,
        lang: String,
        cx: &mut Context<Self>,
    ) {
        if self
            .tts_playing
            .as_ref()
            .is_some_and(|active| active.key == key)
        {
            self.stop_tts_playback();
            self.status_line = "已停止朗读".to_string();
            cx.notify();
            return;
        }
        self.stop_tts_playback();
        self.tts_seq = self.tts_seq.wrapping_add(1).max(1);
        let generation = self.tts_seq;
        match ocri_platform::tts::speak(&text, &lang, generation) {
            Ok(()) => {
                self.tts_playing = Some(TtsPlayback {
                    key,
                    generation,
                    display: display.clone(),
                });
                self.status_line = format!("正在朗读 {display}");
            }
            Err(e) => {
                self.status_line = format!("朗读失败：{e}");
            }
        }
        cx.notify();
    }

    fn schedule_translate(&mut self, cx: &mut Context<Self>) {
        self.stop_tts_playback();
        let text = self.source_text.trim().to_string();
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        if text.is_empty() {
            self.cards = build_idle_cards(&self.config);
            self.status_line.clear();
            cx.notify();
            return;
        }
        let services: Vec<String> = self.config.translate_services().into_iter().collect();
        self.cards = build_idle_cards(&self.config)
            .into_iter()
            .map(|mut card| {
                card.status = CardStatus::Loading;
                card.elapsed_ms = None;
                card
            })
            .collect();
        cx.notify();

        // 每个服务独立发起请求、独立更新卡片：快的服务先出结果，慢或失败的服务不阻塞其它卡片。
        for key in services {
            let client = self.client.clone();
            let config = self.config.clone();
            let from = self.from.clone();
            let to = self.to.clone();
            let text = text.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(280))
                    .await;
                let still = this
                    .update(cx, |app, _| {
                        app.seq == seq && app.source_text.trim() == text
                    })
                    .unwrap_or(false);
                if !still {
                    return;
                }
                let key_for_task = key.clone();
                let started = std::time::Instant::now();
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        ui_runtime().block_on(async move {
                            translate_one(&client, &config, &key_for_task, &text, &from, &to).await
                        })
                    })
                    .await;
                let elapsed_ms = started.elapsed().as_millis() as u64;
                let _ = this.update(cx, |app, cx| {
                    if app.seq != seq {
                        return;
                    }
                    if let Some(card) = app.cards.iter_mut().find(|c| c.instance_key == key) {
                        card.status = match res {
                            Ok(data) => CardStatus::Done(data),
                            Err(e) => CardStatus::Error(e),
                        };
                        card.elapsed_ms = Some(elapsed_ms);
                        card.reveal = Some(CardReveal::enter(Instant::now()));
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(crate) fn reorder_translate_card(
        &mut self,
        from_key: &str,
        to_key: &str,
        cx: &mut Context<Self>,
    ) {
        if !ocri_core::reorder_vec_by_key(&mut self.cards, from_key, to_key, |card| {
            card.instance_key.as_str()
        }) {
            return;
        }
        let order: Vec<String> = self
            .cards
            .iter()
            .map(|card| card.instance_key.clone())
            .collect();
        self.config
            .set("translate_service_list", serde_json::json!(order));
        cx.notify();
    }

    fn swap_languages(&mut self, cx: &mut Context<Self>) {
        self.request_close_lang_menu();
        let old_from = if self.from == "auto" {
            "en".to_string()
        } else {
            self.from.clone()
        };
        self.from = self.to.clone();
        self.to = old_from;
        self.config
            .set("translate_source_language", serde_json::json!(self.from));
        self.config
            .set("translate_target_language", serde_json::json!(self.to));
        if !self.source_text.trim().is_empty() {
            self.schedule_translate(cx);
        }
        cx.notify();
    }

    fn clear_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_tts_playback();
        self.source_text.clear();
        self.source_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.cards = build_idle_cards(&self.config);
        self.status_line.clear();
        self.seq = self.seq.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn set_dark_mode(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        self.config.set(
            "app_theme",
            serde_json::json!(if dark { "dark" } else { "light" }),
        );
        theme::apply_theme(cx, dark, &self.palette, self.system_ui_font.as_deref());
        cx.notify();
    }

    pub(crate) fn set_palette(&mut self, palette: &str, cx: &mut Context<Self>) {
        let def = palette_by_id(palette);
        if self.palette == def.id {
            return;
        }
        self.palette = def.id.to_string();
        self.config
            .set("app_palette", serde_json::json!(self.palette));
        theme::apply_theme(cx, self.dark, &self.palette, self.system_ui_font.as_deref());
        // 窗口/任务栏与托盘图标跟随主题配色（使用调色板的主题种子色，保证白色图形对比度）。
        ocri_platform::set_theme_icon_rgb(def.seed);
        self.save_status = format!("已切换为「{}」配色并立即生效", def.label);
        cx.notify();
    }

    pub(crate) fn select_language(&mut self, source: bool, key: String, cx: &mut Context<Self>) {
        self.request_close_lang_menu();
        if source {
            self.from = key;
            self.config
                .set("translate_source_language", serde_json::json!(self.from));
        } else {
            self.to = key;
            self.config
                .set("translate_target_language", serde_json::json!(self.to));
        }
        if !self.source_text.trim().is_empty() {
            self.schedule_translate(cx);
        }
        cx.notify();
    }

    /// 退出快捷键录制并恢复旧全局热键（切标签页 / 返回 / 点击取消共用）。
    pub(crate) fn cancel_hotkey_recording(&mut self) {
        self.recording_hotkey = false;
        if self.hotkey_suspended {
            let _ = ocri_platform::resume_hotkeys();
            self.hotkey_suspended = false;
        }
    }

    pub(crate) fn open_donate(&mut self, cx: &mut Context<Self>) {
        self.donate_open = true;
        self.donate_tab = 0;
        cx.notify();
    }

    pub(crate) fn close_donate(&mut self, cx: &mut Context<Self>) {
        self.donate_open = false;
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_settings = false;
        self.cancel_hotkey_recording();
        self.open_lang_menu = None;
        self.menu_anim = LangMenuAnim::settled();
        self.pressed_switch = None;
        if self.donate_open {
            self.close_donate(cx);
        }
        self.donate_open = false;
        let input = self.source_input.clone();
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn toggle_lang_menu(&mut self, side: LangMenuSide, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.open_lang_menu == Some(side) && self.menu_anim.closing_at.is_none() {
            self.request_close_lang_menu();
        } else {
            self.open_lang_menu = Some(side);
            self.menu_anim = LangMenuAnim::enter(now);
        }
        cx.notify();
    }

    pub(crate) fn request_close_lang_menu(&mut self) {
        if self.open_lang_menu.is_none() || self.menu_anim.closing_at.is_some() {
            return;
        }
        let now = Instant::now();
        let opacity = self.menu_anim.opacity.sample(now);
        self.menu_anim.opacity_at_close = opacity.clamp(0.0, 1.0);
        self.menu_anim.closing_at = Some(now);
    }

    pub(crate) fn sample_menu_frame(&mut self, now: Instant) -> Option<LangMenuFrame> {
        if self.open_lang_menu.is_none() {
            return None;
        }
        let frame = self.menu_anim.sample(now);
        if frame.is_none() && self.menu_anim.closing_at.is_none() {
            self.open_lang_menu = None;
        }
        frame
    }

    pub(crate) fn start_copy_feedback(&mut self, key: impl Into<String>, cx: &mut Context<Self>) {
        let now = Instant::now();
        let hold_end = motion::COPY_SWITCH_DELAY_MS + motion::COPY_HOLD_MS;
        let fade_end = hold_end + motion::COPY_FADE_MS;
        self.copy_feedback.retain(|_, feedback| {
            now.saturating_duration_since(feedback.clicked_at)
                .as_secs_f32()
                * 1000.0
                < fade_end
        });
        self.copy_feedback
            .insert(key.into(), CopyFeedback { clicked_at: now });
        cx.notify();
    }

    /// 每张卡/原文复制按钮各自维护反馈，点击另一个复制按钮不会等待上一个动画结束。
    pub(crate) fn sample_copy_feedback(&mut self, now: Instant) -> Vec<CopyFeedbackFrame> {
        let hold_end = motion::COPY_SWITCH_DELAY_MS + motion::COPY_HOLD_MS;
        let fade_end = hold_end + motion::COPY_FADE_MS;
        let mut frames = Vec::new();
        self.copy_feedback.retain(|key, feedback| {
            let elapsed_ms = now
                .saturating_duration_since(feedback.clicked_at)
                .as_secs_f32()
                * 1000.0;
            if elapsed_ms >= fade_end {
                return false;
            }
            let (copy_opacity, check_opacity) = if elapsed_ms < motion::COPY_SWITCH_DELAY_MS {
                (1.0, 0.0)
            } else if elapsed_ms < hold_end {
                (0.0, 1.0)
            } else {
                let t = ((elapsed_ms - hold_end) / motion::COPY_FADE_MS).clamp(0.0, 1.0);
                (t, 1.0 - t)
            };
            frames.push(CopyFeedbackFrame {
                key: key.clone(),
                copy_opacity,
                check_opacity,
            });
            true
        });
        frames
    }

    /// 检查 GitHub 最新正式版；结果只用于展示提示和跳转 Release 页面，不自动下载安装。
    pub(crate) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update_check, update::UpdateCheckState::Checking) {
            return;
        }
        self.update_check = update::UpdateCheckState::Checking;
        cx.notify();
        let client = self.client.clone();
        let current = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async move {
                    let res =
                        ui_runtime().block_on(update::fetch_latest_release(&client, &current));
                    match res {
                        Ok(info) => {
                            if update::version_is_newer(&info.version, &current) {
                                update::UpdateCheckState::Available(info)
                            } else {
                                update::UpdateCheckState::UpToDate {
                                    version: info.version,
                                }
                            }
                        }
                        Err(err) => update::UpdateCheckState::Failed(err),
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.update_check = state;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn start_tab_transition(&mut self) {
        self.tab_transition = TabTransition::start(Instant::now());
    }

    pub(crate) fn sample_tab_transition(&mut self, now: Instant) -> (f32, f32, bool) {
        self.tab_transition.sample(now)
    }

    pub(crate) fn test_ocr_service(&mut self, key: String, cx: &mut Context<Self>) {
        let state_key = format!("ocr:{key}");
        if matches!(
            self.service_tests.get(&state_key),
            Some(ServiceTestState::Testing)
        ) {
            return;
        }
        // 测试前立即应用当前输入框内容，避免 450ms 自动保存防抖导致测到旧 Key。
        self.apply_settings_now(cx);
        self.service_tests
            .insert(state_key.clone(), ServiceTestState::Testing);
        cx.notify();
        let client = self.client.clone();
        let config = self.config.clone();
        let key_for_task = key.clone();
        cx.spawn(async move |this, cx| {
            let (res, elapsed_ms) = cx
                .background_executor()
                .spawn(async move {
                    let started = Instant::now();
                    let res = ui_runtime().block_on(ocri_engine::test_ocr_service(
                        &client,
                        &config,
                        &key_for_task,
                    ));
                    (res, started.elapsed().as_millis() as u64)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = match res {
                    Ok(text) => ServiceTestState::Success {
                        detail: summarize_test_detail(&text, 36),
                        elapsed_ms,
                    },
                    Err(err) => ServiceTestState::Failed(summarize_test_detail(&err, 180)),
                };
                app.service_tests.insert(state_key, state);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn test_translate_service(&mut self, key: String, cx: &mut Context<Self>) {
        let state_key = format!("tr:{key}");
        if matches!(
            self.service_tests.get(&state_key),
            Some(ServiceTestState::Testing)
        ) {
            return;
        }
        self.apply_settings_now(cx);
        self.service_tests
            .insert(state_key.clone(), ServiceTestState::Testing);
        cx.notify();
        let client = self.client.clone();
        let config = self.config.clone();
        let key_for_task = key.clone();
        cx.spawn(async move |this, cx| {
            let (res, elapsed_ms) = cx
                .background_executor()
                .spawn(async move {
                    let started = Instant::now();
                    let res = ui_runtime().block_on(ocri_engine::test_translate_service(
                        &client,
                        &config,
                        &key_for_task,
                    ));
                    (res, started.elapsed().as_millis() as u64)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = match res {
                    Ok(text) => ServiceTestState::Success {
                        detail: summarize_test_detail(&text, 36),
                        elapsed_ms,
                    },
                    Err(err) => ServiceTestState::Failed(summarize_test_detail(&err, 180)),
                };
                app.service_tests.insert(state_key, state);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn start_ocr_param_reveal(&mut self) {
        self.ocr_param_reveal = SectionReveal::enter(Instant::now());
    }

    pub(crate) fn sample_ocr_param_reveal(&mut self, now: Instant) -> (f32, f32, bool) {
        self.ocr_param_reveal.sample(now)
    }

    pub(crate) fn start_param_reveal(&mut self, key: &str) {
        self.param_reveals
            .insert(key.to_string(), SectionReveal::enter(Instant::now()));
    }

    pub(crate) fn stop_param_reveal(&mut self, key: &str) {
        self.param_reveals.remove(key);
    }

    pub(crate) fn sample_param_reveal(
        &mut self,
        key: &str,
        now: Instant,
    ) -> Option<(f32, f32, bool)> {
        self.param_reveals
            .get_mut(key)
            .map(|state| state.sample(now))
    }
}

#[cfg(windows)]
fn apply_windows_round_corners(window: &mut Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(w) = handle.as_raw() {
            let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
            if unsafe { IsWindow(hwnd) } == 0 {
                log::debug!("DwmSetWindowAttribute skipped: invalid HWND {:?}", hwnd);
                return;
            }
            let preference = DWMWCP_ROUND;
            let hr = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    &preference as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&preference) as u32,
                )
            };
            if hr < 0 {
                // 非 Win11 或 DWM 不可用时保持系统默认窗口形状，不影响启动。
                log::debug!(
                    "DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE) failed: HRESULT=0x{:08X}",
                    hr as u32
                );
            }
        }
    }
}

/// 让主窗不出现在任务栏，但仍保留标准标题栏（最小化/最大化/关闭）：
/// 平台侧通过隐藏 owner 窗口实现，避免 WS_EX_TOOLWINDOW 把标题栏退化成仅关闭按钮的小样式。
#[cfg(windows)]
fn apply_windows_popup_window_style(window: &mut Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(w) = handle.as_raw() {
            ocri_platform::apply_no_taskbar_window_style(w.hwnd.get() as isize);
        }
    }
}

#[cfg(windows)]
fn set_topmost(window: &mut Window, on: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(w) = handle.as_raw() {
            let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
            unsafe {
                SetWindowPos(
                    hwnd,
                    if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}
#[cfg(not(windows))]
fn set_topmost(_window: &mut Window, _on: bool) {}

impl Render for TranslateApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(text) = self.pending_ocr_text.take() {
            self.source_text = text.clone();
            self.source_input
                .update(cx, |state, cx| state.set_value(text, window, cx));
            self.schedule_translate(cx);
        }
        if self.focus_input_next_render && !self.show_settings {
            self.focus_input_next_render = false;
            let input = self.source_input.clone();
            input.update(cx, |state, cx| state.focus(window, cx));
        }
        if self.show_settings {
            views::settings_view::render(self, window, cx)
        } else {
            views::translate_view::render(self, window, cx)
        }
    }
}

pub fn run(config: Config) {
    // 启动时先清理上次标记删除的离线 OCR 引擎包（此时尚未加载 ONNX Runtime，可安全删除）。
    ocri_engine::ocr_packs::cleanup_pending_deletions();
    // 临时验证包：把字体渲染诊断追加到与启动日志相同的 system_font.log。
    std::env::set_var(
        "OCRI_SYSTEM_FONT_LOG",
        config.path().with_file_name("system_font.log"),
    );
    std::env::remove_var("OCRI_FONT_DIAG_FAMILY");
    // 强制灰度文本渲染仅为历史诊断实验：GPUI 灰度路径使用 ALIASED 1x1 alpha 纹理，
    // 会产生 8 级覆盖率锯齿。这里固定走 ClearType 子像素渲染，不再读取旧配置项。
    std::env::set_var("OCRI_FORCE_GRAYSCALE", "false");
    // 验证包：跟随系统字体时关闭 GPUI 的增强对比度/gamma alpha 修正，直接使用原始覆盖度。
    let disable_text_enhance = cfg!(windows) && config.bool("follow_system_font", false);
    std::env::set_var(
        "OCRI_DISABLE_TEXT_ENHANCE",
        if disable_text_enhance {
            "true"
        } else {
            "false"
        },
    );
    gpui_kit::application()
        .with_assets(OcriAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // 跟随系统界面字体（如鸿蒙黑体 SemiBold）时使用灰度文本渲染：
            // GPUI 灰度路径已改为 ClearType 3x1 覆盖度转单通道灰阶，无子像素彩边且保留完整灰阶；
            // 默认模式仍保持系统 ClearType 行为。
            if cfg!(windows) && config.bool("follow_system_font", false) {
                cx.set_text_rendering_mode(gpui_kit::TextRenderingMode::Grayscale);
            }
            let prefs_theme = config.string("app_theme", "system");
            let dark = matches!(prefs_theme.as_str(), "dark");
            let palette = config.string("app_palette", DEFAULT_PALETTE_ID);
            // 系统字体只在启动阶段解析一次；关闭时完全不读取系统字体设置。
            let follow_system_font = config.bool("follow_system_font", false);
            let mut system_font =
                fonts::resolve_startup(follow_system_font, config.path(), |family| {
                    let text_system = cx.text_system();
                    let font_id = text_system.resolve_font(&gpui_kit::font(family));
                    text_system
                        .get_font_for_id(font_id)
                        .is_some_and(|resolved| resolved.family.eq_ignore_ascii_case(family))
                });
            // 在 GPUI 字体系统上做枚举检查、字重探测与按需字体注册，再写诊断日志。
            let gpui_font_injection = gpui_font::prepare(cx, &mut system_font);
            if let Some(family) = gpui_font_injection.family.as_deref() {
                std::env::set_var("OCRI_FONT_DIAG_FAMILY", family);
            }
            let _ = fonts::write_startup_log(config.path(), &system_font);
            log::info!("{}", system_font.diagnostic_line());
            let resolved_system_font = gpui_font_injection.family;
            theme::apply_theme(
                cx,
                dark,
                palette_by_id(&palette).id,
                resolved_system_font.as_deref(),
            );
            gpui_font::append_ui_font_diag(cx, config.path());
            if std::env::args().any(|arg| arg == "--gallery") {
                let gallery_palette = palette.clone();
                let gallery_font = resolved_system_font.clone();
                let window = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(120.), px(80.)),
                            size(px(780.), px(900.)),
                        ))),
                        window_min_size: Some(size(px(560.), px(600.))),
                        titlebar: Some(TitlebarOptions {
                            title: Some("Ocri Gallery".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    move |window, cx| {
                        cx.new(|cx| {
                            gallery::GalleryApp::new(
                                window,
                                cx,
                                gallery_palette.clone(),
                                gallery_font.clone(),
                            )
                        })
                    },
                );
                window.detach();
                ocri_platform::set_theme_icon_rgb(palette_by_id(&palette).seed);
                return;
            }
            let (restored_bounds, restored_display_id) = initial_window_bounds(&config, cx);
            let cfg = config.clone();
            let initial_system_font = resolved_system_font.clone();
            let window = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(restored_bounds)),
                    display_id: restored_display_id,
                    window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Ocri".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| {
                        TranslateApp::new(window, cx, cfg.clone(), initial_system_font.clone())
                    })
                },
            );
            window.detach();
            ocri_platform::set_theme_icon_rgb(palette_by_id(&palette).seed);
        });
}
