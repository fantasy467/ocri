//! Persistent MD3E spring/tween math shared by components and views.
//!
//! All runtime motion state (`start_time`, `from`, `to`, `velocity`, `current`) lives in the
//! owning `Entity`/`TranslateApp`; render code only samples that state. While any spring is
//! active the view asks GPUI for the next animation frame instead of rebuilding transient IDs.

use super::tokens::SpringSpec;
use gpui_kit::*;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Analytic closed-form solution for a unit-mass damped spring:
/// x'' + 2*zeta*omega*x' + omega^2*x = 0, omega = sqrt(stiffness).
/// Returns `(position, velocity)` at elapsed `t` seconds from `(from, v0)` toward `to`.
pub fn spring_eval(spec: SpringSpec, from: f32, to: f32, v0: f32, t: f32) -> (f32, f32) {
    let t = t.max(0.0);
    let w = spec.stiffness.sqrt();
    let z = spec.damping_ratio;
    let d0 = from - to; // relative displacement from target
    if w <= f32::EPSILON {
        return (to, 0.0);
    }
    if (z - 1.0).abs() < 1e-4 {
        // Critically damped.
        let c = v0 + w * d0;
        let e = (-w * t).exp();
        let x = (d0 + c * t) * e;
        let v = (c - w * (d0 + c * t)) * e;
        (to + x, v)
    } else if z < 1.0 {
        // Under-damped (produces the visible slight overshoot).
        let wd = w * (1.0 - z * z).sqrt();
        let a = d0;
        let b = (v0 + z * w * d0) / wd;
        let e = (-z * w * t).exp();
        let cos = (wd * t).cos();
        let sin = (wd * t).sin();
        let x = e * (a * cos + b * sin);
        let v = e * (-z * w * (a * cos + b * sin) + (-a * wd * sin + b * wd * cos));
        (to + x, v)
    } else {
        // Over-damped.
        let s = w * (z * z - 1.0).sqrt();
        let r1 = -z * w + s;
        let r2 = -z * w - s;
        let a = (v0 - r2 * d0) / (r1 - r2);
        let b = d0 - a;
        let e1 = (r1 * t).exp();
        let e2 = (r2 * t).exp();
        let x = a * e1 + b * e2;
        let v = a * r1 * e1 + b * r2 * e2;
        (to + x, v)
    }
}

/// Persistent spring state. Fields are deliberately public for frame-sampling diagnostics.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub spec: SpringSpec,
    pub start_time: Instant,
    pub from: f32,
    pub to: f32,
    pub initial_velocity: f32,
    pub current: f32,
    pub current_velocity: f32,
}

impl Spring {
    pub fn settled(value: f32, spec: SpringSpec) -> Self {
        Self {
            spec,
            start_time: Instant::now(),
            from: value,
            to: value,
            initial_velocity: 0.0,
            current: value,
            current_velocity: 0.0,
        }
    }

    pub fn new(from: f32, to: f32, spec: SpringSpec, now: Instant) -> Self {
        let current = from;
        Self {
            spec,
            start_time: now,
            from,
            to,
            initial_velocity: 0.0,
            current,
            current_velocity: 0.0,
        }
    }

    fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start_time).as_secs_f32()
    }

    fn evaluate(&self, now: Instant) -> (f32, f32) {
        let dt = self.elapsed(now);
        if dt >= 3.0 {
            return (self.to, 0.0);
        }
        spring_eval(self.spec, self.from, self.to, self.initial_velocity, dt)
    }

    /// Sample and persist `current`/`current_velocity` at `now`.
    pub fn sample(&mut self, now: Instant) -> f32 {
        let (x, v) = self.evaluate(now);
        self.current = x;
        self.current_velocity = v;
        x
    }

    /// Retarget while preserving the current position and velocity for continuous springs.
    pub fn retarget(&mut self, to: f32, spec: SpringSpec, now: Instant) {
        let same_target = (to - self.to).abs() < 1e-4;
        if same_target && spec == self.spec {
            return;
        }
        self.sample(now);
        if (to - self.current).abs() < 1e-4 && self.current_velocity.abs() < 1e-3 {
            self.snap(to, spec, now);
            return;
        }
        self.from = self.current;
        self.initial_velocity = self.current_velocity;
        self.to = to;
        self.spec = spec;
        self.start_time = now;
    }

    pub fn snap(&mut self, value: f32, spec: SpringSpec, now: Instant) {
        self.spec = spec;
        self.start_time = now;
        self.from = value;
        self.to = value;
        self.initial_velocity = 0.0;
        self.current = value;
        self.current_velocity = 0.0;
    }

    /// True while the spring has not converged; callers request an animation frame.
    pub fn is_active(&self, now: Instant) -> bool {
        let dt = self.elapsed(now);
        if dt >= 3.0 {
            return false;
        }
        let (x, v) = self.evaluate(now);
        (self.to - x).abs() > 0.0015 || v.abs() > 0.02
    }
}

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

pub fn color_lerp(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = clamp01(t);
    Hsla {
        h: lerp(a.h, b.h, t),
        s: lerp(a.s, b.s, t),
        l: lerp(a.l, b.l, t),
        a: lerp(a.a, b.a, t),
    }
}

pub fn ms_to_secs(ms: f32) -> Duration {
    Duration::from_secs_f32((ms / 1000.0).max(0.0))
}

/// Debug-only runtime motion trace used by the visual acceptance capture.
/// Enable with `OCRI_UI_MOTION_TRACE=1`; release builds compile to a no-op.
pub fn trace_motion(kind: &str, detail: impl FnOnce() -> String) {
    #[cfg(debug_assertions)]
    {
        static ENABLED: OnceLock<bool> = OnceLock::new();
        if !*ENABLED.get_or_init(|| std::env::var_os("OCRI_UI_MOTION_TRACE").is_some()) {
            return;
        }
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        eprintln!("[MOTION] {ms} {kind} {}", detail());
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (kind, detail);
    }
}
