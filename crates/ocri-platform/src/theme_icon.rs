//! 主题配色应用图标：浅色扫描取景框 + Lato Black 字母 A。
//! 静态 exe/安装包图标用默认蓝色版本；窗口与托盘图标在运行时按当前主题配色重新生成。
//! 字母 A 的字形以 128px 高的 8 位灰度蒙版内嵌，运行时与 SDF 扫描框合成并缩放，保证小尺寸抗锯齿。

const MASK_W: usize = 130;
const MASK_H: usize = 128;
const A_MASK: &[u8] = include_bytes!("../assets/icon_a_mask.bin");

// 1024x1024 设计稿：圆角方块 + 四角扫描框 + 放大的 A。
const GLYPH_HEIGHT: f32 = 420.0;
const GLYPH_CENTER_Y: f32 = 516.0;
const FRAME_L: f32 = 184.0;
const FRAME_T: f32 = 184.0;
const FRAME_R: f32 = 840.0;
const FRAME_B: f32 = 840.0;
const FRAME_ARM: f32 = 116.0;
const FRAME_STROKE: f32 = 66.0;

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// 圆角矩形有符号距离：负值在内部，正值在外部。
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (hw - r);
    let dy = (py - cy).abs() - (hh - r);
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 1e-6 {
        clamp01((wx * vx + wy * vy) / len2)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

fn coverage(sd: f32, pixel: f32) -> f32 {
    clamp01(0.5 - sd / pixel)
}

fn scan_frame_sd(px: f32, py: f32) -> f32 {
    let l = FRAME_L;
    let t = FRAME_T;
    let r = FRAME_R;
    let b = FRAME_B;
    let a = FRAME_ARM;
    let segments = [
        (l, t + a, l, t),
        (l, t, l + a, t),
        (r - a, t, r, t),
        (r, t, r, t + a),
        (l, b - a, l, b),
        (l, b, l + a, b),
        (r - a, b, r, b),
        (r, b, r, b - a),
    ];
    let mut d = f32::MAX;
    for (ax, ay, bx, by) in segments {
        d = d.min(sd_segment(px, py, ax, ay, bx, by));
    }
    d - FRAME_STROKE * 0.5
}

/// 从内嵌灰度蒙版双线性采样 A 字的覆盖度（设计坐标 1024x1024）。
fn sample_a(px: f32, py: f32) -> f32 {
    let glyph_w = GLYPH_HEIGHT * (MASK_W as f32 / MASK_H as f32);
    let left = 512.0 - glyph_w * 0.5;
    let top = GLYPH_CENTER_Y - GLYPH_HEIGHT * 0.5;
    if px < left || px > left + glyph_w || py < top || py > top + GLYPH_HEIGHT {
        return 0.0;
    }
    let fx = ((px - left) / glyph_w * MASK_W as f32 - 0.5).clamp(0.0, (MASK_W - 1) as f32);
    let fy = ((py - top) / GLYPH_HEIGHT * MASK_H as f32 - 0.5).clamp(0.0, (MASK_H - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(MASK_W - 1);
    let y1 = (y0 + 1).min(MASK_H - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let at = |x: usize, y: usize| A_MASK[y * MASK_W + x] as f32 / 255.0;
    let top_v = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
    let bottom_v = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
    top_v * (1.0 - ty) + bottom_v * ty
}

/// 以 1024x1024 设计稿坐标绘制 RGBA 图标像素（默认使用调色板蓝色种子色，可传入任意主题色）。
pub fn render_icon_rgba(rgb: u32, size: u32) -> Vec<u8> {
    let size = size.max(1);
    let tile_rgb = [
        ((rgb >> 16) & 0xFF) as f32,
        ((rgb >> 8) & 0xFF) as f32,
        (rgb & 0xFF) as f32,
    ];
    let pixel = 1024.0 / size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        let py = (y as f32 + 0.5) * pixel;
        for x in 0..size {
            let px = (x as f32 + 0.5) * pixel;
            let tile = coverage(
                sd_round_rect(px, py, 512.0, 512.0, 468.0, 468.0, 226.0),
                pixel,
            );
            if tile <= 0.0 {
                continue;
            }
            let scan = coverage(scan_frame_sd(px, py), pixel);
            // 字母蒙版来自 128px 位图，用 4x4 亚像素采样保证 16px/32px 图标也有平滑边缘。
            let mut glyph_sum = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let ox = ((sx as f32 + 0.5) / 4.0 - 0.5) * pixel;
                    let oy = ((sy as f32 + 0.5) / 4.0 - 0.5) * pixel;
                    glyph_sum += sample_a(px + ox, py + oy);
                }
            }
            let glyph = glyph_sum / 16.0;
            let white = scan.max(glyph);
            let idx = ((y * size + x) * 4) as usize;
            for c in 0..3 {
                let v = tile_rgb[c] * (1.0 - white) + 255.0 * white;
                out[idx + c] = v.round().clamp(0.0, 255.0) as u8;
            }
            out[idx + 3] = (tile * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub fn render_icon_png(rgb: u32, size: u32) -> Result<Vec<u8>, String> {
    let rgba = render_icon_rgba(rgb, size);
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_theme_icon_png_with_expected_size_and_color() {
        let png = render_icon_png(0x3A6FB0, 32).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        let rgba = render_icon_rgba(0x3A6FB0, 32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        // 圆角外透明、方块底色不透明，并且存在白色扫描框/字母像素
        let corner = &rgba[0..4];
        assert_eq!(corner[3], 0);
        let tile_pixel = ((15 * 32 + 16) * 4) as usize;
        assert!(rgba[tile_pixel + 3] > 0);
        let white_pixels = rgba
            .chunks_exact(4)
            .filter(|p| p[3] > 0 && p[0] > 240 && p[1] > 240 && p[2] > 240)
            .count();
        assert!(
            white_pixels > 20,
            "expected white glyph pixels, got {white_pixels}"
        );
        assert_eq!(A_MASK.len(), MASK_W * MASK_H);
    }
}
