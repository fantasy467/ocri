//! MD3E language dropdown trigger + menu.
//! Trigger: pure card surface (#FFFFFF / #1E222B), 34px tall, 8px radius, no border/shadow.
//! Menu: #FFFFFF / #2B2930, only a light single-layer shadow, animated open/collapse.

use crate::components::focus_ring;
use crate::components::interaction::{HoverMotion, RowHoverMotion};
use crate::theme::animation::lerp;
use crate::theme::tokens::{ColorTokens, ShapeScale, StyledTypeExt, TypeToken};
use gpui_kit::assets::IconName;
use gpui_kit::component::{v_flex, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type PickHandler = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug)]
pub struct LangMenuFrame {
    /// 0.85 -> 1.00 spring scale (emulated via width/height since GPUI has no affine transform).
    pub scale: f32,
    /// -6px -> 0px vertical offset.
    pub y: f32,
    /// 0 -> 1 opacity.
    pub opacity: f32,
    /// True while any spring/closing frame still needs request_animation_frame.
    pub active: bool,
}

impl Default for LangMenuFrame {
    fn default() -> Self {
        Self {
            scale: 1.0,
            y: 0.0,
            opacity: 1.0,
            active: false,
        }
    }
}

pub struct LangTrigger {
    id: SharedString,
    label: SharedString,
    open: bool,
    on_click: Option<ClickHandler>,
}

impl LangTrigger {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, open: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            open,
            on_click: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("md3e-lang-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-lang-hover-{}", self.id)),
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
        // 视觉铁律：语言选择器始终为纯卡片色，无边框无阴影；开合态仅靠状态层/箭头表达。
        let bg = tokens.surface_container_low;
        let fg = tokens.on_surface;
        let _ = self.open;

        let mut trigger = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(34.))
            .pl(px(12.))
            .pr(px(8.))
            .gap(px(4.))
            .rounded(px(ShapeScale::INPUT_RADIUS))
            .bg(bg)
            .text_color(fg)
            .cursor_pointer()
            .track_focus(&focus_handle);
        if hover_alpha > 0.0001 {
            trigger = trigger.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded(px(ShapeScale::INPUT_RADIUS))
                    .bg(tokens.on_surface.opacity(hover_alpha)),
            );
        }
        trigger = trigger
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .truncate()
                    .md3e_type(TypeToken::LabelLarge)
                    .text_color(fg)
                    .child(self.label),
            )
            .child(
                Icon::new(IconName::ChevronDown)
                    .with_size(px(16.))
                    .text_color(tokens.on_surface_variant),
            );
        let handler = self.on_click;
        let click_handler = handler.clone();
        let focus_for_click = focus_handle.clone();
        trigger = trigger.on_click(move |event, window, cx| {
            window.focus(&focus_for_click, cx);
            if let Some(handler) = click_handler.as_ref() {
                handler(event, window, cx);
            }
        });
        let hover_for_event = hover_state.clone();
        trigger = trigger.on_hover(move |hovered, window, cx| {
            let t = Instant::now();
            hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            window.refresh();
        });
        trigger = trigger.on_key_down(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                if let Some(handler) = handler.as_ref() {
                    handler(&ClickEvent::default(), window, cx);
                }
                cx.stop_propagation();
            }
        });
        if let Some(ring) = focus_ring::render_animated(
            SharedString::from(format!("lang-trigger-{}", self.id)),
            is_focused,
            ShapeScale::INPUT_RADIUS,
            2.0,
            tokens.secondary,
            window,
            cx,
        ) {
            trigger = trigger.child(ring);
        }
        trigger.into_any_element()
    }
}

pub fn render_lang_menu(
    id: impl Into<SharedString>,
    tokens: &ColorTokens,
    items: &[(SharedString, SharedString)],
    selected_key: &str,
    frame: LangMenuFrame,
    on_pick: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    render_lang_menu_with_width(
        id,
        tokens,
        items,
        selected_key,
        frame,
        200.0,
        on_pick,
        window,
        cx,
    )
}

/// Same menu as `render_lang_menu` with an explicit card width (used by `MdSelect`).
pub fn render_lang_menu_with_width(
    id: impl Into<SharedString>,
    tokens: &ColorTokens,
    items: &[(SharedString, SharedString)],
    selected_key: &str,
    frame: LangMenuFrame,
    width: f32,
    on_pick: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id: SharedString = id.into();
    let on_pick: PickHandler = Rc::new(on_pick);
    let scroll_id = SharedString::from(format!("md3e-lang-menu-scroll-{}", id));
    let mut list = v_flex()
        .id(scroll_id)
        .w_full()
        .max_h(px(296.))
        .overflow_y_scroll()
        .gap(px(0.));
    let now = Instant::now();
    for (key, label) in items.iter() {
        let selected = key.as_ref() == selected_key;
        let (container, fg) = if selected {
            (tokens.tertiary_container, tokens.on_tertiary_container)
        } else {
            (hsla(0.0, 0.0, 0.0, 0.0), tokens.on_surface)
        };
        let layer_content = if selected {
            tokens.on_tertiary_container
        } else {
            tokens.on_surface
        };
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-lang-item-hover-{}-{}", id, key)),
                cx,
                |_, cx| cx.new(|_| RowHoverMotion::new()),
            )
            .read(cx)
            .clone();
        let (hover_alpha, radius_p, hover_active) = hover_state.update(cx, |h, _| h.sample(now));
        if hover_active {
            window.request_animation_frame();
        }
        // 列表项 hover 内侧圆角 4px -> 12px（EXPRESSIVE_FAST_SPATIAL 800, 0.6）。
        let radius = lerp(ShapeScale::XS, 12.0, radius_p);
        let on_pick = on_pick.clone();
        let key_value = key.clone();
        let mut item = div()
            .id(SharedString::from(format!("md3e-lang-item-{}-{}", id, key)))
            .relative()
            .flex()
            .items_center()
            .flex_none()
            .w_full()
            .h(px(40.))
            .px(px(12.))
            .rounded(px(radius))
            .bg(container)
            .text_color(fg)
            .cursor_pointer();
        if hover_alpha > 0.0001 {
            item = item.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded(px(radius))
                    .bg(layer_content.opacity(hover_alpha)),
            );
        }
        let hover_for_event = hover_state.clone();
        item = item
            .child(
                div()
                    .md3e_type(TypeToken::LabelLarge)
                    .text_color(fg)
                    .child(label.clone()),
            )
            .on_hover(move |hovered, w, cx| {
                let t = Instant::now();
                hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
                w.refresh();
            })
            .on_click(move |_, w, cx| {
                on_pick(key_value.clone(), w, cx);
            });
        list = list.child(item);
    }

    let visible_rows = items.len().min(7) as f32;
    let full_height = visible_rows * 40.0 + 8.0;
    let scale = frame.scale.clamp(0.5, 1.2);
    let width = width.max(120.0);
    let inner = div().w(px(width)).p(px(4.)).child(list);
    let menu = div()
        .relative()
        .w(px(width * scale))
        .h(px(full_height.min(296.0 + 8.0) * scale))
        .overflow_hidden()
        .rounded(px(ShapeScale::MENU_RADIUS))
        .bg(tokens.surface_container_high)
        .shadow(tokens.menu_shadow(tokens.surface.l < 0.5))
        .text_color(tokens.on_surface)
        .occlude()
        .opacity(frame.opacity.clamp(0.0, 1.0))
        .child(inner);
    menu.into_any_element()
}
