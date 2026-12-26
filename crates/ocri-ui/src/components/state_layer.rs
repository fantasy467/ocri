//! Unified MD3E state layer (hover/focus/pressed/dragged) drawn above a container.

use crate::theme::tokens::StateLayer;
use gpui_kit::Hsla;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerState {
    None,
    Hover,
    Focus,
    Pressed,
    Dragged,
}

pub fn alpha_for(state: LayerState) -> f32 {
    match state {
        LayerState::None => 0.0,
        LayerState::Hover => StateLayer::HOVER,
        LayerState::Focus => StateLayer::FOCUS,
        LayerState::Pressed => StateLayer::PRESSED,
        LayerState::Dragged => StateLayer::DRAGGED,
    }
}

/// Composite an `on_*` content color at the state-layer alpha over a container color.
pub fn apply(container: Hsla, content: Hsla, state: LayerState) -> Hsla {
    let a = alpha_for(state);
    if a <= 0.0 {
        return container;
    }
    container.blend(content.opacity(a))
}

pub fn hover_bg(container: Hsla, content: Hsla) -> Hsla {
    apply(container, content, LayerState::Hover)
}

pub fn focus_bg(container: Hsla, content: Hsla) -> Hsla {
    apply(container, content, LayerState::Focus)
}

pub fn pressed_bg(container: Hsla, content: Hsla) -> Hsla {
    apply(container, content, LayerState::Pressed)
}
