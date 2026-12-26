//! Lightweight card loading indicator: 2px indeterminate linear progress bar.
//! No infinite rotating rings.

use crate::theme::tokens::ColorTokens;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Duration;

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
                Animation::new(Duration::from_millis(1250)).repeat_synced(),
                move |el, t| {
                    let eased = if t < 0.5 {
                        4.0 * t * t * t
                    } else {
                        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                    };
                    el.left(relative(-0.25 + eased * 1.25))
                },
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
