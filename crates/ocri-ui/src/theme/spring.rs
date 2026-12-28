//! Stateless analytic damped-spring engine.
//!
//! Ported 1:1 from CirrusMusic `ui/theme/spring_math.h`
//! (https://github.com/Guang233/CirrusMusic, MIT License, Copyright (c) 2026 Guang233).
//! `displacement` is measured from the target; retargeting only replaces the target and keeps
//! the current `velocity`, which gives interruption continuity without any extra state.

/// Analytic state of a unit-mass damped harmonic oscillator (displacement measured from target).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringState {
    pub displacement: f64,
    pub velocity: f64,
}

/// Exact closed-form state after `dt_secs` seconds for stiffness `k` and damping ratio `zeta`.
///
/// The three cases (under-damped / critically damped / over-damped) match `springAdvance` in
/// CirrusMusic's `spring_math.h`.
pub fn spring_advance(
    stiffness: f64,
    damping_ratio: f64,
    state: SpringState,
    dt_secs: f64,
) -> SpringState {
    if stiffness <= 0.0 || dt_secs <= 0.0 {
        return state;
    }
    let w = stiffness.sqrt();
    let z = damping_ratio.max(0.0);
    let d0 = state.displacement;
    let v0 = state.velocity;
    let t = dt_secs;
    if (z - 1.0).abs() < 1e-12 {
        // Critically damped.
        let b = v0 + w * d0;
        let e = (-w * t).exp();
        return SpringState {
            displacement: (d0 + b * t) * e,
            velocity: (b - w * (d0 + b * t)) * e,
        };
    }
    if z < 1.0 {
        // Under-damped: produces the visible slight overshoot.
        let wd = w * (1.0 - z * z).sqrt();
        let a = d0;
        let b = (v0 + z * w * d0) / wd;
        let e = (-z * w * t).exp();
        let c = (wd * t).cos();
        let sn = (wd * t).sin();
        return SpringState {
            displacement: e * (a * c + b * sn),
            velocity: e * ((b * wd - a * z * w) * c - (a * wd + b * z * w) * sn),
        };
    }
    // Over-damped.
    let r = w * (z * z - 1.0).sqrt();
    let r1 = -z * w + r;
    let r2 = -z * w - r;
    let c2 = (v0 - r1 * d0) / (r2 - r1);
    let c1 = d0 - c2;
    let e1 = (r1 * t).exp();
    let e2 = (r2 * t).exp();
    SpringState {
        displacement: c1 * e1 + c2 * e2,
        velocity: c1 * r1 * e1 + c2 * r2 * e2,
    }
}

/// Time for a unit step (from -1 toward 0) to stay within `threshold` of the target.
pub fn spring_settle_seconds(stiffness: f64, damping_ratio: f64, threshold: f64) -> f64 {
    if stiffness <= 0.0 {
        return 0.0;
    }
    const STEP: f64 = 0.0005;
    const LIMIT: f64 = 5.0;
    let mut last = 0.0;
    let mut t = 0.0;
    while t < LIMIT {
        let s = spring_advance(
            stiffness,
            damping_ratio,
            SpringState {
                displacement: -1.0,
                velocity: 0.0,
            },
            t,
        );
        if s.displacement.abs() > threshold {
            last = t;
        }
        t += STEP;
    }
    last + STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_damped_reaches_target_accurately() {
        let start = SpringState {
            displacement: 1.0,
            velocity: 0.0,
        };
        let s = spring_advance(800.0, 0.6, start, 0.5);
        assert!(s.displacement.abs() < 0.02, "residual={}", s.displacement);
        // 解析解与逐步数值积分一致（验证分段公式而不是粗略近似）。
        let mut numeric = start;
        let h = 0.0001f64;
        let steps = 5000;
        for _ in 0..steps {
            let a = -800.0 * numeric.displacement - 2.0 * 0.6 * 800.0_f64.sqrt() * numeric.velocity;
            numeric.velocity += a * h;
            numeric.displacement += numeric.velocity * h;
        }
        assert!(
            (numeric.displacement - s.displacement).abs() < 1e-3,
            "analytic={} numeric={}",
            s.displacement,
            numeric.displacement
        );
    }

    #[test]
    fn critical_and_over_damped_closed_forms_are_exact_at_zero() {
        let start = SpringState {
            displacement: -0.75,
            velocity: 1.2,
        };
        for z in [0.6, 1.0, 1.5] {
            let s = spring_advance(380.0, z, start, 0.0);
            assert!((s.displacement - start.displacement).abs() < 1e-12);
            assert!((s.velocity - start.velocity).abs() < 1e-12);
        }
        // 临界阻尼在 z=1 时与欠阻尼 z=1-1e-6、过阻尼 z=1+1e-6 连续。
        let s_crit = spring_advance(200.0, 1.0, start, 0.35);
        let s_under = spring_advance(200.0, 1.0 - 1e-6, start, 0.35);
        let s_over = spring_advance(200.0, 1.0 + 1e-6, start, 0.35);
        assert!((s_crit.displacement - s_under.displacement).abs() < 1e-4);
        assert!((s_crit.displacement - s_over.displacement).abs() < 1e-4);
    }

    #[test]
    fn retarget_keeps_velocity_continuous() {
        // 在未收敛时改变目标：原样保留当前速度，位移只按新目标重算。
        let mid = spring_advance(
            800.0,
            0.6,
            SpringState {
                displacement: 1.0,
                velocity: 0.0,
            },
            0.08,
        );
        assert!(mid.velocity < 0.0, "spring should be moving toward target");
        // 新目标对应的 displacement 变化 = 旧目标 - 新目标；速度不重置为 0。
        let new_disp = mid.displacement + 0.5;
        let after = spring_advance(
            800.0,
            0.6,
            SpringState {
                displacement: new_disp,
                velocity: mid.velocity,
            },
            0.0001,
        );
        assert!(
            (after.velocity - mid.velocity).abs() < 0.2,
            "retarget must preserve inertia: before={} after={}",
            mid.velocity,
            after.velocity
        );
        let settled = spring_settle_seconds(800.0, 0.8, 0.001);
        assert!(settled > 0.05 && settled < 2.0, "settle={settled}");
    }
}
