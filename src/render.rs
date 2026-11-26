use crate::config::{Config, ImageData};

#[derive(Clone, Copy)]
pub enum Backdrop {
    Transparent,
    PreviewChecker,
}

pub fn render(cfg: &Config, width: usize, height: usize, backdrop: Backdrop) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut layer = vec![0.0f32; width * height * 4];
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    if cfg.use_image {
        if let Some(image) = &cfg.image {
            draw_image(&mut layer, width, height, cx, cy, image, cfg.size);
        } else {
            draw_vector(&mut layer, width, height, cx, cy, cfg);
        }
    } else {
        draw_vector(&mut layer, width, height, cx, cy, cfg);
    }

    let opacity = cfg.opacity.clamp(0.0, 1.0);
    for px in layer.chunks_exact_mut(4) {
        px[0] *= opacity;
        px[1] *= opacity;
        px[2] *= opacity;
        px[3] *= opacity;
    }

    let mut out = vec![0u8; width * height * 4];
    if matches!(backdrop, Backdrop::PreviewChecker) {
        let mut bg = vec![0.0f32; width * height * 4];
        paint_checkerboard(&mut bg, width, height);
        for i in 0..width * height {
            let ia = layer[i * 4 + 3];
            let inv = 1.0 - ia;
            let r = layer[i * 4] + bg[i * 4] * inv;
            let g = layer[i * 4 + 1] + bg[i * 4 + 1] * inv;
            let b = layer[i * 4 + 2] + bg[i * 4 + 2] * inv;
            out[i * 4] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            out[i * 4 + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            out[i * 4 + 2] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            out[i * 4 + 3] = 255;
        }
    } else {
        for i in 0..width * height {
            let r = (layer[i * 4] * 255.0).round().clamp(0.0, 255.0) as u8;
            let g = (layer[i * 4 + 1] * 255.0).round().clamp(0.0, 255.0) as u8;
            let b = (layer[i * 4 + 2] * 255.0).round().clamp(0.0, 255.0) as u8;
            let a = (layer[i * 4 + 3] * 255.0).round().clamp(0.0, 255.0) as u8;
            // UpdateLayeredWindow expects premultiplied BGRA, top-down.
            out[i * 4] = b;
            out[i * 4 + 1] = g;
            out[i * 4 + 2] = r;
            out[i * 4 + 3] = a;
        }
    }
    out
}

fn paint_checkerboard(buf: &mut [f32], width: usize, height: usize) {
    const CELL: usize = 14;
    const A: [f32; 3] = [20.0 / 255.0, 27.0 / 255.0, 35.0 / 255.0];
    const B: [f32; 3] = [13.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0];
    for y in 0..height {
        for x in 0..width {
            let c = if (x / CELL + y / CELL) % 2 == 0 { A } else { B };
            let i = (y * width + x) * 4;
            buf[i] = c[0];
            buf[i + 1] = c[1];
            buf[i + 2] = c[2];
            buf[i + 3] = 1.0;
        }
    }
}

fn draw_vector(buf: &mut [f32], w: usize, h: usize, cx: f32, cy: f32, cfg: &Config) {
    let half = cfg.size * 0.5;
    let gap = cfg.gap.clamp(0.0, (half - 1.0).max(0.0));
    let thickness = cfg.thickness.max(0.5);
    let outline = if cfg.outline {
        cfg.outline_width.max(0.0)
    } else {
        0.0
    };
    let arm = half - gap;
    if arm > 0.5 {
        let arms: [(f32, f32, f32, f32); 4] = [
            (cx - gap, cy, cx - half, cy),
            (cx + gap, cy, cx + half, cy),
            (cx, cy - gap, cx, cy - half),
            (cx, cy + gap, cx, cy + half),
        ];
        if outline > 0.0 {
            let color = rgb(cfg.outline_color);
            for &(x1, y1, x2, y2) in &arms {
                paint_capsule(
                    buf,
                    w,
                    h,
                    x1,
                    y1,
                    x2,
                    y2,
                    thickness * 0.5 + outline,
                    color,
                    1.0,
                );
            }
        }
        let color = rgb(cfg.color);
        for &(x1, y1, x2, y2) in &arms {
            paint_capsule(buf, w, h, x1, y1, x2, y2, thickness * 0.5, color, 1.0);
        }
    }

    if cfg.dot {
        let radius = cfg.dot_size.max(1.0) * 0.5;
        if outline > 0.0 {
            paint_circle(
                buf,
                w,
                h,
                cx,
                cy,
                radius + outline,
                rgb(cfg.outline_color),
                1.0,
            );
        }
        paint_circle(buf, w, h, cx, cy, radius, rgb(cfg.color), 1.0);
    }
}

