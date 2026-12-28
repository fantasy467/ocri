//! Unified MD3E state layer (hover/focus/pressed/dragged) drawn above a container.

use crate::theme::tokens::StateLayer;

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

// ---------------------------------------------------------------------------
// Rounded state layer / clipped ripple
//
// SDF and coverage formulas are ported 1:1 from CirrusMusic (MIT License,
// https://github.com/Guang233/CirrusMusic):
//   - `ui/controls/StateLayer.qml`
//   - `ui/controls/shaders/ripple.frag` (roundedBox SDF + circle coverage)
//
// GPUI's `ContentMask` only carries an axis-aligned rectangle, so
// `overflow_hidden()` cannot clip a hover/ripple layer to four independent
// corner radii. Hover layers therefore use a background with the host's exact
// radii, and ripples are painted as a path intersection of the ripple circle
// and the rounded-rectangle contour (anti-aliased by the GPUI path rasterizer).
// ---------------------------------------------------------------------------

use gpui_kit::*;

use super::interaction::RippleFrame;

/// Four independent corner radii in logical pixels (top-left, top-right, bottom-right, bottom-left).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundedRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl RoundedRadii {
    pub const fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    pub fn clamped_for(&self, width: f32, height: f32) -> Self {
        let max_r = width.max(0.0).min(height.max(0.0)) * 0.5;
        Self {
            top_left: self.top_left.clamp(0.0, max_r),
            top_right: self.top_right.clamp(0.0, max_r),
            bottom_right: self.bottom_right.clamp(0.0, max_r),
            bottom_left: self.bottom_left.clamp(0.0, max_r),
        }
    }
}

/// Disabled-state opacity tokens (MD3E): content 0.38, container 0.12.
pub const DISABLED_CONTENT_ALPHA: f32 = 0.38;
pub const DISABLED_CONTAINER_ALPHA: f32 = 0.12;

/// Signed distance from local point `(x, y)` to a rounded rectangle `[0..w] x [0..h]`
/// with four independent corner radii. Negative inside, positive outside.
///
/// Mirrors `roundedBox(p, halfSize, r)` from CirrusMusic `ripple.frag` with
/// quadrant-selected radii (`p.x >= 0`, `p.y >= 0`).
pub fn rounded_box_sdf(x: f32, y: f32, w: f32, h: f32, radii: RoundedRadii) -> f32 {
    let w = w.max(0.0);
    let h = h.max(0.0);
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let p_x = x - half_w;
    let p_y = y - half_h;
    let radius = match (p_x >= 0.0, p_y >= 0.0) {
        (true, true) => radii.bottom_right,
        (true, false) => radii.top_right,
        (false, true) => radii.bottom_left,
        (false, false) => radii.top_left,
    }
    .clamp(0.0, half_w.min(half_h));
    let q_x = p_x.abs() - half_w + radius;
    let q_y = p_y.abs() - half_h + radius;
    let outside = (q_x.max(0.0).powi(2) + q_y.max(0.0).powi(2)).sqrt();
    q_x.max(q_y).min(0.0) + outside - radius
}

/// 1px anti-aliased coverage of a ripple expanding from `center` clipped to a
/// rounded rectangle, matching `ripple.frag`: `inside * circle * strength`.
pub fn ripple_coverage(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radii: RoundedRadii,
    center_x: f32,
    center_y: f32,
    radius: f32,
) -> f32 {
    let d = rounded_box_sdf(x, y, w, h, radii);
    let inside = (0.5 - d).clamp(0.0, 1.0);
    if inside <= 0.0 || radius <= 0.0 {
        return 0.0;
    }
    let dist = ((x - center_x).powi(2) + (y - center_y).powi(2)).sqrt();
    let circle = (0.5 + radius - dist).clamp(0.0, 1.0);
    inside * circle
}

/// Full-host rounded state overlay (hover/focus/press indicator).
///
/// Uses a background with the host's four radii rather than `overflow_hidden`,
/// so the shape is exact and never leaves a square corner block.
pub fn layer_overlay(radii: RoundedRadii, color: Hsla, alpha: f32) -> Div {
    let alpha = alpha.clamp(0.0, 1.0);
    let radii = radii.clamped_for(100_000.0, 100_000.0);
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(color.opacity(alpha))
        .rounded_tl(px(radii.top_left))
        .rounded_tr(px(radii.top_right))
        .rounded_br(px(radii.bottom_right))
        .rounded_bl(px(radii.bottom_left))
}

