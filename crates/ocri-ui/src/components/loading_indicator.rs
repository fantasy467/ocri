//! Lightweight card loading indicator: 2px indeterminate linear progress bar.
//! No infinite rotating rings.

use crate::theme::tokens::ColorTokens;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Duration;

/// Period of the indeterminate 2px linear bar.
pub const LINEAR_SWEEP_MS: u64 = 1250;
/// Bar width as a fraction of the track width.
pub const LINEAR_BAR_FRACTION: f32 = 0.25;

/// Eased progress 0..1 for a full 1250ms cycle (smooth ease-in-out).
pub fn linear_sweep_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Left edge (in track-width fractions) of the 25% bar at cycle progress `t`.
///
/// Starts at -0.25 (bar's right edge at the track's left edge) and ends at 1.0
/// (bar's left edge at the track's right edge), so the bar sweeps the entire
/// container width instead of stopping early.
pub fn linear_sweep_left(t: f32) -> f32 {
    -LINEAR_BAR_FRACTION + linear_sweep_ease(t) * (1.0 + LINEAR_BAR_FRACTION)
}

/// 0..=1 coverage of the track swept by the bar at progress `t`.
pub fn linear_sweep_coverage(t: f32) -> f32 {
    let left = linear_sweep_left(t);
    let right = left + LINEAR_BAR_FRACTION;
    (right.clamp(0.0, 1.0) - left.clamp(0.0, 1.0)).max(0.0)
}

pub struct LoadingIndicator {
    id: SharedString,
    tokens: ColorTokens,
}

impl LoadingIndicator {
    pub fn linear(id: impl Into<SharedString>, tokens: ColorTokens) -> Self {
        Self {
            id: id.into(),
            tokens,
        }
    }

    pub fn render(self) -> AnyElement {
        let tokens = self.tokens;
        let anim_id = SharedString::from(format!("md3e-linear-indicator-{}", self.id));
        // 滑块宽度占轨道 25%，按容器实际宽度动态换算：从 -25%（完全移出左侧）
        // 扫到 100%（左边缘抵达右边界，整块滑块完全移出右侧），由轨道 overflow_hidden 裁切。
        let bar = div()
            .absolute()
            .top(px(0.))
            .left(relative(-0.25))
            .h(px(2.))
            .w(relative(0.25))
            .rounded(px(2.))
            .bg(tokens.primary)
            .with_animation(
                anim_id,
                Animation::new(Duration::from_millis(LINEAR_SWEEP_MS)).repeat_synced(),
                move |el, t| el.left(relative(linear_sweep_left(t as f32))),
            );
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .h(px(2.))
            .overflow_hidden()
            .rounded_tl(px(12.))
            .rounded_tr(px(12.))
            .bg(tokens.surface_container_highest)
            .child(bar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{linear_sweep_coverage, linear_sweep_left, LINEAR_BAR_FRACTION};

    #[test]
    fn linear_bar_sweeps_full_container_width() {
        // Start fully outside left, end fully outside right.
        let start = linear_sweep_left(0.0);
        let end = linear_sweep_left(1.0);
        assert!((start + LINEAR_BAR_FRACTION).abs() < 1e-5, "start={start}");
        assert!((end - 1.0).abs() < 1e-5, "end={end}");
        // 整段行程单调且中段覆盖整个容器宽度。
        let mut prev = start;
        for i in 1..=1000 {
            let t = i as f32 / 1000.0;
            let x = linear_sweep_left(t);
            assert!(x >= prev - 1e-5, "sweep must be monotonic at t={t}");
            prev = x;
        }
        assert!((linear_sweep_coverage(0.5) - 1.0).abs() < 1e-4);
        assert_eq!(linear_sweep_coverage(0.0), 0.0);
        assert_eq!(linear_sweep_coverage(1.0), 0.0);
    }
}

/// Public atom alias used by Gallery and cross-project consumers.
pub type MdLoadingIndicator = LoadingIndicator;