fn draw_image(
    buf: &mut [f32],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    image: &ImageData,
    target_size: f32,
) {
    let max_dim = image.width.max(image.height) as f32;
    if max_dim <= 0.0 {
        return;
    }
    let scale = target_size.max(1.0) / max_dim;
    let dw = ((image.width as f32 * scale).round() as i32).max(1);
    let dh = ((image.height as f32 * scale).round() as i32).max(1);
    let x0 = cx - dw as f32 * 0.5;
    let y0 = cy - dh as f32 * 0.5;

    for dy in 0..dh {
        for dx in 0..dw {
            let px = x0 + dx as f32 + 0.5;
            let py = y0 + dy as f32 + 0.5;
            let sx = (px - x0) / dw as f32 * image.width as f32 - 0.5;
            let sy = (py - y0) / dh as f32 * image.height as f32 - 0.5;
            let [r, g, b, a] = sample_bilinear(image, sx, sy);
            if a <= 0.0 {
                continue;
            }
            let xi = px.floor() as i32;
            let yi = py.floor() as i32;
            if xi < 0 || yi < 0 {
                continue;
            }
            blend(buf, w, h, xi, yi, [r, g, b], a);
        }
    }
}

fn sample_bilinear(image: &ImageData, x: f32, y: f32) -> [f32; 4] {
    let iw = image.width as i32;
    let ih = image.height as i32;
    let x = x.clamp(0.0, (iw - 1) as f32);
    let y = y.clamp(0.0, (ih - 1) as f32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = (x0 + 1).min(iw - 1);
    let y1 = (y0 + 1).min(ih - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let p00 = pixel(image, x0, y0);
    let p10 = pixel(image, x1, y0);
    let p01 = pixel(image, x0, y1);
    let p11 = pixel(image, x1, y1);

    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
        out[c] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

fn pixel(image: &ImageData, x: i32, y: i32) -> [f32; 4] {
    let i = ((y as u32 * image.width + x as u32) * 4) as usize;
    [
        image.pixels[i] as f32 / 255.0,
        image.pixels[i + 1] as f32 / 255.0,
        image.pixels[i + 2] as f32 / 255.0,
        image.pixels[i + 3] as f32 / 255.0,
    ]
}

fn rgb(color: [u8; 3]) -> [f32; 3] {
    [
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
    ]
}

fn paint_capsule(
    buf: &mut [f32],
    w: usize,
    h: usize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    radius: f32,
    color: [f32; 3],
    alpha: f32,
) {
    let min_x = (x1.min(x2) - radius - 2.0).floor() as i32;
    let max_x = (x1.max(x2) + radius + 2.0).ceil() as i32;
    let min_y = (y1.min(y2) - radius - 2.0).floor() as i32;
    let max_y = (y1.max(y2) + radius + 2.0).ceil() as i32;
    let min_x = min_x.max(0);
    let min_y = min_y.max(0);
    let max_x = max_x.min(w as i32 - 1);
    let max_y = max_y.min(h as i32 - 1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let d = segment_distance(px, py, x1, y1, x2, y2) - radius;
            let coverage = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if coverage > 0.0 {
                blend(buf, w, h, x, y, color, coverage);
            }
        }
    }
}

fn segment_distance(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let vx = x2 - x1;
    let vy = y2 - y1;
    let wx = px - x1;
    let wy = py - y1;
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

fn paint_circle(
    buf: &mut [f32],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [f32; 3],
    alpha: f32,
) {
    if radius <= 0.0 {
        return;
    }
    let min_x = (cx - radius - 2.0).floor() as i32;
    let max_x = (cx + radius + 2.0).ceil() as i32;
    let min_y = (cy - radius - 2.0).floor() as i32;
    let max_y = (cy + radius + 2.0).ceil() as i32;
    for y in min_y.max(0)..=max_y.min(h as i32 - 1) {
        for x in min_x.max(0)..=max_x.min(w as i32 - 1) {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - radius;
            let coverage = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if coverage > 0.0 {
                blend(buf, w, h, x, y, color, coverage);
            }
        }
    }
}

#[inline]
fn blend(buf: &mut [f32], w: usize, h: usize, x: i32, y: i32, color: [f32; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.0 {
        return;
    }
    let idx = ((y as usize) * w + x as usize) * 4;
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    buf[idx] = color[0] * a + buf[idx] * inv;
    buf[idx + 1] = color[1] * a + buf[idx + 1] * inv;
    buf[idx + 2] = color[2] * a + buf[idx + 2] * inv;
    buf[idx + 3] = a + buf[idx + 3] * inv;
}
