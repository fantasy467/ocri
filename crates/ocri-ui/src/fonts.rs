//! 系统界面字体跟随（Windows，兼容 noMeiryoUI）。
//!
//! 仅在设置项 `follow_system_font` 开启时，于应用启动阶段执行一次：
//! 1. `SystemParametersInfoW(SPI_GETNONCLIENTMETRICS)` 读取完整 `ncm.lfMessageFont`；
//!    仅当该 API 调用失败时才回退读取 `HKCU\Control Panel\Desktop\WindowMetrics\MessageFont`
//!    （REG_BINARY LOGFONTW 整体解析）。
//! 2. 首选 DirectWrite 官方 `IDWriteGdiInterop::CreateFontFromLOGFONT(&lfMessageFont)`，
//!    从返回的 `IDWriteFont` 读取 `GetFontFamily().GetFamilyNames()`（en-US 英文名 + 本地化名）
//!    与 `GetWeight()`。这样 noMeiryoUI 写入 GDI 全名（如 `鸿蒙黑体 SemiBold`）时也能正确解析。
//! 3. 仅当 `CreateFontFromLOGFONT` 失败或结果无法被 GPUI 直接加载时，遍历系统字体集合兜底：
//!    比对 `FULL_NAME`、`WIN32_FAMILY_NAMES + WIN32_SUBFAMILY_NAMES`、以及去掉末尾字重词后的
//!    家族名；命中后记录对应 `IDWriteFont::GetWeight()`。
//! 4. 优先将 en-US 英文 Family Name 交给 GPUI `resolve_font` 校验（必须直接命中），
//!    不被接受时再尝试当前 locale、zh-CN、zh-TW 等本地化名；最终返回引擎真正能加载的名称与字重。
//! 5. 开启且解析成功时，普通 UI 文本字重抬升封顶在 Medium 500，标题等粗体层级保持 700；
//!    若 DirectWrite 命中结果带伪粗体（`GetSimulations` 含 `BOLD`）则完全不做字重抬升。
//!    开关关闭时完全不介入，保持 100% 原始字体与字重。
//! 6. 启动时把带时间戳的一行诊断日志覆盖写入配置同级的 `system_font.log`。
//!
//! 结果只在启动时解析一次并缓存；图标字体与等宽字体不受影响。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 解析成功时的系统 UI 字重（0 表示未启用/未解析成功，沿用设计 Token 的原始字重）。
static RESOLVED_UI_WEIGHT: AtomicU16 = AtomicU16::new(0);

/// 普通 UI 文本（400/500 字重）的字重地板上限：与系统界面字体解析出的
/// Semibold（603 归一化为 600）对齐，正文 400/500 统一抬到 600，标题 700 保持不变。
const BODY_WEIGHT_BOOST_CAP: f32 = 600.0;

/// 按设计层级映射字重：普通 UI 文本封顶 500，标题等粗体层级保持至少 700。
pub(crate) fn map_type_weight(token_weight: f32, system_weight: u16) -> f32 {
    if system_weight < 100 {
        return token_weight;
    }
    let system = f32::from(system_weight).clamp(100.0, 900.0);
    if token_weight <= 500.0 {
        token_weight
            .max(system.min(BODY_WEIGHT_BOOST_CAP))
            .clamp(100.0, BODY_WEIGHT_BOOST_CAP)
    } else {
        token_weight.max(system).clamp(100.0, 900.0)
    }
}

/// 普通 UI 文本字重映射：开启并解析成功时 `max(原字重, 系统字重)`，否则保持原字重。
pub fn effective_type_weight(token_weight: f32) -> f32 {
    let mapped = map_type_weight(token_weight, RESOLVED_UI_WEIGHT.load(Ordering::Relaxed));
    crate::gpui_font::quantize_ui_weight(mapped)
}

/// 不参与系统字重抬升、但仍需按当前字族可用字重做量化的固定 Token 字重
/// （例如等宽快捷键输入框里的 LabelLarge）。
pub fn static_ui_weight(token_weight: f32) -> f32 {
    crate::gpui_font::quantize_ui_weight(token_weight)
}

/// 根容器默认字重（让没有显式设定字重的文本同样跟随系统 UI 字重）。
pub fn base_font_weight() -> f32 {
    let system = RESOLVED_UI_WEIGHT.load(Ordering::Relaxed);
    let weight = if system >= 100 {
        f32::from(system)
    } else {
        400.0
    };
    crate::gpui_font::quantize_ui_weight(weight)
}

fn store_resolved_weight(weight: u32) {
    let stored = if (100..=900).contains(&weight) {
        weight as u16
    } else {
        0
    };
    RESOLVED_UI_WEIGHT.store(stored, Ordering::Relaxed);
}

