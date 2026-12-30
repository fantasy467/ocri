//! Settings center with 3 tabs: 翻译服务 / OCR 识别 / 设置。

use crate::components::button::{Button, ConnectedButtonGroup};
use crate::components::card::Card;
use crate::components::focus_ring;
use crate::components::interaction::{HoverMotion, RowHoverMotion};
use crate::components::switch::Switch;
use crate::components::tabs::Tabs;
use crate::components::text_field::{HotkeyRecorder, TextField};
use crate::theme::input_mode;
use crate::theme::tokens::{
    ColorTokens, PaletteDef, ShapeScale, Spacing, StyledTypeExt, TypeToken, PALETTES,
};
use crate::update::{
    UpdateCheckState, ATTRIBUTION_URL, ISSUES_URL, LICENSE_URL, RELEASES_URL, REPO_URL,
};
use crate::{HotkeyCapture, HotkeySlot, OcrEntry, ServiceTestState, TranslateApp, TranslateEntry};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::time::Instant;

fn field(
    id: &str,
    state: &Entity<InputState>,
    tokens: &ColorTokens,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    TextField::new(SharedString::from(id.to_string()), state).render(tokens, window, cx)
}

fn link_button(
    id: &str,
    label: &str,
    url: &'static str,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    Button::new(SharedString::from(id.to_string()))
        .text()
        .xs()
        .label(label.to_string())
        .on_click(move |_, _, cx| cx.open_url(url))
        .render(tokens, dark, window, cx)
}

fn format_test_elapsed(elapsed_ms: u64) -> String {
    if elapsed_ms < 1000 {
        format!("{}ms", elapsed_ms)
    } else {
        format!("{:.2}s", elapsed_ms as f64 / 1000.0)
    }
}

fn render_service_test_footer(
    id: &str,
    state: Option<&ServiceTestState>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let testing = matches!(state, Some(ServiceTestState::Testing));
    let button_label = if testing {
        "测试中…"
    } else {
        "测试服务"
    };
    let button = Button::new(SharedString::from(id.to_string()))
        .text()
        .xs()
        .label(button_label.to_string())
        .disabled(testing)
        .on_click(on_click)
        .render(tokens, dark, window, cx);
    let mut footer = v_flex().w_full().gap(px(6.)).items_center().child(button);
    if let Some(state) = state {
        let (status, color) = match state {
            ServiceTestState::Testing => ("正在测试服务…".to_string(), tokens.on_surface_variant),
            ServiceTestState::Success { detail, elapsed_ms } => {
                let elapsed = format_test_elapsed(*elapsed_ms);
                (
                    if detail.is_empty() {
                        format!("测试成功（耗时 {elapsed}）")
                    } else {
                        format!("测试成功：{detail}（耗时 {elapsed}）")
                    },
                    tokens.primary,
                )
            }
            ServiceTestState::Failed(detail) => (format!("测试失败：{detail}"), tokens.error),
        };
        footer = footer.child(
            div()
                .w_full()
                .text_center()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(color)
                .child(status),
        );
    }
    footer.into_any_element()
}

fn format_pack_mb(bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if (mib - mib.round()).abs() < 0.05 {
        format!("{:.0}MB", mib)
    } else {
        format!("{:.1}MB", mib)
    }
}

/// 设置页「离线 OCR 引擎包」与 OCR 参数卡片共用的下载/进度/删除行。
fn render_ocr_pack_row(
    app: &TranslateApp,
    spec: &'static ocri_engine::ocr_packs::OcrPackSpec,
    scope: &'static str,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let state = ocri_engine::ocr_packs::pack_state(spec);
    let download = app
        .ocr_download
        .as_ref()
        .filter(|download| download.pack_id == spec.id);
    let error = app
        .ocr_pack_error
        .as_ref()
        .filter(|(pack_id, _)| pack_id == spec.id)
        .map(|(_, message)| message.clone());
    let is_selected = app.ocr_selected == spec.service;

    let mut info = v_flex()
        .flex_1()
        .min_w(px(0.))
        .gap(px(3.))
        .child(
            div()
                .truncate()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(tokens.on_surface)
                .child(spec.name.to_string()),
        )
        .when(scope != "inline", |el| {
            el.child(
                div()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .child(spec.description.to_string()),
            )
        })
        .child(
            div()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child(format!(
                    "下载{} · 解压{}",
                    format_pack_mb(spec.download_size),
                    format_pack_mb(spec.install_size)
                )),
        );

    if let Some(download) = download {
        let (text, color) = match download.phase {
            crate::OcrPackPhase::Downloading => {
                let total = download.total.unwrap_or(0);
                if total > 0 {
                    let pct = (download.received.saturating_mul(100) / total).min(100);
                    (
                        format!(
                            "下载中{}%（{:.1}/{}）",
                            pct,
                            download.received as f64 / (1024.0 * 1024.0),
                            format_pack_mb(total)
                        ),
                        tokens.primary,
                    )
                } else {
                    (
                        format!("下载中{}", format_pack_mb(download.received)),
                        tokens.primary,
                    )
                }
            }
            crate::OcrPackPhase::Installing => {
                ("校验通过，正在解压安装…".to_string(), tokens.primary)
            }
        };
        info = info.child(
            div()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(color)
                .child(text),
        );
    } else {
        let (status_text, status_color) = match state {
            ocri_engine::ocr_packs::OcrPackState::Installed => {
                if is_selected {
                    ("已安装 · 当前使用".to_string(), tokens.primary)
                } else {
                    ("已安装".to_string(), tokens.primary)
                }
            }
            ocri_engine::ocr_packs::OcrPackState::PendingDelete => {
                ("已标记删除，重启 Ocri 后自动清理".to_string(), tokens.error)
            }
            ocri_engine::ocr_packs::OcrPackState::NotInstalled => {
                ("未安装".to_string(), tokens.on_surface_variant)
            }
        };
        info = info.child(
            div()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(status_color)
                .child(status_text),
        );
    }

    if let Some(message) = error {
        info = info.child(
            div()
                .w_full()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.error)
                .child(message),
        );
    }

    let action: Option<AnyElement> = if let Some(download) = download {
        let label = match download.phase {
            crate::OcrPackPhase::Downloading => "下载中",
            crate::OcrPackPhase::Installing => "解压中",
        };
        Some(
            Button::new(SharedString::from(format!(
                "ocr-pack-action-{}-{}",
                spec.id, scope
            )))
            .filled()
            .xs()
            .disabled(true)
            .label(label.to_string())
            .render(tokens, dark, window, cx),
        )
    } else {
        match state {
            ocri_engine::ocr_packs::OcrPackState::NotInstalled => {
                let pack_id = spec.id.to_string();
                Some(
                    Button::new(SharedString::from(format!(
                        "ocr-pack-action-{}-{}",
                        spec.id, scope
                    )))
                    .filled()
                    .xs()
                    .label("下载并启用".to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_ocr_pack_download(&pack_id, cx);
                    }))
                    .render(tokens, dark, window, cx),
                )
            }
            ocri_engine::ocr_packs::OcrPackState::Installed => {
                let pack_id = spec.id.to_string();
                Some(
                    Button::new(SharedString::from(format!(
                        "ocr-pack-action-{}-{}",
                        spec.id, scope
                    )))
                    .text()
                    .xs()
                    .label("删除".to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_ocr_pack(&pack_id, cx);
                    }))
                    .render(tokens, dark, window, cx),
                )
            }
            ocri_engine::ocr_packs::OcrPackState::PendingDelete => None,
        }
    };

    let mut top = h_flex().w_full().items_start().gap(px(8.)).child(info);
    if let Some(action) = action {
        top = top.child(div().flex_none().child(action));
    }
    v_flex().w_full().gap(px(4.)).child(top).into_any_element()
}

fn ocr_pack_inline(
    app: &TranslateApp,
    service: &str,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> Option<AnyElement> {
    let spec = ocri_engine::ocr_packs::pack_for_service(service)?;
    Some(render_ocr_pack_row(
        app, spec, "inline", tokens, dark, window, cx,
    ))
}

fn grouped_radii(index: usize, count: usize) -> (f32, f32, f32, f32) {
    let first = index == 0;
    let last = index + 1 == count;
    (
        if first {
            ShapeScale::CARD_RADIUS
        } else {
            ShapeScale::XS
        },
        if first {
            ShapeScale::CARD_RADIUS
        } else {
            ShapeScale::XS
        },
        if last {
            ShapeScale::CARD_RADIUS
        } else {
            ShapeScale::XS
        },
        if last {
            ShapeScale::CARD_RADIUS
        } else {
            ShapeScale::XS
        },
    )
}

fn translate_has_params(entry: &TranslateEntry) -> bool {
    entry.custom_idx.is_some()
        || matches!(
            entry.key.as_str(),
            "chatglm" | "geminipro" | "openai" | "deepl" | "google_cloud"
        )
}

struct PaletteTooltip {
    label: SharedString,
    tokens: ColorTokens,
    dark: bool,
}

impl Render for PaletteTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(self.tokens.surface_container_high)
            .shadow(self.tokens.menu_shadow(self.dark))
            .md3e_type(TypeToken::LabelSmall)
            .text_color(self.tokens.on_surface)
            .child(self.label.clone())
    }
}

