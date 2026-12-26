//! GPUI 渲染层的系统字体诊断与注入准备。
//!
//! 本模块不改动 `fonts.rs` 的 `LOGFONTW` / DirectWrite 解析决策，只负责：
//! 1. 检查 GPUI `TextSystem::all_font_names()` 是否枚举到解析出的字体名；
//! 2. 在 Windows 上用 GDI interop 读取 `GetSimulations()` 与命中字体文件路径，
//!    识别是否触发伪粗体（`BOLD`）；
//! 3. 把 `resolved_weight` 按 100 步进阶梯归一化，并限制普通 UI 文本的字重抬升
//!    上限为 500（Medium），避免 603 / 600 被全量铺到小字号导致过粗、发糊；
//! 4. 用 GPUI 的实际字体解析路径验证最终会渲染的字重能否直接命中；
//! 5. 当字体既未被 GPUI 枚举、也无法直接解析时，在 Windows 上读取字体文件并调用
//!    `TextSystem::add_fonts` 注册后再试。

use crate::fonts::{self, SystemFontResolution};
use gpui_kit::{App, FontWeight};

/// 普通 UI 文本（原字重 400/500）的字重地板上限：跟随 noMeiryoUI 解析出的
/// Semibold（603 归一化为 600）抬升到 600，标题 700 保持层级。
const BODY_BOOST_CAP: u32 = 600;

/// 当前 UI 字族的「请求字重 -> GPUI 能直接命中的实际字重」映射。
/// GPUI Windows 走 `IDWriteFontSet::GetMatchingFonts(family, weight, ...)` 精确匹配；
/// 静态中文字体（如 Microsoft YaHei UI）只有 400/700 等离散字重，没有 500 Medium 时，
/// 500 会直接解析失败并掉进系统 fallback（Segoe UI + 隐式 CJK fallback），
/// 于是同为 500 的设计 Token 和 400 的正文会渲染成两套字形。这里在主题安装时按
/// 当前字族实际可命中的字重建立映射，把缺失的 500 量化到最近的可用字重（通常 400）。
static UI_WEIGHT_MAP: std::sync::OnceLock<std::sync::RwLock<Vec<(u16, u16)>>> =
    std::sync::OnceLock::new();

/// 按当前主题最终生效的字族建立设计字重（400/500/700）到实际可命中字重的映射。
pub fn configure_family_weights(text_system: &gpui_kit::TextSystem, family: &str) {
    let family = family.trim();
    if family.is_empty() || family.starts_with('.') {
        return;
    }
    let pairs: Vec<(u16, u16)> = [400u16, 500, 700]
        .into_iter()
        .map(|requested| {
            (
                requested,
                select_weight_for_family(text_system, family, requested),
            )
        })
        .collect();
    let lock = UI_WEIGHT_MAP.get_or_init(|| std::sync::RwLock::new(Vec::new()));
    if let Ok(mut guard) = lock.write() {
        *guard = pairs;
    }
}

