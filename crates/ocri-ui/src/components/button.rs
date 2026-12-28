//! MD3E buttons: Filled / Tonal / Outlined / Text / IconButton / ConnectedButtonGroup.
//! Hover layer fades with FAST_EFFECTS, press rebound uses EXPRESSIVE_FAST_SPATIAL and a
//! lazily-created pointer-origin ripple. All motion state is persistent in keyed Entities.

use crate::components::focus_ring;
use crate::components::interaction::{
    pressed_radius, ButtonMotion, ButtonMotionFrame, HoverMotion, Ripple,
};
use crate::components::state_layer;
use crate::theme::animation::{clamp01, color_lerp, trace_motion, Spring};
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

/// Public atom alias used by Gallery and cross-project consumers.
pub type MdButton = Button;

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

        // Rounded-clipped state layer + ripple (four independent corner radii).
        // Never uses a rectangular overflow_hidden clip, which leaks square corner blocks.
        let radii = state_layer::RoundedRadii::all(radius);
        if frame.hover_alpha > 0.0001 {
            el = el.child(state_layer::layer_overlay(
                radii,
                content,
                frame.hover_alpha,
            ));
        }
        if let Some(ripple) = frame.ripple {
            if ripple.alpha > 0.0001 {
                el = el.child(state_layer::ripple_layer(radii, Some(ripple), content));
            }
        }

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

/// Connected button group.
///
/// Ported from CirrusMusic `ButtonGroupLayout.qml` + `Button.qml` (MIT License):
/// - 2px gaps, outer corners h/2, inner corners `toggled ? h/2 : down ? 4 : 8` animated
///   with EXPRESSIVE_FAST_SPATIAL (threshold 0.1);
/// - pressing an item expands it by `natural_width * 0.15`, while its immediate
///   neighbours give up the same total width, each capped by
///   `shrink_limit = max(0, 2 * (side_padding - 4))` so labels never elide;
/// - width deltas are animated with EXPRESSIVE_FAST_SPATIAL (threshold 0.1);
/// - hover / clipped ripple share the same four corner radii as the host.
pub const GROUP_EXPANDED_RATIO: f32 = 0.15;
pub const GROUP_GAP: f32 = 2.0;

#[derive(Clone)]
pub struct GroupItem {
    pub id: SharedString,
    pub label: Option<SharedString>,
    pub icon: Option<IconName>,
    pub selected: bool,
}

/// Pure width-delta calculation matching `ButtonGroupLayout.relayout()`.
pub fn group_press_deltas(
    natural_widths: &[f32],
    shrink_limits: &[f32],
    pressed: Option<usize>,
    expanded_ratio: f32,
) -> Vec<f32> {
    let n = natural_widths.len();
    let mut deltas = vec![0.0; n];
    let Some(idx) = pressed.filter(|&i| i < n) else {
        return deltas;
    };
    let grow = natural_widths[idx].max(0.0) * expanded_ratio;
    let mut neighbours: Vec<usize> = Vec::with_capacity(2);
    if idx > 0 {
        neighbours.push(idx - 1);
    }
    if idx + 1 < n {
        neighbours.push(idx + 1);
    }
    let mut given = 0.0;
    if !neighbours.is_empty() {
        for &i in &neighbours {
            let limit = shrink_limits.get(i).copied().unwrap_or(0.0).max(0.0);
            deltas[i] = -(grow / neighbours.len() as f32).min(limit);
            given -= deltas[i];
        }
        deltas[idx] = given;
    } else {
        deltas[idx] = grow;
    }
    deltas
}

fn group_side_padding(height: f32) -> f32 {
    if height <= 32.0 {
        12.0
    } else if height <= 40.0 {
        16.0
    } else {
        24.0
    }
}

fn estimated_label_width(label: &str, font_size: f32) -> f32 {
    label
        .chars()
        .map(|ch| {
            if ch.is_ascii() {
                font_size * 0.58
            } else {
                font_size
            }
        })
        .sum()
}

fn group_item_natural_width(item: &GroupItem, height: f32) -> f32 {
    let padding = group_side_padding(height);
    let icon_w = if item.icon.is_some() { 18.0 } else { 0.0 };
    let label_w = item
        .label
        .as_deref()
        .map(|l| estimated_label_width(l, 13.0).ceil())
        .unwrap_or(0.0);
    let gap = if item.icon.is_some() && item.label.is_some() {
        4.0
    } else {
        0.0
    };
    (padding * 2.0 + icon_w + label_w + gap).max(height)
}

struct GroupLayoutAnim {
    natural: Vec<f32>,
    shrink_limit: Vec<f32>,
    widths: Vec<Spring>,
    pressed: Option<usize>,
}

