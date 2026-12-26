//! Global input-mode tracking: keyboard focus rings only appear after real keyboard navigation.

use gpui_kit::KeyDownEvent;
use std::sync::atomic::{AtomicBool, Ordering};

static KEYBOARD_FOCUS_MODE: AtomicBool = AtomicBool::new(false);

pub fn keyboard_focus_mode() -> bool {
    KEYBOARD_FOCUS_MODE.load(Ordering::Relaxed)
}

/// Returns true if the mode changed.
pub fn note_mouse_down() -> bool {
    KEYBOARD_FOCUS_MODE
        .compare_exchange(true, false, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

/// Returns true if the mode changed.
pub fn note_key_down(event: &KeyDownEvent) -> bool {
    if is_modifier_only(event) {
        return false;
    }
    KEYBOARD_FOCUS_MODE
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

fn is_modifier_only(event: &KeyDownEvent) -> bool {
    let key = event.keystroke.key.as_str();
    matches!(
        key,
        "alt"
            | "control"
            | "ctrl"
            | "shift"
            | "win"
            | "super"
            | "cmd"
            | "meta"
            | "platform"
            | "fn"
            | "function"
            | "capslock"
            | "caps_lock"
            | "numlock"
            | "num_lock"
            | "scrolllock"
            | "scroll_lock"
    )
}
