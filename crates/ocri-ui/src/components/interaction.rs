//! Persistent interaction motion state (hover layer, press rebound, ripple, row radius).
//! Every field lives in a keyed `Entity`; render only samples time-based values.

use crate::theme::animation::{clamp01, ease_out_cubic, lerp, Spring};
use crate::theme::tokens::{motion, StateLayer};
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct HoverMotion {
    pub hovered: bool,
    pub hover: Spring,
}

impl HoverMotion {
    pub fn new() -> Self {
        Self {
            hovered: false,
            hover: Spring::settled(0.0, motion::effects::FAST_EFFECTS),
        }
    }

    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        self.hover.retarget(
            if hovered { 1.0 } else { 0.0 },
            motion::effects::FAST_EFFECTS,
            now,
        );
    }

    /// Returns `(progress, active)`; progress may slightly overshoot for spatial springs.
    pub fn sample(&mut self, now: Instant) -> (f32, bool) {
        let value = self.hover.sample(now);
        (value, self.hover.is_active(now))
    }

    pub fn layer_alpha(&mut self, now: Instant) -> (f32, bool) {
        let (progress, active) = self.sample(now);
        (StateLayer::HOVER * clamp01(progress), active)
    }
}

/// List row hover: FAST_EFFECTS 0..0.08 layer + EXPRESSIVE_FAST_SPATIAL 4px -> 12px radius.
#[derive(Clone, Copy, Debug)]
pub struct RowHoverMotion {
    pub hovered: bool,
    pub layer: Spring,
    pub radius: Spring,
}

impl RowHoverMotion {
    pub fn new() -> Self {
        Self {
            hovered: false,
            layer: Spring::settled(0.0, motion::effects::FAST_EFFECTS),
            radius: Spring::settled(0.0, motion::expressive::FAST_SPATIAL),
        }
    }

    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        let hover_target = if hovered { 1.0 } else { 0.0 };
        self.layer
            .retarget(hover_target, motion::effects::FAST_EFFECTS, now);
        self.radius
            .retarget(hover_target, motion::expressive::FAST_SPATIAL, now);
    }

    /// `(layer_alpha, radius_spring, active)`; radius_spring 0=base 4px, 1=12px (may overshoot slightly).
    pub fn sample(&mut self, now: Instant) -> (f32, f32, bool) {
        let l = self.layer.sample(now);
        let r = self.radius.sample(now);
        let active = self.layer.is_active(now) || self.radius.is_active(now);
        (StateLayer::HOVER * clamp01(l), r, active)
    }
}

impl Default for HoverMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for RowHoverMotion {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    pub origin_x: f32,
    pub origin_y: f32,
    pub start_radius: f32,
    pub max_radius: f32,
    pub start_time: Instant,
    pub release_time: Option<Instant>,
    pub alpha_at_release: f32,
}

impl Ripple {
    pub fn new(origin_x: f32, origin_y: f32, width: f32, height: f32, now: Instant) -> Self {
        let w = width.max(1.0);
        let h = height.max(1.0);
        let ox = origin_x.clamp(0.0, w);
        let oy = origin_y.clamp(0.0, h);
        let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
        let farthest = corners
            .iter()
            .map(|(cx, cy)| ((ox - cx).powi(2) + (oy - cy).powi(2)).sqrt())
            .fold(0.0_f32, f32::max);
        Self {
            origin_x: ox,
            origin_y: oy,
            start_radius: w.max(h) * motion::RIPPLE_START_RADIUS_RATIO,
            max_radius: farthest + motion::RIPPLE_END_PADDING,
            start_time: now,
            release_time: None,
            alpha_at_release: 0.0,
        }
    }

    pub fn radius_alpha(&self, now: Instant) -> (f32, f32) {
        let secs = now.saturating_duration_since(self.start_time).as_secs_f32();
        let grow = ease_out_cubic(secs / (motion::RIPPLE_GROW_MS / 1000.0));
        let radius = lerp(self.start_radius, self.max_radius, grow);
        let alpha_in = clamp01(secs / (motion::RIPPLE_FADE_IN_MS / 1000.0)) * StateLayer::PRESSED;
        let alpha = match self.release_time {
            None => alpha_in,
            Some(released) => {
                let out = clamp01(
                    now.saturating_duration_since(released).as_secs_f32()
                        / (motion::RIPPLE_FADE_OUT_MS / 1000.0),
                );
                self.alpha_at_release * (1.0 - out)
            }
        };
        (radius, alpha)
    }

