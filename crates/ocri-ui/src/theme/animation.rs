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
///
/// Delegates to the stateless CirrusMusic-compatible engine in `theme::spring`.
pub fn spring_eval(spec: SpringSpec, from: f32, to: f32, v0: f32, t: f32) -> (f32, f32) {
    if spec.stiffness <= f32::EPSILON {
        return (to, 0.0);
    }
    let s = crate::theme::spring::spring_advance(
        f64::from(spec.stiffness),
        f64::from(spec.damping_ratio),
        crate::theme::spring::SpringState {
            displacement: f64::from(from - to),
            velocity: f64::from(v0),
        },
        f64::from(t.max(0.0)),
    );
    (to + s.displacement as f32, s.velocity as f32)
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
    /// Displacement threshold below which this spring counts as settled.
    pub position_threshold: f32,
}

impl Spring {
    pub const DEFAULT_POSITION_THRESHOLD: f32 = 0.0015;

    pub fn settled(value: f32, spec: SpringSpec) -> Self {
        Self::settled_with_threshold(value, spec, Self::DEFAULT_POSITION_THRESHOLD)
    }

    /// Settled spring with a custom displacement threshold (e.g. Switch handle 0.05).
    pub fn settled_with_threshold(value: f32, spec: SpringSpec, threshold: f32) -> Self {
        Self {
            spec,
            start_time: Instant::now(),
            from: value,
            to: value,
            initial_velocity: 0.0,
            current: value,
            current_velocity: 0.0,
            position_threshold: threshold.max(0.0),
        }
    }

    pub fn new(from: f32, to: f32, spec: SpringSpec, now: Instant) -> Self {
        Self::new_with_threshold(from, to, spec, now, Self::DEFAULT_POSITION_THRESHOLD)
    }

    pub fn new_with_threshold(
        from: f32,
        to: f32,
        spec: SpringSpec,
        now: Instant,
        threshold: f32,
    ) -> Self {
        let current = from;
        Self {
            spec,
            start_time: now,
            from,
            to,
            initial_velocity: 0.0,
            current,
            current_velocity: 0.0,
            position_threshold: threshold.max(0.0),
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
        let velocity_threshold = (self.position_threshold * 0.5).max(0.02);
        (self.to - x).abs() > self.position_threshold || v.abs() > velocity_threshold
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

#[cfg(test)]
mod tests {
    use super::{spring_eval, Spring};
    use crate::theme::tokens::motion;
    use std::time::{Duration, Instant};

    #[test]
    fn spring_eval_matches_stateless_engine_and_preserves_interrupt_velocity() {
        let spec = motion::expressive::FAST_SPATIAL;
        let (x, v) = spring_eval(spec, 0.0, 1.0, 0.0, 0.05);
        assert!(x > 0.0 && x < 1.0);
        assert!(v > 0.0);
        let now = Instant::now();
        let mut s = Spring::new(0.0, 1.0, spec, now);
        let mid = s.sample(now + Duration::from_millis(50));
        let mid_v = s.current_velocity;
        s.retarget(0.2, spec, now + Duration::from_millis(50));
        assert!(
            (s.initial_velocity - mid_v).abs() < 1e-6,
            "velocity must be preserved on retarget"
        );
        assert!((s.from - mid).abs() < 1e-6);
        assert_eq!(s.to, 0.2);
    }

    #[test]
    fn settle_threshold_is_respected() {
        let now = Instant::now();
        let mut s = Spring::settled_with_threshold(0.0, motion::expressive::FAST_SPATIAL, 0.05);
        s.retarget(1.0, motion::expressive::FAST_SPATIAL, now);
        // 约 0.1s 后位移已 >0.95 附近，但对 0.05 阈值应比默认 0.0015 更早收敛。
        let active_at_150ms = s.is_active(now + Duration::from_millis(150));
        let mut strict = Spring::settled(0.0, motion::expressive::FAST_SPATIAL);
        strict.retarget(1.0, motion::expressive::FAST_SPATIAL, now);
        let strict_at_150ms = strict.is_active(now + Duration::from_millis(150));
        assert!(!active_at_150ms || strict_at_150ms);
    }
}