/// 紧凑配色圆点：26px 纯色圆，选中时外扩 2px 显示 2px primary 圆环 + 12px 对勾，
/// 悬停显示中文名称 Tooltip。布局槽保持 26px，因此 9 枚 × 2 行仅占约 60px 高。
fn render_palette_dot(
    def: PaletteDef,
    selected: bool,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let hover_state = window
        .use_keyed_state(
            SharedString::from(format!("md3e-palette-hover-{}", def.id)),
            cx,
            |_, cx| cx.new(|_| HoverMotion::new()),
        )
        .read(cx)
        .clone();
    let now = Instant::now();
    let (hover_alpha, hover_active) = hover_state.update(cx, |h, _| h.layer_alpha(now));
    if hover_active {
        window.request_animation_frame();
    }
    let swatch = ColorTokens::for_palette(def.id, false).primary;
    let id_click = def.id;
    let label: SharedString = def.label.into();
    let tooltip_tokens = *tokens;
    let mut cell = div()
        .id(SharedString::from(format!("palette-chip-{}", def.id)))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded_full()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size(px(26.))
                .rounded_full()
                .bg(swatch),
        );
    if hover_alpha > 0.0001 {
        cell = cell.child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size(px(26.))
                .rounded_full()
                .bg(tokens.on_surface.opacity(hover_alpha)),
        );
    }
    if selected {
        cell = cell
            .child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .left(px(-4.))
                    .size(px(34.))
                    .rounded_full()
                    .border(px(2.))
                    .border_color(tokens.primary),
            )
            .child(
                Icon::new(IconName::Check)
                    .with_size(px(12.))
                    .text_color(tokens.on_primary),
            );
    }
    let hover_for_event = hover_state.clone();
    cell = cell
        .tooltip(move |_, cx| {
            let label = label.clone();
            cx.new(|_| PaletteTooltip {
                label,
                tokens: tooltip_tokens,
                dark,
            })
            .into()
        })
        .on_hover(move |hovered, w, cx| {
            let t = Instant::now();
            hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            w.refresh();
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_palette(id_click, cx);
        }));
    cell.into_any_element()
}

fn render_appearance_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let dark_pressed = app.pressed_switch.as_deref() == Some("dark-mode-switch");
    let dark_switch = Switch::new("dark-mode-switch", app.dark)
        .pressed(dark_pressed)
        .on_mouse_down(cx.listener(|this, _, _, cx| {
            this.pressed_switch = Some("dark-mode-switch".to_string());
            cx.notify();
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            let on = !this.dark;
            this.set_dark_mode(on, cx);
            this.save_status = if on {
                "深色模式已开启并立即生效".to_string()
            } else {
                "浅色模式已开启并立即生效".to_string()
            };
            cx.notify();
        }))
        .render(tokens, window, cx);

    let mut grid_rows: Vec<AnyElement> = Vec::new();
    for chunk in PALETTES.chunks(9) {
        let mut row = h_flex().w_full().items_center().gap(px(8.));
        for def in chunk {
            let selected = app.palette == def.id;
            row = row.child(render_palette_dot(*def, selected, tokens, dark, window, cx));
        }
        grid_rows.push(row.into_any_element());
    }

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut card = Card::outlined(tokens, dark)
        .px(px(14.))
        .pt(px(2.))
        .pb(px(10.))
        .gap(px(4.))
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child("深色模式"),
                )
                .child(dark_switch),
        );

    // 仅 Windows 提供系统界面字体跟随；默认关闭，关闭时完全保持应用默认字体。
    #[cfg(windows)]
    {
        let follow_pressed = app.pressed_switch.as_deref() == Some("follow-system-font-switch");
        let follow_switch = Switch::new("follow-system-font-switch", app.follow_system_font)
            .pressed(follow_pressed)
            .on_mouse_down(cx.listener(|this, _, _, cx| {
                this.pressed_switch = Some("follow-system-font-switch".to_string());
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                let on = !this.follow_system_font;
                this.follow_system_font = on;
                this.config.set("follow_system_font", serde_json::json!(on));
                this.save_status = if on {
                    "已开启跟随系统界面字体，重启应用后生效".to_string()
                } else {
                    "已关闭跟随系统界面字体，重启应用后恢复默认字体".to_string()
                };
                cx.notify();
            }))
            .render(tokens, window, cx);
        card = card.child(
            h_flex()
                .w_full()
                .min_h(px(40.))
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(2.))
                        .child(
                            div()
                                .md3e_type(TypeToken::TitleSmall)
                                .text_color(tokens.on_surface)
                                .child("跟随系统界面字体（兼容 noMeiryoUI）"),
                        )
                        .child(
                            div()
                                .md3e_type(TypeToken::LabelSmall)
                                .text_color(tokens.on_surface_variant)
                                .child("开启后读取 Windows 系统消息字体，重启应用生效；图标字体与等宽字体不受影响。"),
                        ),
                )
                .child(follow_switch),
        );
    }

    card.child(
        v_flex()
            .w_full()
            .pt(px(4.))
            .gap(px(6.))
            .child(
                div()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .child("配色主题"),
            )
            .child(v_flex().w_full().gap(px(8.)).children(grid_rows)),
    )
    .into_any_element()
}

fn render_proxy_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let proxy_pressed = app.pressed_switch.as_deref() == Some("proxy-switch");
    let proxy_switch = Switch::new("proxy-switch", app.proxy_enabled)
        .pressed(proxy_pressed)
        .on_mouse_down(cx.listener(|this, _, _, cx| {
            this.pressed_switch = Some("proxy-switch".to_string());
            cx.notify();
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.proxy_enabled = !this.proxy_enabled;
            let enabled = this.proxy_enabled;
            this.apply_settings_now(cx);
            if !(enabled && this.config.proxy_config().is_none()) {
                this.save_status = if enabled {
                    "内置代理已启用并立即生效".to_string()
                } else {
                    "内置代理已关闭，强制直连".to_string()
                };
            }
            cx.notify();
        }))
        .render(tokens, window, cx);

    let host = field("proxy-host", &app.proxy_host, tokens, window, cx);
    let port = field("proxy-port", &app.proxy_port, tokens, window, cx);
    let user = field("proxy-user", &app.proxy_user, tokens, window, cx);
    let pass = TextField::new("proxy-pass", &app.proxy_pass)
        .password(true)
        .render(tokens, window, cx);

    Card::outlined(tokens, dark)
        .px(px(14.))
        .pt(px(2.))
        .pb(px(10.))
        .gap(px(6.))
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child("启用内置代理"),
                )
                .child(proxy_switch),
        )
        // 两行统一 1:1 两列栅格，列/行 gap 均为 6px，边界严格对齐。
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w(px(0.)).child(host))
                .child(div().flex_1().min_w(px(0.)).child(port)),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w(px(0.)).child(user))
                .child(div().flex_1().min_w(px(0.)).child(pass)),
        )
        .into_any_element()
}

fn render_auto_start_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let auto_pressed = app.pressed_switch.as_deref() == Some("autostart-switch");
    let auto_switch = Switch::new("autostart-switch", app.auto_start)
        .pressed(auto_pressed)
        .on_mouse_down(cx.listener(|this, _, _, cx| {
            this.pressed_switch = Some("autostart-switch".to_string());
            cx.notify();
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.auto_start = !this.auto_start;
            let on = this.auto_start;
            this.apply_settings_now(cx);
            this.save_status = if on {
                "开机自启动已开启并立即生效".to_string()
            } else {
                "开机自启动已关闭".to_string()
            };
            cx.notify();
        }))
        .render(tokens, window, cx);

    Card::outlined(tokens, dark)
        .px(px(14.))
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child("开机自启动"),
                )
                .child(auto_switch),
        )
        .into_any_element()
}