    pub fn needs_frames(&self, now: Instant) -> bool {
        if let Some(released) = self.release_time {
            now.saturating_duration_since(released).as_secs_f32()
                < motion::RIPPLE_FADE_OUT_MS / 1000.0
        } else {
            let secs = now.saturating_duration_since(self.start_time).as_secs_f32();
            secs < (motion::RIPPLE_GROW_MS.max(motion::RIPPLE_FADE_IN_MS) / 1000.0)
        }
    }

    pub fn is_done(&self, now: Instant) -> bool {
        self.release_time.is_some() && !self.needs_frames(now)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RippleFrame {
    pub origin_x: f32,
    pub origin_y: f32,
    pub radius: f32,
    pub alpha: f32,
}

#[derive(Debug)]
pub struct ButtonMotion {
    pub hovered: bool,
    pub pressed: bool,
    pub hover: Spring,
    pub press: Spring,
    pub ripple: Option<Ripple>,
}

impl ButtonMotion {
    pub fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            hover: Spring::settled(0.0, motion::effects::FAST_EFFECTS),
            press: Spring::settled(0.0, motion::expressive::FAST_SPATIAL),
            ripple: None,
        }
    }

    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        self.hover.retarget(
            if hovered { 1.0 } else { 0.0 },
            motion::effects::FAST_EFFECTS,
            now,
        );
    }

    pub fn press(&mut self, origin_x: f32, origin_y: f32, width: f32, height: f32, now: Instant) {
        self.pressed = true;
        self.press
            .retarget(1.0, motion::expressive::FAST_SPATIAL, now);
        // Ripple is created lazily on first pointer down.
        self.ripple = Some(Ripple::new(origin_x, origin_y, width, height, now));
    }

    pub fn release(&mut self, now: Instant) {
        if !self.pressed && self.ripple.is_none() {
            return;
        }
        self.pressed = false;
        self.press
            .retarget(0.0, motion::expressive::FAST_SPATIAL, now);
        if let Some(ripple) = self.ripple.as_mut() {
            if ripple.release_time.is_none() {
                let (_, alpha) = ripple.radius_alpha(now);
                ripple.release_time = Some(now);
                ripple.alpha_at_release = alpha;
            }
        }
    }

    /// Sample and persist all spring/ripple values. Returns active flag for request_animation_frame.
    pub fn sample(&mut self, now: Instant) -> ButtonMotionFrame {
        let hover = self.hover.sample(now);
        let press = self.press.sample(now);
        if let Some(ripple) = self.ripple.as_ref() {
            if ripple.is_done(now) {
                self.ripple = None;
            }
        }
        let ripple_frames = self.ripple.as_ref().map(|r| {
            let (radius, alpha) = r.radius_alpha(now);
            RippleFrame {
                origin_x: r.origin_x,
                origin_y: r.origin_y,
                radius,
                alpha,
            }
        });
        let active = self.hover.is_active(now)
            || self.press.is_active(now)
            || self
                .ripple
                .as_ref()
                .map(|r| r.needs_frames(now))
                .unwrap_or(false);
        ButtonMotionFrame {
            hover_alpha: StateLayer::HOVER * clamp01(hover),
            press,
            ripple: ripple_frames,
            active,
        }
    }
}

impl Default for ButtonMotion {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ButtonMotionFrame {
    pub hover_alpha: f32,
    /// 0 = resting pill radius (h/2), 1 = pressed 8px radius; under-damped spring overshoots >1.
    pub press: f32,
    pub ripple: Option<RippleFrame>,
    pub active: bool,
}

/// 按钮按压圆角：h/2 -> 8，使用 EXPRESSIVE_FAST_SPATIAL 弹簧（含轻微过冲回弹）。
pub fn pressed_radius(rest_radius: f32, press_spring: f32) -> f32 {
    rest_radius + (8.0 - rest_radius) * press_spring
}