/// 诊断当前主题实际使用的字族、字重量化表以及 DirectWrite 对 400/500/700 的真实命中面。
/// 追加到 `system_font.log`，不参与渲染逻辑。
pub fn append_ui_font_diag(cx: &gpui_kit::App, config_path: &std::path::Path) {
    let family = gpui_kit::component::Theme::global(cx)
        .font_family
        .to_string();
    let map = weight_map_text();
    let gpui_probe = [400u16, 500, 700]
        .into_iter()
        .map(|w| {
            format!(
                "{}:{}",
                w,
                gpui_resolves(cx.text_system(), &family, f32::from(w))
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let dwrite_probe = [400u16, 500, 700]
        .into_iter()
        .map(|w| match dwrite_actual_weight(&family, w) {
            Some((actual, count)) => format!("{}:face{}/n{}", w, actual, count),
            None => format!("{}:none", w),
        })
        .collect::<Vec<_>>()
        .join(",");
    let line = format!(
        "[UiFontDiag] family=\"{}\" map={} gpui={} dwrite={}\n",
        family, map, gpui_probe, dwrite_probe
    );
    let log_path = config_path.with_file_name("system_font.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

fn weight_map_text() -> String {
    let Some(lock) = UI_WEIGHT_MAP.get() else {
        return "empty".to_string();
    };
    let Ok(guard) = lock.read() else {
        return "locked".to_string();
    };
    guard
        .iter()
        .map(|(requested, mapped)| format!("{}->{}", requested, mapped))
        .collect::<Vec<_>>()
        .join(",")
}

/// 选择「请求字重 -> GPUI 实际请求字重」的最优候选：
/// 不仅看 GPUI 能否解析到目标字族，还比较 DirectWrite 返回的首个字体面的真实字重。
/// 例如 Microsoft YaHei UI 没有 Medium 500，DirectWrite 对 500 可能返回同族
/// Semibold 600 / Bold 700 面；GPUI 的按字族判断会误以为 500 可用，导致 500 文本
/// 实际以偏粗面渲染。这里改为挑选真实命中面字重最接近目标设计字重的候选；
/// 同距离时优先较轻的一侧（500 会选真实命中 400 Regular 的请求，而不是 600 Semibold）。
fn select_weight_for_family(
    text_system: &gpui_kit::TextSystem,
    family: &str,
    requested: u16,
) -> u16 {
    let mut candidates = vec![400u16, 500, 600, 700, 300, 800, 200, 900, 100];
    if !candidates.contains(&requested) {
        candidates.push(requested);
    }
    let mut best: Option<((u32, bool, u32, u16), u16)> = None;
    for probe in candidates {
        if !gpui_resolves(text_system, family, f32::from(probe)) {
            continue;
        }
        let actual = dwrite_actual_weight(family, probe)
            .map(|(actual, _)| actual)
            .unwrap_or(probe);
        let diff = (i32::from(actual) - i32::from(requested)).unsigned_abs();
        // 真实字重距离优先；同距离优先较轻的真实面（500 不落到 600 Semibold），
        // 再按候选请求离原请求的距离、候选值排序。
        let score = (
            diff,
            actual > requested,
            (i32::from(probe) - i32::from(requested)).unsigned_abs(),
            probe,
        );
        if best.map_or(true, |(best_score, _)| score < best_score) {
            best = Some((score, probe));
        }
    }
    if let Some((_, probe)) = best {
        return probe;
    }
    nearest_resolvable_weight(text_system, family, requested)
}

#[cfg(windows)]
fn dwrite_actual_weight(family: &str, requested: u16) -> Option<(u16, u32)> {
    use windows::core::HSTRING;
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory5, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    };
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut collection = None;
        factory
            .GetSystemFontCollection(false, &mut collection, false)
            .ok()?;
        let collection = collection?;
        let fontset = collection.GetFontSet().ok()?;
        let family_h = HSTRING::from(family);
        let matching = fontset
            .GetMatchingFonts(
                &family_h,
                DWRITE_FONT_WEIGHT(i32::from(requested)),
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .ok()?;
        let count = matching.GetFontCount();
        if count == 0 {
            return None;
        }
        let face_ref = matching.GetFontFaceReference(0).ok()?;
        let face = face_ref.CreateFontFace().ok()?;
        let actual = face.GetWeight().0.clamp(0, 999) as u16;
        Some((actual, count))
    }
}

#[cfg(not(windows))]
fn dwrite_actual_weight(_family: &str, _requested: u16) -> Option<(u16, u32)> {
    None
}

/// 把设计字重量化到当前 UI 字族真实存在的字重，避免 GPUI 精确匹配失败后 fallback 到别的字体。
pub fn quantize_ui_weight(weight: f32) -> f32 {
    let rounded = weight.round();
    if !(100.0..=900.0).contains(&rounded) {
        return weight;
    }
    let key = rounded as u16;
    let Some(lock) = UI_WEIGHT_MAP.get() else {
        return weight;
    };
    let Ok(guard) = lock.read() else {
        return weight;
    };
    guard
        .iter()
        .find(|(requested, _)| *requested == key)
        .map(|(_, mapped)| f32::from(*mapped))
        .unwrap_or(weight)
}

/// 在当前字族里找离请求字重最近、且 GPUI 能直接命中的字重；同距离优先较轻的一侧。
fn nearest_resolvable_weight(
    text_system: &gpui_kit::TextSystem,
    family: &str,
    requested: u16,
) -> u16 {
    if gpui_resolves(text_system, family, f32::from(requested)) {
        return requested;
    }
    let mut candidates = vec![400u16, 500, 600, 700, 300, 800, 200, 900, 100];
    candidates.sort_by_key(|candidate| {
        (
            (i32::from(*candidate) - i32::from(requested)).unsigned_abs(),
            *candidate,
        )
    });
    for candidate in candidates {
        if gpui_resolves(text_system, family, f32::from(candidate)) {
            return candidate;
        }
    }
    requested
}

/// GPUI 层探测后真正用于根样式/主题注入的字体。
#[derive(Clone, Debug, Default)]
pub struct GpuiFontInjection {
    pub family: Option<String>,
}

/// 在创建窗口和调用 `theme::apply_theme` 之前运行。
///
/// 会把 GPUI 诊断字段写回 `resolution`（供 `system_font.log` 输出），并返回最终注入参数。
pub fn prepare(cx: &App, resolution: &mut SystemFontResolution) -> GpuiFontInjection {
    // 未启用或解析失败：不切换字族、不抬升字重，保持原有默认字体与原始字重。
    if !resolution.enabled || resolution.reason != "ok" || resolution.resolved_family.is_none() {
        fonts::set_injection_weight(0);
        resolution.gpui_injected_weight = 0;
        resolution.gpui_applied_weight = 400;
        return GpuiFontInjection::default();
    }

    // 解析链路保持原样；这里只把解析出的字重按 100 步进阶梯归一化（603→600），
    // 绝不把 603 这种非标准字重直接传给 GPUI / DirectWrite。
    resolution.dwrite_raw_weight = resolution.resolved_weight;
    let normalized_weight = normalize_weight_step(resolution.resolved_weight);
    resolution.resolved_weight = normalized_weight;

    // Windows：通过 GDI interop 命中字体检查伪粗体与字体文件路径（只读诊断）。
    let probe = probe_logfont(resolution);
    resolution.dwrite_simulations = probe.simulations.clone();
    resolution.matched_font_file = probe.font_files.join(";");

    // 若 GDI 命中结果带伪粗体（BOLD），完全不做字重抬升；否则普通 UI 最多抬到 Medium 500。
    let desired_boost = desired_body_boost(normalized_weight, probe.synthetic);

    let text_system = cx.text_system();
    let mut all_names = text_system.all_font_names();
    let (mut has_en_us, mut has_localized, mut matching_names) =
        inspect_names(&all_names, resolution);
    #[allow(unused_mut)]
    let mut registered = false;

    let mut candidates = family_candidates(resolution, has_localized, &matching_names);
    let mut chosen = choose_family_and_weight(&text_system, &candidates, desired_boost);

    // `all_font_names()` 里完全没有解析出的字体时：若没有可直接命中的替代名称，
    // 尝试读取 DirectWrite 命中的字体文件并注册进 GPUI 字体系统，然后重新枚举与探测。
    if chosen.is_none() && !has_en_us && !has_localized {
        #[cfg(windows)]
        {
            registered = register_font_files(cx, &probe);
        }
        if registered {
            all_names = text_system.all_font_names();
            (has_en_us, has_localized, matching_names) = inspect_names(&all_names, resolution);
            candidates = family_candidates(resolution, has_localized, &matching_names);
            chosen = choose_family_and_weight(&text_system, &candidates, desired_boost);
        }
    }

    resolution.gpui_has_en_us = has_en_us;
    resolution.gpui_has_localized = has_localized;
    resolution.gpui_matching_names = matching_names;
    resolution.gpui_font_registered = registered;

    match chosen {
        Some((family, applied_boost)) => {
            // 0 表示不抬升字重；否则只可能是 500（普通 UI 封顶 Medium）。
            fonts::set_injection_weight(applied_boost.unwrap_or(0));
            resolution.gpui_injected_family = Some(family.clone());
            resolution.gpui_injected_weight = applied_boost.unwrap_or(0);
            resolution.gpui_applied_weight = applied_boost.unwrap_or(400);
            GpuiFontInjection {
                family: Some(family),
            }
        }
        None => {
            // 所有候选都未能通过 GPUI 的「字族 + 字重」验证：宁可不切换字族，也不注入会回退的字重。
            fonts::set_injection_weight(0);
            resolution.gpui_injected_weight = 0;
            resolution.gpui_applied_weight = 400;
            GpuiFontInjection::default()
        }
    }
}

/// 按 100 步进标准阶梯归一化字重：550..649 → 600（SemiBold），603 → 600。
fn normalize_weight_step(raw_weight: u32) -> u32 {
    let bounded = raw_weight.clamp(1, 999) as f32;
    let steps = ((bounded + 50.0) / 100.0).floor() as u32;
    (steps * 100).clamp(100, 900)
}

/// 普通 UI 文本的抬升目标：伪粗体时完全不抬升；否则只抬到 Medium 500。
fn desired_body_boost(normalized_weight: u32, synthetic_bold: bool) -> Option<u32> {
    if synthetic_bold || normalized_weight < 500 {
        None
    } else {
        Some(BODY_BOOST_CAP.min(normalized_weight))
    }
}

fn inspect_names(
    all_names: &[String],
    resolution: &SystemFontResolution,
) -> (bool, bool, Vec<String>) {
    let has_en_us = resolution
        .matched_en_us
        .as_deref()
        .is_some_and(|expected| has_name(all_names, expected));
    let has_localized = resolution
        .matched_localized
        .as_deref()
        .is_some_and(|expected| has_name(all_names, expected));

    let mut matching: Vec<String> = all_names
        .iter()
        .filter(|name| {
            let lower = name.to_lowercase();
            lower.contains("harmony") || name.contains("鸿蒙")
        })
        .cloned()
        .collect();
    matching.sort_unstable();
    matching.dedup();
    (has_en_us, has_localized, matching)
}

fn has_name(all_names: &[String], expected: &str) -> bool {
    all_names
        .iter()
        .any(|name| name.eq_ignore_ascii_case(expected))
}

fn family_candidates(
    resolution: &SystemFontResolution,
    has_localized: bool,
    matching_names: &[String],
) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push = |name: Option<&str>| {
        if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
            if !candidates
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(name))
            {
                candidates.push(name.to_string());
            }
        }
    };

    // 优先沿用解析结果（en-US 优先）；若 GPUI 枚举到的本地化名/模糊匹配名能直接命中，
    // 也会作为后续候选参与「字族 + 实际字重」探测。
    push(resolution.resolved_family.as_deref());
    if has_localized {
        push(resolution.matched_localized.as_deref());
    }
    for name in matching_names {
        push(Some(name.as_str()));
    }
    push(resolution.matched_en_us.as_deref());
    push(resolution.matched_localized.as_deref());
    candidates
}

fn choose_family_and_weight(
    text_system: &gpui_kit::TextSystem,
    candidates: &[String],
    desired_boost: Option<u32>,
) -> Option<(String, Option<u32>)> {
    for family in candidates {
        // 先尝试带 Medium 抬升的目标字重；若任一实际渲染字重不能直接命中，则退回不抬升。
        if let Some(boost) = desired_boost {
            if rendered_weights(Some(boost))
                .into_iter()
                .all(|probe| gpui_resolves(text_system, family, probe as f32))
            {
                return Some((family.clone(), Some(boost)));
            }
        }
        // 不抬升字重时验证设计 Token 的 400/500/700 都能直接命中。
        if rendered_weights(None)
            .into_iter()
            .all(|probe| gpui_resolves(text_system, family, probe as f32))
        {
            return Some((family.clone(), None));
        }
        // 最后兜底：至少常规 400 能命中，先保证正文字族切换，避免完全回退到默认字体。
        if gpui_resolves(text_system, family, 400.0) {
            return Some((family.clone(), None));
        }
    }
    None
}

/// 设计 Token 的字重只有 400/500/700；根字重与封顶映射后实际会渲染的字重集合。
fn rendered_weights(boost: Option<u32>) -> Vec<u32> {
    let system_weight = boost.unwrap_or(0) as u16;
    let mut weights: Vec<u32> = [400.0_f32, 500.0, 700.0]
        .into_iter()
        .map(|token| fonts::map_type_weight(token, system_weight) as u32)
        .collect();
    weights.sort_unstable();
    weights.dedup();
    weights
}

/// 判断 GPUI 是否能把该「字族 + 字重」**直接**解析到目标字族，而不是回退到 fallback 字体。
fn gpui_resolves(text_system: &gpui_kit::TextSystem, family: &str, weight: f32) -> bool {
    let mut font = gpui_kit::font(family);
    font.weight = FontWeight(weight);
    let font_id = text_system.resolve_font(&font);
    text_system
        .get_font_for_id(font_id)
        .is_some_and(|resolved| resolved.family.eq_ignore_ascii_case(family))
}

/// Windows GDI interop 命中字体的只读诊断信息。
#[derive(Clone, Debug, Default)]
struct LogfontProbe {
    /// `NONE` / `BOLD` / `OBLIQUE` / `BOLD|OBLIQUE` / `PROBE_FAILED`
    simulations: String,
    synthetic: bool,
    font_files: Vec<String>,
}

#[cfg(windows)]
fn probe_logfont(resolution: &SystemFontResolution) -> LogfontProbe {
    use windows::core::Interface;
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_SIMULATIONS_BOLD, DWRITE_FONT_SIMULATIONS_NONE,
        DWRITE_FONT_SIMULATIONS_OBLIQUE,
    };
    use windows::Win32::Graphics::Gdi::LOGFONTW;

    let mut probe = LogfontProbe {
        simulations: "PROBE_FAILED".to_string(),
        ..Default::default()
    };

    let mut logfont = LOGFONTW::default();
    logfont.lfWeight = resolution.raw_lf_weight as i32;
    for (slot, unit) in logfont
        .lfFaceName
        .iter_mut()
        .zip(resolution.raw_logfont_face.encode_utf16().take(31))
    {
        *slot = unit;
    }

    unsafe {
        let Ok(factory): Result<IDWriteFactory, _> =
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
        else {
            return probe;
        };
        let Ok(gdi) = factory.GetGdiInterop() else {
            return probe;
        };
        let Ok(font) = gdi.CreateFontFromLOGFONT(&logfont) else {
            return probe;
        };

        let simulations = font.GetSimulations();
        probe.synthetic = simulations.0 != DWRITE_FONT_SIMULATIONS_NONE.0;
        let mut names = Vec::new();
        if simulations.contains(DWRITE_FONT_SIMULATIONS_BOLD) {
            names.push("BOLD");
        }
        if simulations.contains(DWRITE_FONT_SIMULATIONS_OBLIQUE) {
            names.push("OBLIQUE");
        }
        probe.simulations = if names.is_empty() {
            "NONE".to_string()
        } else {
            names.join("|")
        };

        let Ok(face) = font.CreateFontFace() else {
            return probe;
        };
        probe.font_files = font_face_file_paths(&face);
    }
    probe
}