impl GroupLayoutAnim {
    fn new(natural: Vec<f32>, shrink_limit: Vec<f32>) -> Self {
        let widths = natural
            .iter()
            .map(|_| {
                Spring::settled_with_threshold(
                    0.0,
                    crate::theme::tokens::motion::expressive::FAST_SPATIAL,
                    0.1,
                )
            })
            .collect();
        Self {
            natural,
            shrink_limit,
            widths,
            pressed: None,
        }
    }

    fn ensure(&mut self, natural: Vec<f32>, shrink_limit: Vec<f32>) {
        if self.natural.len() != natural.len() {
            *self = Self::new(natural, shrink_limit);
            return;
        }
        self.natural = natural;
        self.shrink_limit = shrink_limit;
        if self.pressed.is_some_and(|i| i >= self.natural.len()) {
            self.pressed = None;
        }
    }

    fn set_pressed(&mut self, pressed: Option<usize>, now: Instant) {
        if self.pressed == pressed {
            return;
        }
        self.pressed = pressed;
        let deltas = group_press_deltas(
            &self.natural,
            &self.shrink_limit,
            pressed,
            GROUP_EXPANDED_RATIO,
        );
        for (spring, delta) in self.widths.iter_mut().zip(deltas) {
            spring.retarget(
                delta,
                crate::theme::tokens::motion::expressive::FAST_SPATIAL,
                now,
            );
        }
    }

    fn sample(&mut self, now: Instant) -> (Vec<f32>, bool) {
        let active = self.widths.iter().any(|s| s.is_active(now));
        let deltas = self.widths.iter_mut().map(|s| s.sample(now)).collect();
        (deltas, active)
    }
}

struct GroupItemAnim {
    hover: HoverMotion,
    outer: Spring,
    inner: Spring,
    press: Spring,
    selection: Spring,
    ripple: Option<Ripple>,
    bounds: Bounds<Pixels>,
}

impl GroupItemAnim {
    fn new(height: f32, selected: bool) -> Self {
        let radius = height * 0.5;
        let fast = crate::theme::tokens::motion::expressive::FAST_SPATIAL;
        Self {
            hover: HoverMotion::new(),
            outer: Spring::settled_with_threshold(radius, fast, 0.1),
            inner: Spring::settled_with_threshold(
                if selected { radius } else { ShapeScale::SM },
                fast,
                0.1,
            ),
            press: Spring::settled_with_threshold(0.0, fast, 0.002),
            selection: Spring::settled(
                if selected { 1.0 } else { 0.0 },
                crate::theme::tokens::motion::effects::DEFAULT_EFFECTS,
            ),
            ripple: None,
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.))),
        }
    }

    fn sync_targets(&mut self, height: f32, selected: bool, down: bool, now: Instant) {
        let radius = height * 0.5;
        let fast = crate::theme::tokens::motion::expressive::FAST_SPATIAL;
        let inner_target = if selected {
            radius
        } else if down {
            ShapeScale::XS
        } else {
            ShapeScale::SM
        };
        self.outer.retarget(radius, fast, now);
        self.inner.retarget(inner_target, fast, now);
        self.press.retarget(if down { 1.0 } else { 0.0 }, fast, now);
        self.selection.retarget(
            if selected { 1.0 } else { 0.0 },
            crate::theme::tokens::motion::effects::DEFAULT_EFFECTS,
            now,
        );
    }

    fn press(&mut self, lx: f32, ly: f32, w: f32, h: f32, now: Instant) {
        self.press.retarget(
            1.0,
            crate::theme::tokens::motion::expressive::FAST_SPATIAL,
            now,
        );
        self.ripple = Some(Ripple::new(lx, ly, w, h, now));
    }

    fn release(&mut self, now: Instant) {
        self.press.retarget(
            0.0,
            crate::theme::tokens::motion::expressive::FAST_SPATIAL,
            now,
        );
        if let Some(ripple) = self.ripple.as_mut() {
            if ripple.release_time.is_none() {
                let (_, alpha) = ripple.radius_alpha(now);
                ripple.release_time = Some(now);
                ripple.alpha_at_release = alpha;
            }
        }
    }
}

#[allow(dead_code)]
pub struct ConnectedButtonGroup {
    id: SharedString,
    items: Vec<GroupItem>,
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

    /// Icon-only item (existing API).
    pub fn item(
        mut self,
        id: impl Into<SharedString>,
        icon: Option<IconName>,
        selected: bool,
    ) -> Self {
        self.items.push(GroupItem {
            id: id.into(),
            label: None,
            icon,
            selected,
        });
        self
    }