/// GPUI 渲染层验证通过后的实际注入字重（0 表示不做字重抬升，仅切换字族）。
pub fn set_injection_weight(weight: u32) {
    store_resolved_weight(weight);
}

/// 启动时的系统字体解析结果（只解析一次，缓存后供主题层与诊断日志使用）。
#[derive(Clone, Debug)]
pub struct SystemFontResolution {
    pub enabled: bool,
    pub config_path: String,
    pub raw_logfont_face: String,
    pub raw_lf_weight: u32,
    pub matched_en_us: Option<String>,
    pub matched_localized: Option<String>,
    pub resolved_family: Option<String>,
    /// GPUI 层按 100 步进标准阶梯归一化后的字重（例如 603→600）。
    pub resolved_weight: u32,
    /// DirectWrite `GetWeight()` 返回的原始字重（归一化前，仅诊断用）。
    pub dwrite_raw_weight: u32,
    /// GDI interop 命中字体的 `GetSimulations()`：`NONE` / `BOLD` / `OBLIQUE` 等。
    pub dwrite_simulations: String,
    /// GDI interop 命中的字体文件路径（多个用 `;` 分隔）。
    pub matched_font_file: String,
    pub fallback_used: bool,
    pub reason: &'static str,
    /// `gdi_interop` / `info_string` / `family_scan` / `none`
    pub resolve_method: &'static str,
    /// `spi` 或 `registry`；未读取系统字体时为空。
    pub font_source: &'static str,
    pub timestamp: String,
    /// GPUI `all_font_names()` 是否包含解析出的 en-US 家族名。
    pub gpui_has_en_us: bool,
    /// GPUI `all_font_names()` 是否包含解析出的本地化家族名。
    pub gpui_has_localized: bool,
    /// GPUI `all_font_names()` 中模糊包含 `harmony` 或 `鸿蒙` 的名称。
    pub gpui_matching_names: Vec<String>,
    /// 经过 GPUI 渲染层探测后真正交给 Theme 的字体家族名。
    pub gpui_injected_family: Option<String>,
    /// 经过 GPUI 渲染层探测后真正注入的字重（0 表示不抬升字重）。
    pub gpui_injected_weight: u32,
    /// 实际传入 GPUI 根/正文字体的 FontWeight 数值（通常 400 或封顶后的 500）。
    pub gpui_applied_weight: u32,
    /// 是否通过 DirectWrite 取字体文件并调用 `TextSystem::add_fonts` 注册。
    pub gpui_font_registered: bool,
}

impl SystemFontResolution {
    pub fn resolved_family(&self) -> Option<&str> {
        self.resolved_family.as_deref()
    }

    /// 启动诊断日志，固定一行（写入 `system_font.log` 与日志系统）。
    pub fn diagnostic_line(&self) -> String {
        let config_path = escape_log_value(&self.config_path);
        let raw = escape_log_value(&self.raw_logfont_face);
        let en_us = escape_log_value(self.matched_en_us.as_deref().unwrap_or(""));
        let localized = escape_log_value(self.matched_localized.as_deref().unwrap_or(""));
        let resolved = escape_log_value(self.resolved_family.as_deref().unwrap_or(""));
        let gpui_injected = escape_log_value(self.gpui_injected_family.as_deref().unwrap_or(""));
        let simulations = escape_log_value(&self.dwrite_simulations);
        let matched_font_file = escape_log_value(&self.matched_font_file);
        let gpui_matching = self
            .gpui_matching_names
            .iter()
            .map(|name| format!("\"{}\"", escape_log_value(name)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "[SystemFont] timestamp={} enabled={} config_path=\"{}\" raw_logfont_face=\"{}\" raw_lf_weight={} matched_en_us=\"{}\" matched_localized=\"{}\" resolved_family=\"{}\" resolved_weight={} dwrite_raw_weight={} dwrite_simulations=\"{}\" matched_font_file=\"{}\" gpui_has_en_us={} gpui_has_localized={} gpui_matching_names=[{}] gpui_injected_family=\"{}\" gpui_injected_weight={} gpui_applied_weight={} gpui_font_registered={} fallback_used={} reason=\"{}\" resolve_method=\"{}\" font_source=\"{}\"",
            self.timestamp,
            self.enabled,
            config_path,
            raw,
            self.raw_lf_weight,
            en_us,
            localized,
            resolved,
            self.resolved_weight,
            self.dwrite_raw_weight,
            simulations,
            matched_font_file,
            self.gpui_has_en_us,
            self.gpui_has_localized,
            gpui_matching,
            gpui_injected,
            self.gpui_injected_weight,
            self.gpui_applied_weight,
            self.gpui_font_registered,
            self.fallback_used,
            self.reason,
            self.resolve_method,
            self.font_source
        )
    }
}

fn escape_log_value(value: &str) -> String {
    // 路径和字体名中的反斜杠原样保留，便于直接阅读 Windows 路径；只转义会破坏字段边界的引号。
    value.replace('"', "\\\"")
}

fn timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_utc_timestamp(secs)
}

