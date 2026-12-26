//! MD3E deterministic design tokens (Variant: TonalSpot, Spec2025, seed #6750A4, contrast 0.0).
//! This module is intentionally free of any Ocri business fields so it can be reused by Kordwin.

use gpui_kit::prelude::*;
use gpui_kit::*;

pub fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

#[derive(Clone, Copy)]
pub struct ColorTokens {
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub primary_container: Hsla,
    pub on_primary_container: Hsla,
    pub secondary: Hsla,
    pub on_secondary: Hsla,
    pub secondary_container: Hsla,
    pub on_secondary_container: Hsla,
    pub tertiary: Hsla,
    pub on_tertiary: Hsla,
    pub tertiary_container: Hsla,
    pub on_tertiary_container: Hsla,
    pub error: Hsla,
    pub on_error: Hsla,
    pub error_container: Hsla,
    pub on_error_container: Hsla,
    pub surface: Hsla,
    pub surface_container_lowest: Hsla,
    pub surface_container_low: Hsla,
    pub surface_container: Hsla,
    pub surface_container_high: Hsla,
    pub surface_container_highest: Hsla,
    pub on_surface: Hsla,
    pub on_surface_variant: Hsla,
    pub outline: Hsla,
    pub outline_variant: Hsla,
    pub shadow: Hsla,
    pub scrim: Hsla,
}

pub const DEFAULT_PALETTE_ID: &str = "blue";

#[derive(Clone, Copy, Debug)]
pub struct PaletteDef {
    pub id: &'static str,
    pub label: &'static str,
    pub seed: u32,
}

/// 常见 MD3 / M3E 配色（含无彩色黑白）。顺序即设置页网格顺序，前 18 项按 3 列排布。
pub const PALETTES: &[PaletteDef] = &[
    PaletteDef {
        id: "purple",
        label: "默认紫",
        seed: 0x6750A4,
    },
    PaletteDef {
        id: "indigo",
        label: "靛蓝",
        seed: 0x4F5BD5,
    },
    PaletteDef {
        id: "blue",
        label: "云海蓝",
        seed: 0x3A6FB0,
    },
    PaletteDef {
        id: "sky",
        label: "天空蓝",
        seed: 0x2F8DB5,
    },
    PaletteDef {
        id: "cyan",
        label: "青蓝",
        seed: 0x26939F,
    },
    PaletteDef {
        id: "teal",
        label: "青碧",
        seed: 0x2E8B82,
    },
    PaletteDef {
        id: "green",
        label: "森林绿",
        seed: 0x4C8C4A,
    },
    PaletteDef {
        id: "lime",
        label: "青柠",
        seed: 0x6E922F,
    },
    PaletteDef {
        id: "yellow",
        label: "暖阳黄",
        seed: 0xA58A1F,
    },
    PaletteDef {
        id: "amber",
        label: "琥珀",
        seed: 0xB37A1F,
    },
    PaletteDef {
        id: "orange",
        label: "活力橙",
        seed: 0xC06424,
    },
    PaletteDef {
        id: "coral",
        label: "珊瑚",
        seed: 0xBF5A4E,
    },
    PaletteDef {
        id: "red",
        label: "玫瑰红",
        seed: 0xB64254,
    },
    PaletteDef {
        id: "pink",
        label: "樱花粉",
        seed: 0xB64D80,
    },
    PaletteDef {
        id: "magenta",
        label: "洋红",
        seed: 0xA63F95,
    },
    PaletteDef {
        id: "brown",
        label: "暖棕",
        seed: 0x8A6650,
    },
    PaletteDef {
        id: "slate",
        label: "雾蓝灰",
        seed: 0x5B6D83,
    },
    PaletteDef {
        id: "mono",
        label: "黑白",
        seed: 0x777777,
    },
];

pub fn palette_by_id(id: &str) -> &'static PaletteDef {
    PALETTES.iter().find(|p| p.id == id).unwrap_or(&PALETTES[0])
}

fn rgb_parts(value: u32) -> [f32; 3] {
    [
        ((value >> 16) & 0xFF) as f32 / 255.0,
        ((value >> 8) & 0xFF) as f32 / 255.0,
        (value & 0xFF) as f32 / 255.0,
    ]
}

fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn desaturate(c: [f32; 3], amount: f32) -> [f32; 3] {
    let gray = luma(c);
    mix_rgb(c, [gray, gray, gray], amount)
}

fn shift_hue(c: [f32; 3], deg: f32) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let mut h = if d <= f32::EPSILON {
        0.0
    } else if max == c[0] {
        ((c[1] - c[2]) / d) % 6.0
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    } / 6.0;
    h = (h + deg / 360.0).rem_euclid(1.0);
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    let v = max;
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i.rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn rgba(rgb: [f32; 3]) -> Hsla {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
    hex((r << 16) | (g << 8) | b)
}

fn on_color(bg: [f32; 3]) -> Hsla {
    if luma(bg) > 0.56 {
        hex(0x1D1B20)
    } else {
        hex(0xFFFFFF)
    }
}

impl ColorTokens {
    /// 默认配色（紫丁香）：相对旧版整体浅一个层级。
    pub fn light() -> Self {
        Self::for_palette(DEFAULT_PALETTE_ID, false)
    }

    pub fn dark() -> Self {
        Self::for_palette(DEFAULT_PALETTE_ID, true)
    }

    pub fn for_dark(dark: bool) -> Self {
        Self::for_palette(DEFAULT_PALETTE_ID, dark)
    }

    pub fn for_palette(palette_id: &str, dark: bool) -> Self {
        let def = palette_by_id(palette_id);
        if def.id == "mono" {
            return Self::monochrome(dark);
        }
        let seed = rgb_parts(def.seed);
        let tertiary_seed = shift_hue(desaturate(seed, 0.12), 62.0);
        let white = [1.0, 1.0, 1.0];
        if !dark {
            let primary = mix_rgb(seed, white, 0.12);
            let primary_container = mix_rgb(seed, white, 0.80);
            let on_primary_container = mix_rgb(seed, [0.0, 0.0, 0.0], 0.36);
            let sec = desaturate(seed, 0.58);
            let secondary = mix_rgb(sec, [0.0, 0.0, 0.0], 0.12);
            let secondary_container = mix_rgb(sec, white, 0.79);
            let on_secondary_container = mix_rgb(sec, [0.0, 0.0, 0.0], 0.40);
            let tertiary = mix_rgb(tertiary_seed, white, 0.08);
            let tertiary_container = mix_rgb(tertiary_seed, white, 0.78);
            let on_tertiary_container = mix_rgb(tertiary_seed, [0.0, 0.0, 0.0], 0.38);
            let surface = mix_rgb(seed, white, 0.94);
            let highest = mix_rgb(seed, white, 0.84);
            Self {
                primary: rgba(primary),
                on_primary: on_color(primary),
                primary_container: rgba(primary_container),
                on_primary_container: rgba(on_primary_container),
                secondary: rgba(secondary),
                on_secondary: on_color(secondary),
                secondary_container: rgba(secondary_container),
                on_secondary_container: rgba(on_secondary_container),
                tertiary: rgba(tertiary),
                on_tertiary: on_color(tertiary),
                tertiary_container: rgba(tertiary_container),
                on_tertiary_container: rgba(on_tertiary_container),
                error: hex(0xB3261E),
                on_error: hex(0xFFFFFF),
                error_container: hex(0xF9DEDC),
                on_error_container: hex(0x8C1D18),
                // 视觉铁律：浅色页面底为柔和主题浅色，卡片/输入卡/设置行纯白，零边框零阴影。
                surface: rgba(surface),
                surface_container_lowest: hex(0xFFFFFF),
                surface_container_low: hex(0xFFFFFF),
                surface_container: rgba(surface),
                surface_container_high: hex(0xFFFFFF),
                surface_container_highest: rgba(highest),
                on_surface: hex(0x1D1B20),
                on_surface_variant: hex(0x49454F),
                outline: hex(0x79747E),
                outline_variant: hex(0xCAC4D0),
                shadow: hex(0x000000),
                scrim: hex(0x000000),
            }
        } else {
            let base = rgb_parts(0x1D1B20);
            let surface = mix_rgb(seed, base, 0.955);
            let primary = mix_rgb(seed, white, 0.72);
            let on_primary = mix_rgb(seed, [0.0, 0.0, 0.0], 0.45);
            let primary_container = mix_rgb(seed, surface, 0.52);
            let on_primary_container = mix_rgb(seed, white, 0.78);
            let sec = desaturate(seed, 0.58);
            let secondary = mix_rgb(sec, white, 0.62);
            let on_secondary = mix_rgb(sec, surface, 0.45);
            let secondary_container = mix_rgb(sec, surface, 0.42);
            let on_secondary_container = mix_rgb(sec, white, 0.76);
            let tertiary = mix_rgb(tertiary_seed, white, 0.62);
            let on_tertiary = mix_rgb(tertiary_seed, surface, 0.45);
            let tertiary_container = mix_rgb(tertiary_seed, surface, 0.48);
            let on_tertiary_container = mix_rgb(tertiary_seed, white, 0.78);
            Self {
                primary: rgba(primary),
                on_primary: rgba(on_primary),
                primary_container: rgba(primary_container),
                on_primary_container: rgba(on_primary_container),
                secondary: rgba(secondary),
                on_secondary: rgba(on_secondary),
                secondary_container: rgba(secondary_container),
                on_secondary_container: rgba(on_secondary_container),
                tertiary: rgba(tertiary),
                on_tertiary: rgba(on_tertiary),
                tertiary_container: rgba(tertiary_container),
                on_tertiary_container: rgba(on_tertiary_container),
                error: hex(0xF2B8B5),
                on_error: hex(0x601410),
                error_container: hex(0x8C1D18),
                on_error_container: hex(0xF9DEDC),
                // 紧凑桌面深色体系：页面底 #12151C，卡片/分组行 #1E222B，
                // 单行输入框与页面同底；悬浮菜单用高一层 #252A34。
                surface: hex(0x12151C),
                surface_container_lowest: hex(0x1E222B),
                surface_container_low: hex(0x1E222B),
                surface_container: hex(0x12151C),
                surface_container_high: hex(0x252A34),
                surface_container_highest: hex(0x2C323D),
                on_surface: hex(0xE6E8EE),
                on_surface_variant: hex(0xB8BDC9),
                outline: hex(0x938F99),
                outline_variant: hex(0x49454F),
                shadow: hex(0x000000),
                scrim: hex(0x000000),
            }
        }
    }