/// Build a rounded-rectangle polygon (clockwise, local coordinates in pixels).
pub fn rounded_rect_polygon(
    w: f32,
    h: f32,
    radii: RoundedRadii,
    segments: usize,
) -> Vec<(f32, f32)> {
    let radii = radii.clamped_for(w, h);
    let seg = segments.max(2);
    let mut pts = Vec::with_capacity(seg * 4 + 4);
    let corners = [
        // (center_x, center_y, start_angle, end_angle, radius)
        (
            w - radii.top_right,
            radii.top_right,
            -std::f32::consts::FRAC_PI_2,
            0.0,
            radii.top_right,
        ),
        (
            w - radii.bottom_right,
            h - radii.bottom_right,
            0.0,
            std::f32::consts::FRAC_PI_2,
            radii.bottom_right,
        ),
        (
            radii.bottom_left,
            h - radii.bottom_left,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
            radii.bottom_left,
        ),
        (
            radii.top_left,
            radii.top_left,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
            radii.top_left,
        ),
    ];
    for (cx, cy, a0, a1, r) in corners {
        if r <= 0.0 {
            pts.push((cx, cy));
            continue;
        }
        for i in 0..=seg {
            let t = i as f32 / seg as f32;
            let a = a0 + (a1 - a0) * t;
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    dedup_polygon(pts)
}

fn dedup_polygon(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = out.last() {
            if (last.0 - p.0).abs() < 1e-4 && (last.1 - p.1).abs() < 1e-4 {
                continue;
            }
        }
        out.push(p);
    }
    if out.len() > 1 {
        let first = out[0];
        let last = *out.last().unwrap();
        if (first.0 - last.0).abs() < 1e-4 && (first.1 - last.1).abs() < 1e-4 {
            out.pop();
        }
    }
    out
}

/// Convex polygon for a circle centered at `(cx, cy)` with `radius`.
pub fn circle_polygon(cx: f32, cy: f32, radius: f32, segments: usize) -> Vec<(f32, f32)> {
    let n = segments.max(12);
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            (cx + radius * a.cos(), cy + radius * a.sin())
        })
        .collect()
}

