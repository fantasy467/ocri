//! Keyboard-only 3px FocusRing with persistent FAST_EFFECTS opacity fade.

use crate::theme::animation::Spring;
use crate::theme::input_mode;
use crate::theme::tokens::motion;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Instant;

struct FocusAnim {
    opacity: Spring,
}

pub fn should_show(is_focused: bool) -> bool {
    is_focused && input_mode::keyboard_focus_mode()
}

/// 渲染 3px secondary 焦点环，透明度使用 FAST_EFFECTS (3800, 1.0) 弹簧过渡。
/// 仅 keyboard_focus_mode 为真且控件聚焦时目标为 1；鼠标点击时平滑回到 0。
pub fn render_animated(
    id: impl Into<SharedString>,
    is_focused: bool,
    container_radius: f32,
    offset: f32,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let key = SharedString::from(format!("md3e-focus-opacity-{}", id.into()));
    let state = window
        .use_keyed_state(key, cx, |_, cx| {
            cx.new(|_| FocusAnim {
                opacity: Spring::settled(0.0, motion::effects::FAST_EFFECTS),
            })
        })
        .read(cx)
        .clone();
    let now = Instant::now();
    let target = if should_show(is_focused) { 1.0 } else { 0.0 };
    let (opacity, active) = state.update(cx, |anim, _| {
        anim.opacity
            .retarget(target, motion::effects::FAST_EFFECTS, now);
        let value = anim.opacity.sample(now);
        (value, anim.opacity.is_active(now))
    });
    if active {
        window.request_animation_frame();
    }
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.001 {
        return None;
    }
    let inset = -offset;
    let radius = if offset < 0.0 {
        (container_radius - 2.0).max(0.0)
    } else {
        (container_radius + 5.0).max(0.0)
    };
    Some(
        div()
            .absolute()
            .top(px(inset))
            .bottom(px(inset))
            .left(px(inset))
            .right(px(inset))
            .rounded(px(radius))
            .border(px(3.))
            .border_color(color)
            .opacity(opacity)
            .into_any_element(),
    )
}
