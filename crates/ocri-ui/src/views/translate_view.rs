//! Main translate panel: top bar, input card, language selects, parallel result cards.

use crate::components::button::Button;
use crate::components::card::Card;
use crate::components::lang_select::{render_lang_menu, LangTrigger};
use crate::components::loading_indicator::LoadingIndicator;
use crate::theme::input_mode;
use crate::theme::tokens::{ColorTokens, Spacing, StyledTypeExt, TypeToken};
use crate::{lang_label, CardStatus, LangMenuSide, ResultCard, TranslateApp, LANGUAGES};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use ocri_core::TranslateData;
use std::time::Instant;

#[derive(Clone)]
pub(crate) struct CardDrag {
    pub key: String,
    pub label: String,
}

struct CardDragPreview {
    label: SharedString,
    position: Point<Pixels>,
    tokens: ColorTokens,
    dark: bool,
}

impl Render for CardDragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let width = px(280.);
        div()
            .pl(self.position.x - px(140.))
            .pt(self.position.y - px(20.))
            .child(
                h_flex()
                    .w(width)
                    .h(px(40.))
                    .px(px(12.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(12.))
                    .bg(self.tokens.surface_container_high)
                    .border(px(1.))
                    .border_color(self.tokens.outline_variant)
                    .shadow(self.tokens.menu_shadow(self.dark))
                    .child(
                        Icon::new(IconName::GripVertical)
                            .with_size(px(16.))
                            .text_color(self.tokens.on_surface_variant),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .md3e_type(TypeToken::LabelLarge)
                            .text_color(self.tokens.on_surface)
                            .child(self.label.clone()),
                    ),
            )
    }
}

fn top_status_text(app: &TranslateApp) -> Option<String> {
    if app.ocr_busy {
        return Some("正在识别…".to_string());
    }
    let s = app.status_line.as_str();
    if s.contains("失败") || s.contains("未生效") || s.contains("取消") {
        return Some(s.to_string());
    }
    None
}

fn copy_stack(tokens: &ColorTokens, copy_opacity: f32, check_opacity: f32) -> AnyElement {
    div()
        .relative()
        .w(px(16.))
        .h(px(16.))
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(copy_opacity.clamp(0.0, 1.0))
                .child(
                    Icon::new(IconName::Copy)
                        .with_size(px(16.))
                        .text_color(tokens.on_surface_variant),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(check_opacity.clamp(0.0, 1.0))
                .child(
                    Icon::new(IconName::Check)
                        .with_size(px(16.))
                        .text_color(tokens.primary),
                ),
        )
        .into_any_element()
}

fn render_header(
    app: &mut TranslateApp,
    tokens: &ColorTokens,
    dark: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let top_status = top_status_text(app);
    let pinned = app.pinned;
    let is_error = top_status
        .as_deref()
        .map(|s| s.contains("失败") || s.contains("未生效"))
        .unwrap_or(false);

    let ocr_button = Button::new("ocr-run")
        .primary_tonal()
        .xs()
        .height(30.0)
        .icon(IconName::ScanText)
        .icon_size(16.0)
        .label("OCR 识屏")
        .on_click(cx.listener(|this, _, _, cx| this.start_ocr_capture(cx)))
        .render(tokens, dark, window, cx);

    let mut left = h_flex()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden()
        .items_center()
        .gap(px(Spacing::SM))
        .child(ocr_button);
    if let Some(status) = top_status {
        left = left.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .md3e_type(TypeToken::BodySmall)
                .text_color(if is_error {
                    tokens.error
                } else {
                    tokens.on_surface_variant
                })
                .child(status),
        );
    }

    let pin_button = Button::new("pin")
        .icon_button()
        .icon(IconName::Pin)
        .selected(pinned)
        .on_click(cx.listener(|this, _, window, cx| {
            this.pinned = !this.pinned;
            crate::set_topmost(window, this.pinned);
            this.config
                .set("translate_always_on_top", serde_json::json!(this.pinned));
            cx.notify();
        }))
        .render(tokens, dark, window, cx);
    let settings_button = Button::new("settings")
        .icon_button()
        .icon(IconName::Settings)
        .on_click(cx.listener(|this, _, _, cx| {
            this.show_settings = true;
            this.settings_tab = 0;
            this.request_close_lang_menu();
            this.save_status.clear();
            cx.notify();
        }))
        .render(tokens, dark, window, cx);

    h_flex()
        .w_full()
        .h(px(40.))
        .items_center()
        .justify_between()
        .child(left)
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(Spacing::XXS))
                .child(pin_button)
                .child(settings_button),
        )
        .into_any_element()
}

