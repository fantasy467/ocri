//! Compact desktop MD3E switch: 40x22 track (radius 11), no outline border.
//! Off knob 12px@x5, on knob 16px@x21, pressed knob 18px (@x2 off / @x19 on).
//! knob_x / knob_size / track color / knob color all animate together (4-item sync spring).

use crate::components::focus_ring;
use crate::components::interaction::HoverMotion;
use crate::theme::animation::{clamp01, color_lerp, trace_motion, Spring};
use crate::theme::tokens::{motion, ColorTokens};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseDownHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

struct SwitchAnim {
    x: Spring,
    size: Spring,
    track_mix: Spring,
    knob_mix: Spring,
}

impl SwitchAnim {
    fn new(on: bool) -> Self {
        let spec = motion::standard::FAST_SPATIAL;
        let x = if on { 21.0 } else { 5.0 };
        let size = if on { 16.0 } else { 12.0 };
        let mix = if on { 1.0 } else { 0.0 };
        Self {
            x: Spring::settled(x, spec),
            size: Spring::settled(size, spec),
            track_mix: Spring::settled(mix, spec),
            knob_mix: Spring::settled(mix, spec),
        }
    }

    fn sync_targets(&mut self, on: bool, pressed: bool, now: Instant) {
        let spec = motion::standard::FAST_SPATIAL;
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
        let mix = if on { 1.0 } else { 0.0 };
        self.x.retarget(target_x, spec, now);
        self.size.retarget(target_size, spec, now);
        self.track_mix.retarget(mix, spec, now);
        self.knob_mix.retarget(mix, spec, now);
    }

    fn sample(&mut self, now: Instant) -> SwitchFrame {
        let x = self.x.sample(now);
        let size = self.size.sample(now);
        let track_mix = self.track_mix.sample(now);
        let knob_mix = self.knob_mix.sample(now);
        SwitchFrame {
            x,
            size,
            track_mix,
            knob_mix,
            active: self.x.is_active(now)
                || self.size.is_active(now)
                || self.track_mix.is_active(now)
                || self.knob_mix.is_active(now),
        }
    }
}

struct SwitchFrame {
    x: f32,
    size: f32,
    track_mix: f32,
    knob_mix: f32,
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

        let mix = clamp01(frame.track_mix);
        let track_color = color_lerp(tokens.outline_variant, tokens.primary, mix);
        let knob_color = color_lerp(tokens.outline, tokens.on_primary, clamp01(frame.knob_mix));
        let knob_size = frame.size.clamp(10.0, 20.0);
        let knob_x = frame.x.clamp(0.0, (40.0 - knob_size).max(1.0));
        let knob_y = (22.0 - knob_size) / 2.0;
        if frame.active {
            trace_motion("switch", || {
                format!(
                    "id={} x_raw={:.5} x={:.4} size_raw={:.5} size={:.4} track_mix={:.5} knob_mix={:.5}",
                    self.id, frame.x, knob_x, frame.size, knob_size, frame.track_mix, frame.knob_mix
                )
            });
        }

        let mut base = div()
            .id(self.id.clone())
            .relative()
            .w(px(40.))
            .h(px(22.))
            .rounded(px(11.))
            .bg(track_color)
            .cursor_pointer()
            .track_focus(&focus_handle);
        if hover_alpha > 0.0001 {
            base = base.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .w(px(40.))
                    .h(px(22.))
                    .rounded(px(11.))
                    .bg(tokens.on_surface.opacity(hover_alpha)),
            );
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