    /// Label + optional leading icon item.
    pub fn label_item(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: Option<IconName>,
        selected: bool,
    ) -> Self {
        self.items.push(GroupItem {
            id: id.into(),
            label: Some(label.into()),
            icon,
            selected,
        });
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let on_select = self.on_select;
        let height = self.height;
        let pill = height / 2.0;
        let count = self.items.len();
        let side_padding = group_side_padding(height);
        let shrink_limit = (2.0 * (side_padding - 4.0)).max(0.0);
        let natural: Vec<f32> = self
            .items
            .iter()
            .map(|it| group_item_natural_width(it, height))
            .collect();
        let limits = vec![shrink_limit; count];
        let layout_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-cbg-layout-{}", self.id)),
                cx,
                |_, cx| {
                    let natural = natural.clone();
                    let limits = limits.clone();
                    cx.new(|_| GroupLayoutAnim::new(natural, limits))
                },
            )
            .read(cx)
            .clone();
        let now = Instant::now();
        let (deltas, layout_active) = layout_state.update(cx, |a, _| {
            a.ensure(natural.clone(), limits.clone());
            a.sample(now)
        });
        if layout_active {
            window.request_animation_frame();
        }
        let mut row = h_flex().items_center().gap(px(GROUP_GAP));
        for (idx, item_def) in self.items.into_iter().enumerate() {
            let GroupItem {
                id,
                label,
                icon,
                selected,
            } = item_def;
            let focus_handle = window
                .use_keyed_state(
                    SharedString::from(format!("md3e-cbg-focus-{}", id)),
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone();
            let is_focused = focus_handle.is_focused(window);
            let item_state = window
                .use_keyed_state(
                    SharedString::from(format!("md3e-cbg-motion-{}", id)),
                    cx,
                    |_, cx| cx.new(|_| GroupItemAnim::new(height, selected)),
                )
                .read(cx)
                .clone();
            let delta_now = deltas.get(idx).copied().unwrap_or(0.0);
            let down_now = layout_state.read(cx).pressed == Some(idx);
            let frame = item_state.update(cx, |a, _| {
                a.sync_targets(height, selected, down_now, now);
                let outer = a.outer.sample(now);
                let inner = a.inner.sample(now);
                let press = a.press.sample(now);
                let selection = a.selection.sample(now);
                let (hover_alpha, hover_active) = a.hover.layer_alpha(now);
                if a.ripple.as_ref().is_some_and(|r| r.is_done(now)) {
                    a.ripple = None;
                }
                let ripple = a.ripple.as_ref().map(|r| {
                    let (radius, alpha) = r.radius_alpha(now);
                    crate::components::interaction::RippleFrame {
                        origin_x: r.origin_x,
                        origin_y: r.origin_y,
                        radius,
                        alpha,
                    }
                });
                let active = a.outer.is_active(now)
                    || a.inner.is_active(now)
                    || a.press.is_active(now)
                    || a.selection.is_active(now)
                    || hover_active
                    || a.ripple.as_ref().is_some_and(|r| r.needs_frames(now));
                (outer, inner, press, selection, hover_alpha, ripple, active)
            });
            let (outer_raw, inner_raw, _press, selection_raw, hover_alpha, ripple, active) = frame;
            if active {
                window.request_animation_frame();
            }
            let w_i = (natural[idx] + delta_now).max(height);
            let pad_i = side_padding + delta_now.min(0.0) / 2.0;
            let outer_r = outer_raw.clamp(0.0, pill);
            let inner_r = inner_raw.clamp(0.0, pill);
            let (tl, tr, br, bl) = if count <= 1 {
                (pill, pill, pill, pill)
            } else if idx == 0 {
                (outer_r, inner_r, inner_r, outer_r)
            } else if idx + 1 == count {
                (inner_r, outer_r, outer_r, inner_r)
            } else {
                (inner_r, inner_r, inner_r, inner_r)
            };
            let selection = clamp01(selection_raw);
            let container = color_lerp(
                tokens.surface_container,
                tokens.secondary_container,
                selection,
            );
            let content = color_lerp(
                tokens.on_surface_variant,
                tokens.on_secondary_container,
                selection,
            );
            let base_bg = if is_focused {
                state_layer::focus_bg(container, content)
            } else {
                container
            };
            let radii = state_layer::RoundedRadii {
                top_left: tl,
                top_right: tr,
                bottom_right: br,
                bottom_left: bl,
            };
            let bounds_rc: Rc<RefCell<Bounds<Pixels>>> = Rc::new(RefCell::new(Bounds::new(
                point(px(0.), px(0.)),
                size(px(0.), px(0.)),
            )));
            let bounds_canvas = bounds_rc.clone();
            let mut el = div()
                .id(id.clone())
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(if icon.is_some() && label.is_some() {
                    4.0
                } else {
                    0.0
                }))
                .w(px(w_i))
                .h(px(height))
                .px(px(pad_i))
                .bg(base_bg)
                .text_color(content)
                .rounded_tl(px(tl))
                .rounded_tr(px(tr))
                .rounded_br(px(br))
                .rounded_bl(px(bl))
                .track_focus(&focus_handle)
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
            if hover_alpha > 0.0001 {
                el = el.child(state_layer::layer_overlay(radii, content, hover_alpha));
            }
            if let Some(ripple) = ripple {
                if ripple.alpha > 0.0001 {
                    el = el.child(state_layer::ripple_layer(radii, Some(ripple), content));
                }
            }
            if let Some(icon) = icon {
                el = el.child(Icon::new(icon).with_size(px(18.)).text_color(content));
            }
            if let Some(label) = label {
                el = el.child(
                    div()
                        .md3e_type(TypeToken::LabelLarge)
                        .text_color(content)
                        .whitespace_nowrap()
                        .child(label),
                );
            }
            let hover_state = item_state.clone();
            el = el.on_hover(move |hovered, window, cx| {
                let t = Instant::now();
                hover_state.update(cx, |a, _| a.hover.set_hovered(*hovered, t));
                window.refresh();
            });
            let down_layout = layout_state.clone();
            let down_item = item_state.clone();
            let down_bounds = bounds_rc.clone();
            let down_id = id.clone();
            let down_fallbacks = (natural[idx], height);
            el = el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let b = *down_bounds.borrow();
                let w = if b.size.width.as_f32() > 1.0 {
                    b.size.width.as_f32()
                } else {
                    down_fallbacks.0
                };
                let h = if b.size.height.as_f32() > 1.0 {
                    b.size.height.as_f32()
                } else {
                    down_fallbacks.1
                };
                let lx = (event.position.x.as_f32() - b.origin.x.as_f32()).clamp(0.0, w);
                let ly = (event.position.y.as_f32() - b.origin.y.as_f32()).clamp(0.0, h);
                let t = Instant::now();
                down_layout.update(cx, |a, _| a.set_pressed(Some(idx), t));
                down_item.update(cx, |a, _| a.press(lx, ly, w, h, t));
                let _ = &down_id;
                window.refresh();
            });
            let release_layout = layout_state.clone();
            let release_item = item_state.clone();
            let release = move |window: &mut Window, cx: &mut App| {
                let t = Instant::now();
                release_layout.update(cx, |a, _| {
                    if a.pressed == Some(idx) {
                        a.set_pressed(None, t);
                    }
                });
                release_item.update(cx, |a, _| a.release(t));
                window.refresh();
            };
            let release_up = release.clone();
            el = el.on_mouse_up(MouseButton::Left, move |_, window, cx| {
                release_up(window, cx);
            });
            el = el.on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                release(window, cx);
            });
            let handler = on_select.clone();
            let focus_for_click = focus_handle.clone();
            el = el.on_click(move |_event, window, cx| {
                window.focus(&focus_for_click, cx);
                if let Some(h) = handler.as_ref() {
                    h(idx, window, cx);
                }
            });
            let handler = on_select.clone();
            el = el.on_key_down(move |event, window, cx| {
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
                tl.max(tr).max(br).max(bl),
                2.0,
                tokens.secondary,
                window,
                cx,
            ) {
                el = el.child(ring);
            }
            row = row.child(el);
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::group_press_deltas;

    #[test]
    fn group_press_expands_pressed_item_and_shrinks_neighbours_with_padding_cap() {
        let natural = [60.0, 80.0, 60.0];
        let limits = [24.0, 24.0, 24.0];
        let deltas = group_press_deltas(&natural, &limits, Some(1), 0.15);
        // grow = 80*0.15 = 12; two neighbours each -6, pressed +12.
        assert!((deltas[0] + 6.0).abs() < 1e-4);
        assert!((deltas[2] + 6.0).abs() < 1e-4);
        assert!((deltas[1] - 12.0).abs() < 1e-4);
        // Edge item with a single neighbour: grow 9, neighbour capped at 4.
        let deltas = group_press_deltas(&[60.0, 80.0, 60.0], &[4.0, 24.0, 24.0], Some(0), 0.15);
        assert!((deltas[0] - 4.0).abs() < 1e-4);
        assert!((deltas[1] + 4.0).abs() < 1e-4);
        // Single item grows itself fully.
        let deltas = group_press_deltas(&[100.0], &[24.0], Some(0), 0.15);
        assert!((deltas[0] - 15.0).abs() < 1e-4);
        // Released: all zero.
        assert_eq!(
            group_press_deltas(&[60.0, 80.0], &[24.0, 24.0], None, 0.15),
            vec![0.0, 0.0]
        );
    }
}