fn render_dictionary(
    pronunciations: &[ocri_core::model::Pronunciation],
    explanations: &[ocri_core::model::Explanation],
    sentence: &[ocri_core::model::Sentence],
    tokens: &ColorTokens,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(p) = pronunciations.first() {
        if !p.symbol.is_empty() {
            children.push(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child(format!("/{}/", p.symbol))
                    .into_any_element(),
            );
        }
    }
    for e in explanations {
        let text = e.explains.join("；");
        children.push(
            h_flex()
                .w_full()
                .min_w(px(0.))
                .items_start()
                .gap(px(6.))
                .child(
                    div()
                        .flex_none()
                        .md3e_type(TypeToken::LabelSmall)
                        .text_color(tokens.primary)
                        .min_w(px(28.))
                        .child(e.trait_name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .md3e_type(TypeToken::BodyMedium)
                        .text_color(tokens.on_surface)
                        .child(text),
                )
                .into_any_element(),
        );
    }
    for s in sentence {
        if !s.source.is_empty() {
            children.push(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child(s.source.clone())
                    .into_any_element(),
            );
        }
    }
    if children.is_empty() {
        children.push(
            div()
                .md3e_type(TypeToken::BodyMedium)
                .text_color(tokens.on_surface_variant)
                .child("（词典模式暂无内容）")
                .into_any_element(),
        );
    }
    v_flex()
        .w_full()
        .gap(px(4.))
        .children(children)
        .into_any_element()
}

fn render_result_card(
    index: usize,
    card: &mut ResultCard,
    tokens: &ColorTokens,
    dark: bool,
    feedback_here: Option<(f32, f32)>,
    speaking: bool,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let display = card.display.clone();
    let status_badge: Option<String> = match &card.status {
        CardStatus::Done(_) => Some(match card.elapsed_ms {
            Some(ms) => format!("{:.1}s", ms as f64 / 1000.0),
            None => "完成".to_string(),
        }),
        CardStatus::Error(_) => Some("失败".to_string()),
        _ => None,
    };
    let copy_text: Option<String> = match &card.status {
        CardStatus::Done(data) => Some(crate::card_text(data)),
        _ => None,
    };
    let copy_enabled = copy_text.is_some();
    let display_for_copy = display.clone();

    let instance_key = card.instance_key.clone();
    let speak_text = copy_text.clone();
    let mut copy_button = Button::new(SharedString::from(format!("copy-result-{index}")))
        .small_icon_button()
        .disabled(!copy_enabled)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(text) = copy_text.clone() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                this.status_line = format!("已复制 {} 译文", display_for_copy);
                this.start_copy_feedback(instance_key.clone(), cx);
                cx.notify();
            }
        }));
    copy_button = if let Some((copy_op, check_op)) = feedback_here {
        copy_button.content(copy_stack(tokens, copy_op, check_op))
    } else {
        copy_button.icon(IconName::Copy)
    };
    let copy_button = copy_button.render(tokens, dark, window, cx);

    let speak_key = card.instance_key.clone();
    let speak_display = display.clone();
    let speak_enabled = copy_enabled;
    let speak_button = Button::new(SharedString::from(format!("speak-result-{index}")))
        .small_icon_button()
        .selected(speaking)
        .icon(if speaking {
            IconName::CircleStop
        } else {
            IconName::Volume2
        })
        .disabled(!speak_enabled)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(text) = speak_text.clone() {
                this.toggle_tts(speak_key.clone(), text, speak_display.clone(), cx);
            }
        }))
        .render(tokens, dark, window, cx);

    // 按住左侧抓手拖动卡片，松开到另一张卡片上即可把当前卡片移到目标位置。
    let drag_info = CardDrag {
        key: card.instance_key.clone(),
        label: display.clone(),
    };
    let preview_tokens = *tokens;
    let drag_handle = div()
        .id(SharedString::from(format!(
            "drag-handle-{}",
            card.instance_key
        )))
        .flex_none()
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_grab()
        .child(
            Icon::new(IconName::GripVertical)
                .with_size(px(16.))
                .text_color(tokens.on_surface_variant),
        )
        .on_drag(drag_info, move |info: &CardDrag, position, _window, cx| {
            let label: SharedString = info.label.clone().into();
            cx.new(|_| CardDragPreview {
                label,
                position,
                tokens: preview_tokens,
                dark,
            })
        });

    let header = h_flex()
        .w_full()
        .h(px(24.))
        .items_center()
        .justify_between()
        .gap(px(Spacing::SM))
        .child(
            h_flex()
                .flex_1()
                .min_w(px(0.))
                .items_center()
                .gap(px(4.))
                .child(drag_handle)
                .child(
                    div()
                        .md3e_type(TypeToken::LabelLarge)
                        .text_color(tokens.on_surface)
                        .child(display.clone()),
                )
                .when_some(status_badge, |el, badge| {
                    el.child(
                        div()
                            .md3e_type(TypeToken::LabelSmall)
                            .text_color(tokens.on_surface_variant)
                            .child(badge),
                    )
                }),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(2.))
                .child(speak_button)
                .child(copy_button),
        );

    let loading = matches!(card.status, CardStatus::Loading);
    let now = Instant::now();
    let reveal_frame = if let Some(reveal) = card.reveal.as_mut() {
        let (opacity, y, active) = reveal.sample(now);
        if active {
            window.request_animation_frame();
        }
        if !active && opacity >= 0.999 && y.abs() < 0.05 {
            card.reveal = None;
        }
        Some((opacity, y))
    } else {
        None
    };
    let mut body: AnyElement = match &card.status {
        CardStatus::Idle => div()
            .md3e_type(TypeToken::BodySmall)
            .text_color(tokens.on_surface_variant)
            .child("输入文字后自动翻译…")
            .into_any_element(),
        CardStatus::Loading => h_flex()
            .h(px(24.))
            .items_center()
            .child(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child("翻译中…"),
            )
            .into_any_element(),
        CardStatus::Done(data) => match data {
            TranslateData::Text(text) => div()
                .w_full()
                .min_w(px(0.))
                .md3e_type(TypeToken::BodyMedium)
                .text_color(tokens.on_surface)
                .child(text.clone())
                .into_any_element(),
            TranslateData::Dictionary {
                pronunciations,
                explanations,
                sentence,
                ..
            } => render_dictionary(pronunciations, explanations, sentence, tokens),
        },
        CardStatus::Error(message) => div()
            .w_full()
            .rounded(px(8.))
            .bg(tokens.error_container)
            .px(px(10.))
            .py(px(6.))
            .md3e_type(TypeToken::BodySmall)
            .text_color(tokens.on_error_container)
            .child(message.clone())
            .into_any_element(),
    };

    if let Some((opacity, y)) = reveal_frame {
        // Loading -> Done：内容淡入 + y 6px -> 0（持久化弹簧逐帧采样）。
        body = div()
            .w_full()
            .min_w(px(0.))
            .relative()
            .top(px(y))
            .opacity(opacity.clamp(0.0, 1.0))
            .child(body)
            .into_any_element();
    }

    let mut card_el = Card::outlined(tokens, dark)
        .relative()
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.));
    if loading {
        card_el = card_el.child(
            LoadingIndicator::linear(SharedString::from(format!("result-{index}")), *tokens)
                .render(),
        );
    }
    card_el.child(header).child(body).into_any_element()
}

