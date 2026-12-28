pub mod animation;
pub mod input_mode;
pub mod spring;
pub mod tokens;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use tokens::ColorTokens;

/// Windows 下不让主题停留在 `.SystemUIFont`：GPUI 会把它映射为
/// `SPI_GETICONTITLELOGFONT.lfFaceName` 的原始 GDI 全名（noMeiryoUI 可能是
/// 「鸿蒙黑体 SemiBold」这类 DirectWrite 不认的名字），解析失败后回退到没有
/// CJK 字形的 Segoe UI，再由系统按字重/文本段做隐式 CJK fallback，导致同页
/// 不同控件出现不同字体。关闭跟随系统字体时固定选一款 DirectWrite 直接可命中的
/// 中文 UI 字体，保证全应用字体族一致且不受 noMeiryoUI 影响。
#[cfg(windows)]
fn default_ui_font_family(cx: &App) -> Option<SharedString> {
    const CANDIDATES: &[&str] = &[
        "Microsoft YaHei UI",
        "Microsoft YaHei",
        "DengXian",
        "SimSun",
        "NSimSun",
    ];
    let text_system = cx.text_system();
    let resolves = |family: &str| {
        let font_id = text_system.resolve_font(&font(family));
        text_system
            .get_font_for_id(font_id)
            .is_some_and(|resolved| resolved.family.eq_ignore_ascii_case(family))
    };
    for family in CANDIDATES {
        if resolves(family) {
            return Some((*family).into());
        }
    }
    // 兜底：候选英文名都失败时，从 GPUI 实际枚举到的字体名里找常见中文 UI 字体。
    let names = text_system.all_font_names();
    for needle in [
        "microsoft yahei ui",
        "microsoft yahei",
        "dengxian",
        "simsun",
        "nsimsun",
        "微软雅黑",
        "等线",
        "宋体",
    ] {
        if let Some(found) = names.iter().find(|name| {
            let lower = name.to_lowercase();
            lower.contains(needle) || name.contains(needle)
        }) {
            if resolves(found) {
                return Some(found.clone().into());
            }
        }
    }
    names.iter().find_map(|family| {
        if resolves(family) {
            Some(family.clone().into())
        } else {
            None
        }
    })
}

/// Apply the MD3E palette to our tokens and keep GPUI Kit input internals (caret, selection,
/// placeholder, scrollbar) in sync. `system_font_family` is the single root font entry:
/// `Some(family)` is the family resolved once at startup for「跟随系统界面字体（兼容
/// noMeiryoUI）」; `None` uses a deterministic CJK-capable default font on Windows rather
/// than GPUI's fragile `.SystemUIFont` fallback. Re-applied after every `Theme::change` so
/// palette / light-dark switches do not discard it. Icon and monospace fonts stay untouched.
pub fn apply_theme(cx: &mut App, dark: bool, palette: &str, system_font_family: Option<&str>) {
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    let t = ColorTokens::for_palette(palette, dark);
    let system_font_family = system_font_family
        .filter(|family| !family.is_empty())
        .map(str::to_string);
    let default_font_family: Option<SharedString> = if system_font_family.is_none() {
        #[cfg(windows)]
        {
            default_ui_font_family(cx)
        }
        #[cfg(not(windows))]
        {
            None
        }
    } else {
        None
    };
    let active_font_family: Option<String> = system_font_family.clone().or_else(|| {
        default_font_family
            .as_ref()
            .map(|family| family.to_string())
            .filter(|family| !family.is_empty())
            .or_else(|| {
                let current = Theme::global(cx).font_family.to_string();
                (!current.is_empty() && !current.starts_with('.')).then_some(current)
            })
    });
    // 必须走 Theme::update（而不是只改 Theme::global_mut 的字段）：
    // Theme::update 会在修改后重建 gpui_base 主题（typography.sans / 输入框默认字体）
    // 并 refresh_windows，保证根字体在窗口首次布局前以及每次切主题后都真正生效。
    Theme::update(cx, |theme| {
        if let Some(font_family) = system_font_family {
            theme.font_family = font_family.into();
        } else if let Some(default_font_family) = default_font_family {
            theme.font_family = default_font_family;
        }
        theme.colors.background = t.surface;
        theme.colors.foreground = t.on_surface;
        theme.colors.muted_foreground = t.on_surface_variant;
        theme.colors.input = t.surface_container_highest;
        theme.colors.border = t.outline_variant;
        theme.colors.ring = t.secondary;
        theme.colors.primary = t.primary;
        theme.colors.primary_foreground = t.on_primary;
        theme.colors.caret = t.primary;
        theme.colors.selection = t.primary.opacity(0.30);
        theme.colors.list = t.surface_container_low;
        theme.colors.list_hover = t.surface_container_high;
        theme.colors.danger = t.error;
        theme.colors.danger_foreground = t.on_error;
    });
    // 字族确定后再按该字族实际含有的字重建立 400/500/700 量化表，
    // 防止缺失的 Medium 500 精确匹配失败后掉回系统 fallback 字体。
    if let Some(family) = active_font_family.as_deref() {
        crate::gpui_font::configure_family_weights(cx.text_system(), family);
    }
}