fn format_utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    // Howard Hinnant civil_from_days：把 Unix 天数转换为公历日期。
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 启动阶段执行一次的解析入口。
///
/// `verify` 只会在启动阶段调用，用于确认候选名称能被当前 UI 框架的字体引擎直接命中。
pub fn resolve_startup(
    enabled: bool,
    config_path: &Path,
    verify: impl Fn(&str) -> bool,
) -> SystemFontResolution {
    let base = SystemFontResolution {
        enabled: false,
        config_path: config_path.display().to_string(),
        raw_logfont_face: String::new(),
        raw_lf_weight: 0,
        matched_en_us: None,
        matched_localized: None,
        resolved_family: None,
        resolved_weight: 0,
        dwrite_raw_weight: 0,
        dwrite_simulations: String::new(),
        matched_font_file: String::new(),
        fallback_used: false,
        reason: "disabled",
        resolve_method: "none",
        font_source: "",
        timestamp: timestamp_now(),
        gpui_has_en_us: false,
        gpui_has_localized: false,
        gpui_matching_names: Vec::new(),
        gpui_injected_family: None,
        gpui_injected_weight: 0,
        gpui_applied_weight: 0,
        gpui_font_registered: false,
    };

    #[cfg(windows)]
    let resolution = resolve_windows(enabled, base, &verify);
    #[cfg(not(windows))]
    let resolution = {
        let _ = (enabled, verify);
        SystemFontResolution {
            reason: "non_windows",
            ..base
        }
    };

    // 解析阶段先暂存字重；随后 GPUI 层 prepare 会按伪粗体与 500 封顶策略写入实际注入字重。
    store_resolved_weight(if resolution.reason == "ok" {
        resolution.resolved_weight
    } else {
        0
    });
    resolution
}

/// 把诊断日志覆盖写入配置文件同级的 `system_font.log`（每次启动恰好一行）。
pub fn write_startup_log(config_path: &Path, resolution: &SystemFontResolution) -> Option<PathBuf> {
    let log_path = config_path.with_file_name("system_font.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(error) = std::fs::write(&log_path, format!("{}\n", resolution.diagnostic_line())) {
        log::warn!("写入 system_font.log 失败：{error}");
        return None;
    }
    Some(log_path)
}

#[cfg(windows)]
fn resolve_windows(
    enabled: bool,
    mut resolution: SystemFontResolution,
    verify: &dyn Fn(&str) -> bool,
) -> SystemFontResolution {
    if !enabled {
        return resolution;
    }
    resolution.enabled = true;

    let Some(message) = read_system_message_font() else {
        resolution.fallback_used = true;
        resolution.reason = "api_failed";
        return resolution;
    };
    resolution.raw_logfont_face = message.face_name;
    resolution.raw_lf_weight = message.lf_weight;
    resolution.font_source = message.source;
    if resolution.raw_logfont_face.is_empty() {
        resolution.fallback_used = true;
        resolution.reason = "api_failed";
        return resolution;
    }

    let attempt = resolve_font_with_directwrite(
        &message.logfont,
        &resolution.raw_logfont_face,
        resolution.raw_lf_weight,
        verify,
    );
    if let Some(attempt) = attempt {
        resolution.matched_en_us = attempt.en_us;
        resolution.matched_localized = attempt.localized;
        resolution.resolve_method = attempt.method;
        if let Some(family) = attempt.resolved_family {
            resolution.resolved_family = Some(family);
            resolution.resolved_weight = attempt.resolved_weight;
            resolution.fallback_used = false;
            resolution.reason = "ok";
        } else {
            resolution.fallback_used = true;
            resolution.reason = "not_found";
        }
    } else {
        resolution.fallback_used = true;
        resolution.reason = "not_found";
        resolution.resolve_method = "none";
    }
    resolution
}

#[cfg(windows)]
struct SystemMessageFont {
    logfont: windows_sys::Win32::Graphics::Gdi::LOGFONTW,
    face_name: String,
    lf_weight: u32,
    source: &'static str,
}

#[cfg(windows)]
fn lf_weight_u32(weight: i32) -> u32 {
    if weight > 0 {
        weight as u32
    } else {
        0
    }
}