pub(crate) fn render(
    app: &mut TranslateApp,
    window: &mut Window,
    cx: &mut Context<TranslateApp>,
) -> AnyElement {
    let dark = app.dark;
    let tokens = ColorTokens::for_palette(&app.palette, dark);
    let now = Instant::now();
    let copy_frames = app.sample_copy_feedback(now);
    if !copy_frames.is_empty() {
        window.request_animation_frame();
    }

    let header = render_header(app, &tokens, dark, window, cx);

    // Input card
    let footer_status = if !app.status_line.is_empty() {
        app.status_line.clone()
    } else if app.source_text.is_empty() {
        "输入文字自动翻译".to_string()
    } else {
        format!("{} 字", app.source_text.chars().count())
    };
    let has_source = !app.source_text.is_empty();

    let source_feedback = copy_frames
        .iter()
        .find(|f| f.key == "source")
        .map(|f| (f.copy_opacity, f.check_opacity));
    let mut copy_source = Button::new("copy-source")
        .small_icon_button()
        .disabled(!has_source)
        .on_click(cx.listener(|this, _, _, cx| {
            let text = this.source_text.clone();
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                this.status_line = "已复制原文到剪贴板".into();
                this.start_copy_feedback("source", cx);
                cx.notify();
            }
        }));
    copy_source = if let Some((copy_op, check_op)) = source_feedback {
        copy_source.content(copy_stack(&tokens, copy_op, check_op))
    } else {
        copy_source.icon(IconName::Copy)
    };
    let copy_source_button = copy_source.render(&tokens, dark, window, cx);
    let source_speaking = app
        .tts_playing
        .as_ref()
        .is_some_and(|active| active.key == "source");
    let speak_source_button = Button::new("speak-source")
        .small_icon_button()
        .selected(source_speaking)
        .icon(if source_speaking {
            IconName::CircleStop
        } else {
            IconName::Volume2
        })
        .disabled(!has_source)
        .on_click(cx.listener(|this, _, _, cx| this.toggle_source_tts(cx)))
        .render(&tokens, dark, window, cx);
    let clear_button = Button::new("clear")
        .small_icon_button()
        .icon(IconName::Eraser)
        .disabled(!has_source)
        .on_click(cx.listener(|this, _, window, cx| this.clear_input(window, cx)))
        .render(&tokens, dark, window, cx);
    let retranslate_button = Button::new("retranslate")
        .small_icon_button()
        .icon(IconName::RefreshCw)
        .on_click(cx.listener(|this, _, _, cx| this.schedule_translate(cx)))
        .render(&tokens, dark, window, cx);

    let (input_has_text, input_composing) = {
        let state = app.source_input.read(cx);
        (!state.value().is_empty(), state.is_composing())
    };
    // 只要 source_input 已有文本或处于 IME 预编辑态，立即隐藏占位符，绝不与蓝色预编辑字块叠字。
    let source_is_empty = app.source_text.is_empty() && !input_has_text && !input_composing;
    let input_card = Card::outlined(&tokens, dark)
        .px(px(12.))
        .pt(px(10.))
        .pb(px(10.))
        .gap(px(6.))
        .child(
            div()
                .relative()
                .w_full()
                .min_h(px(104.))
                .max_h(px(180.))
                .overflow_hidden()
                .when(source_is_empty, |el| {
                    // 自管占位符：已有文本或 IME 预编辑态时立即隐藏，绝不与预编辑叠字。
                    el.child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .top(px(10.))
                            .md3e_type(TypeToken::BodyLarge)
                            .text_color(tokens.on_surface_variant.opacity(0.72))
                            .child("输入要翻译的文字…"),
                    )
                })
                .child(
                    // 不在此处设置 min_h：GPUI Input 外层为 items_center，
                    // 多行 Textarea 被撑到 104px 时会把文本垂直居中；改由外层容器占位，
                    // 文本从顶部左上角起排，高度随 auto_grow(2, 8) 增长。
                    Textarea::new(&app.source_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .max_h(px(180.))
                        .text_size(px(16.))
                        .line_height(px(24.)),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .h(px(28.))
                .items_center()
                .justify_between()
                .gap(px(Spacing::SM))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .md3e_type(TypeToken::BodySmall)
                        .text_color(tokens.on_surface_variant)
                        .child(footer_status),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(Spacing::XXS))
                        .child(speak_source_button)
                        .child(copy_source_button)
                        .child(clear_button)
                        .child(retranslate_button),
                ),
        )
        .into_any_element();

    // Language bar
    let now = Instant::now();
    let menu_frame = app.sample_menu_frame(now);
    if let Some(frame) = menu_frame.as_ref().filter(|f| f.active) {
        crate::theme::animation::trace_motion("menu", || {
            format!(
                "scale={:.5} y={:.4} opacity={:.5}",
                frame.scale, frame.y, frame.opacity
            )
        });
        window.request_animation_frame();
    }
    let menu_visual = menu_frame.unwrap_or_default();
    let from_open = app.open_lang_menu == Some(LangMenuSide::From);
    let to_open = app.open_lang_menu == Some(LangMenuSide::To);
    let from_label = lang_label(&app.from);
    let to_label = lang_label(&app.to);
    let from_value = app.from.clone();
    let to_value = app.to.clone();

    let from_trigger = LangTrigger::new("from-lang", from_label, from_open)
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_lang_menu(LangMenuSide::From, cx);
        }))
        .render(&tokens, window, cx);
    let to_trigger = LangTrigger::new("to-lang", to_label, to_open)
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_lang_menu(LangMenuSide::To, cx);
        }))
        .render(&tokens, window, cx);

    let mut from_wrap = div().relative().flex_1().min_w(px(0.)).child(from_trigger);
    let mut to_wrap = div().relative().flex_1().min_w(px(0.)).child(to_trigger);

    if from_open || to_open {
        let viewport = window.viewport_size();
        let close_from_backdrop = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.request_close_lang_menu();
            cx.notify();
        });
        let close_to_backdrop = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.request_close_lang_menu();
            cx.notify();
        });
        let from_items: Vec<(SharedString, SharedString)> = LANGUAGES
            .iter()
            .map(|l| (SharedString::from(l.key), SharedString::from(l.label)))
            .collect();
        let target_items: Vec<(SharedString, SharedString)> = LANGUAGES
            .iter()
            .filter(|l| l.key != "auto")
            .map(|l| (SharedString::from(l.key), SharedString::from(l.label)))
            .collect();
        if from_open {
            let pick_from = cx.listener(|this, key: &SharedString, _, cx| {
                this.select_language(true, key.to_string(), cx);
            });
            let menu = render_lang_menu(
                "from-menu",
                &tokens,
                &from_items,
                &from_value,
                menu_visual,
                move |key, w, cx| pick_from(&key, w, cx),
                window,
                cx,
            );
            let backdrop = deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("from-menu-backdrop")
                        .w(viewport.width)
                        .h(viewport.height)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close_from_backdrop),
                ),
            )
            .with_priority(30);
            let menu_deferred = deferred(
                div()
                    .absolute()
                    .top(px(38. + menu_visual.y))
                    .left(px(0.))
                    .child(menu),
            )
            .with_priority(40);
            from_wrap = from_wrap.child(backdrop).child(menu_deferred);
        }
        if to_open {
            let pick_to = cx.listener(|this, key: &SharedString, _, cx| {
                this.select_language(false, key.to_string(), cx);
            });
            let menu = render_lang_menu(
                "to-menu",
                &tokens,
                &target_items,
                &to_value,
                menu_visual,
                move |key, w, cx| pick_to(&key, w, cx),
                window,
                cx,
            );
            let backdrop = deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("to-menu-backdrop")
                        .w(viewport.width)
                        .h(viewport.height)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close_to_backdrop),
                ),
            )
            .with_priority(30);
            let menu_deferred = deferred(
                div()
                    .absolute()
                    .top(px(38. + menu_visual.y))
                    .right(px(0.))
                    .child(menu),
            )
            .with_priority(40);
            to_wrap = to_wrap.child(backdrop).child(menu_deferred);
        }
    }

    let swap_button = Button::new("swap")
        .icon_button()
        .icon(IconName::ArrowRightLeft)
        .icon_size(18.0)
        .on_click(cx.listener(|this, _, _, cx| this.swap_languages(cx)))
        .render(&tokens, dark, window, cx);

    let language_bar = h_flex()
        .w_full()
        .h(px(34.))
        .items_center()
        .gap(px(8.))
        .child(from_wrap)
        .child(swap_button)
        .child(to_wrap)
        .into_any_element();

    // Parallel result cards（按住左侧抓手可拖动排序）
    let speaking_key = app.tts_playing.as_ref().map(|p| p.key.clone());
    let card_elements: Vec<AnyElement> = app
        .cards
        .iter_mut()
        .enumerate()
        .map(|(idx, card)| {
            let feedback_here = copy_frames
                .iter()
                .find(|f| f.key == card.instance_key)
                .map(|f| (f.copy_opacity, f.check_opacity));
            let speaking = speaking_key.as_deref() == Some(card.instance_key.as_str());
            let card_key = card.instance_key.clone();
            let card_el = render_result_card(
                idx,
                card,
                &tokens,
                dark,
                feedback_here,
                speaking,
                window,
                cx,
            );
            let can_drop_key = card_key.clone();
            let over_key = card_key.clone();
            let drop_key = card_key.clone();
            let over_tokens = tokens;
            div()
                .id(SharedString::from(format!("result-card-{card_key}")))
                .w_full()
                .rounded(px(14.))
                // 预留透明描边，拖动悬停到目标卡片时只换描边颜色，不引起布局跳动。
                .border(px(2.))
                .border_color(tokens.primary.opacity(0.0))
                .can_drop(move |value, _, _| {
                    value
                        .downcast_ref::<CardDrag>()
                        .is_some_and(|drag| drag.key != can_drop_key)
                })
                .drag_over::<CardDrag>(move |style, dragged, _, _| {
                    if dragged.key == over_key {
                        style
                    } else {
                        style.border_color(over_tokens.primary)
                    }
                })
                .on_drop(cx.listener(move |this, drag: &CardDrag, _, cx| {
                    this.reorder_translate_card(&drag.key, &drop_key, cx);
                }))
                .child(card_el)
                .into_any_element()
        })
        .collect();
    let results = div()
        .id("translate-results")
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .overflow_y_scroll()
        .child(
            v_flex()
                .w_full()
                .gap(px(2.))
                .pb(px(4.))
                .children(card_elements),
        )
        .into_any_element();

    let root = v_flex()
        .relative()
        .size_full()
        .bg(tokens.surface)
        .text_color(tokens.on_surface)
        .font_weight(FontWeight(crate::fonts::base_font_weight()))
        .pt(px(8.))
        .px(px(12.))
        .pb(px(12.))
        .gap(px(8.))
        .child(header)
        .child(input_card)
        .child(language_bar)
        .child(results)
        .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, cx| {
            if input_mode::note_mouse_down() {
                cx.notify();
            }
            let _ = this;
        }))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key.as_str() == "tab" {
                if input_mode::note_key_down(event) {
                    cx.notify();
                }
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
                return;
            }
            if input_mode::note_key_down(event) {
                cx.notify();
            }
            let _ = this;
        }))
        .capture_any_mouse_up(cx.listener(|this, _: &MouseUpEvent, _, cx| {
            if this.pressed_switch.take().is_some() {
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "escape" && this.open_lang_menu.is_some() {
                this.request_close_lang_menu();
                cx.notify();
                cx.stop_propagation();
            }
            let _ = window;
        }));
    root.into_any_element()
}