fn edge_value(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

fn segment_intersection(
    p: (f32, f32),
    q: (f32, f32),
    _a: (f32, f32),
    _b: (f32, f32),
    d_p: f32,
    d_q: f32,
) -> (f32, f32) {
    let denom = d_p - d_q;
    if denom.abs() < 1e-9 {
        return p;
    }
    let t = (d_p / denom).clamp(0.0, 1.0);
    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
}

/// Sutherland–Hodgman convex clipping: keeps the part of `subject` inside `clip`.
/// Expects `clip` in clockwise order in screen coordinates (y down), matching
/// `rounded_rect_polygon` and `circle_polygon`.
pub fn clip_convex_polygon(subject: &[(f32, f32)], clip: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if subject.len() < 3 || clip.len() < 3 {
        return Vec::new();
    }
    let mut output = subject.to_vec();
    for i in 0..clip.len() {
        if output.is_empty() {
            break;
        }
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        let input = std::mem::take(&mut output);
        let mut prev = *input.last().unwrap();
        let mut prev_d = edge_value(a, b, prev);
        let mut prev_in = prev_d >= -1e-5;
        for cur in input {
            let cur_d = edge_value(a, b, cur);
            let cur_in = cur_d >= -1e-5;
            if cur_in {
                if !prev_in {
                    output.push(segment_intersection(prev, cur, a, b, prev_d, cur_d));
                }
                output.push(cur);
            } else if prev_in {
                output.push(segment_intersection(prev, cur, a, b, prev_d, cur_d));
            }
            prev = cur;
            prev_d = cur_d;
            prev_in = cur_in;
        }
    }
    output
}

/// Geometry of the ripple path in host-local coordinates after clipping to rounded corners.
pub fn clipped_ripple_polygon(
    w: f32,
    h: f32,
    radii: RoundedRadii,
    origin_x: f32,
    origin_y: f32,
    radius: f32,
) -> Vec<(f32, f32)> {
    if radius <= 0.0 || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let host = rounded_rect_polygon(w, h, radii, 12);
    let dist = radius.hypot(w.max(h));
    let circle = circle_polygon(
        origin_x,
        origin_y,
        radius,
        (dist * 0.35).clamp(24.0, 128.0) as usize,
    );
    clip_convex_polygon(&circle, &host)
}

fn paint_ripple_path(
    bounds: Bounds<Pixels>,
    radii: RoundedRadii,
    origin_x: f32,
    origin_y: f32,
    radius: f32,
    color: Hsla,
    window: &mut Window,
) {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let poly = clipped_ripple_polygon(w, h, radii, origin_x, origin_y, radius);
    if poly.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill();
    let first = point(px(poly[0].0), px(poly[0].1));
    builder.move_to(bounds.origin + first);
    for &(x, y) in &poly[1..] {
        builder.line_to(bounds.origin + point(px(x), px(y)));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Paints a ripple clipped to the host's four rounded corners.
///
/// Place this as a full-size absolute child above the host background/label and
/// below interactive content if necessary. It is lazy: nothing is painted when
/// `frame` is `None` or alpha is effectively zero.
pub fn ripple_layer(radii: RoundedRadii, frame: Option<RippleFrame>, color: Hsla) -> AnyElement {
    canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _| {
            let Some(frame) = frame else {
                return;
            };
            if frame.alpha <= 0.001 || frame.radius <= 0.0 {
                return;
            }
            paint_ripple_path(
                bounds,
                radii,
                frame.origin_x,
                frame.origin_y,
                frame.radius,
                color.opacity(frame.alpha),
                window,
            );
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        circle_polygon, clip_convex_polygon, clipped_ripple_polygon, ripple_coverage,
        rounded_box_sdf, rounded_rect_polygon, RoundedRadii,
    };

    #[test]
    fn sdf_matches_rounded_corner_shape() {
        let r = RoundedRadii::all(10.0);
        assert!(rounded_box_sdf(20.0, 20.0, 100.0, 40.0, r) < 0.0);
        // 左上角 (0.5,0.5) 在半径 10 的圆角外
        assert!(rounded_box_sdf(0.5, 0.5, 100.0, 40.0, r) > 2.0);
        // 直角矩形会在 (0.5,0.5) 内，而圆角矩形必须排除
        assert!(rounded_box_sdf(0.5, 0.5, 100.0, 40.0, RoundedRadii::default()) < 0.0);
        // 药丸两端对称
        let pill = RoundedRadii::all(20.0);
        assert!(rounded_box_sdf(2.0, 20.0, 100.0, 40.0, pill).abs() < 0.5);
        assert!(rounded_box_sdf(98.0, 20.0, 100.0, 40.0, pill).abs() < 0.5);
    }

    #[test]
    fn ripple_coverage_is_zero_in_square_corner() {
        let radii = RoundedRadii::all(12.0);
        // 圆心在宿主中心、半径足以覆盖整个宿主时，方形角落仍不可见。
        let center = (50.0, 20.0);
        assert_eq!(
            ripple_coverage(1.0, 1.0, 100.0, 40.0, radii, center.0, center.1, 200.0),
            0.0
        );
        assert!(ripple_coverage(50.0, 20.0, 100.0, 40.0, radii, center.0, center.1, 200.0) > 0.99);
        // 覆盖层扩散到边界时圆内区域仍被圆角裁切。
        let poly = clipped_ripple_polygon(100.0, 40.0, radii, 50.0, 20.0, 200.0);
        assert!(poly.len() >= 3);
        for &(x, y) in &poly {
            assert!(
                rounded_box_sdf(x, y, 100.0, 40.0, radii) <= 0.2,
                "clipped polygon point ({x},{y}) escaped rounded host"
            );
        }
    }

    #[test]
    fn asymmetric_radii_clip_independently() {
        let radii = RoundedRadii {
            top_left: 4.0,
            top_right: 16.0,
            bottom_right: 16.0,
            bottom_left: 4.0,
        };
        // 左上 4px 圆角内，右下 16px 圆角外。
        assert!(rounded_box_sdf(2.0, 2.0, 120.0, 48.0, radii) < 0.0);
        assert!(rounded_box_sdf(118.0, 46.0, 120.0, 48.0, radii) > 2.0);
    }

    #[test]
    fn convex_clip_handles_partial_circle() {
        let host = rounded_rect_polygon(100.0, 40.0, RoundedRadii::all(10.0), 12);
        let circle = circle_polygon(0.0, 0.0, 20.0, 48);
        let clipped = clip_convex_polygon(&circle, &host);
        assert!(!clipped.is_empty());
        for &(x, y) in &clipped {
            assert!(x >= -0.01 && y >= -0.01 && x <= 100.01 && y <= 40.01);
        }
    }
}