fn render_hotkey_row(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
    id: &'static str,
    title: &'static str,
    slot: HotkeySlot,
) -> AnyElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let active = app.recording_hotkey && app.hotkey_target == slot;
    let value = match slot {
        HotkeySlot::Ocr => app.hotkey_text.as_str(),
        HotkeySlot::Screenshot => app.screenshot_hotkey_text.as_str(),
        HotkeySlot::Pin => app.pin_hotkey_text.as_str(),
        HotkeySlot::SelectionTranslate => app.selection_translate_hotkey_text.as_str(),
        HotkeySlot::InputTranslate => app.input_translate_hotkey_text.as_str(),
    };
    let recorder_text = if active {
        "按快捷键…"
    } else if value.is_empty() {
        "未设置"
    } else {
        value
    };
    let recorder = HotkeyRecorder::new(id, recorder_text.to_string(), active, mono_font)
        .on_click(cx.listener(move |this, _, window, cx| {
            if this.recording_hotkey && this.hotkey_target == slot {
                this.cancel_hotkey_recording();
                this.save_status = "已取消录制".to_string();
            } else {
                if this.recording_hotkey {
                    this.cancel_hotkey_recording();
                }
                this.hotkey_target = slot;
                this.recording_hotkey = true;
                if !this.hotkey_suspended {
                    let _ = ocri_platform::suspend_hotkeys();
                    this.hotkey_suspended = true;
                }
                this.focus_handle.focus(window, cx);
                this.save_status.clear();
            }
            cx.notify();
        }))
        .render(tokens, window, cx);
    let clear_button = Button::new(SharedString::from(format!("clear-hotkey-{}", id)))
        .text()
        .xs()
        .label("清除")
        .disabled(value.is_empty())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.clear_hotkey(slot, cx);
        }))
        .render(tokens, app.dark, window, cx);
    h_flex()
        .w_full()
        .min_h(px(42.))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(tokens.on_surface)
                .child(title),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(4.))
                .child(recorder)
                .child(clear_button),
        )
        .into_any_element()
}

fn render_hotkey_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let ocr_row = render_hotkey_row(
        app,
        tokens,
        window,
        cx,
        "hotkey-recorder",
        "OCR 识屏快捷键",
        HotkeySlot::Ocr,
    );
    let input_translate_row = render_hotkey_row(
        app,
        tokens,
        window,
        cx,
        "input-translate-hotkey-recorder",
        "输入翻译快捷键",
        HotkeySlot::InputTranslate,
    );
    let selection_translate_row = render_hotkey_row(
        app,
        tokens,
        window,
        cx,
        "selection-translate-hotkey-recorder",
        "划词翻译快捷键",
        HotkeySlot::SelectionTranslate,
    );
    let hint = div()
        .w_full()
        .pb(px(8.))
        .md3e_type(TypeToken::LabelSmall)
        .text_color(tokens.on_surface_variant)
        .child("输入翻译：呼出主窗口并聚焦输入框。划词翻译：先选中文字再按快捷键，自动复制并翻译（会临时使用剪贴板，读取后尽量恢复原文本）；管理员窗口、终端或游戏可能不支持。")
        .into_any_element();
    Card::outlined(tokens, dark)
        .px(px(14.))
        .child(ocr_row)
        .child(input_translate_row)
        .child(selection_translate_row)
        .child(hint)
        .into_any_element()
}

fn render_screenshot_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let pressed = app.pressed_switch.as_deref() == Some("screenshot-enabled-switch");
    let enabled_switch = Switch::new("screenshot-enabled-switch", app.screenshot_enabled)
        .pressed(pressed)
        .on_mouse_down(cx.listener(|this, _, _, cx| {
            this.pressed_switch = Some("screenshot-enabled-switch".to_string());
            cx.notify();
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.screenshot_enabled = !this.screenshot_enabled;
            this.apply_settings_now(cx);
            cx.notify();
        }))
        .render(tokens, window, cx);
    let mut card = Card::outlined(tokens, dark)
        .px(px(14.))
        .pt(px(2.))
        .pb(px(10.))
        .gap(px(6.))
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child("截图与贴图"),
                )
                .child(enabled_switch),
        );
    if app.screenshot_enabled {
        let shot_row = render_hotkey_row(
            app,
            tokens,
            window,
            cx,
            "screenshot-hotkey-recorder",
            "截图快捷键",
            HotkeySlot::Screenshot,
        );
        let pin_row = render_hotkey_row(
            app,
            tokens,
            window,
            cx,
            "pin-hotkey-recorder",
            "贴图快捷键",
            HotkeySlot::Pin,
        );
        let save_file_pressed =
            app.pressed_switch.as_deref() == Some("screenshot-save-file-switch");
        let save_file_switch =
            Switch::new("screenshot-save-file-switch", app.screenshot_save_to_file)
                .pressed(save_file_pressed)
                .on_mouse_down(cx.listener(|this, _, _, cx| {
                    this.pressed_switch = Some("screenshot-save-file-switch".to_string());
                    cx.notify();
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.screenshot_save_to_file = !this.screenshot_save_to_file;
                    let on = this.screenshot_save_to_file;
                    this.apply_settings_now(cx);
                    this.save_status = if on {
                        "截图将同时保存到文件夹并复制到剪贴板".to_string()
                    } else {
                        "截图将仅复制到剪贴板，不保存文件".to_string()
                    };
                    cx.notify();
                }))
                .render(tokens, window, cx);
        let save_file_row = h_flex()
            .w_full()
            .min_h(px(42.))
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .md3e_type(TypeToken::TitleSmall)
                            .text_color(tokens.on_surface)
                            .child("同时保存截图到文件夹"),
                    )
                    .child(
                        div()
                            .md3e_type(TypeToken::LabelSmall)
                            .text_color(tokens.on_surface_variant)
                            .child("关闭时截图只复制到剪贴板，不写入文件"),
                    ),
            )
            .child(save_file_switch)
            .into_any_element();
        let pick_button = Button::new("pick-screenshot-dir")
            .tonal()
            .xs()
            .label("选择目录")
            .on_click(cx.listener(|this, _, window, cx| {
                let initial = this.screenshot_save_dir_input.read(cx).value().to_string();
                match ocri_platform::pick_folder_dialog(&initial) {
                    Ok(path) => {
                        this.screenshot_save_dir_input.update(cx, |s, cx| {
                            s.set_value(path.clone(), window, cx);
                        });
                        this.apply_settings_now(cx);
                        if this.config.string("screenshot_save_dir", "") == path {
                            this.save_status = format!("截图保存目录已设为 {}", path);
                        }
                    }
                    Err(e) => {
                        if e != "已取消选择目录" {
                            this.save_status = format!("选择目录失败：{e}");
                        }
                    }
                }
                cx.notify();
            }))
            .render(tokens, dark, window, cx);
        let save_dir_row = v_flex()
            .w_full()
            .gap(px(4.))
            .pt(px(2.))
            .child(
                div()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .child("截图保存目录（留空使用默认图片目录下的 Ocri 文件夹）"),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w(px(0.)).child(field(
                        "screenshot-save-dir",
                        &app.screenshot_save_dir_input,
                        tokens,
                        window,
                        cx,
                    )))
                    .child(pick_button),
            )
            .into_any_element();
        card = card.child(shot_row).child(pin_row).child(save_file_row);
        if app.screenshot_save_to_file {
            card = card.child(save_dir_row);
        }
        let hint = div()
            .md3e_type(TypeToken::LabelSmall)
            .text_color(tokens.on_surface_variant)
            .child(if app.screenshot_save_to_file {
                "截图：悬停窗口默认框选，单击截窗口，按住拖动自由框选，完成后复制到剪贴板并保存到上方文件夹，不弹窗、无工具条。贴图：同样框选，完成后直接贴在屏幕，可拖动，双击关闭。"
            } else {
                "截图：悬停窗口默认框选，单击截窗口，按住拖动自由框选，完成后直接复制到剪贴板、不保存文件，不弹窗、无工具条；需要留档时可开启上方「同时保存截图到文件夹」。贴图：同样框选，完成后直接贴在屏幕，可拖动，双击关闭。"
            })
            .into_any_element();
        card = card.child(hint);
    }
    card.into_any_element()
}

fn render_general_tab(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let appearance = render_appearance_card(app, tokens, dark, window, cx);
    let proxy = render_proxy_card(app, tokens, dark, window, cx);
    let auto_start = render_auto_start_card(app, tokens, dark, window, cx);
    let hotkey = render_hotkey_card(app, tokens, dark, window, cx);
    let screenshot = render_screenshot_card(app, tokens, dark, window, cx);
    let about = render_about_card(app, tokens, dark, window, cx);
    v_flex()
        .w_full()
        .gap(px(10.))
        .child(appearance)
        .child(proxy)
        .child(auto_start)
        .child(hotkey)
        .child(screenshot)
        .child(about)
        .into_any_element()
}

