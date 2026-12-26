//! MD3E buttons: Filled / Tonal / Outlined / Text / IconButton / ConnectedButtonGroup.
//! Hover layer fades with FAST_EFFECTS, press rebound uses EXPRESSIVE_FAST_SPATIAL and a
//! lazily-created pointer-origin ripple. All motion state is persistent in keyed Entities.

use crate::components::focus_ring;
use crate::components::interaction::{
    pressed_radius, ButtonMotion, ButtonMotionFrame, HoverMotion,
};
use crate::components::state_layer;
use crate::theme::animation::{clamp01, trace_motion};
use crate::theme::tokens::{ColorTokens, ShapeScale, StateLayer, StyledTypeExt, TypeToken};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseDownHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Filled,
    Tonal,
    PrimaryTonal,
    Outlined,
    Text,
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Xs,
    S,
    M,
}

impl ButtonSize {
    pub fn height(self) -> f32 {
        match self {
            ButtonSize::Xs => 32.0,
            ButtonSize::S => 40.0,
            ButtonSize::M => 56.0,
        }
    }

    pub fn padding_x(self) -> f32 {
        match self {
            ButtonSize::Xs => 12.0,
            ButtonSize::S => 16.0,
            ButtonSize::M => 24.0,
        }
    }

    pub fn icon(self) -> f32 {
        match self {
            ButtonSize::Xs => 20.0,
            ButtonSize::S => 20.0,
            ButtonSize::M => 24.0,
        }
    }

    pub fn gap(self) -> f32 {
        match self {
            ButtonSize::Xs => 4.0,
            ButtonSize::S => 8.0,
            ButtonSize::M => 8.0,
        }
    }
}

pub struct Button {
    id: SharedString,
    variant: ButtonVariant,
    size: ButtonSize,
    label: Option<SharedString>,
    icon: Option<IconName>,
    icon_size: Option<f32>,
    custom_content: Option<AnyElement>,
    square: Option<f32>,
    height_override: Option<f32>,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
    on_mouse_down: Option<MouseDownHandler>,
}