#[cfg(windows)]
fn read_system_message_font() -> Option<SystemMessageFont> {
    use core::ffi::c_void;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
    };

    let mut ncm: NONCLIENTMETRICSW = unsafe { std::mem::zeroed() };
    ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            &mut ncm as *mut _ as *mut c_void,
            0,
        ) != 0
    };
    if ok {
        // API 成功时直接采用完整 lfMessageFont（即使 faceName 为空也不再读注册表）。
        let logfont: windows_sys::Win32::Graphics::Gdi::LOGFONTW =
            unsafe { std::ptr::read(&ncm.lfMessageFont) };
        return Some(SystemMessageFont {
            face_name: utf16_until_nul(&logfont.lfFaceName),
            lf_weight: lf_weight_u32(logfont.lfWeight),
            logfont,
            source: "spi",
        });
    }

    // 仅当 SPI 调用失败时，才退化为读取 WindowMetrics 的 REG_BINARY LOGFONTW。
    read_window_metrics_logfont().map(|logfont| SystemMessageFont {
        face_name: utf16_until_nul(&logfont.lfFaceName),
        lf_weight: lf_weight_u32(logfont.lfWeight),
        logfont,
        source: "registry",
    })
}

#[cfg(windows)]
fn read_window_metrics_logfont() -> Option<windows_sys::Win32::Graphics::Gdi::LOGFONTW> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY,
    };

    let path: Vec<u16> = "Control Panel\\Desktop\\WindowMetrics\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "MessageFont\0".encode_utf16().collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return None;
        }
        let mut value_type = 0u32;
        let mut size = 0u32;
        let query_header = RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut size,
        ) == ERROR_SUCCESS
            && value_type == REG_BINARY
            && size >= 60;
        let mut result = None;
        if query_header {
            let mut buffer = vec![0u8; size as usize];
            let mut read_size = size;
            if RegQueryValueExW(
                hkey,
                value_name.as_ptr(),
                std::ptr::null(),
                &mut value_type,
                buffer.as_mut_ptr(),
                &mut read_size,
            ) == ERROR_SUCCESS
            {
                let mut logfont: windows_sys::Win32::Graphics::Gdi::LOGFONTW = std::mem::zeroed();
                let copy_len = buffer.len().min(std::mem::size_of::<
                    windows_sys::Win32::Graphics::Gdi::LOGFONTW,
                >());
                std::ptr::copy_nonoverlapping(
                    buffer.as_ptr(),
                    &mut logfont as *mut _ as *mut u8,
                    copy_len,
                );
                result = Some(logfont);
            }
        }
        RegCloseKey(hkey);
        result
    }
}

#[cfg(windows)]
fn to_directwrite_logfont(
    lf: &windows_sys::Win32::Graphics::Gdi::LOGFONTW,
) -> windows::Win32::Graphics::Gdi::LOGFONTW {
    windows::Win32::Graphics::Gdi::LOGFONTW {
        lfHeight: lf.lfHeight,
        lfWidth: lf.lfWidth,
        lfEscapement: lf.lfEscapement,
        lfOrientation: lf.lfOrientation,
        lfWeight: lf.lfWeight,
        lfItalic: lf.lfItalic,
        lfUnderline: lf.lfUnderline,
        lfStrikeOut: lf.lfStrikeOut,
        lfCharSet: windows::Win32::Graphics::Gdi::FONT_CHARSET(lf.lfCharSet),
        lfOutPrecision: windows::Win32::Graphics::Gdi::FONT_OUTPUT_PRECISION(lf.lfOutPrecision),
        lfClipPrecision: windows::Win32::Graphics::Gdi::FONT_CLIP_PRECISION(lf.lfClipPrecision),
        lfQuality: windows::Win32::Graphics::Gdi::FONT_QUALITY(lf.lfQuality),
        lfPitchAndFamily: lf.lfPitchAndFamily,
        lfFaceName: lf.lfFaceName,
    }
}

#[cfg(windows)]
fn utf16_until_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end]).trim().to_string()
}

#[cfg(windows)]
#[derive(Clone)]
struct DirectWriteAttempt {
    en_us: Option<String>,
    localized: Option<String>,
    resolved_family: Option<String>,
    resolved_weight: u32,
    method: &'static str,
}

#[cfg(windows)]
#[derive(Clone, Default)]
struct FamilyLocalizedNames {
    family: Vec<(String, String)>,
    win32_gdi: Vec<(String, String)>,
    typographic: Vec<(String, String)>,
}

#[cfg(windows)]
fn current_user_locale() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    use windows::Win32::System::SystemServices::LOCALE_NAME_MAX_LENGTH;

    let mut locale_buffer = [0u16; LOCALE_NAME_MAX_LENGTH as usize];
    let locale_len = unsafe { GetUserDefaultLocaleName(&mut locale_buffer) };
    if locale_len > 0 {
        let len = (locale_len as usize).saturating_sub(1);
        String::from_utf16_lossy(&locale_buffer[..len.min(locale_buffer.len())])
    } else {
        String::new()
    }
}

#[cfg(windows)]
fn normalized_weight(dwrite_weight: u32, raw_lf_weight: u32) -> u32 {
    if (1..=1000).contains(&dwrite_weight) {
        dwrite_weight.clamp(100, 900)
    } else if (1..=1000).contains(&raw_lf_weight) {
        raw_lf_weight.clamp(100, 900)
    } else {
        400
    }
}