fn build_ocr_param_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    key: &str,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> Option<AnyElement> {
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut delete_row: Option<AnyElement> = None;
    let title: &'static str;
    match key {
        "system" => {
            title = "Windows 系统 OCR 参数";
            rows.push(
                div()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .child("使用 Windows 内置 OCR 引擎，无需填写参数；点击下方按钮可识别测试图验证系统语言包是否可用。")
                    .into_any_element(),
            );
        }
        "tesseract" => {
            title = "Tesseract 参数";
            rows.push(field(
                "tess-language",
                &app.tess_language,
                tokens,
                window,
                cx,
            ));
            if let Some(pack) = ocr_pack_inline(app, "tesseract", tokens, dark, window, cx) {
                rows.push(pack);
            }
        }
        "rapidocr" => {
            title = "RapidOCR 参数";
            rows.push(
                div()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .child("PP-OCRv5 mobile 本地 ONNX 推理，中英混排、小字与多字体截图识别效果最好；无需填写参数。")
                    .into_any_element(),
            );
            if let Some(pack) = ocr_pack_inline(app, "rapidocr", tokens, dark, window, cx) {
                rows.push(pack);
            }
        }
        "ocr_space" => {
            title = "OCR.space 参数";
            rows.push(field(
                "ocr-space-key",
                &app.ocr_space_key,
                tokens,
                window,
                cx,
            ));
            rows.push(link_button(
                "ocr-space-link",
                "获取 OCR.space 免费 Key（25,000 次/月）",
                "https://ocr.space/ocrapi/freekey",
                tokens,
                dark,
                window,
                cx,
            ));
        }
        "baidu_accurate" => {
            title = "百度 OCR 高精度参数";
            rows.push(field("baidu-id", &app.baidu_id, tokens, window, cx));
            rows.push(field("baidu-secret", &app.baidu_secret, tokens, window, cx));
            rows.push(link_button(
                "baidu-link",
                "打开百度智能云 OCR 控制台",
                "https://console.bce.baidu.com/ai/#/ai/ocr/overview/index",
                tokens,
                dark,
                window,
                cx,
            ));
        }
        "tencent_accurate" => {
            title = "腾讯云 OCR 高精度参数";
            rows.push(field("tencent-id", &app.tencent_id, tokens, window, cx));
            rows.push(field("tencent-key", &app.tencent_key, tokens, window, cx));
            rows.push(link_button(
                "tencent-link",
                "打开腾讯云 OCR 控制台（每月 1000 次）",
                "https://console.cloud.tencent.com/ocr",
                tokens,
                dark,
                window,
                cx,
            ));
        }
        "azure_vision" => {
            title = "Azure AI Vision 参数";
            rows.push(field(
                "azure-endpoint",
                &app.azure_endpoint,
                tokens,
                window,
                cx,
            ));
            rows.push(field("azure-key", &app.azure_key, tokens, window, cx));
            rows.push(link_button(
                "azure-link",
                "打开 Azure Portal 创建 Computer Vision F0",
                "https://portal.azure.com/",
                tokens,
                dark,
                window,
                cx,
            ));
        }
        "google_vision" => {
            title = "Google Cloud Vision 参数";
            rows.push(field(
                "google-vision-key",
                &app.google_vision_key,
                tokens,
                window,
                cx,
            ));
            rows.push(link_button(
                "google-vision-link",
                "打开 Google Cloud Vision 启用页",
                "https://console.cloud.google.com/apis/library/vision.googleapis.com",
                tokens,
                dark,
                window,
                cx,
            ));
        }
        "custom_openai_vision" => {
            title = "自定义视觉 OCR 参数";
            rows.push(field("vision-base", &app.vision_base, tokens, window, cx));
            rows.push(field("vision-key", &app.vision_key, tokens, window, cx));
            rows.push(field("vision-model", &app.vision_model, tokens, window, cx));
        }
        "custom_http_ocr" => {
            title = "自定义 HTTP OCR 参数";
            rows.push(field(
                "custom-http-url",
                &app.custom_http_url,
                tokens,
                window,
                cx,
            ));
            rows.push(field(
                "custom-http-key",
                &app.custom_http_key,
                tokens,
                window,
                cx,
            ));
            rows.push(field(
                "custom-http-body",
                &app.custom_http_body,
                tokens,
                window,
                cx,
            ));
            rows.push(field(
                "custom-http-path",
                &app.custom_http_path,
                tokens,
                window,
                cx,
            ));
        }
        _ => {
            let pos = app.custom_ocr.iter().position(|entry| entry.key == key)?;
            let entry = &app.custom_ocr[pos];
            let is_http = entry.template == "custom_http_ocr";
            title = if is_http {
                "自定义 HTTP OCR 参数"
            } else {
                "OpenAI 兼容视觉 OCR 参数"
            };
            let id = entry.id.clone();
            let id_click = id.clone();
            let name = entry.name.clone();
            let base = entry.base.clone();
            let api_key = entry.api_key.clone();
            let model = entry.model.clone();
            let body = entry.body.clone();
            let text_path = entry.text_path.clone();
            rows.push(field(
                &format!("ocr-custom-name-{id}"),
                &name,
                tokens,
                window,
                cx,
            ));
            rows.push(field(
                &format!("ocr-custom-base-{id}"),
                &base,
                tokens,
                window,
                cx,
            ));
            rows.push(field(
                &format!("ocr-custom-key-{id}"),
                &api_key,
                tokens,
                window,
                cx,
            ));
            if is_http {
                rows.push(field(
                    &format!("ocr-custom-body-{id}"),
                    &body,
                    tokens,
                    window,
                    cx,
                ));
                rows.push(field(
                    &format!("ocr-custom-path-{id}"),
                    &text_path,
                    tokens,
                    window,
                    cx,
                ));
            } else {
                rows.push(field(
                    &format!("ocr-custom-model-{id}"),
                    &model,
                    tokens,
                    window,
                    cx,
                ));
                rows.push(link_button(
                    "ocr-custom-openai-link",
                    "打开 OpenAI API Keys",
                    "https://platform.openai.com/api-keys",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            let delete_btn = Button::new(SharedString::from(format!("ocr-custom-del-{id}")))
                .text()
                .xs()
                .label("删除此服务".to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_custom_ocr(&id_click, cx);
                }))
                .render(tokens, dark, window, cx);
            delete_row = Some(
                h_flex()
                    .w_full()
                    .justify_end()
                    .child(delete_btn)
                    .into_any_element(),
            );
        }
    }
    if rows.is_empty() {
        return None;
    }
    let test_state_key = format!("ocr:{key}");
    let test_state = app.service_tests.get(&test_state_key).cloned();
    let key_for_test = key.to_string();
    rows.push(render_service_test_footer(
        &format!("ocr-test-btn-{key}"),
        test_state.as_ref(),
        cx.listener(move |this, _, _, cx| {
            this.test_ocr_service(key_for_test.clone(), cx);
        }),
        tokens,
        dark,
        window,
        cx,
    ));
    if let Some(row) = delete_row {
        rows.push(row);
    }
    let card = Card::outlined(tokens, dark)
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.))
        .child(
            div()
                .md3e_type(TypeToken::LabelMedium)
                .text_color(tokens.primary)
                .child(title.to_string()),
        )
        .children(rows)
        .into_any_element();
    Some(card)
}

