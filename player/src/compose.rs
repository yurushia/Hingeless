//! Draws the one-screen picture on the CPU, as the window shows it, for screenshots and checks.

use image::{imageops, RgbaImage};
use zakuro_gpu::{backend::SHADOW, Panel};

pub fn compose(top: &RgbaImage, bottom: &RgbaImage, panels: &[Panel], width: u32, height: u32) -> RgbaImage {
    let filter = imageops::FilterType::Triangle;
    let mut out = imageops::resize(top, width, height, filter);
    let (full_width, full_height) = (width as f32, height as f32);
    let scale = bottom.width() as f32 / 320.0;
    for panel in panels {
        let [x, y, w, h] = panel.place;
        let (x, y, w, h) = (x * full_width, y * full_height, w * full_width, h * full_height);
        let radius = panel.radius * h / panel.source[3];
        if panel.shadow {
            let (dark, spread) = SHADOW;
            let soft = spread * full_height;
            cover(&mut out, [x, y + soft * 0.4, w, h], radius, soft, |_, _| ([0.0; 3], dark));
        }
        let [sx, sy, sw, sh] = panel.source.map(|c| (c * scale).round() as u32);
        let piece = imageops::resize(&*imageops::crop_imm(bottom, sx, sy, sw, sh), w.round() as u32, h.round() as u32, filter);
        cover(&mut out, [x, y, w, h], radius, 0.0, |u, v| {
            let at = |share: f32, size: u32| ((share * size as f32) as u32).min(size - 1);
            let pixel = piece.get_pixel(at(u, piece.width()), at(v, piece.height()));
            let rgb = [pixel[0], pixel[1], pixel[2]].map(f32::from);
            // its colour comes multiplied by its alpha
            let alpha = if panel.clear { pixel[3] as f32 / 255.0 } else { 1.0 };
            (if alpha > 0.0 { rgb.map(|c| c / alpha) } else { rgb }, alpha)
        });
    }
    out.pixels_mut().for_each(|pixel| pixel[3] = 255);
    out
}

/// blends colour over a rounded rectangle whose edge fades over soft pixels to either side.
fn cover(out: &mut RgbaImage, [x, y, w, h]: [f32; 4], radius: f32, soft: f32, colour: impl Fn(f32, f32) -> ([f32; 3], f32)) {
    let edge = |low: f32, high: f32, most: u32| (low.floor().max(0.0) as u32, (high.ceil().max(0.0) as u32).min(most));
    let ((left, right), (top, bottom)) = (edge(x - soft, x + w + soft, out.width()), edge(y - soft, y + h + soft, out.height()));
    for py in top..bottom {
        for px in left..right {
            let (cx, cy) = (px as f32 + 0.5 - x, py as f32 + 0.5 - y);
            let from = [(cx - w / 2.0).abs() - w / 2.0 + radius, (cy - h / 2.0).abs() - h / 2.0 + radius];
            let beyond = from[0].max(0.0).hypot(from[1].max(0.0)) + from[0].max(from[1]).min(0.0) - radius;
            let covered = if soft > 0.0 {
                let t = ((beyond + soft) / (2.0 * soft)).clamp(0.0, 1.0);
                1.0 - t * t * (3.0 - 2.0 * t)
            } else {
                (0.5 - beyond).clamp(0.0, 1.0)
            };
            if covered <= 0.0 {
                continue;
            }
            let (rgb, alpha) = colour((cx / w).clamp(0.0, 1.0), (cy / h).clamp(0.0, 1.0));
            let alpha = alpha * covered;
            let pixel = out.get_pixel_mut(px, py);
            for (channel, new) in pixel.0.iter_mut().zip(rgb) {
                *channel = (*channel as f32 * (1.0 - alpha) + new * alpha).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