impl Button {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            variant: ButtonVariant::Text,
            size: ButtonSize::Xs,
            label: None,
            icon: None,
            icon_size: None,
            custom_content: None,
            square: None,
            height_override: None,
            selected: false,
            disabled: false,
            on_click: None,
            on_mouse_down: None,
        }
    }

    pub fn filled(mut self) -> Self {
        self.variant = ButtonVariant::Filled;
        self
    }

    pub fn tonal(mut self) -> Self {
        self.variant = ButtonVariant::Tonal;
        self
    }

    /// Primary-container tonal: used by the translate header OCR pill.
    pub fn primary_tonal(mut self) -> Self {
        self.variant = ButtonVariant::PrimaryTonal;
        self
    }

    pub fn outlined(mut self) -> Self {
        self.variant = ButtonVariant::Outlined;
        self
    }

    pub fn text(mut self) -> Self {
        self.variant = ButtonVariant::Text;
        self
    }

    pub fn icon_button(mut self) -> Self {
        self.variant = ButtonVariant::Icon;
        self.size = ButtonSize::Xs;
        self.square = Some(30.0);
        self
    }

    pub fn small_icon_button(mut self) -> Self {
        self.variant = ButtonVariant::Icon;
        self.size = ButtonSize::Xs;
        self.square = Some(28.0);
        self.icon_size = Some(16.0);
        self
    }

    pub fn xs(mut self) -> Self {
        self.size = ButtonSize::Xs;
        self
    }

    pub fn s(mut self) -> Self {
        self.size = ButtonSize::S;
        self
    }

    pub fn m(mut self) -> Self {
        self.size = ButtonSize::M;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Arbitrary custom visual content (used by animated Copy/Check cross-fade).
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.custom_content = Some(content.into_any_element());
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height_override = Some(height);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub fn on_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Rc::new(handler));
        self
    }

    pub fn render(
        self,
        tokens: &ColorTokens,
        dark: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("md3e-button-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        let motion = window
            .use_keyed_state(
                SharedString::from(format!("md3e-button-motion-{}", self.id)),
                cx,
                |_, cx| cx.new(|_| ButtonMotion::new()),
            )
            .read(cx)
            .clone();
        let now = Instant::now();
        let frame: ButtonMotionFrame = motion.update(cx, |m, _| m.sample(now));
        if frame.active {
            window.request_animation_frame();
        }

        let height = self
            .height_override
            .unwrap_or_else(|| self.square.unwrap_or_else(|| self.size.height()));
        let rest_radius = height / 2.0;
        let radius = pressed_radius(rest_radius, frame.press);
        if frame.active {
            let (ripple_radius, ripple_alpha) = frame
                .ripple
                .map(|r| (r.radius, r.alpha))
                .unwrap_or((0.0, 0.0));
            trace_motion("button", || {
                format!(
                    "id={} press={:.5} radius={:.3} rest_radius={:.2} ripple_radius={:.3} ripple_alpha={:.4} hover={:.4}",
                    self.id, frame.press, radius, rest_radius, ripple_radius, ripple_alpha, frame.hover_alpha
                )
            });
        }

        let (container, content) = match self.variant {
            ButtonVariant::Filled => (tokens.primary, tokens.on_primary),
            ButtonVariant::Tonal => (tokens.secondary_container, tokens.on_secondary_container),
            ButtonVariant::PrimaryTonal => (tokens.primary_container, tokens.on_primary_container),
            // 无边框：Outlined 也用纯色底 + primary 内容色表达层级。
            ButtonVariant::Outlined => (tokens.surface_container, tokens.primary),
            ButtonVariant::Text => (hsla(0.0, 0.0, 0.0, 0.0), tokens.primary),
            ButtonVariant::Icon => {
                if self.selected {
                    (tokens.secondary_container, tokens.primary)
                } else {
                    (hsla(0.0, 0.0, 0.0, 0.0), tokens.on_surface_variant)
                }
            }
        };
        let content = if self.disabled {
            content.opacity(StateLayer::DISABLED_CONTENT)
        } else {
            content
        };
        let container = if self.disabled
            && !matches!(
                self.variant,
                ButtonVariant::Text | ButtonVariant::Icon | ButtonVariant::Outlined
            ) {
            container.opacity(StateLayer::DISABLED_CONTAINER)
        } else {
            container
        };
        let base_bg = if is_focused && !self.disabled {
            state_layer::focus_bg(container, content)
        } else {
            container
        };

        let icon_size = self.icon_size.unwrap_or_else(|| self.size.icon());
        let bounds: Rc<RefCell<Bounds<Pixels>>> = Rc::new(RefCell::new(Bounds::new(
            point(px(0.), px(0.)),
            size(px(0.), px(0.)),
        )));
        let bounds_for_canvas = bounds.clone();

        let mut el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .gap(px(
                if self.label.is_some() || self.custom_content.is_some() {
                    self.size.gap()
                } else {
                    0.0
                },
            ))
            .rounded(px(radius))
            .bg(base_bg)
            .text_color(content);
        if !self.disabled {
            el = el.track_focus(&focus_handle).cursor_pointer();
        }
        if let Some(square) = self.square {
            el = el.w(px(square));
        } else {
            el = el.px(px(self.size.padding_x()));
        }

        // Invisible bounds probe for converting window pointer coords to button-local ripple coords.
        el = el.child(
            div().absolute().top(px(0.)).left(px(0.)).size_full().child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_for_canvas.borrow_mut() = bounds;
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            ),
        );

        // Clipped layer: animated hover state layer (0 -> 0.08) + ripple circle.
        let mut clip = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .rounded(px(radius))
            .overflow_hidden();
        if frame.hover_alpha > 0.0001 {
            clip = clip.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .bg(content.opacity(frame.hover_alpha)),
            );
        }
        if let Some(ripple) = frame.ripple {
            if ripple.alpha > 0.0001 {
                clip = clip.child(
                    div()
                        .absolute()
                        .left(px(ripple.origin_x - ripple.radius))
                        .top(px(ripple.origin_y - ripple.radius))
                        .w(px(ripple.radius * 2.0))
                        .h(px(ripple.radius * 2.0))
                        .rounded_full()
                        .bg(content.opacity(ripple.alpha)),
                );
            }
        }
        el = el.child(clip);

        if let Some(custom) = self.custom_content {
            el = el.child(custom);
        } else {
            if let Some(icon) = self.icon {
                el = el.child(Icon::new(icon).with_size(px(icon_size)).text_color(content));
            }
            if let Some(label) = self.label.clone() {
                el = el.child(
                    div()
                        .md3e_type(TypeToken::LabelLarge)
                        .text_color(content)
                        .child(label),
                );
            }
        }

        let disabled = self.disabled;
        let on_click = self.on_click;
        let focus_for_click = focus_handle.clone();
        let click_handler = on_click.clone();
        el = el.on_click(move |event, window, cx| {
            if !disabled {
                window.focus(&focus_for_click, cx);
                if let Some(handler) = click_handler.as_ref() {
                    handler(event, window, cx);
                }
            }
        });

        let motion_down = motion.clone();
        let bounds_down = bounds.clone();
        let square_fallback = self.square;
        let height_fallback = height;
        let down_handler = self.on_mouse_down;
        el = el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if !disabled {
                let b = *bounds_down.borrow();
                let w = if b.size.width.as_f32() > 1.0 {
                    b.size.width.as_f32()
                } else {
                    square_fallback.unwrap_or(120.0)
                };
                let h = if b.size.height.as_f32() > 1.0 {
                    b.size.height.as_f32()
                } else {
                    height_fallback
                };
                let lx = event.position.x.as_f32() - b.origin.x.as_f32();
                let ly = event.position.y.as_f32() - b.origin.y.as_f32();
                let t = Instant::now();
                motion_down.update(cx, |m, _| m.press(lx, ly, w, h, t));
                window.refresh();
            }
            if let Some(handler) = down_handler.as_ref() {
                handler(event, window, cx);
            }
        });

        let motion_up = motion.clone();
        let release = move |window: &mut Window, cx: &mut App| {
            let t = Instant::now();
            motion_up.update(cx, |m, _| m.release(t));
            window.refresh();
        };
        let release_a = release.clone();
        el = el.on_mouse_up(MouseButton::Left, move |_, window, cx| {
            release_a(window, cx)
        });
        let release_b = release.clone();
        el = el.on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            if !disabled {
                release_b(window, cx)
            }
        });

        if !self.disabled {
            let motion_hover = motion.clone();
            el = el.on_hover(move |hovered, window, cx| {
                let t = Instant::now();
                motion_hover.update(cx, |m, _| m.set_hovered(*hovered, t));
                window.refresh();
            });
        }

        el = el.on_key_down(move |event, window, cx| {
            if disabled {
                return;
            }
            let key = event.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                if let Some(handler) = on_click.as_ref() {
                    handler(&ClickEvent::default(), window, cx);
                }
                cx.stop_propagation();
            }
        });

        if let Some(ring) = focus_ring::render_animated(
            SharedString::from(format!("button-{}", self.id)),
            is_focused,
            radius,
            2.0,
            tokens.secondary,
            window,
            cx,
        ) {
            el = el.child(ring);
        }
        let _ = (dark, radius);
        el.into_any_element()
    }
}