    /// 无彩色黑白主题：无任何主题色倾向，仅靠黑白灰色阶分层。
    fn monochrome(dark: bool) -> Self {
        if !dark {
            Self {
                primary: hex(0x2B2B30),
                on_primary: hex(0xFFFFFF),
                primary_container: hex(0xE4E4E8),
                on_primary_container: hex(0x1C1C1E),
                secondary: hex(0x5C5C63),
                on_secondary: hex(0xFFFFFF),
                secondary_container: hex(0xE6E6EA),
                on_secondary_container: hex(0x1C1C1E),
                tertiary: hex(0x47474D),
                on_tertiary: hex(0xFFFFFF),
                tertiary_container: hex(0xE9E9EC),
                on_tertiary_container: hex(0x1C1C1E),
                error: hex(0xB3261E),
                on_error: hex(0xFFFFFF),
                error_container: hex(0xF9DEDC),
                on_error_container: hex(0x8C1D18),
                surface: hex(0xF6F6F7),
                surface_container_lowest: hex(0xFFFFFF),
                surface_container_low: hex(0xFFFFFF),
                surface_container: hex(0xF6F6F7),
                surface_container_high: hex(0xFFFFFF),
                surface_container_highest: hex(0xE5E5E8),
                on_surface: hex(0x1C1C1E),
                on_surface_variant: hex(0x47474C),
                outline: hex(0x76767D),
                outline_variant: hex(0xC6C6CD),
                shadow: hex(0x000000),
                scrim: hex(0x000000),
            }
        } else {
            Self {
                primary: hex(0xE7E7EA),
                on_primary: hex(0x1C1C1E),
                primary_container: hex(0x49494F),
                on_primary_container: hex(0xE7E7EA),
                secondary: hex(0xC8C8CE),
                on_secondary: hex(0x1C1C1E),
                secondary_container: hex(0x47474D),
                on_secondary_container: hex(0xE7E7EA),
                tertiary: hex(0xBDBDC4),
                on_tertiary: hex(0x1C1C1E),
                tertiary_container: hex(0x44444A),
                on_tertiary_container: hex(0xE7E7EA),
                error: hex(0xF2B8B5),
                on_error: hex(0x601410),
                error_container: hex(0x8C1D18),
                on_error_container: hex(0xF9DEDC),
                surface: hex(0x121212),
                surface_container_lowest: hex(0x1E1E1E),
                surface_container_low: hex(0x1E1E1E),
                surface_container: hex(0x121212),
                surface_container_high: hex(0x262626),
                surface_container_highest: hex(0x2E2E2E),
                on_surface: hex(0xE8E8EA),
                on_surface_variant: hex(0xBDBDC4),
                outline: hex(0x92929A),
                outline_variant: hex(0x494950),
                shadow: hex(0x000000),
                scrim: hex(0x000000),
            }
        }
    }

