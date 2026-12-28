//! `MdSelect` atom: compact 34px trigger with no border/shadow, plus an animated
//! floating menu (scale 0.85→1.0, y −6→0, fade with FAST_EFFECTS/FAST_SPATIAL springs).
//!
//! The menu is rendered as a deferred overlay sibling by the caller so it can
//! escape scrolling/clipping ancestors; see `SelectMenuAnim` for persistent motion.

use crate::components::lang_select::{render_lang_menu_with_width, LangMenuFrame, LangTrigger};
use crate::theme::animation::{ease_out_cubic, Spring};
use crate::theme::tokens::{motion, ColorTokens};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

pub type SelectMenuFrame = LangMenuFrame;

/// Persistent open/close motion for a floating select menu.
pub struct SelectMenuAnim {
    scale: Spring,
    y: Spring,
    opacity: Spring,
    closing_at: Option<Instant>,
    opacity_at_close: f32,
}

impl SelectMenuAnim {
    pub fn new() -> Self {
        Self {
            scale: Spring::settled(1.0, motion::standard::FAST_SPATIAL),
            y: Spring::settled(1.0, motion::standard::FAST_SPATIAL),
            opacity: Spring::settled(1.0, motion::effects::FAST_EFFECTS),
            closing_at: None,
            opacity_at_close: 1.0,
        }
    }

    pub fn open(&mut self, now: Instant) {
        self.closing_at = None;
        self.scale = Spring::new(0.0, 1.0, motion::standard::FAST_SPATIAL, now);
        self.y = Spring::new(0.0, 1.0, motion::standard::FAST_SPATIAL, now);
        self.opacity = Spring::new(0.0, 1.0, motion::effects::FAST_EFFECTS, now);
    }

    pub fn close(&mut self, now: Instant) {
        if self.closing_at.is_some() {
            return;
        }
        let current = self.sample(now).map(|f| f.opacity).unwrap_or(0.0);
        self.closing_at = Some(now);
        self.opacity_at_close = current;
    }

    pub fn is_closing(&self) -> bool {
        self.closing_at.is_some()
    }

    pub fn sample(&mut self, now: Instant) -> Option<SelectMenuFrame> {
        if let Some(closed_at) = self.closing_at {
            let secs = now.saturating_duration_since(closed_at).as_secs_f32();
            let total = motion::MENU_CLOSE_MS as f32 / 1000.0;
            if secs >= total {
                self.closing_at = None;
                return None;
            }
            let sp = self.scale.sample(now);
            let yp = self.y.sample(now);
            return Some(SelectMenuFrame {
                scale: motion::MENU_SCALE_FROM
                    + (motion::MENU_SCALE_TO - motion::MENU_SCALE_FROM) * sp,
                y: motion::MENU_Y_FROM * (1.0 - yp),
                opacity: (self.opacity_at_close * (1.0 - secs / total)).clamp(0.0, 1.0),
                active: true,
            });
        }
        let sp = self.scale.sample(now);
        let yp = self.y.sample(now);
        let op = self.opacity.sample(now);
        Some(SelectMenuFrame {
            scale: motion::MENU_SCALE_FROM + (motion::MENU_SCALE_TO - motion::MENU_SCALE_FROM) * sp,
            y: motion::MENU_Y_FROM * (1.0 - yp),
            opacity: op.clamp(0.0, 1.0),
            active: self.scale.is_active(now)
                || self.y.is_active(now)
                || self.opacity.is_active(now),
        })
    }
}

impl Default for SelectMenuAnim {
    fn default() -> Self {
        Self::new()
    }
}

/// Compact select trigger. Pure card surface, 34px, 8px radius, no border/shadow.
pub struct MdSelect {
    trigger: LangTrigger,
}

impl MdSelect {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, open: bool) -> Self {
        Self {
            trigger: LangTrigger::new(id, label, open),
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.trigger = self.trigger.on_click(handler);
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        self.trigger.render(tokens, window, cx)
    }
}

/// Floating select menu with the light single-layer shadow and spring scale/fade.
pub fn render_select_menu(
    id: impl Into<SharedString>,
    tokens: &ColorTokens,
    items: &[(SharedString, SharedString)],
    selected_key: &str,
    frame: SelectMenuFrame,
    width: f32,
    on_pick: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    render_lang_menu_with_width(
        id,
        tokens,
        items,
        selected_key,
        frame,
        width,
        on_pick,
        window,
        cx,
    )
}

/// Opening progress curve used when an external owner animates the menu.
pub fn menu_scale(progress: f32) -> f32 {
    motion::MENU_SCALE_FROM + (motion::MENU_SCALE_TO - motion::MENU_SCALE_FROM) * progress
}

/// Close opacity curve: linear fade over MENU_CLOSE_MS.
pub fn menu_close_opacity(alpha_at_close: f32, elapsed_secs: f32) -> f32 {
    let total = motion::MENU_CLOSE_MS as f32 / 1000.0;
    (alpha_at_close * (1.0 - elapsed_secs / total)).clamp(0.0, 1.0)
}

/// Small pure helper retained for callers that want eased backdrop dimming.
pub fn backdrop_alpha(elapsed_secs: f32, duration_secs: f32) -> f32 {
    ease_out_cubic((elapsed_secs / duration_secs.max(0.001)).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::{backdrop_alpha, menu_close_opacity, menu_scale};

    #[test]
    fn select_menu_curves_follow_motion_tokens() {
        assert!((menu_scale(0.0) - 0.85).abs() < 1e-5);
        assert!((menu_scale(1.0) - 1.0).abs() < 1e-5);
        assert!((menu_close_opacity(1.0, 0.0) - 1.0).abs() < 1e-5);
        assert_eq!(menu_close_opacity(1.0, 0.1001), 0.0);
        assert_eq!(backdrop_alpha(0.0, 0.1), 0.0);
        assert_eq!(backdrop_alpha(0.2, 0.1), 1.0);
    }
}