fn render_ocr_tab(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let entries: Vec<OcrEntry> = app.ocr_entries.clone();
    let count = entries.len();
    let selected_key = app.ocr_selected.clone();
    let now = Instant::now();
    let selected_card = if app.ocr_param_open {
        build_ocr_param_card(app, tokens, dark, &selected_key, window, cx)
    } else {
        None
    };
    let mut param_wrapped: Option<AnyElement> = None;
    if let Some(card) = selected_card {
        let (opacity, y, active) = app.sample_ocr_param_reveal(now);
        if active {
            window.request_animation_frame();
        }
        param_wrapped = Some(
            div()
                .w_full()
                .relative()
                .top(px(y))
                .opacity(opacity)
                .child(card)
                .into_any_element(),
        );
    }

    let mut rows_list = v_flex().w_full().gap(px(2.));
    for (idx, entry) in entries.iter().enumerate() {
        let selected = selected_key == entry.key;
        let label_text = if let Some(ci) = entry.custom_idx {
            app.custom_ocr[ci].name.read(cx).value().to_string()
        } else {
            entry.label.clone()
        };
        let (tl, tr, bl, br) = grouped_radii(idx, count);
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("md3e-ocr-focus-{}", entry.key)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-ocr-hover-{}", entry.key)),
                cx,
                |_, cx| cx.new(|_| RowHoverMotion::new()),
            )
            .read(cx)
            .clone();
        let (hover_alpha, radius_p, hover_active) = hover_state.update(cx, |h, _| h.sample(now));
        if hover_active {
            window.request_animation_frame();
        }

        let bg = tokens.surface_container_low;
        let content = if selected {
            tokens.primary
        } else {
            tokens.on_surface
        };
        let layer_color = if selected {
            tokens.primary
        } else {
            tokens.on_surface
        };
        // 精致桌面单选指示器：16×16；选中 2px primary 圆环 + 内部 8px 实心圆点；
        // 未选中 1.5px outline-variant 圆环。
        let dot = div()
            .size(px(16.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(selected, |el| {
                el.border(px(2.))
                    .border_color(tokens.primary)
                    .child(div().size(px(8.)).rounded_full().bg(tokens.primary))
            })
            .when(!selected, |el| {
                el.border(px(1.5)).border_color(tokens.outline_variant)
            });
        let tl_r = tl + (12.0 - tl) * radius_p;
        let tr_r = tr + (12.0 - tr) * radius_p;
        let bl_r = bl + (12.0 - bl) * radius_p;
        let br_r = br + (12.0 - br) * radius_p;
        let id_click = entry.key.clone();
        let label_click = label_text.clone();
        let mut row = div()
            .id(SharedString::from(format!("ocr-item-{}", entry.key)))
            .relative()
            .w_full()
            .h(px(40.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded_tl(px(tl_r))
            .rounded_tr(px(tr_r))
            .rounded_bl(px(bl_r))
            .rounded_br(px(br_r))
            .bg(bg)
            .text_color(content)
            .cursor_pointer()
            .track_focus(&focus_handle);
        if hover_alpha > 0.0001 {
            row = row.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded_tl(px(tl_r))
                    .rounded_tr(px(tr_r))
                    .rounded_bl(px(bl_r))
                    .rounded_br(px(br_r))
                    .bg(layer_color.opacity(hover_alpha)),
            );
        }
        row = row.child(dot).child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(content)
                .child(label_text.clone()),
        );
        let hover_for_event = hover_state.clone();
        row = row.on_hover(move |hovered, w, cx| {
            let t = Instant::now();
            hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            w.refresh();
        });
        let focus_for_click = focus_handle.clone();
        row = row.on_click(cx.listener(move |this, _, window, cx| {
            window.focus(&focus_for_click, cx);
            if this.ocr_selected != id_click {
                this.ocr_selected = id_click.clone();
                this.ocr_param_open = true;
                this.apply_settings_now(cx);
                this.save_status = format!("OCR 已切换为 {} 并立即生效", label_click);
                this.start_ocr_param_reveal();
                cx.notify();
            } else {
                // 再次点击当前 OCR 服务：收起/展开它下面的参数、链接与测试按钮。
                this.ocr_param_open = !this.ocr_param_open;
                if this.ocr_param_open {
                    this.start_ocr_param_reveal();
                }
                cx.notify();
            }
        }));
        let focus_for_key = focus_handle.clone();
        let id_key = entry.key.clone();
        let label_key = label_text.clone();
        row = row.on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                window.focus(&focus_for_key, cx);
                if this.ocr_selected != id_key {
                    this.ocr_selected = id_key.clone();
                    this.ocr_param_open = true;
                    this.apply_settings_now(cx);
                    this.save_status = format!("OCR 已切换为 {} 并立即生效", label_key);
                    this.start_ocr_param_reveal();
                    cx.notify();
                } else {
                    this.ocr_param_open = !this.ocr_param_open;
                    if this.ocr_param_open {
                        this.start_ocr_param_reveal();
                    }
                    cx.notify();
                }
                cx.stop_propagation();
            }
        }));
        if let Some(ring) = focus_ring::render_animated(
            SharedString::from(format!("ocr-item-{}", entry.key)),
            is_focused,
            ShapeScale::CARD_RADIUS,
            -5.0,
            tokens.secondary,
            window,
            cx,
        ) {
            row = row.child(ring);
        }
        let mut entry_el = v_flex().w_full().gap(px(2.)).child(row);
        if selected {
            if let Some(card) = param_wrapped.take() {
                entry_el = entry_el.child(card);
            }
        }
        rows_list = rows_list.child(entry_el);
    }

    // 底部「添加 OCR 服务」入口：默认新增 OpenAI 兼容视觉 OCR，可添加多个实例。
    let add_hover = window
        .use_keyed_state(SharedString::from("md3e-ocr-add-hover"), cx, |_, cx| {
            cx.new(|_| HoverMotion::new())
        })
        .read(cx)
        .clone();
    let (add_hover_alpha, add_active) = add_hover.update(cx, |h, _| h.layer_alpha(now));
    if add_active {
        window.request_animation_frame();
    }
    let mut add_row = div()
        .id("ocr-add-service")
        .relative()
        .w_full()
        .h(px(36.))
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(ShapeScale::CARD_RADIUS))
        .bg(tokens.surface_container_low)
        .cursor_pointer()
        .child(
            div()
                .w(px(16.))
                .text_center()
                .md3e_type(TypeToken::LabelLarge)
                .text_color(tokens.primary)
                .child("+"),
        )
        .child(
            div()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(tokens.primary)
                .child("添加 OCR 服务"),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_right()
                .truncate()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("OpenAI 兼容视觉"),
        );
    if add_hover_alpha > 0.0001 {
        add_row = add_row.child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .rounded(px(ShapeScale::CARD_RADIUS))
                .bg(tokens.primary.opacity(add_hover_alpha)),
        );
    }
    let add_hover_event = add_hover.clone();
    add_row = add_row
        .on_hover(move |hovered, w, cx| {
            let t = Instant::now();
            add_hover_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            w.refresh();
        })
        .on_click(cx.listener(|this, _, window, cx| this.add_custom_ocr(window, cx)));
    let mut pack_section = v_flex().w_full().gap(px(6.)).pt(px(6.)).child(
        div()
            .md3e_type(TypeToken::LabelMedium)
            .text_color(tokens.on_surface_variant)
            .child("离线 OCR 引擎包"),
    );
    pack_section = pack_section.child(
        div()
            .md3e_type(TypeToken::LabelSmall)
            .text_color(tokens.on_surface_variant)
            .child("按需下载，不占用安装包体积；安装完成后自动校验并切换为当前 OCR。"),
    );
    for spec in ocri_engine::ocr_packs::OCR_PACKS {
        let row = render_ocr_pack_row(app, spec, "card", tokens, dark, window, cx);
        pack_section = pack_section.child(
            div()
                .w_full()
                .px(px(14.))
                .py(px(10.))
                .rounded(px(ShapeScale::CARD_RADIUS))
                .bg(tokens.surface_container_low)
                .child(row),
        );
    }
    v_flex()
        .w_full()
        .gap(px(10.))
        .child(rows_list)
        .child(add_row)
        .child(pack_section)
        .into_any_element()
}

