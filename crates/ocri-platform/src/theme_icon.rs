//! 主题配色应用图标：纯几何绘制的简洁对话气泡图标，输出带透明通道的 PNG。
//! 静态 exe/安装包图标用默认蓝色版本；窗口与托盘图标在运行时按当前主题配色重新生成。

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

fn sd_triangle(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let cross = |p: (f32, f32), q: (f32, f32)| p.0 * q.1 - p.1 * q.0;
    let s1 = cross((b.0 - a.0, b.1 - a.1), (px - a.0, py - a.1));
    let s2 = cross((c.0 - b.0, c.1 - b.1), (px - b.0, py - b.1));
    let s3 = cross((a.0 - c.0, a.1 - c.1), (px - c.0, py - c.1));
    let inside = (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
    let d = sd_segment(px, py, a.0, a.1, b.0, b.1)
        .min(sd_segment(px, py, b.0, b.1, c.0, c.1))
        .min(sd_segment(px, py, c.0, c.1, a.0, a.1));
    if inside {
        -d
    } else {
        d
    }
}

fn coverage(sd: f32, pixel: f32) -> f32 {
    clamp01(0.5 - sd / pixel)
}

/// 以 1024x1024 设计稿坐标绘制 RGBA 图标像素。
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
            // 背景圆角方块
            let tile = coverage(
                sd_round_rect(px, py, 512.0, 512.0, 468.0, 468.0, 226.0),
                pixel,
            );
            if tile <= 0.0 {
                continue;
            }
            // 白色对话气泡外轮廓：圆角矩形 + 左下尾巴 + 圆润尾尖
            let d_bubble = sd_round_rect(px, py, 512.0, 495.0, 290.0, 243.0, 142.0);
            let d_tail = sd_triangle(px, py, (278.0, 700.0), (454.0, 700.0), (242.0, 846.0));
            let d_tip = ((px - 252.0).powi(2) + (py - 852.0).powi(2)).sqrt() - 22.0;
            let outer = coverage(d_bubble.min(d_tail).min(d_tip), pixel);
            // 挖空气泡内部形成干净的环形气泡，再放一条短横作为文字意象
            let cutout = coverage(
                sd_round_rect(px, py, 512.0, 495.0, 172.0, 121.0, 72.0),
                pixel,
            );
            let bar = coverage(sd_round_rect(px, py, 512.0, 520.0, 88.0, 26.0, 26.0), pixel);
            let white = (outer * (1.0 - cutout)).max(bar);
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
        // 中心横条应为白色，圆角外应透明
        let center = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(&rgba[center..center + 3], &[255, 255, 255]);
        let corner = &rgba[0..4];
        assert_eq!(corner[3], 0);
    }
}