#[cfg(windows)]
fn resolve_font_with_directwrite(
    logfont: &windows_sys::Win32::Graphics::Gdi::LOGFONTW,
    raw_logfont_face: &str,
    raw_lf_weight: u32,
    verify: &dyn Fn(&str) -> bool,
) -> Option<DirectWriteAttempt> {
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory5, DWRITE_FACTORY_TYPE_SHARED,
    };

    let factory: IDWriteFactory5 = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()? };
    let current_locale = current_user_locale();

    // 首选：把完整 LOGFONTW 交给官方 IDWriteGdiInterop 解析。
    let primary = try_gdi_interop(&factory, logfont, raw_lf_weight, &current_locale, verify);
    if let Some(attempt) = &primary {
        if attempt.resolved_family.is_some() {
            return primary;
        }
    }

    // 兜底：CreateFontFromLOGFONT 失败，或返回的字体名无法被 GPUI 加载时，遍历系统字体集合。
    let fallback = scan_system_fonts(
        &factory,
        raw_logfont_face,
        raw_lf_weight,
        &current_locale,
        verify,
    );
    match (primary, fallback) {
        (_, Some(fallback)) if fallback.resolved_family.is_some() => Some(fallback),
        (Some(primary), Some(_)) => Some(primary),
        (Some(primary), None) => Some(primary),
        (None, Some(fallback)) => Some(fallback),
        (None, None) => None,
    }
}

#[cfg(windows)]
fn try_gdi_interop(
    factory: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    logfont: &windows_sys::Win32::Graphics::Gdi::LOGFONTW,
    raw_lf_weight: u32,
    current_locale: &str,
    verify: &dyn Fn(&str) -> bool,
) -> Option<DirectWriteAttempt> {
    let dwrite_logfont = to_directwrite_logfont(logfont);
    unsafe {
        let gdi = factory.GetGdiInterop().ok()?;
        let font = gdi.CreateFontFromLOGFONT(&dwrite_logfont).ok()?;
        let weight = normalized_weight(font.GetWeight().0 as u32, raw_lf_weight);
        let family = font.GetFontFamily().ok()?;
        let names = localized_names(&family.GetFamilyNames().ok()?);
        if names.is_empty() {
            return None;
        }
        let family_names = FamilyLocalizedNames {
            family: names,
            ..Default::default()
        };
        let en_us = preferred_en_us(&family_names);
        let localized = preferred_localized_for_family(&family_names, current_locale);
        let candidates = candidate_names(&family_names, current_locale, en_us.as_deref());
        let resolved_family = candidates
            .into_iter()
            .find(|candidate| verify(candidate.as_str()));
        Some(DirectWriteAttempt {
            en_us,
            localized,
            resolved_family,
            resolved_weight: weight,
            method: "gdi_interop",
        })
    }
}

#[cfg(windows)]
fn scan_system_fonts(
    factory: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    raw_logfont_face: &str,
    raw_lf_weight: u32,
    current_locale: &str,
    verify: &dyn Fn(&str) -> bool,
) -> Option<DirectWriteAttempt> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
        DWRITE_INFORMATIONAL_STRING_FULL_NAME,
        DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_FAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES,
    };

    let clean_raw = raw_logfont_face.trim().trim_start_matches('@');
    let raw_key = font_name_key(clean_raw);
    if raw_key.is_empty() {
        return None;
    }
    let base_key = font_name_key(&strip_style_suffix(clean_raw));
    let target_weight = normalized_weight(raw_lf_weight, raw_lf_weight);

    let mut first_matched: Option<DirectWriteAttempt> = None;

    unsafe {
        let mut collection = None;
        factory
            .GetSystemFontCollection(false, &mut collection, false)
            .ok()?;
        let collection = collection?;

        let family_count = collection.GetFontFamilyCount();
        for family_index in 0..family_count {
            let Ok(font_family) = collection.GetFontFamily(family_index) else {
                continue;
            };
            let Ok(names) = font_family.GetFamilyNames() else {
                continue;
            };
            let family_entries = localized_names(&names);
            if family_entries.is_empty() {
                continue;
            }
            let Ok(font) = font_family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT(target_weight as i32),
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            ) else {
                continue;
            };
            let weight = normalized_weight(font.GetWeight().0 as u32, raw_lf_weight);

            let full_names = font_informational_names(&font, DWRITE_INFORMATIONAL_STRING_FULL_NAME);
            let win32_family =
                font_informational_names(&font, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES);
            let win32_subfamily =
                font_informational_names(&font, DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES);
            let typographic = font_informational_names(
                &font,
                DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_FAMILY_NAMES,
            );

            // info_string：完整名，或 Win32 家族名+子家族名（含跨 locale 组合）。
            let info_match = entries_contain_key(&full_names, &raw_key)
                || entries_contain_key(&win32_family, &raw_key)
                || family_subfamily_matches(&win32_family, &win32_subfamily, &raw_key);

            // family_scan：家族名本身，或去掉末尾字重词后的家族名。
            let family_match = entries_contain_key(&family_entries, &raw_key)
                || entries_contain_key(&family_entries, &base_key)
                || entries_contain_stripped_key(&family_entries, &base_key)
                || entries_contain_key(&win32_family, &base_key)
                || entries_contain_stripped_key(&win32_family, &base_key);
            if !info_match && !family_match {
                continue;
            }

            let names = FamilyLocalizedNames {
                family: family_entries,
                win32_gdi: win32_family.clone(),
                typographic,
            };
            let en_us = preferred_en_us(&names);
            let localized = preferred_localized_for_family(&names, current_locale);
            let candidates = candidate_names(&names, current_locale, en_us.as_deref());
            let resolved_family = candidates
                .into_iter()
                .find(|candidate| verify(candidate.as_str()));
            let method = if info_match {
                "info_string"
            } else {
                "family_scan"
            };
            let attempt = DirectWriteAttempt {
                en_us,
                localized,
                resolved_family,
                resolved_weight: weight,
                method,
            };
            if attempt.resolved_family.is_some() {
                return Some(attempt);
            }
            if first_matched.is_none() {
                first_matched = Some(attempt);
            }
        }
    }
    first_matched
}