fn build_translate_param_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    entry: &TranslateEntry,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> Option<AnyElement> {
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut delete_row: Option<AnyElement> = None;
    let title;
    if let Some(ci) = entry.custom_idx {
        let custom = &app.custom_translate[ci];
        let id = custom.id.clone();
        let id_click = id.clone();
        let name = custom.name.clone();
        let base = custom.base.clone();
        let api_key = custom.api_key.clone();
        let model = custom.model.clone();
        title = "OpenAI 兼容参数".to_string();
        rows.push(field(
            &format!("tr-custom-name-{id}"),
            &name,
            tokens,
            window,
            cx,
        ));
        rows.push(field(
            &format!("tr-custom-base-{id}"),
            &base,
            tokens,
            window,
            cx,
        ));
        rows.push(field(
            &format!("tr-custom-key-{id}"),
            &api_key,
            tokens,
            window,
            cx,
        ));
        rows.push(field(
            &format!("tr-custom-model-{id}"),
            &model,
            tokens,
            window,
            cx,
        ));
        rows.push(link_button(
            "tr-custom-openai-link",
            "打开 OpenAI API Keys",
            "https://platform.openai.com/api-keys",
            tokens,
            dark,
            window,
            cx,
        ));
        let delete_btn = Button::new(SharedString::from(format!("tr-custom-del-{id}")))
            .text()
            .xs()
            .label("删除此服务".to_string())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remove_custom_translate(&id_click, cx);
            }))
            .render(tokens, dark, window, cx);
        delete_row = Some(
            h_flex()
                .w_full()
                .justify_end()
                .child(delete_btn)
                .into_any_element(),
        );
    } else {
        match entry.key.as_str() {
            "google" => {
                title = "谷歌翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "google2" => {
                title = "谷歌翻译 2 参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 新版网页 RPC 接口（batchexecute / MkEWBc），无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "bing" => {
                title = "微软翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "lingva" => {
                title = "Lingva / 备用翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 备用翻译服务，无需配置；可点击下方按钮测试备用节点当前是否可用。")
                        .into_any_element(),
                );
            }
            "ecdict" => {
                title = "ECDICT 英汉词典参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 英汉词典与备用翻译：优先查询有道词典，查不到时自动回退 Google / 微软翻译；无需配置。")
                        .into_any_element(),
                );
            }
            "google_cloud" => {
                title = "Google Cloud 翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("Google 官方 Cloud Translation API（v2），需要填写 Google Cloud API Key；每月有一定免费翻译额度，超出按量计费。")
                        .into_any_element(),
                );
                rows.push(field(
                    "google-cloud-key",
                    &app.google_cloud_key,
                    tokens,
                    window,
                    cx,
                ));
                rows.push(link_button(
                    "google-cloud-link",
                    "打开 Google Cloud Translation 控制台",
                    "https://console.cloud.google.com/apis/library/translate.googleapis.com",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            "volcengine" => {
                title = "火山翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "tencent" => {
                title = "腾讯翻译君参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "transmart" => {
                title = "腾讯交互翻译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "caiyun" => {
                title = "彩云小译参数".to_string();
                rows.push(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("免 Key 免费翻译服务，无需配置；点击下方按钮会发送测试词验证当前网络是否能正常返回翻译。")
                        .into_any_element(),
                );
            }
            "chatglm" => {
                title = "智谱 AI 参数".to_string();
                rows.push(field("chatglm-key", &app.chatglm_key, tokens, window, cx));
                rows.push(field(
                    "chatglm-model",
                    &app.chatglm_model,
                    tokens,
                    window,
                    cx,
                ));
                rows.push(link_button(
                    "chatglm-link",
                    "打开智谱 AI 开放平台",
                    "https://open.bigmodel.cn/",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            "geminipro" => {
                title = "Gemini 参数".to_string();
                rows.push(field("gemini-key", &app.gemini_key, tokens, window, cx));
                rows.push(field("gemini-model", &app.gemini_model, tokens, window, cx));
                rows.push(link_button(
                    "gemini-link",
                    "打开 Google AI Studio 获取 Gemini Key",
                    "https://aistudio.google.com/app/apikey",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            "openai" => {
                title = "OpenAI 兼容参数".to_string();
                rows.push(field("openai-base", &app.openai_base, tokens, window, cx));
                rows.push(field("openai-key", &app.openai_key, tokens, window, cx));
                rows.push(field("openai-model", &app.openai_model, tokens, window, cx));
                rows.push(link_button(
                    "openai-link",
                    "打开 OpenAI API Keys",
                    "https://platform.openai.com/api-keys",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            "deepl" => {
                title = "DeepL 参数".to_string();
                rows.push(field("deepl-key", &app.deepl_key, tokens, window, cx));
                rows.push(link_button(
                    "deepl-link",
                    "打开 DeepL API Free（50 万字符/月）",
                    "https://www.deepl.com/pro-api",
                    tokens,
                    dark,
                    window,
                    cx,
                ));
            }
            _ => return None,
        }
    }
    if rows.is_empty() {
        return None;
    }
    let test_state_key = format!("tr:{}", entry.key);
    let test_state = app.service_tests.get(&test_state_key).cloned();
    let key_for_test = entry.key.clone();
    rows.push(render_service_test_footer(
        &format!("tr-test-btn-{}", entry.key),
        test_state.as_ref(),
        cx.listener(move |this, _, _, cx| {
            this.test_translate_service(key_for_test.clone(), cx);
        }),
        tokens,
        dark,
        window,
        cx,
    ));
    if let Some(row) = delete_row {
        rows.push(row);
    }
    let card = Card::outlined(tokens, dark)
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.))
        .child(
            div()
                .md3e_type(TypeToken::LabelMedium)
                .text_color(tokens.primary)
                .child(title),
        )
        .children(rows)
        .into_any_element();
    Some(card)
}

fn render_translate_tab(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let entries: Vec<TranslateEntry> = app.tr_entries.clone();
    let count = entries.len();
    let now = Instant::now();
    let toggles_snapshot = app.tr_toggles.clone();
    let enabled_for = |idx: usize| -> bool {
        toggles_snapshot
            .get(idx)
            .map(|(_, on)| *on)
            .unwrap_or(false)
    };

    let mut param_frames: HashMap<String, (f32, f32)> = HashMap::new();
    let mut any_param_active = false;
    for entry in entries.iter() {
        if app.tr_param_open.contains(&entry.key) {
            if let Some((opacity, y, active)) = app.sample_param_reveal(&entry.key, now) {
                param_frames.insert(entry.key.clone(), (opacity, y));
                any_param_active |= active;
            }
        }
    }
    if any_param_active {
        window.request_animation_frame();
    }

    let mut rows_list = v_flex().w_full().gap(px(2.));
    for (idx, entry) in entries.iter().enumerate() {
        let key = entry.key.clone();
        let on = enabled_for(idx);
        let label_text = if let Some(ci) = entry.custom_idx {
            app.custom_translate[ci].name.read(cx).value().to_string()
        } else {
            entry.label.clone()
        };
        let label_for_click = label_text.clone();
        let key_for_click = key.clone();
        let (tl, tr, bl, br) = grouped_radii(idx, count);
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-tr-hover-{}", key)),
                cx,
                |_, cx| cx.new(|_| RowHoverMotion::new()),
            )
            .read(cx)
            .clone();
        let (hover_alpha, radius_p, hover_active) = hover_state.update(cx, |h, _| h.sample(now));
        if hover_active {
            window.request_animation_frame();
        }
        let switch_id = SharedString::from(format!("tr-switch-{key}"));
        let switch_pressed = app.pressed_switch.as_deref() == Some(switch_id.as_ref());
        let pressed_id = switch_id.to_string();
        let switch = Switch::new(switch_id, on)
            .pressed(switch_pressed)
            .on_mouse_down(cx.listener(move |this, _, _, cx| {
                this.pressed_switch = Some(pressed_id.clone());
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some((_, v)) = this.tr_toggles.get_mut(idx) {
                    *v = !*v;
                }
                let enabled_now = this.tr_toggles.get(idx).map(|(_, v)| *v).unwrap_or(false);
                this.apply_settings_now(cx);
                // 开启时自动展开带参数的配置；关闭开关时收回配置，和 OCR 再次点击收起保持同一套观感。
                if enabled_now && translate_has_params(&this.tr_entries[idx]) {
                    this.tr_param_open.insert(key_for_click.clone());
                    this.start_param_reveal(&key_for_click);
                } else if !enabled_now {
                    this.tr_param_open.remove(&key_for_click);
                    this.stop_param_reveal(&key_for_click);
                }
                this.save_status = format!(
                    "{}已{}并立即生效",
                    label_for_click,
                    if enabled_now { "启用" } else { "停用" }
                );
                cx.notify();
            }))
            .render(tokens, window, cx);
        let tl_r = tl + (12.0 - tl) * radius_p;
        let tr_r = tr + (12.0 - tr) * radius_p;
        let bl_r = bl + (12.0 - bl) * radius_p;
        let br_r = br + (12.0 - br) * radius_p;
        let mut row = h_flex()
            .id(SharedString::from(format!("tr-row-{key}")))
            .relative()
            .w_full()
            .h(px(40.))
            .px(px(14.))
            .items_center()
            .justify_between()
            .gap(px(8.))
            .rounded_tl(px(tl_r))
            .rounded_tr(px(tr_r))
            .rounded_bl(px(bl_r))
            .rounded_br(px(br_r))
            .bg(tokens.surface_container_low);
        if hover_alpha > 0.0001 {
            row = row.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded_tl(px(tl_r))
                    .rounded_tr(px(tr_r))
                    .rounded_bl(px(bl_r))
                    .rounded_br(px(br_r))
                    .bg(tokens.on_surface.opacity(hover_alpha)),
            );
        }
        let key_for_toggle = key.clone();
        let label_area = div()
            .id(SharedString::from(format!("tr-label-{key}")))
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                // 点击服务名称：展开/收起它下面的参数、链接与测试按钮，不改变启用开关。
                if this.tr_param_open.contains(&key_for_toggle) {
                    this.tr_param_open.remove(&key_for_toggle);
                    this.stop_param_reveal(&key_for_toggle);
                } else {
                    this.tr_param_open.insert(key_for_toggle.clone());
                    this.start_param_reveal(&key_for_toggle);
                }
                cx.notify();
            }))
            .child(
                div()
                    .truncate()
                    .md3e_type(TypeToken::TitleSmall)
                    .text_color(tokens.on_surface)
                    .child(label_text.clone()),
            );
        let hover_for_event = hover_state.clone();
        row = row
            .child(label_area)
            .child(switch)
            .on_hover(move |hovered, w, cx| {
                let t = Instant::now();
                hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
                w.refresh();
            });
        let mut entry_el = v_flex().w_full().gap(px(2.)).child(row);
        if app.tr_param_open.contains(&key) {
            if let Some(card) = build_translate_param_card(app, tokens, dark, entry, window, cx) {
                let card = if let Some((opacity, y)) = param_frames.get(&key).copied() {
                    div()
                        .w_full()
                        .relative()
                        .top(px(y))
                        .opacity(opacity)
                        .child(card)
                        .into_any_element()
                } else {
                    card
                };
                entry_el = entry_el.child(card);
            }
        }
        rows_list = rows_list.child(entry_el);
    }

    // 底部「添加翻译服务」入口：默认 OpenAI 兼容，可添加多个自定义实例。
    let add_hover = window
        .use_keyed_state(SharedString::from("md3e-tr-add-hover"), cx, |_, cx| {
            cx.new(|_| HoverMotion::new())
        })
        .read(cx)
        .clone();
    let (add_hover_alpha, add_active) = add_hover.update(cx, |h, _| h.layer_alpha(now));
    if add_active {
        window.request_animation_frame();
    }
    let mut add_row = div()
        .id("tr-add-service")
        .relative()
        .w_full()
        .h(px(36.))
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(ShapeScale::CARD_RADIUS))
        .bg(tokens.surface_container_low)
        .cursor_pointer()
        .child(
            div()
                .w(px(16.))
                .text_center()
                .md3e_type(TypeToken::LabelLarge)
                .text_color(tokens.primary)
                .child("+"),
        )
        .child(
            div()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(tokens.primary)
                .child("添加翻译服务"),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_right()
                .truncate()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("OpenAI 兼容"),
        );
    if add_hover_alpha > 0.0001 {
        add_row = add_row.child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .rounded(px(ShapeScale::CARD_RADIUS))
                .bg(tokens.primary.opacity(add_hover_alpha)),
        );
    }
    let add_hover_event = add_hover.clone();
    add_row = add_row
        .on_hover(move |hovered, w, cx| {
            let t = Instant::now();
            add_hover_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            w.refresh();
        })
        .on_click(cx.listener(|this, _, window, cx| this.add_custom_translate(window, cx)));
    v_flex()
        .w_full()
        .gap(px(10.))
        .child(rows_list)
        .child(add_row)
        .into_any_element()
}