    /// 视觉铁律：静止卡片/控件全部 L0 无阴影，仅悬浮下拉菜单保留极轻单层阴影：
    /// offset_x = 0, offset_y = 2, blur = 8, Light rgba(0,0,0,.08), Dark rgba(0,0,0,.32)。
    pub fn menu_shadow(&self, dark: bool) -> Vec<gpui_kit::BoxShadow> {
        let mut color = self.shadow;
        color.a = if dark {
            motion::MENU_SHADOW_DARK_ALPHA
        } else {
            motion::MENU_SHADOW_LIGHT_ALPHA
        };
        vec![gpui_kit::BoxShadow::new(
            px(motion::MENU_SHADOW_OFFSET_X),
            px(motion::MENU_SHADOW_OFFSET_Y),
            color,
        )
        .blur_radius(px(motion::MENU_SHADOW_BLUR))
        .spread_radius(px(0.))]
    }
}

pub struct ShapeScale;

impl ShapeScale {
    pub const NONE: f32 = 0.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const LG_INC: f32 = 20.0;
    pub const XL: f32 = 28.0;
    pub const XL_INC: f32 = 32.0;
    pub const XXL: f32 = 48.0;
    pub const FULL: f32 = 9999.0;

    pub const CARD_RADIUS: f32 = 12.0;
    pub const INPUT_RADIUS: f32 = 8.0;
    pub const MENU_RADIUS: f32 = 8.0;
    pub const DIALOG_RADIUS: f32 = 20.0;
    pub const PILL_RADIUS: f32 = 9999.0;
}

pub struct Spacing;

impl Spacing {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
}

pub struct StateLayer;

impl StateLayer {
    pub const HOVER: f32 = 0.08;
    pub const FOCUS: f32 = 0.10;
    pub const PRESSED: f32 = 0.10;
    pub const DRAGGED: f32 = 0.16;
    pub const DISABLED_CONTENT: f32 = 0.38;
    pub const DISABLED_CONTAINER: f32 = 0.12;
}

pub struct Elevation;

impl Elevation {
    pub const L0: u8 = 0;
    pub const L1: u8 = 1;
    pub const L2: u8 = 2;
    pub const L3: u8 = 3;
    pub const L4: u8 = 4;
    pub const L5: u8 = 5;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    pub stiffness: f32,
    pub damping_ratio: f32,
    pub spatial: bool,
}

impl SpringSpec {
    pub const fn new(stiffness: f32, damping_ratio: f32, spatial: bool) -> Self {
        Self {
            stiffness,
            damping_ratio,
            spatial,
        }
    }

    /// Convert {stiffness, damping_ratio, spatial} into gpui's physical spring config.
    pub fn config(self) -> SpringConfig {
        let damping = 2.0 * self.damping_ratio * self.stiffness.sqrt();
        SpringConfig::new(self.stiffness, damping, 1.0)
    }
}

pub mod motion {
    use super::SpringSpec;