#[cfg(any(windows, test))]
fn entries_contain_key(entries: &[(String, String)], key: &str) -> bool {
    !key.is_empty() && entries.iter().any(|(_, name)| font_name_key(name) == key)
}

#[cfg(any(windows, test))]
fn entries_contain_stripped_key(entries: &[(String, String)], key: &str) -> bool {
    !key.is_empty()
        && entries
            .iter()
            .any(|(_, name)| font_name_key(&strip_style_suffix(name)) == key)
}

#[cfg(any(windows, test))]
fn family_subfamily_matches(
    family_entries: &[(String, String)],
    subfamily_entries: &[(String, String)],
    raw_key: &str,
) -> bool {
    if raw_key.is_empty() {
        return false;
    }
    for (_, family) in family_entries {
        for (_, subfamily) in subfamily_entries {
            if !subfamily.trim().is_empty() {
                let combined = format!("{family} {subfamily}");
                if font_name_key(&combined) == raw_key {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn font_informational_names(
    font: &windows::Win32::Graphics::DirectWrite::IDWriteFont,
    info_id: windows::Win32::Graphics::DirectWrite::DWRITE_INFORMATIONAL_STRING_ID,
) -> Vec<(String, String)> {
    use windows::core::BOOL;
    use windows::Win32::Graphics::DirectWrite::IDWriteLocalizedStrings;

    unsafe {
        let mut strings: Option<IDWriteLocalizedStrings> = None;
        let mut exists = BOOL(0);
        if font
            .GetInformationalStrings(info_id, &mut strings, &mut exists)
            .is_err()
            || !exists.as_bool()
        {
            return Vec::new();
        }
        match strings {
            Some(strings) => localized_names(&strings),
            None => Vec::new(),
        }
    }
}

#[cfg(windows)]
fn localized_names(
    names: &windows::Win32::Graphics::DirectWrite::IDWriteLocalizedStrings,
) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let count = unsafe { names.GetCount() };
    for index in 0..count {
        let Ok(locale_len) = (unsafe { names.GetLocaleNameLength(index) }) else {
            continue;
        };
        let mut locale_buffer = vec![0u16; locale_len as usize + 1];
        if unsafe { names.GetLocaleName(index, &mut locale_buffer) }.is_err() {
            continue;
        }
        let Ok(string_len) = (unsafe { names.GetStringLength(index) }) else {
            continue;
        };
        let mut string_buffer = vec![0u16; string_len as usize + 1];
        if unsafe { names.GetString(index, &mut string_buffer) }.is_err() {
            continue;
        }
        let locale = String::from_utf16_lossy(&locale_buffer[..locale_len as usize]);
        let name = String::from_utf16_lossy(&string_buffer[..string_len as usize]);
        if !name.trim().is_empty() {
            result.push((locale, name.trim().to_string()));
        }
    }
    result
}

#[cfg(any(windows, test))]
fn entry_name(entries: &[(String, String)], locale: &str) -> Option<String> {
    entries
        .iter()
        .find(|(entry_locale, _)| entry_locale.eq_ignore_ascii_case(locale))
        .map(|(_, name)| name.clone())
}

#[cfg(windows)]
fn preferred_en_us(names: &FamilyLocalizedNames) -> Option<String> {
    for entries in [&names.family, &names.win32_gdi, &names.typographic] {
        if let Some(name) = entry_name(entries, "en-US") {
            return Some(name);
        }
    }
    for entries in [&names.family, &names.win32_gdi, &names.typographic] {
        if let Some((_, name)) = entries
            .iter()
            .find(|(locale, _)| locale.to_ascii_lowercase().starts_with("en-"))
        {
            return Some(name.clone());
        }
    }
    None
}

#[cfg(any(windows, test))]
fn preferred_localized(
    entries: &[(String, String)],
    fallback_entries: &[&[(String, String)]],
    current_locale: &str,
) -> Option<String> {
    for target in [current_locale, "zh-CN", "zh-TW", "en-US"] {
        if target.is_empty() {
            continue;
        }
        if let Some(name) = entry_name(entries, target) {
            return Some(name);
        }
        for fallback in fallback_entries {
            if let Some(name) = entry_name(fallback, target) {
                return Some(name);
            }
        }
    }
    entries
        .first()
        .or_else(|| fallback_entries.iter().find_map(|entries| entries.first()))
        .map(|(_, name)| name.clone())
}

#[cfg(windows)]
fn preferred_localized_for_family(
    names: &FamilyLocalizedNames,
    current_locale: &str,
) -> Option<String> {
    preferred_localized(
        &names.family,
        &[&names.win32_gdi, &names.typographic],
        current_locale,
    )
}

#[cfg(windows)]
fn candidate_names(
    names: &FamilyLocalizedNames,
    current_locale: &str,
    en_us: Option<&str>,
) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push = |value: &str| {
        let value = value.trim();
        if !value.is_empty()
            && !candidates
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
        {
            candidates.push(value.to_string());
        }
    };

    // 关键：优先 en-US 英文 Family Name，其次是按当前 locale 选择的本地化名称。
    if let Some(en_us) = en_us {
        push(en_us);
    }
    if let Some(localized) = preferred_localized_for_family(names, current_locale) {
        push(&localized);
    }
    for entries in [&names.family, &names.win32_gdi, &names.typographic] {
        if let Some(name) = entry_name(entries, "en-US") {
            push(&name);
        }
        if !current_locale.is_empty() {
            if let Some(name) = entry_name(entries, current_locale) {
                push(&name);
            }
        }
        for locale in ["zh-CN", "zh-TW"] {
            if let Some(name) = entry_name(entries, locale) {
                push(&name);
            }
        }
        for (_, name) in entries.iter() {
            push(name);
        }
    }
    candidates
}

/// 去掉 GDI 字体全名末尾的字重/样式后缀，用于命中失败后的家族名兜底匹配。
#[cfg(any(windows, test))]
fn strip_style_suffix(name: &str) -> String {
    const SUFFIXES: &[&str] = &[
        " extrabold",
        " extra bold",
        " ultrabold",
        " ultra bold",
        " semibold",
        " semi bold",
        " semilight",
        " semi light",
        " extralight",
        " extra light",
        " ultralight",
        " ultra light",
        " bold italic",
        " bold oblique",
        " italic",
        " oblique",
        " black",
        " heavy",
        " thin",
        " light",
        " medium",
        " regular",
        " bold",
    ];
    let mut current = name.trim().to_string();
    loop {
        let lower = current.to_ascii_lowercase();
        let mut stripped = false;
        for suffix in SUFFIXES {
            if lower.ends_with(suffix) {
                let cut = current.len().saturating_sub(suffix.len());
                if current.is_char_boundary(cut) {
                    let base = current[..cut].trim();
                    if !base.is_empty() {
                        current = base.to_string();
                        stripped = true;
                        break;
                    }
                }
            }
        }
        if !stripped {
            break;
        }
    }
    current
}

/// 去掉分隔符并转小写，用于跨 GDI 全名 / DirectWrite 本地化名称的匹配。
#[cfg(any(windows, test))]
fn font_name_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolution(reason: &'static str) -> SystemFontResolution {
        SystemFontResolution {
            enabled: true,
            config_path: r"C:\Users\demo\AppData\Roaming\ocri\config.json".to_string(),
            raw_logfont_face: "鸿蒙黑体 SemiBold".to_string(),
            raw_lf_weight: 600,
            matched_en_us: Some("HarmonyOS Sans SC".to_string()),
            matched_localized: Some("鸿蒙黑体".to_string()),
            resolved_family: Some("HarmonyOS Sans SC".to_string()),
            resolved_weight: 600,
            dwrite_raw_weight: 603,
            dwrite_simulations: "NONE".to_string(),
            matched_font_file: r"C:\Windows\Fonts\HarmonyOS_Sans_SC.ttf".to_string(),
            fallback_used: false,
            reason,
            resolve_method: "gdi_interop",
            font_source: "spi",
            timestamp: "2026-12-26T02:00:00Z".to_string(),
            gpui_has_en_us: false,
            gpui_has_localized: true,
            gpui_matching_names: vec!["鸿蒙黑体".to_string()],
            gpui_injected_family: Some("鸿蒙黑体".to_string()),
            gpui_injected_weight: 500,
            gpui_applied_weight: 500,
            gpui_font_registered: false,
        }
    }

    #[test]
    fn diagnostic_line_has_required_fields() {
        assert_eq!(
            resolution("ok").diagnostic_line(),
            "[SystemFont] timestamp=2026-12-26T02:00:00Z enabled=true config_path=\"C:\\Users\\demo\\AppData\\Roaming\\ocri\\config.json\" raw_logfont_face=\"鸿蒙黑体 SemiBold\" raw_lf_weight=600 matched_en_us=\"HarmonyOS Sans SC\" matched_localized=\"鸿蒙黑体\" resolved_family=\"HarmonyOS Sans SC\" resolved_weight=600 dwrite_raw_weight=603 dwrite_simulations=\"NONE\" matched_font_file=\"C:\\Windows\\Fonts\\HarmonyOS_Sans_SC.ttf\" gpui_has_en_us=false gpui_has_localized=true gpui_matching_names=[\"鸿蒙黑体\"] gpui_injected_family=\"鸿蒙黑体\" gpui_injected_weight=500 gpui_applied_weight=500 gpui_font_registered=false fallback_used=false reason=\"ok\" resolve_method=\"gdi_interop\" font_source=\"spi\""
        );
    }

    #[test]
    fn disabled_resolution_is_not_fallback() {
        let res = resolve_startup(false, Path::new(r"C:\cfg\config.json"), |_| true);
        assert!(!res.enabled);
        assert!(res.resolved_family().is_none());
        assert!(!res.fallback_used);
        assert_eq!(res.raw_lf_weight, 0);
        assert_eq!(res.resolved_weight, 0);
        assert_eq!(res.resolve_method, "none");
        assert_eq!(res.font_source, "");
        #[cfg(not(windows))]
        assert_eq!(res.reason, "non_windows");
        #[cfg(windows)]
        assert_eq!(res.reason, "disabled");
        assert_eq!(base_font_weight(), 400.0);
    }

    #[test]
    fn style_suffix_and_name_key_normalize() {
        assert_eq!(
            strip_style_suffix("Microsoft YaHei UI Semibold"),
            "Microsoft YaHei UI"
        );
        assert_eq!(
            strip_style_suffix("Microsoft YaHei UI Bold Italic"),
            "Microsoft YaHei UI"
        );
        assert_eq!(strip_style_suffix("微软雅黑"), "微软雅黑");
        assert_eq!(strip_style_suffix("鸿蒙黑体 SemiBold"), "鸿蒙黑体");
        assert_eq!(font_name_key("Microsoft YaHei UI"), "microsoftyaheiui");
        assert_eq!(font_name_key("微软 雅黑"), "微软雅黑");
    }

    #[test]
    fn en_us_and_localized_names_are_extracted() {
        let family = vec![
            ("zh-CN".to_string(), "鸿蒙黑体".to_string()),
            ("en-US".to_string(), "HarmonyOS Sans SC".to_string()),
        ];
        assert_eq!(
            entry_name(&family, "en-US").as_deref(),
            Some("HarmonyOS Sans SC")
        );
        assert_eq!(
            preferred_localized(&family, &[], "zh-CN").as_deref(),
            Some("鸿蒙黑体")
        );
        assert_eq!(
            preferred_localized(&family, &[], "en-US").as_deref(),
            Some("HarmonyOS Sans SC")
        );
    }

    #[test]
    fn win32_family_plus_subfamily_matches_gdi_full_name() {
        let family = vec![
            ("zh-CN".to_string(), "鸿蒙黑体".to_string()),
            ("en-US".to_string(), "HarmonyOS Sans SC".to_string()),
        ];
        let subfamily = vec![("en-US".to_string(), "SemiBold".to_string())];
        let raw_key = font_name_key("鸿蒙黑体 SemiBold");
        assert!(family_subfamily_matches(&family, &subfamily, &raw_key));
        assert!(!family_subfamily_matches(&family, &subfamily, "other"));
    }

    #[test]
    fn type_weight_boost_maps_body_text_to_semibold() {
        assert_eq!(map_type_weight(400.0, 600), 600.0);
        assert_eq!(map_type_weight(500.0, 600), 600.0);
        assert_eq!(map_type_weight(700.0, 600), 700.0);
        assert_eq!(map_type_weight(400.0, 500), 500.0);
        assert_eq!(map_type_weight(400.0, 400), 400.0);
        assert_eq!(map_type_weight(400.0, 0), 400.0);
    }

    #[test]
    fn utc_timestamp_formats_known_epoch() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_767_225_600), "2026-01-01T00:00:00Z");
    }
}
