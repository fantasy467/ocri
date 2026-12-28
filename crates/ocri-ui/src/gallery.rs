//! `ocri --gallery`: independent atom acceptance page for the Cirrus upgrade.
//!
//! This window only exercises theme/component atoms with zero app/business coupling.
//! It does not install tray/close-to-tray behavior and never touches the main
//! translation state.

use crate::components::button::{Button, ConnectedButtonGroup};
use crate::components::interaction::{ButtonMotion, ButtonMotionFrame};
use crate::components::lang_select::LangMenuFrame;
use crate::components::loading_indicator::{LoadingIndicator, LINEAR_BAR_FRACTION};
use crate::components::select::{render_select_menu, MdSelect, SelectMenuAnim};
use crate::components::state_layer::{layer_overlay, ripple_layer, RoundedRadii};
use crate::components::switch::Switch;
use crate::components::tabs::Tabs;
use crate::components::text_field::TextField;
use crate::theme;
use crate::theme::tokens::{ColorTokens, ShapeScale, StateLayer, StyledTypeExt, TypeToken};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

const GALLERY_OPTIONS: [&str; 5] = ["简体中文", "English", "日本語", "한국어", "Français"];

struct RippleDemoSpec {
    id: &'static str,
    label: &'static str,
    width: f32,
    height: f32,
    radii: RoundedRadii,
}

const RIPPLE_DEMOS: [RippleDemoSpec; 2] = [
    RippleDemoSpec {
        id: "asym",
        label: "四角独立 24 / 8 / 24 / 8",
        width: 220.0,
        height: 52.0,
        radii: RoundedRadii {
            top_left: 24.0,
            top_right: 8.0,
            bottom_right: 24.0,
            bottom_left: 8.0,
        },
    },
    RippleDemoSpec {
        id: "pill",
        label: "药丸按钮 180 × 40",
        width: 180.0,
        height: 40.0,
        radii: RoundedRadii::all(20.0),
    },
];

pub struct GalleryApp {
    palette: String,
    system_font: Option<String>,
    dark: bool,
    switch_a: bool,
    switch_b: bool,
    tab: usize,
    group_selected: usize,
    select_open: bool,
    select_index: usize,
    select_anim: Entity<SelectMenuAnim>,
    demo_motions: Vec<Entity<ButtonMotion>>,
    input: Entity<gpui_kit::component::input::InputState>,
}

impl GalleryApp {
    pub fn new(
        window: &mut Window,
        cx: &mut App,
        palette: String,
        system_font: Option<String>,
    ) -> Self {
        let dark = std::env::args().any(|a| a == "--gallery-dark");
        let mut demo_motions = Vec::new();
        for _ in RIPPLE_DEMOS {
            demo_motions.push(cx.new(|_| ButtonMotion::new()));
        }
        let input = cx.new(|cx| {
            let mut state = gpui_kit::component::input::InputState::new(window, cx);
            state.set_placeholder("输入框占位符与中文预编辑", window, cx);
            state
        });
        Self {
            palette,
            system_font,
            dark,
            switch_a: false,
            switch_b: true,
            tab: 0,
            group_selected: 1,
            select_open: false,
            select_index: 0,
            select_anim: cx.new(|_| SelectMenuAnim::new()),
            demo_motions,
            input,
        }
    }

    fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        theme::apply_theme(cx, dark, &self.palette, self.system_font.as_deref());
        cx.notify();
    }

    fn close_select(&mut self, cx: &mut Context<Self>) {
        if self.select_open {
            self.select_open = false;
            let now = Instant::now();
            self.select_anim.update(cx, |a, _| a.close(now));
            cx.notify();
        }
    }

    fn toggle_select(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.select_open {
            self.select_open = false;
            self.select_anim.update(cx, |a, _| a.close(now));
        } else {
            self.select_open = true;
            self.select_anim.update(cx, |a, _| a.open(now));
        }
        cx.notify();
    }

    fn render_ripple_demo(
        &self,
        spec: &RippleDemoSpec,
        motion: Entity<ButtonMotion>,
        tokens: &ColorTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let frame: ButtonMotionFrame = motion.update(cx, |m, _| m.sample(now));
        if frame.active {
            window.request_animation_frame();
        }
        let bounds: Rc<RefCell<Bounds<Pixels>>> = Rc::new(RefCell::new(Bounds::new(
            point(px(0.), px(0.)),
            size(px(0.), px(0.)),
        )));
        let bounds_canvas = bounds.clone();
        let radii = spec.radii;
        let base = tokens.primary_container;
        let fg = tokens.on_primary_container;
        let mut el = div()
            .id(SharedString::from(format!("ripple-demo-{}", spec.id)))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(spec.width))
            .h(px(spec.height))
            .bg(base)
            .text_color(fg)
            .rounded_tl(px(radii.top_left))
            .rounded_tr(px(radii.top_right))
            .rounded_br(px(radii.bottom_right))
            .rounded_bl(px(radii.bottom_left))
            .cursor_pointer();
        el = el.child(
            div().absolute().top(px(0.)).left(px(0.)).size_full().child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_canvas.borrow_mut() = bounds;
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            ),
        );
        if frame.hover_alpha > 0.0001 {
            el = el.child(layer_overlay(radii, tokens.on_surface, frame.hover_alpha));
        }
        if let Some(ripple) = frame.ripple {
            if ripple.alpha > 0.0001 {
                el = el.child(ripple_layer(radii, Some(ripple), tokens.primary));
            }
        }
        el = el.child(
            div()
                .md3e_type(TypeToken::LabelLarge)
                .text_color(fg)
                .child(spec.label),
        );
        let motion_down = motion.clone();
        let bounds_down = bounds.clone();
        let (w_fallback, h_fallback) = (spec.width, spec.height);
        el = el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let b = *bounds_down.borrow();
            let w = if b.size.width.as_f32() > 1.0 {
                b.size.width.as_f32()
            } else {
                w_fallback
            };
            let h = if b.size.height.as_f32() > 1.0 {
                b.size.height.as_f32()
            } else {
                h_fallback
            };
            let lx = (event.position.x.as_f32() - b.origin.x.as_f32()).clamp(0.0, w);
            let ly = (event.position.y.as_f32() - b.origin.y.as_f32()).clamp(0.0, h);
            let t = Instant::now();
            motion_down.update(cx, |m, _| m.press(lx, ly, w, h, t));
            window.refresh();
        });
        let motion_up = motion.clone();
        el = el.on_mouse_up(MouseButton::Left, move |_, window, cx| {
            let t = Instant::now();
            motion_up.update(cx, |m, _| m.release(t));
            window.refresh();
        });
        let motion_out = motion.clone();
        el = el.on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            let t = Instant::now();
            motion_out.update(cx, |m, _| m.release(t));
            window.refresh();
        });
        let motion_hover = motion;
        el = el.on_hover(move |hovered, window, cx| {
            let t = Instant::now();
            motion_hover.update(cx, |m, _| m.set_hovered(*hovered, t));
            window.refresh();
        });
        el.into_any_element()
    }

    fn section(
        &self,
        title: &'static str,
        caption: &'static str,
        tokens: &ColorTokens,
        content: impl IntoElement,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap(px(4.))
            .p(px(16.))
            .rounded(px(ShapeScale::CARD_RADIUS))
            .bg(tokens.surface_container_low)
            .child(
                div()
                    .md3e_type(TypeToken::TitleMedium)
                    .text_color(tokens.on_surface)
                    .child(title),
            )
            .child(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child(caption),
            )
            .child(div().w_full().pt(px(8.)).child(content))
    }
}

