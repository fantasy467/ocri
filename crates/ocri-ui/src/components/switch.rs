//! Compact desktop MD3E switch: 40x22 track (radius 11), no outline border.
//! Off knob 12px@x5, on knob 16px@x21, pressed knob 18px (@x2 off / @x19 on).
//!
//! Three independent springs ported from CirrusMusic `ui/controls/Switch.qml`
//! (MIT License, https://github.com/Guang233/CirrusMusic):
//! - `selection` (default effects, 380/0.8): drives track color and knob color
//!   through one linear RGBA mix;
//! - `position` (expressive fast spatial, 800/0.6, threshold 0.002): drives knob x;
//! - `handle` (expressive fast spatial, 800/0.6, threshold 0.05): drives knob diameter
//!   including the pressed growth to 18px.

use crate::components::focus_ring;
use crate::components::interaction::HoverMotion;
use crate::components::state_layer::{layer_overlay, RoundedRadii};
use crate::theme::animation::{clamp01, color_lerp, trace_motion, Spring};
use crate::theme::tokens::{motion, ColorTokens};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseDownHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

const TRACK_W: f32 = 40.0;
const TRACK_H: f32 = 22.0;
const POSITION_THRESHOLD: f32 = 0.002;
const HANDLE_THRESHOLD: f32 = 0.05;

struct SwitchAnim {
    selection: Spring,
    position: Spring,
    handle: Spring,
}

impl SwitchAnim {
    fn new(on: bool) -> Self {
        let mix = if on { 1.0 } else { 0.0 };
        let x = if on { 21.0 } else { 5.0 };
        let size = if on { 16.0 } else { 12.0 };
        Self {
            selection: Spring::settled_with_threshold(
                mix,
                motion::effects::DEFAULT_EFFECTS,
                Spring::DEFAULT_POSITION_THRESHOLD,
            ),
            position: Spring::settled_with_threshold(
                x,
                motion::expressive::FAST_SPATIAL,
                POSITION_THRESHOLD,
            ),
            handle: Spring::settled_with_threshold(
                size,
                motion::expressive::FAST_SPATIAL,
                HANDLE_THRESHOLD,
            ),
        }
    }

    fn sync_targets(&mut self, on: bool, pressed: bool, now: Instant) {
        let target_x = if pressed {
            if on {
                19.0
            } else {
                2.0
            }
        } else if on {
            21.0
        } else {
            5.0
        };
        let target_size = if pressed {
            18.0
        } else if on {
            16.0
        } else {
            12.0
        };
        let target_mix = if on { 1.0 } else { 0.0 };
        self.selection
            .retarget(target_mix, motion::effects::DEFAULT_EFFECTS, now);
        self.position
            .retarget(target_x, motion::expressive::FAST_SPATIAL, now);
        self.handle
            .retarget(target_size, motion::expressive::FAST_SPATIAL, now);
    }

    fn sample(&mut self, now: Instant) -> SwitchFrame {
        let selection = self.selection.sample(now);
        let x = self.position.sample(now);
        let size = self.handle.sample(now);
        SwitchFrame {
            selection,
            x,
            size,
            active: self.selection.is_active(now)
                || self.position.is_active(now)
                || self.handle.is_active(now),
        }
    }
}

struct SwitchFrame {
    selection: f32,
    x: f32,
    size: f32,
    active: bool,
}

pub struct Switch {
    id: SharedString,
    on: bool,
    pressed: bool,
    on_click: Option<ClickHandler>,
    on_mouse_down: Option<MouseDownHandler>,
}

impl Switch {
    pub fn new(id: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            pressed: false,
            on_click: None,
            on_mouse_down: None,
        }
    }

    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = pressed;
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

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("md3e-switch-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        let anim_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-switch-motion-{}", self.id)),
                cx,
                |_, cx| cx.new(|_| SwitchAnim::new(self.on)),
            )
            .read(cx)
            .clone();
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-switch-hover-{}", self.id)),
                cx,
                |_, cx| cx.new(|_| HoverMotion::new()),
            )
            .read(cx)
            .clone();

        let on = self.on;
        let pressed = self.pressed;
        let now = Instant::now();
        let frame = anim_state.update(cx, |a, _| {
            a.sync_targets(on, pressed, now);
            a.sample(now)
        });
        let (hover_alpha, hover_active) = hover_state.update(cx, |h, _| h.layer_alpha(now));
        if frame.active || hover_active {
            window.request_animation_frame();
        }

        // One linear RGBA mix drives both track and knob colors.
        let selection = clamp01(frame.selection);
        let track_color = color_lerp(tokens.outline_variant, tokens.primary, selection);
        let knob_color = color_lerp(tokens.outline, tokens.on_primary, selection);
        let knob_size = frame.size.clamp(10.0, 20.0);
        let knob_x = frame.x.clamp(0.0, (TRACK_W - knob_size).max(0.0));
        let knob_y = (TRACK_H - knob_size) / 2.0;
        if frame.active {
            trace_motion("switch", || {
                format!(
                    "id={} selection={:.5} x_raw={:.5} x={:.4} size_raw={:.5} size={:.4}",
                    self.id, frame.selection, frame.x, knob_x, frame.size, knob_size
                )
            });
        }

        let mut base = div()
            .id(self.id.clone())
            .relative()
            .w(px(TRACK_W))
            .h(px(TRACK_H))
            .rounded(px(TRACK_H * 0.5))
            .bg(track_color)
            .cursor_pointer()
            .track_focus(&focus_handle);
        if hover_alpha > 0.0001 {
            base = base.child(layer_overlay(
                RoundedRadii::all(TRACK_H * 0.5),
                tokens.on_surface,
                hover_alpha,
            ));
        }
        base = base.child(
            div()
                .absolute()
                .left(px(knob_x))
                .top(px(knob_y))
                .w(px(knob_size))
                .h(px(knob_size))
                .rounded_full()
                .bg(knob_color),
        );

        let on_click = self.on_click;
        let click_handler = on_click.clone();
        let focus_for_click = focus_handle.clone();
        base = base.on_click(move |event, window, cx| {
            window.focus(&focus_for_click, cx);
            if let Some(handler) = click_handler.as_ref() {
                handler(event, window, cx);
            }
        });
        if let Some(handler) = self.on_mouse_down {
            base = base.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                handler(event, window, cx);
            });
        }
        let hover_for_event = hover_state.clone();
        base = base.on_hover(move |hovered, window, cx| {
            let t = Instant::now();
            hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            window.refresh();
        });
        base = base.on_key_down(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                if let Some(handler) = on_click.as_ref() {
                    handler(&ClickEvent::default(), window, cx);
                }
                cx.stop_propagation();
            }
        });
        if let Some(ring) = focus_ring::render_animated(
            SharedString::from(format!("switch-{}", self.id)),
            is_focused,
            11.0,
            2.0,
            tokens.secondary,
            window,
            cx,
        ) {
            base = base.child(ring);
        }
        base.into_any_element()
    }
}

/// Public atom alias used by Gallery and cross-project consumers.
pub type MdSwitch = Switch;
