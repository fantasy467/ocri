//! Compact desktop MD3E tabs: 40px height, 13px/500 labels, no divider line,
//! 2.5px full-cell indicator that slides smoothly in x / width with FAST_SPATIAL spring.

use crate::components::focus_ring;
use crate::components::interaction::HoverMotion;
use crate::theme::animation::{lerp, trace_motion, Spring};
use crate::theme::tokens::{motion, ColorTokens};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

struct TabsAnim {
    selected: usize,
    count: usize,
    from_x: f32,
    to_x: f32,
    from_w: f32,
    to_w: f32,
    progress: Spring,
    hovers: Vec<HoverMotion>,
}

impl TabsAnim {
    fn new(selected: usize, count: usize) -> Self {
        let count = count.max(1);
        let x = selected as f32 / count as f32;
        let w = 1.0 / count as f32;
        Self {
            selected,
            count,
            from_x: x,
            to_x: x,
            from_w: w,
            to_w: w,
            progress: Spring::settled(1.0, motion::standard::FAST_SPATIAL),
            hovers: (0..count).map(|_| HoverMotion::new()).collect(),
        }
    }

    fn sync(&mut self, selected: usize, count: usize, now: Instant) {
        let count = count.max(1);
        if count != self.count {
            *self = Self::new(selected, count);
            return;
        }
        if selected != self.selected {
            let p = self.progress.sample(now);
            let current_x = lerp(self.from_x, self.to_x, p);
            let current_w = lerp(self.from_w, self.to_w, p);
            self.from_x = current_x;
            self.from_w = current_w;
            self.to_x = selected as f32 / count as f32;
            self.to_w = 1.0 / count as f32;
            self.progress = Spring::new(0.0, 1.0, motion::standard::FAST_SPATIAL, now);
            self.selected = selected;
        }
    }

    fn sample(&mut self, now: Instant) -> ((f32, f32, bool), Vec<(f32, bool)>) {
        let p = self.progress.sample(now);
        let x = lerp(self.from_x, self.to_x, p);
        let w = lerp(self.from_w, self.to_w, p);
        let indicator_active = self.progress.is_active(now);
        let hovers = self.hovers.iter_mut().map(|h| h.layer_alpha(now)).collect();
        ((x, w, indicator_active), hovers)
    }
}

pub struct Tabs {
    id: SharedString,
    items: Vec<SharedString>,
    selected: usize,
    on_select: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
}

impl Tabs {
    pub fn new(
        id: impl Into<SharedString>,
        items: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
    ) -> Self {
        Self {
            id: id.into(),
            items: items.into_iter().map(Into::into).collect(),
            selected,
            on_select: None,
        }
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let count = self.items.len().max(1);
        let selected = self.selected;
        let id = self.id.clone();
        let anim = window
            .use_keyed_state(
                SharedString::from(format!("md3e-tabs-motion-{}", self.id)),
                cx,
                |_, cx| cx.new(move |_| TabsAnim::new(selected, count)),
            )
            .read(cx)
            .clone();
        let now = Instant::now();
        let ((indicator_x, indicator_w, indicator_active), hover_frames) =
            anim.update(cx, |a, _| {
                a.sync(selected, count, now);
                a.sample(now)
            });
        if indicator_active || hover_frames.iter().any(|(_, active)| *active) {
            if indicator_active {
                trace_motion("tabs", || {
                    format!(
                        "id={} x_frac={:.6} w_frac={:.6} x_px420={:.3} w_px420={:.3}",
                        id,
                        indicator_x,
                        indicator_w,
                        indicator_x * 420.0,
                        indicator_w * 420.0
                    )
                });
            }
            window.request_animation_frame();
        }

        let mut row = h_flex().relative().w_full().h(px(40.)).bg(tokens.surface);
        for (idx, label) in self.items.into_iter().enumerate() {
            let focus_handle = window
                .use_keyed_state(
                    SharedString::from(format!("md3e-tab-focus-{}-{}", id, idx)),
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone();
            let is_focused = focus_handle.is_focused(window);
            let is_selected = idx == selected;
            let fg = if is_selected {
                tokens.primary
            } else {
                tokens.on_surface_variant
            };
            let (hover_alpha, _) = hover_frames.get(idx).copied().unwrap_or((0.0, false));

            let mut tab = div()
                .id(SharedString::from(format!("md3e-tab-{}-{}", id, idx)))
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(fg)
                .track_focus(&focus_handle);
            if hover_alpha > 0.0001 {
                // Rounded 8px hover state layer inset 4px; no full-cell square block.
                tab = tab.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .left(px(4.))
                        .right(px(4.))
                        .bottom(px(4.))
                        .rounded(px(8.))
                        .bg(tokens.on_surface.opacity(hover_alpha)),
                );
            }
            tab = tab.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .font_weight(FontWeight(crate::fonts::effective_type_weight(500.)))
                    .text_color(fg)
                    .child(label),
            );
            let hover_state = anim.clone();
            let hover_idx = idx;
            tab = tab.on_hover(move |hovered, window, cx| {
                let t = Instant::now();
                hover_state.update(cx, |a, _| {
                    if let Some(h) = a.hovers.get_mut(hover_idx) {
                        h.set_hovered(*hovered, t);
                    }
                });
                window.refresh();
            });
            let on_select = self.on_select.clone();
            let focus_for_click = focus_handle.clone();
            tab = tab.on_click(move |_, window, cx| {
                window.focus(&focus_for_click, cx);
                if let Some(handler) = on_select.as_ref() {
                    handler(idx, window, cx);
                }
            });
            let on_select = self.on_select.clone();
            tab = tab.on_key_down(move |event, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "enter" || key == "space" {
                    if let Some(handler) = on_select.as_ref() {
                        handler(idx, window, cx);
                    }
                    cx.stop_propagation();
                }
            });
            if let Some(ring) = focus_ring::render_animated(
                SharedString::from(format!("tab-{}-{}", id, idx)),
                is_focused,
                8.0,
                -5.0,
                tokens.secondary,
                window,
                cx,
            ) {
                tab = tab.child(ring);
            }
            row = row.child(tab);
        }
        // Sliding full-cell indicator: x and width are interpolated from recorded previous values.
        row = row.child(
            div()
                .absolute()
                .bottom(px(0.))
                .left(relative(indicator_x))
                .w(relative(indicator_w))
                .h(px(2.5))
                .rounded(px(1.25))
                .bg(tokens.primary),
        );
        row.into_any_element()
    }
}

/// Public atom alias used by Gallery and cross-project consumers.
pub type MdTabs = Tabs;