impl Render for GalleryApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = ColorTokens::for_palette(&self.palette, self.dark);
        let now = Instant::now();

        // Sample select menu motion.
        let select_frame: Option<LangMenuFrame> =
            if self.select_open || self.select_anim.read(cx).is_closing() {
                let frame = self.select_anim.update(cx, |a, _| a.sample(now));
                if frame.as_ref().is_some_and(|f| f.active) {
                    window.request_animation_frame();
                }
                frame
            } else {
                None
            };

        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .md3e_type(TypeToken::HeadlineSmall)
                            .text_color(tokens.on_surface)
                            .child("Ocri Gallery · Cirrus 原子验收"),
                    )
                    .child(
                        div()
                            .md3e_type(TypeToken::BodySmall)
                            .text_color(tokens.on_surface_variant)
                            .child(
                                "独立验收页：无业务耦合，用于检查弹簧、圆角裁切、变形与浮层动效",
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .md3e_type(TypeToken::LabelLarge)
                            .text_color(tokens.on_surface_variant)
                            .child("深色模式"),
                    )
                    .child(
                        Switch::new("gallery-dark-switch", self.dark)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let next = !this.dark;
                                this.set_dark(next, cx);
                            }))
                            .render(&tokens, window, cx),
                    ),
            );

        let switch_section = self.section(
            "MdSwitch（40 × 22）",
            "三弹簧：selection(default_effects) 线性混合轨道与滑块色，position/handle(fast_spatial) 独立驱动位移与直径；点击或长按切换。",
            &tokens,
            h_flex().gap(px(18.)).flex_wrap().items_center()
                .child(
                    h_flex().gap(px(8.)).items_center()
                        .child(Switch::new("gallery-switch-a", self.switch_a)
                            .on_click(cx.listener(|this, _, _, cx| { this.switch_a = !this.switch_a; cx.notify(); }))
                            .render(&tokens, window, cx))
                        .child(div().md3e_type(TypeToken::LabelLarge).text_color(tokens.on_surface).child(if self.switch_a { "开" } else { "关" })),
                )
                .child(
                    h_flex().gap(px(8.)).items_center()
                        .child(Switch::new("gallery-switch-b", self.switch_b)
                            .on_click(cx.listener(|this, _, _, cx| { this.switch_b = !this.switch_b; cx.notify(); }))
                            .render(&tokens, window, cx))
                        .child(div().md3e_type(TypeToken::LabelLarge).text_color(tokens.on_surface).child(if self.switch_b { "开" } else { "关" })),
                )
                .child(
                    h_flex().gap(px(8.)).items_center()
                        .child(Switch::new("gallery-switch-pressed", true).pressed(true)
                            .render(&tokens, window, cx))
                        .child(div().md3e_type(TypeToken::LabelLarge).text_color(tokens.on_surface_variant).child("按住放大态（18px）")),
                ),
        );

        let button_section = self.section(
            "MdButton / MdConnectedButtonGroup",
            "单按钮按压圆角 h/2 → 8px + 15% 扩张；连接组 2px 间距，按下项按 natural_width×0.15 扩张，邻项从内边距同步让宽（每侧至少保留 4px）。",
            &tokens,
            v_flex().gap(px(14.)).w_full()
                .child(
                    h_flex().gap(px(10.)).flex_wrap().items_center()
                        .child(Button::new("gallery-btn-filled").filled().label("填充").render(&tokens, self.dark, window, cx))
                        .child(Button::new("gallery-btn-tonal").tonal().label("柔和").render(&tokens, self.dark, window, cx))
                        .child(Button::new("gallery-btn-outlined").outlined().label("描边无框").render(&tokens, self.dark, window, cx))
                        .child(Button::new("gallery-btn-text").text().label("文字").render(&tokens, self.dark, window, cx))
                        .child(Button::new("gallery-btn-icon").icon_button().icon(IconName::Settings).render(&tokens, self.dark, window, cx))
                        .child(Button::new("gallery-btn-disabled").filled().label("禁用").disabled(true).render(&tokens, self.dark, window, cx)),
                )
                .child(
                    ConnectedButtonGroup::new("gallery-group", 40.0)
                        .label_item("gallery-group-left", "左", Some(IconName::ArrowLeft), self.group_selected == 0)
                        .label_item("gallery-group-mid", "中间按钮", None, self.group_selected == 1)
                        .label_item("gallery-group-right", "右", Some(IconName::ArrowRight), self.group_selected == 2)
                        .on_select({
                            let listener = cx.listener(|this, idx: &usize, _, cx| {
                                this.group_selected = *idx;
                                cx.notify();
                            });
                            move |idx, window, cx| listener(&idx, window, cx)
                        })
                        .render(&tokens, window, cx),
                ),
        );

        let ripple_section = self.section(
            "MdStateLayer + Ripple",
            "hover 0↔0.08（FAST_EFFECTS）；Ripple 225ms OutCubic 扩散、75ms 淡入至 0.10、松开 150ms 淡出；严格按宿主四独立圆角裁切，无尖角矩形漏块。",
            &tokens,
            h_flex().gap(px(18.)).flex_wrap().items_center().children(
                RIPPLE_DEMOS.iter().enumerate().map(|(i, spec)| {
                    let motion = self.demo_motions[i].clone();
                    self.render_ripple_demo(spec, motion, &tokens, window, cx)
                }),
            ),
        );

        let tabs_section = self.section(
            "MdTabs",
            "40px 高、13/500 标签、无分隔线，2.5px 指示条以 FAST_SPATIAL 弹簧在 x/宽度上同步滑动。",
            &tokens,
            div()
                .w_full()
                .rounded(px(ShapeScale::SM))
                .bg(tokens.surface)
                .child(
                    Tabs::new("gallery-tabs", ["翻译", "历史", "收藏", "设置"], self.tab)
                        .on_select({
                            let listener = cx.listener(|this, idx: &usize, _, cx| {
                                this.tab = *idx;
                                cx.notify();
                            });
                            move |idx, window, cx| listener(&idx, window, cx)
                        })
                        .render(&tokens, window, cx),
                ),
        );

        // Select section with deferred floating menu.
        let options: Vec<(SharedString, SharedString)> = GALLERY_OPTIONS
            .iter()
            .enumerate()
            .map(|(i, label)| {
                (
                    SharedString::from(format!("opt-{i}")),
                    SharedString::from(*label),
                )
            })
            .collect();
        let selected_key = format!("opt-{}", self.select_index);
        let mut select_wrap = div().relative().w(px(200.)).child(
            MdSelect::new(
                "gallery-select",
                GALLERY_OPTIONS[self.select_index],
                self.select_open,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_select(cx)))
            .render(&tokens, window, cx),
        );
        if let (true, Some(frame)) = (self.select_open || select_frame.is_some(), select_frame) {
            let viewport = window.viewport_size();
            let close_backdrop = cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.close_select(cx);
            });
            let pick = cx.listener(|this, key: &SharedString, _, cx| {
                if let Some(idx) = key.strip_prefix("opt-") {
                    if let Ok(idx) = idx.parse::<usize>() {
                        this.select_index = idx;
                    }
                }
                this.close_select(cx);
            });
            let menu = render_select_menu(
                "gallery-select-menu",
                &tokens,
                &options,
                &selected_key,
                frame,
                200.0,
                move |key, w, cx| pick(&key, w, cx),
                window,
                cx,
            );
            let backdrop = deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .id("gallery-select-backdrop")
                        .w(viewport.width)
                        .h(viewport.height)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close_backdrop),
                ),
            )
            .with_priority(30);
            let menu_deferred = deferred(
                div()
                    .absolute()
                    .top(px(40. + frame.y))
                    .left(px(0.))
                    .child(menu),
            )
            .with_priority(40);
            select_wrap = select_wrap.child(backdrop).child(menu_deferred);
        }
        let select_section = self.section(
            "MdSelect（悬浮弹出菜单）",
            "34px 无边框触发器 + 纯色悬浮卡片（极轻单层阴影 y=2 blur=8）；弹出缩放 0.85→1.0、上移 −6→0、弹簧淡入，收起 100ms 淡出。",
            &tokens,
            h_flex().gap(px(16.)).items_center().child(select_wrap).child(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child("点击展开 / 点击空白收起"),
            ),
        );

        let loading_section = self.section(
            "MdLoadingIndicator",
            "2px 线性进度条：滑块宽 25%，从 −25% 扫到 100%，1250ms 周期覆盖整个容器宽度；无随机顶点/旋转圆环。",
            &tokens,
            v_flex().gap(px(12.)).w_full()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(40.))
                        .rounded(px(ShapeScale::SM))
                        .bg(tokens.surface)
                        .child(LoadingIndicator::linear("gallery-linear", tokens).render()),
                )
                .child(
                    div()
                        .md3e_type(TypeToken::BodySmall)
                        .text_color(tokens.on_surface_variant)
                        .child(format!("bar fraction = {:.0}%", LINEAR_BAR_FRACTION * 100.0)),
                ),
        );

        let input_section = self.section(
            "TextField / IME",
            "中文输入法预编辑态：占位符在组合输入期间隐藏，不与预编辑文本重叠。",
            &tokens,
            div()
                .w(px(300.))
                .child(TextField::new("gallery-input", &self.input).render(&tokens, window, cx)),
        );

        v_flex()
            .id("gallery-scroll")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .bg(tokens.surface)
            .text_color(tokens.on_surface)
            .font_weight(FontWeight(crate::fonts::base_font_weight()))
            .p(px(20.))
            .gap(px(14.))
            .child(header)
            .child(switch_section)
            .child(button_section)
            .child(ripple_section)
            .child(tabs_section)
            .child(select_section)
            .child(loading_section)
            .child(input_section)
            .child(
                div()
                    .md3e_type(TypeToken::BodySmall)
                    .text_color(tokens.on_surface_variant)
                    .child(format!(
                        "state layer hover={:.2} / disabled content={:.2} container={:.2}",
                        StateLayer::HOVER,
                        StateLayer::DISABLED_CONTENT,
                        StateLayer::DISABLED_CONTAINER
                    )),
            )
    }
}