    pub mod expressive {
        use super::SpringSpec;
        pub const FAST_SPATIAL: SpringSpec = SpringSpec::new(800.0, 0.6, true);
        pub const DEFAULT_SPATIAL: SpringSpec = SpringSpec::new(380.0, 0.8, true);
        pub const SLOW_SPATIAL: SpringSpec = SpringSpec::new(200.0, 0.8, true);
    }

    pub mod standard {
        use super::SpringSpec;
        pub const FAST_SPATIAL: SpringSpec = SpringSpec::new(1400.0, 0.9, true);
        pub const DEFAULT_SPATIAL: SpringSpec = SpringSpec::new(700.0, 0.9, true);
        pub const SLOW_SPATIAL: SpringSpec = SpringSpec::new(300.0, 0.9, true);
    }

    pub mod effects {
        use super::SpringSpec;
        pub const FAST_EFFECTS: SpringSpec = SpringSpec::new(3800.0, 1.0, false);
        pub const DEFAULT_EFFECTS: SpringSpec = SpringSpec::new(1600.0, 1.0, false);
        pub const SLOW_EFFECTS: SpringSpec = SpringSpec::new(800.0, 1.0, false);
    }

    pub const MENU_SCALE_FROM: f32 = 0.85;
    pub const MENU_SCALE_TO: f32 = 1.0;
    pub const MENU_Y_FROM: f32 = -6.0;
    pub const MENU_CLOSE_MS: u64 = 100;
    pub const POLYGON_MORPH_MS: u64 = 650;

    // 悬浮下拉菜单极轻单层阴影（静止卡片/控件一律 L0 无阴影）。
    pub const MENU_SHADOW_OFFSET_X: f32 = 0.0;
    pub const MENU_SHADOW_OFFSET_Y: f32 = 2.0;
    pub const MENU_SHADOW_BLUR: f32 = 8.0;
    pub const MENU_SHADOW_LIGHT_ALPHA: f32 = 0.08;
    pub const MENU_SHADOW_DARK_ALPHA: f32 = 0.32;

