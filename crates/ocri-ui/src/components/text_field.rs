//! Compact desktop MD3E single-line text field (32px, radius 8, page-colored fill)
//! / password field / hotkey recorder (110x30 monospace pill). Focus uses only a 1.5px primary outline.
//! Built-in GPUI placeholders are disabled at the source; a UI-owned placeholder overlay hides
//! immediately when text exists OR an IME composition is in progress (prevents preedit overlap).

use crate::components::focus_ring;
use crate::components::interaction::HoverMotion;
use crate::theme::tokens::{ColorTokens, ShapeScale, StyledTypeExt, TypeToken};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Instant;

pub struct TextField<'a> {
    id: SharedString,
    state: &'a Entity<InputState>,
    password: bool,
    error: bool,
}

impl<'a> TextField<'a> {
    pub fn new(id: impl Into<SharedString>, state: &'a Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state,
            password: false,
            error: false,
        }
    }

    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let show_placeholder = {
            let state = self.state.read(cx);
            state.value().is_empty() && !state.is_composing()
        };
        let placeholder = crate::placeholder_for(self.state);
        let bg = if self.error {
            tokens.error_container
        } else {
            tokens.surface
        };
        let fg = if self.error {
            tokens.on_error_container
        } else {
            tokens.on_surface
        };
        let mut field = div()
            .id(SharedString::from(format!("md3e-textfield-{}", self.id)))
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(32.))
            .px(px(10.))
            .rounded(px(ShapeScale::INPUT_RADIUS))
            .bg(bg)
            .text_color(fg)
            .type_style(crate::theme::tokens::type_style(
                TypeToken::BodyMedium,
                false,
            ));
        if show_placeholder {
            if let Some(placeholder) = placeholder {
                field = field.child(
                    div()
                        .absolute()
                        .left(px(10.))
                        .top(px(0.))
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .type_style(crate::theme::tokens::type_style(
                            TypeToken::BodyMedium,
                            false,
                        ))
                        .text_color(tokens.on_surface_variant.opacity(0.72))
                        .child(placeholder),
                );
            }
        }
        let input = Input::new(self.state)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false);
        let input = if self.password {
            input.mask_toggle()
        } else {
            input
        };
        field = field.child(
            input
                .w_full()
                .h(px(20.))
                .text_size(px(14.))
                .line_height(px(20.)),
        );
        if focused && !self.error {
            field = field.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded(px(ShapeScale::INPUT_RADIUS))
                    .border(px(1.5))
                    .border_color(tokens.primary),
            );
        }
        field.into_any_element()
    }
}

pub struct HotkeyRecorder {
    id: SharedString,
    text: SharedString,
    recording: bool,
    mono_font: SharedString,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl HotkeyRecorder {
    pub fn new(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        recording: bool,
        mono_font: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            recording,
            mono_font: mono_font.into(),
            on_click: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub fn render(self, tokens: &ColorTokens, window: &mut Window, cx: &mut App) -> AnyElement {
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("md3e-hotkey-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let is_focused = focus_handle.is_focused(window);
        let hover_state = window
            .use_keyed_state(
                SharedString::from(format!("md3e-hotkey-hover-{}", self.id)),
                cx,
                |_, cx| cx.new(|_| HoverMotion::new()),
            )
            .read(cx)
            .clone();
        let now = Instant::now();
        let (hover_alpha, hover_active) = if self.recording {
            (0.0, false)
        } else {
            hover_state.update(cx, |h, _| h.layer_alpha(now))
        };
        if hover_active {
            window.request_animation_frame();
        }
        let recording = self.recording;
        let bg = if recording {
            tokens.primary_container
        } else {
            tokens.surface
        };
        let fg = if recording {
            tokens.on_primary_container
        } else {
            tokens.on_surface
        };

        let mut field = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(110.))
            .h(px(30.))
            .px(px(8.))
            .rounded(px(ShapeScale::INPUT_RADIUS))
            .bg(bg)
            .text_color(fg)
            .text_size(px(12.))
            .line_height(px(16.))
            .type_style(crate::theme::tokens::type_style(
                TypeToken::LabelMedium,
                false,
            ))
            // 等宽快捷键文本不参与系统 UI 字体字重抬升，保持 500 字重，
            // 但仍需按当前 UI 字族可用字重做量化，避免 500 精确匹配失败掉回 fallback 字体。
            .font_weight(FontWeight(crate::fonts::static_ui_weight(500.)))
            .cursor_pointer()
            .track_focus(&focus_handle);
        if hover_alpha > 0.0001 {
            field = field.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded(px(ShapeScale::INPUT_RADIUS))
                    .bg(tokens.on_surface.opacity(hover_alpha)),
            );
        }
        field = field.child(self.text.clone());
        if !recording {
            field = field.font_family(self.mono_font.clone());
        } else {
            let _ = self.mono_font;
        }
        if recording {
            field = field.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded(px(ShapeScale::INPUT_RADIUS))
                    .border(px(1.5))
                    .border_color(tokens.primary),
            );
        }
        let hover_for_event = hover_state.clone();
        field = field.on_hover(move |hovered, window, cx| {
            let t = Instant::now();
            hover_for_event.update(cx, |h, _| h.set_hovered(*hovered, t));
            window.refresh();
        });
        let handler = self.on_click;
        let click_handler = handler.clone();
        let focus_for_click = focus_handle.clone();
        field = field.on_click(move |event, window, cx| {
            window.focus(&focus_for_click, cx);
            if let Some(handler) = click_handler.as_ref() {
                handler(event, window, cx);
            }
        });
        field = field.on_key_down(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "enter" || key == "space" {
                if let Some(handler) = handler.as_ref() {
                    handler(&ClickEvent::default(), window, cx);
                }
                cx.stop_propagation();
            }
        });
        if let Some(ring) = focus_ring::render_animated(
            SharedString::from(format!("hotkey-{}", self.id)),
            is_focused,
            ShapeScale::INPUT_RADIUS,
            2.0,
            tokens.secondary,
            window,
            cx,
        ) {
            field = field.child(ring);
        }
        field.into_any_element()
    }
}