fn render_donate_modal(
    app: &TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let close_btn = Button::new("donate-close")
        .text()
        .xs()
        .height(24.0)
        .label("关闭")
        .on_click(cx.listener(|this, _, _, cx| this.close_donate(cx)))
        .render(tokens, dark, window, cx);
    let tab = app.donate_tab.min(1);
    let switcher = ConnectedButtonGroup::new("donate-switch", 32.0)
        .label_item("donate-tab-alipay", "支付宝", None, tab == 0)
        .label_item("donate-tab-wechat", "微信支付", None, tab == 1)
        .on_select({
            let listener = cx.listener(|this, idx: &usize, _, cx| {
                this.donate_tab = (*idx).min(1);
                cx.notify();
            });
            move |idx, window, cx| listener(&idx, window, cx)
        })
        .render(tokens, window, cx);
    let (src, label) = if tab == 0 {
        ("ocri/donate/alipay.png", "支付宝")
    } else {
        ("ocri/donate/wechat.png", "微信支付")
    };
    let card = v_flex()
        .w(relative(0.82))
        .max_w(px(320.))
        .gap(px(8.))
        .p(px(14.))
        .rounded(px(16.))
        .bg(tokens.surface_container_high)
        .border(px(1.))
        .border_color(tokens.outline_variant)
        .shadow(tokens.menu_shadow(dark))
        .occlude()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .md3e_type(TypeToken::TitleMedium)
                        .text_color(tokens.on_surface)
                        .child("赞赏支持"),
                )
                .child(close_btn),
        )
        .child(
            div()
                .w_full()
                .text_center()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("如果 Ocri 对你有帮助，欢迎扫码赞赏支持。"),
        )
        .child(switcher)
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .w(px(220.))
                        .h(px(220.))
                        .rounded(px(14.))
                        .overflow_hidden()
                        .bg(tokens.surface_container_lowest)
                        .border(px(1.))
                        .border_color(tokens.outline_variant)
                        .child(img(src).w_full().h_full().object_fit(ObjectFit::Contain)),
                )
                .child(
                    div()
                        .md3e_type(TypeToken::LabelMedium)
                        .text_color(tokens.on_surface)
                        .child(label),
                ),
        )
        .child(
            div()
                .w_full()
                .text_center()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("感谢你的支持"),
        );
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(tokens.scrim.opacity(0.45))
        .occlude()
        .child(card)
        .into_any_element()
}

fn about_link_row(
    id: &str,
    title: &str,
    desc: &str,
    button_label: &str,
    url: &'static str,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let button = Button::new(SharedString::from(id.to_string()))
        .tonal()
        .xs()
        .label(button_label.to_string())
        .on_click(move |_, _, cx| cx.open_url(url))
        .render(tokens, dark, window, cx);
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .py(px(6.))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child(desc.to_string()),
                ),
        )
        .child(button)
        .into_any_element()
}

fn render_about_card(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let version = env!("CARGO_PKG_VERSION");
    let open = app.about_open;
    let state = app.update_check.clone();
    let checking = matches!(state, UpdateCheckState::Checking);

    let chevron = Icon::new(if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    })
    .size(px(16.))
    .text_color(tokens.on_surface_variant);

    let header = h_flex()
        .id("about-card-header")
        .w_full()
        .h(px(40.))
        .items_center()
        .justify_between()
        .gap(px(8.))
        .cursor_pointer()
        .on_click(cx.listener(|this, _, _, cx| {
            this.about_open = !this.about_open;
            if this.about_open && matches!(this.update_check, UpdateCheckState::Idle) {
                this.check_for_updates(cx);
            }
            cx.notify();
        }))
        .child(
            div()
                .md3e_type(TypeToken::TitleSmall)
                .text_color(tokens.on_surface)
                .child("关于"),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child(format!("v{}", version)),
                )
                .child(chevron),
        );

    let mut card = Card::outlined(tokens, dark)
        .px(px(14.))
        .pt(px(2.))
        .pb(px(10.))
        .gap(px(6.))
        .child(header);

    if !open {
        return card.into_any_element();
    }

    let check_button = Button::new("update-check")
        .tonal()
        .xs()
        .label(if checking {
            "检查中…"
        } else {
            "检查更新"
        })
        .disabled(checking)
        .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(cx)))
        .render(tokens, dark, window, cx);

    let status_block: AnyElement = match &state {
        UpdateCheckState::Idle => div()
            .w_full()
            .md3e_type(TypeToken::LabelSmall)
            .text_color(tokens.on_surface_variant)
            .child("点击「检查更新」查看 GitHub 上是否有新的正式版。")
            .into_any_element(),
        UpdateCheckState::Checking => div()
            .w_full()
            .md3e_type(TypeToken::LabelSmall)
            .text_color(tokens.on_surface_variant)
            .child("正在从 GitHub 获取最新正式版信息…")
            .into_any_element(),
        UpdateCheckState::UpToDate { version: latest } => div()
            .w_full()
            .md3e_type(TypeToken::LabelMedium)
            .text_color(tokens.primary)
            .child(format!("已是最新版本（v{}，远端 v{}）", version, latest))
            .into_any_element(),
        UpdateCheckState::Failed(msg) => div()
            .w_full()
            .md3e_type(TypeToken::LabelSmall)
            .text_color(tokens.error)
            .child(format!("检查失败：{}", msg))
            .into_any_element(),
        UpdateCheckState::Available(info) => {
            let release_url = info.html_url.clone();
            let open_btn = Button::new("update-open-release")
                .filled()
                .xs()
                .label("打开 Release 页面")
                .on_click(move |_, _, cx| cx.open_url(&release_url))
                .render(tokens, dark, window, cx);
            let date_text = if info.published_at.is_empty() {
                String::new()
            } else {
                format!("发布于 {}", info.published_at)
            };
            v_flex()
                .w_full()
                .gap(px(6.))
                .p(px(10.))
                .rounded(px(10.))
                .bg(tokens.surface_container_low)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .md3e_type(TypeToken::TitleSmall)
                                .text_color(tokens.primary)
                                .child(format!("发现新版本 v{}", info.version)),
                        )
                        .when(!date_text.is_empty(), |row| {
                            row.child(
                                div()
                                    .md3e_type(TypeToken::LabelSmall)
                                    .text_color(tokens.on_surface_variant)
                                    .child(date_text.clone()),
                            )
                        }),
                )
                .child(
                    div()
                        .w_full()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface_variant)
                        .child("更新说明"),
                )
                .child(
                    div()
                        .id("update-notes-scroll")
                        .w_full()
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.on_surface)
                        .child(info.notes.clone()),
                )
                .child(h_flex().w_full().justify_end().gap(px(6.)).child(open_btn))
                .into_any_element()
        }
    };

    card = card
        .child(
            div()
                .w_full()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("Ocri · 截图 OCR 与翻译 · 纯原生 Rust + GPUI 桌面工具"),
        )
        .child(div().w_full().h(px(1.)).bg(tokens.outline_variant))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .pt(px(2.))
                .child(
                    div()
                        .md3e_type(TypeToken::TitleSmall)
                        .text_color(tokens.on_surface)
                        .child("检查更新"),
                )
                .child(check_button),
        )
        .child(
            div()
                .w_full()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child("通过 GitHub Release 检查最新正式版；检查到新版本后可前往 Release 页面下载安装。"),
        )
        .child(status_block)
        .child(div().w_full().h(px(1.)).bg(tokens.outline_variant))
        .child(about_link_row(
            "about-link-repo",
            "GitHub 仓库",
            "fantasy467/ocri",
            "打开仓库",
            REPO_URL,
            tokens,
            dark,
            window,
            cx,
        ))
        .child(about_link_row(
            "about-link-releases",
            "Release 页面",
            "查看所有版本和安装包",
            "打开 Releases",
            RELEASES_URL,
            tokens,
            dark,
            window,
            cx,
        ))
        .child(about_link_row(
            "about-link-issues",
            "问题反馈",
            "提交 Issue 或功能建议",
            "打开 Issues",
            ISSUES_URL,
            tokens,
            dark,
            window,
            cx,
        ))
        .child(about_link_row(
            "about-link-license",
            "开源许可",
            "GPL-3.0-only",
            "查看许可证",
            LICENSE_URL,
            tokens,
            dark,
            window,
            cx,
        ))
        .child(about_link_row(
            "about-link-attribution",
            "第三方组件说明",
            "致谢与开源组件清单",
            "查看致谢",
            ATTRIBUTION_URL,
            tokens,
            dark,
            window,
            cx,
        ));
    card.into_any_element()
}