#[cfg(not(windows))]
fn probe_logfont(_resolution: &SystemFontResolution) -> LogfontProbe {
    LogfontProbe {
        simulations: "UNSUPPORTED".to_string(),
        ..Default::default()
    }
}

#[cfg(windows)]
unsafe fn font_face_file_paths(
    face: &windows::Win32::Graphics::DirectWrite::IDWriteFontFace,
) -> Vec<String> {
    use std::ffi::c_void;

    use windows::core::Interface;
    use windows::Win32::Graphics::DirectWrite::{IDWriteFontFile, IDWriteLocalFontFileLoader};

    let mut paths = Vec::new();
    let mut count = 0_u32;
    if face.GetFiles(&mut count, None).is_err() || count == 0 {
        return paths;
    }
    let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
    if face.GetFiles(&mut count, Some(files.as_mut_ptr())).is_err() {
        return paths;
    }

    for file in files.into_iter().flatten() {
        let Ok(loader) = file.GetLoader() else {
            continue;
        };
        let Ok(local_loader) = loader.cast::<IDWriteLocalFontFileLoader>() else {
            continue;
        };
        let mut key_ptr: *mut c_void = std::ptr::null_mut();
        let mut key_size = 0_u32;
        if file.GetReferenceKey(&mut key_ptr, &mut key_size).is_err() {
            continue;
        }
        let Ok(path_len) = local_loader.GetFilePathLengthFromKey(key_ptr, key_size) else {
            continue;
        };
        let mut buffer = vec![0_u16; path_len as usize + 1];
        if local_loader
            .GetFilePathFromKey(key_ptr, key_size, &mut buffer)
            .is_err()
        {
            continue;
        }
        let end = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(buffer.len());
        let path = String::from_utf16_lossy(&buffer[..end]);
        if !path.is_empty() {
            paths.push(path);
        }
    }
    paths
}