    // 点击 Ripple / 复制反馈时间参数。
    pub const RIPPLE_GROW_MS: f32 = 225.0;
    pub const RIPPLE_FADE_IN_MS: f32 = 75.0;
    pub const RIPPLE_FADE_OUT_MS: f32 = 150.0;
    pub const RIPPLE_START_RADIUS_RATIO: f32 = 0.15;
    pub const RIPPLE_END_PADDING: f32 = 10.0;
    pub const COPY_SWITCH_DELAY_MS: f32 = 180.0;
    pub const COPY_HOLD_MS: f32 = 1200.0;
    pub const COPY_FADE_MS: f32 = 150.0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeToken {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

#[derive(Clone, Copy, Debug)]
pub struct TypeStyle {
    pub size: f32,
    pub line_height: f32,
    pub weight: FontWeight,
    /// MD3E TypeScale 字符间距 token（单位为逻辑像素）。
    ///
    /// gpui 0.3 的 `Styled` / `TextStyleRefinement` 只提供 `text_size`、`line_height`、
    /// `font_weight` 与 OpenType `font_features`，没有 letter-spacing / tracking 样式 API；
    /// 该字段保留完整 TypeScale 设计值，待底层支持后可直接接入，避免当前被误当作已生效样式。
    #[allow(dead_code)]
    pub letter_spacing: f32,
}

impl TypeStyle {
    const fn new(size: f32, line_height: f32, weight: f32, letter_spacing: f32) -> Self {
        Self {
            size,
            line_height,
            weight: FontWeight(weight),
            letter_spacing,
        }
    }
}

/// Returns the 15-item TypeScale token. Emphasized variants follow the spec table.
pub fn type_style(token: TypeToken, emphasized: bool) -> TypeStyle {
    match (token, emphasized) {
        (TypeToken::DisplayLarge, false) => TypeStyle::new(57.0, 64.0, 400.0, -0.2),
        (TypeToken::DisplayLarge, true) => TypeStyle::new(57.0, 64.0, 500.0, 0.0),
        (TypeToken::DisplayMedium, false) => TypeStyle::new(45.0, 52.0, 400.0, 0.0),
        (TypeToken::DisplayMedium, true) => TypeStyle::new(45.0, 52.0, 500.0, 0.0),
        (TypeToken::DisplaySmall, false) => TypeStyle::new(36.0, 44.0, 400.0, 0.0),
        (TypeToken::DisplaySmall, true) => TypeStyle::new(36.0, 44.0, 500.0, 0.0),
        (TypeToken::HeadlineLarge, false) => TypeStyle::new(32.0, 40.0, 400.0, 0.0),
        (TypeToken::HeadlineLarge, true) => TypeStyle::new(32.0, 40.0, 500.0, 0.0),
        (TypeToken::HeadlineMedium, false) => TypeStyle::new(28.0, 36.0, 400.0, 0.0),
        (TypeToken::HeadlineMedium, true) => TypeStyle::new(28.0, 36.0, 500.0, 0.0),
        (TypeToken::HeadlineSmall, false) => TypeStyle::new(24.0, 32.0, 400.0, 0.0),
        (TypeToken::HeadlineSmall, true) => TypeStyle::new(24.0, 32.0, 500.0, 0.0),
        (TypeToken::TitleLarge, false) => TypeStyle::new(22.0, 28.0, 400.0, 0.0),
        (TypeToken::TitleLarge, true) => TypeStyle::new(22.0, 28.0, 500.0, 0.0),
        (TypeToken::TitleMedium, false) => TypeStyle::new(16.0, 24.0, 500.0, 0.2),
        (TypeToken::TitleMedium, true) => TypeStyle::new(16.0, 24.0, 700.0, 0.15),
        (TypeToken::TitleSmall, false) => TypeStyle::new(14.0, 20.0, 500.0, 0.1),
        (TypeToken::TitleSmall, true) => TypeStyle::new(14.0, 20.0, 700.0, 0.1),
        (TypeToken::BodyLarge, false) => TypeStyle::new(16.0, 24.0, 400.0, 0.5),
        (TypeToken::BodyLarge, true) => TypeStyle::new(16.0, 24.0, 500.0, 0.15),
        (TypeToken::BodyMedium, false) => TypeStyle::new(14.0, 20.0, 400.0, 0.2),
        (TypeToken::BodyMedium, true) => TypeStyle::new(14.0, 20.0, 500.0, 0.25),
        (TypeToken::BodySmall, false) => TypeStyle::new(12.0, 16.0, 400.0, 0.4),
        (TypeToken::BodySmall, true) => TypeStyle::new(12.0, 16.0, 500.0, 0.4),
        (TypeToken::LabelLarge, false) => TypeStyle::new(14.0, 20.0, 500.0, 0.1),
        (TypeToken::LabelLarge, true) => TypeStyle::new(14.0, 20.0, 700.0, 0.1),
        (TypeToken::LabelMedium, false) => TypeStyle::new(12.0, 16.0, 500.0, 0.5),
        (TypeToken::LabelMedium, true) => TypeStyle::new(12.0, 16.0, 700.0, 0.5),
        (TypeToken::LabelSmall, false) => TypeStyle::new(11.0, 16.0, 500.0, 0.5),
        (TypeToken::LabelSmall, true) => TypeStyle::new(11.0, 16.0, 700.0, 0.5),
    }
}

pub trait StyledTypeExt: Styled + Sized {
    fn type_style(self, style: TypeStyle) -> Self {
        // gpui 0.3 没有 letter-spacing/tracking API：FontFeatures 仅支持 OpenType feature tag，
        // 不能设置任意字符间距，因此这里只应用 size / line_height / weight，保留 token 待后续底层支持。
        // 开启「跟随系统界面字体」并解析成功时，普通 UI 字重按 max(原字重, 系统字重) 抬升；
        // 关闭或解析失败时保持原 Token 字重不变。
        let weight = crate::fonts::effective_type_weight(style.weight.0);
        self.text_size(px(style.size))
            .line_height(px(style.line_height))
            .font_weight(gpui_kit::FontWeight(weight))
    }

    fn md3e_type(self, token: TypeToken) -> Self {
        self.type_style(type_style(token, false))
    }

    fn md3e_type_emphasized(self, token: TypeToken) -> Self {
        self.type_style(type_style(token, true))
    }
}

impl<T: Styled + Sized> StyledTypeExt for T {}