/// Connected button group: 2px gaps, pill outer corners, inner 8px (unselected) / pill (selected).
#[allow(dead_code)]
pub struct ConnectedButtonGroup {
    id: SharedString,
    items: Vec<(SharedString, Option<IconName>, bool)>,
    height: f32,
    on_select: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
}

#[allow(dead_code)]
impl ConnectedButtonGroup {
    pub fn new(id: impl Into<SharedString>, height: f32) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            height,
            on_select: None,
        }
    }

    pub fn item(
        mut self,
        id: impl Into<SharedString>,
        icon: Option<IconName>,
        selected: bool,
    ) -> Self {
        self.items.push((id.into(), icon, selected));
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let on_select = self.on_select;
        let height = self.height;
        let radius = height / 2.0;
        let count = self.items.len();
        let mut row = h_flex().w_full().items_center().gap(px(2.0));
        for (idx, (id, icon, selected)) in self.items.into_iter().enumerate() {
            let focus_handle = window
                .use_keyed_state(
                    SharedString::from(format!("md3e-cbg-focus-{}", id)),
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone();
            let is_focused = focus_handle.is_focused(window);
            let hover_state = window
                .use_keyed_state(
                    SharedString::from(format!("md3e-cbg-hover-{}", id)),
                    cx,
                    |_, cx| cx.new(|_| HoverMotion::new()),
                )
                .read(cx)
                .clone();
            let now = Instant::now();
            let (hover_alpha, active) = hover_state.update(cx, |h, _| h.layer_alpha(now));
            if active {
                window.request_animation_frame();
            }
            let (container, content) = if selected {
                (tokens.secondary_container, tokens.on_secondary_container)
            } else {
                (tokens.surface_container, tokens.on_surface_variant)
            };
            let base_bg = if is_focused {
                state_layer::focus_bg(container, content)
            } else {
                container
            };
            let inner_radius = if selected { radius } else { ShapeScale::SM };
            let left_radius = if idx == 0 { radius } else { inner_radius };
            let right_radius = if idx + 1 == count {
                radius
            } else {
                inner_radius
            };

            let mut item = div()
                .id(id.clone())
                .relative()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(px(height))
                .bg(base_bg)
                .text_color(content)
                .rounded_tl(px(left_radius))
                .rounded_bl(px(left_radius))
                .rounded_tr(px(right_radius))
                .rounded_br(px(right_radius))
                .track_focus(&focus_handle)
                .cursor_pointer();
            if hover_alpha > 0.0001 {
                item = item.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .rounded_tl(px(left_radius))
                        .rounded_bl(px(left_radius))
                        .rounded_tr(px(right_radius))
                        .rounded_br(px(right_radius))
                        .bg(content.opacity(clamp01(hover_alpha))),
                );
            }
            if let Some(icon) = icon {
                item = item.child(Icon::new(icon).with_size(px(18.)).text_color(content));
            }
            let hover_for_event = hover_state.clone();
            item = item.on_hover(move |hovered, window, cx| {
                let t = Instant::now();
                hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
                window.refresh();
            });
            let handler = on_select.clone();
            let focus_for_click = focus_handle.clone();
            item = item.on_click(move |_event, window, cx| {
                window.focus(&focus_for_click, cx);
                if let Some(h) = handler.as_ref() {
                    h(idx, window, cx);
                }
            });
            let handler = on_select.clone();
            item = item.on_key_down(move |event, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "enter" || key == "space" {
                    if let Some(h) = handler.as_ref() {
                        h(idx, window, cx);
                    }
                    cx.stop_propagation();
                }
            });
            if let Some(ring) = focus_ring::render_animated(
                SharedString::from(format!("cbg-{}-{}", self.id, id)),
                is_focused,
                left_radius.max(right_radius),
                2.0,
                tokens.secondary,
                window,
                cx,
            ) {
                item = item.child(ring);
            }
            row = row.child(item);
        }
        row.into_any_element()
    }
}