/// 读取 GDI interop 命中的字体文件并注册进 GPUI（仅当字体既未被枚举、也无法直接解析时）。
#[cfg(windows)]
fn register_font_files(cx: &App, probe: &LogfontProbe) -> bool {
    use std::borrow::Cow;

    let bytes: Vec<Vec<u8>> = probe
        .font_files
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .filter(|data| !data.is_empty())
        .collect();
    if bytes.is_empty() {
        return false;
    }
    // 这里只注册字体文件本身，不额外叠加高字重；字重仍由 GPUI 的 FontWeight 选择真实字面。
    cx.text_system()
        .add_fonts(bytes.into_iter().map(Cow::Owned).collect())
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolution() -> SystemFontResolution {
        SystemFontResolution {
            enabled: true,
            config_path: r"C:\Users\demo\AppData\Roaming\ocri\config.json".to_string(),
            raw_logfont_face: "鸿蒙黑体 SemiBold".to_string(),
            raw_lf_weight: 600,
            matched_en_us: Some("HarmonyOS Sans SC".to_string()),
            matched_localized: Some("鸿蒙黑体".to_string()),
            resolved_family: Some("HarmonyOS Sans SC".to_string()),
            resolved_weight: 603,
            dwrite_raw_weight: 0,
            dwrite_simulations: String::new(),
            matched_font_file: String::new(),
            fallback_used: false,
            reason: "ok",
            resolve_method: "gdi_interop",
            font_source: "spi",
            timestamp: "2026-12-26T02:00:00Z".to_string(),
            gpui_has_en_us: false,
            gpui_has_localized: false,
            gpui_matching_names: Vec::new(),
            gpui_injected_family: None,
            gpui_injected_weight: 0,
            gpui_applied_weight: 0,
            gpui_font_registered: false,
        }
    }

    #[test]
    fn weight_is_normalized_to_hundred_step() {
        assert_eq!(normalize_weight_step(603), 600);
        assert_eq!(normalize_weight_step(549), 500);
        assert_eq!(normalize_weight_step(550), 600);
        assert_eq!(normalize_weight_step(649), 600);
        assert_eq!(normalize_weight_step(650), 700);
        assert_eq!(normalize_weight_step(400), 400);
    }

    #[test]
    fn body_boost_uses_semibold_floor_and_disables_synthetic_bold() {
        assert_eq!(desired_body_boost(600, false), Some(600));
        assert_eq!(desired_body_boost(700, false), Some(600));
        assert_eq!(desired_body_boost(400, false), None);
        assert_eq!(desired_body_boost(600, true), None);
        assert_eq!(desired_body_boost(700, true), None);
    }

    #[test]
    fn rendered_weights_cover_root_and_design_tokens_after_cap() {
        assert_eq!(rendered_weights(Some(600)), vec![600, 700]);
        assert_eq!(rendered_weights(None), vec![400, 500, 700]);
    }

    #[test]
    fn gpui_name_diagnostics_use_actual_all_font_names() {
        let all = vec![
            "Microsoft YaHei".to_string(),
            "鸿蒙黑体".to_string(),
            "HarmonyOS Sans SC".to_string(),
        ];
        let (has_en_us, has_localized, matching) = inspect_names(&all, &resolution());
        assert!(has_en_us);
        assert!(has_localized);
        assert_eq!(matching, vec!["HarmonyOS Sans SC", "鸿蒙黑体"]);

        let localized_only = vec!["Microsoft YaHei".to_string(), "鸿蒙黑体".to_string()];
        let (has_en_us, has_localized, matching) = inspect_names(&localized_only, &resolution());
        assert!(!has_en_us);
        assert!(has_localized);
        assert_eq!(matching, vec!["鸿蒙黑体"]);

        let (has_en_us, has_localized, matching) =
            inspect_names(&["Microsoft YaHei".to_string()], &resolution());
        assert!(!has_en_us);
        assert!(!has_localized);
        assert!(matching.is_empty());
    }

    #[test]
    fn family_candidates_prefer_resolved_name_then_localized_and_matching() {
        let candidates = family_candidates(&resolution(), true, &["鸿蒙黑体".to_string()]);
        assert_eq!(
            candidates,
            vec!["HarmonyOS Sans SC".to_string(), "鸿蒙黑体".to_string()]
        );
    }
}