pub(crate) fn render(
    app: &mut TranslateApp,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let dark = app.dark;
    let tokens = ColorTokens::for_palette(&app.palette, dark);
    let now = Instant::now();
    let (tab_opacity, tab_y, tab_active) = app.sample_tab_transition(now);
    if tab_active {
        window.request_animation_frame();
    }

    let back_button = Button::new("settings-back")
        .icon_button()
        .icon(IconName::ArrowLeft)
        .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx)))
        .render(&tokens, dark, window, cx);
    let save_status = app.save_status.clone();
    let topbar = h_flex()
        .w_full()
        .h(px(40.))
        .px(px(12.))
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(Spacing::XS))
                .child(back_button)
                .child(
                    div()
                        .md3e_type(TypeToken::TitleMedium)
                        .text_color(tokens.on_surface)
                        .child("设置"),
                ),
        )
        .child(
            h_flex().flex_1().min_w(px(0.)).justify_end().child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .md3e_type(TypeToken::LabelSmall)
                    .text_color(tokens.on_surface_variant)
                    .when(!save_status.is_empty(), |el| el.child(save_status)),
            ),
        )
        .into_any_element();

    let tab_listener = cx.listener(|this, idx: &usize, _window, cx| {
        let was_recording = this.recording_hotkey;
        this.cancel_hotkey_recording();
        if was_recording {
            this.save_status = "已取消录制".to_string();
        }
        if this.settings_tab != *idx {
            this.settings_tab = *idx;
            this.start_tab_transition();
        }
        cx.notify();
    });
    let tabs = Tabs::new(
        "settings-tabs",
        ["翻译服务", "OCR 识别", "设置"],
        app.settings_tab.min(2),
    )
    .on_select(move |idx, window, cx| tab_listener(&idx, window, cx))
    .render(&tokens, window, cx);

    let tab_content: AnyElement = match app.settings_tab {
        0 => render_translate_tab(app, &tokens, dark, window, cx),
        1 => render_ocr_tab(app, &tokens, dark, window, cx),
        2 => render_general_tab(app, &tokens, dark, window, cx),
        _ => render_translate_tab(app, &tokens, dark, window, cx),
    };

    // Tabs 内容切换：淡入 + y 8px -> 0px（持久化 spring）。
    let animated_tab_content = div()
        .w_full()
        .relative()
        .top(px(tab_y))
        .opacity(tab_opacity)
        .child(tab_content)
        .into_any_element();
    let content = v_flex()
        .id("settings-scroll")
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .overflow_y_scroll()
        .p(px(12.))
        .child(animated_tab_content);

    let donate_button = Button::new("settings-donate")
        .text()
        .xs()
        .height(24.0)
        .label("赞赏")
        .on_click(cx.listener(|this, _, _, cx| this.open_donate(cx)))
        .render(&tokens, dark, window, cx);
    let version_footer = h_flex()
        .w_full()
        .flex_none()
        .h(px(34.))
        .items_center()
        .justify_center()
        .gap(px(10.))
        .pb(px(4.))
        .child(
            div()
                .md3e_type(TypeToken::LabelSmall)
                .text_color(tokens.on_surface_variant)
                .child(format!("当前版本：v{}", env!("CARGO_PKG_VERSION"))),
        )
        .child(donate_button);

    let mut root = v_flex()
        .relative()
        .size_full()
        .bg(tokens.surface)
        .text_color(tokens.on_surface)
        .font_weight(FontWeight(crate::fonts::base_font_weight()))
        .pt(px(8.))
        .child(topbar)
        .child(tabs)
        .child(content)
        .child(version_footer)
        .track_focus(&app.focus_handle)
        .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, cx| {
            if input_mode::note_mouse_down() {
                cx.notify();
            }
            let _ = this;
        }))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if input_mode::note_key_down(event) {
                cx.notify();
            }
            if !this.recording_hotkey && event.keystroke.key.as_str() == "tab" {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
        }))
        .capture_any_mouse_up(cx.listener(|this, _: &MouseUpEvent, _, cx| {
            if this.pressed_switch.take().is_some() {
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if this.donate_open {
                if event.keystroke.key.as_str() == "escape" {
                    this.close_donate(cx);
                }
                cx.stop_propagation();
                return;
            }
            if !this.recording_hotkey {
                let _ = window;
                return;
            }
            match crate::hotkey_from_key_event(event) {
                HotkeyCapture::Ignore => {}
                HotkeyCapture::Cancel => {
                    this.cancel_hotkey_recording();
                    this.save_status = "已取消录制".to_string();
                    cx.notify();
                }
                HotkeyCapture::Set(spec) => {
                    let slot = this.hotkey_target;
                    this.recording_hotkey = false;
                    match slot {
                        HotkeySlot::Ocr => this.hotkey_text = spec.clone(),
                        HotkeySlot::Screenshot => this.screenshot_hotkey_text = spec.clone(),
                        HotkeySlot::Pin => this.pin_hotkey_text = spec.clone(),
                        HotkeySlot::SelectionTranslate => {
                            this.selection_translate_hotkey_text = spec.clone()
                        }
                        HotkeySlot::InputTranslate => {
                            this.input_translate_hotkey_text = spec.clone()
                        }
                    }
                    this.apply_settings_now(cx);
                    let (key, default) = match slot {
                        HotkeySlot::Ocr => ("ocr_hotkey", ocri_engine::DEFAULT_HOTKEY),
                        HotkeySlot::Screenshot => {
                            ("screenshot_hotkey", ocri_engine::DEFAULT_SCREENSHOT_HOTKEY)
                        }
                        HotkeySlot::Pin => ("pin_hotkey", ocri_engine::DEFAULT_PIN_HOTKEY),
                        HotkeySlot::SelectionTranslate => (
                            "selection_translate_hotkey",
                            ocri_engine::DEFAULT_SELECTION_TRANSLATE_HOTKEY,
                        ),
                        HotkeySlot::InputTranslate => (
                            "input_translate_hotkey",
                            ocri_engine::DEFAULT_INPUT_TRANSLATE_HOTKEY,
                        ),
                    };
                    if this.config.string(key, default) == spec {
                        this.save_status = format!("快捷键已切换为 {} 并立即生效", spec);
                    }
                    cx.notify();
                }
            }
        }));
    if app.donate_open {
        root = root.child(render_donate_modal(app, &tokens, dark, window, cx));
    }
    root.into_any_element()
}
