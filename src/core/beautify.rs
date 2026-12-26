use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point,
    SpreadMode, Stroke, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeautifyPreset {
    #[default]
    Ocean,
    Sunset,
    Aurora,
    Slate,
}

impl BeautifyPreset {
    pub fn colors(self) -> (Color, Color) {
        match self {
            Self::Ocean => (
                Color::from_rgba8(37, 99, 235, 255),
                Color::from_rgba8(6, 182, 212, 255),
            ),
            Self::Sunset => (
                Color::from_rgba8(249, 115, 22, 255),
                Color::from_rgba8(236, 72, 153, 255),
            ),
            Self::Aurora => (
                Color::from_rgba8(16, 185, 129, 255),
                Color::from_rgba8(99, 102, 241, 255),
            ),
            Self::Slate => (
                Color::from_rgba8(30, 41, 59, 255),
                Color::from_rgba8(71, 85, 105, 255),
            ),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Ocean => Self::Sunset,
            Self::Sunset => Self::Aurora,
            Self::Aurora => Self::Slate,
            Self::Slate => Self::Ocean,
        }
    }

    pub fn try_parse(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "ocean" => Ok(Self::Ocean),
            "sunset" => Ok(Self::Sunset),
            "aurora" => Ok(Self::Aurora),
            "slate" => Ok(Self::Slate),
            other => Err(format!(
                "不支持的美化主题 '{other}'，可选值: ocean, sunset, aurora, slate"
            )),
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::try_parse(name).unwrap_or(Self::Ocean)
    }
}

/// 为截图套上渐变背景、柔和多层投影、圆角裁切与 1px 高光描边。
pub fn beautify_image(src: &RgbaImage, preset: BeautifyPreset, padding: Option<u32>) -> RgbaImage {
    let sw = src.width();
    let sh = src.height();
    if sw == 0 || sh == 0 {
        return src.clone();
    }
    let min_side = sw.min(sh);
    let pad = padding.unwrap_or_else(|| (min_side / 10).clamp(24, 96));
    let radius = ((min_side as f32) * 0.035).clamp(10.0, 22.0);
    let out_w = sw + pad * 2;
    let out_h = sh + pad * 2;

    let Some(mut pixmap) = Pixmap::new(out_w, out_h) else {
        return src.clone();
    };

    // 1. 线性渐变背景
    let (c0, c1) = preset.colors();
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(out_w as f32, out_h as f32),
        vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            ..Default::default()
        };
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, out_w as f32, out_h as f32) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    // 2. 14 层平滑二次衰减投影（消除色带，兼顾无高斯模糊依赖的极速渲染）
    let steps = 14_usize;
    let max_spread = (pad as f32 * 0.55).clamp(14.0, 34.0);
    let y_drop = (pad as f32 * 0.34).clamp(8.0, 22.0);
    for i in (0..steps).rev() {
        let t = (i as f32 + 1.0) / steps as f32; // 1.0(最外层) -> ~0.07(最内层)
        let expand = max_spread * t;
        let oy = y_drop * (0.35 + 0.65 * t);
        let alpha = 0.042 * (1.0 - t * 0.72) * (1.0 - t * 0.5);
        if let Some(path) = rounded_rect_path(
            pad as f32 - expand * 0.85,
            pad as f32 + oy - expand * 0.35,
            sw as f32 + expand * 1.7,
            sh as f32 + expand * 1.15,
            radius + expand * 0.55,
        ) {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba(0.0, 0.0, 0.0, alpha).unwrap_or(Color::BLACK));
            paint.anti_alias = true;
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    // 3. 把 tiny-skia 渐变+阴影画布转为 RgbaImage，并按圆角遮罩写入原图（带抗锯齿边缘）。
    let mut out = pixmap_to_rgba(&pixmap);
    let r = radius;
    let sw_f = sw as f32;
    let sh_f = sh as f32;

    for y in 0..sh {
        for x in 0..sw {
            let alpha = rounded_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, sw_f, sh_f, r);
            if alpha <= 0.0 {
                continue;
            }
            let sp = src.get_pixel(x, y).0;
            let dx = x + pad;
            let dy = y + pad;
            if alpha >= 0.999 {
                out.put_pixel(dx, dy, Rgba([sp[0], sp[1], sp[2], 255]));
            } else {
                let dp = out.get_pixel(dx, dy).0;
                let a = alpha;
                let inv = 1.0 - a;
                let mix = [
                    (sp[0] as f32 * a + dp[0] as f32 * inv).round() as u8,
                    (sp[1] as f32 * a + dp[1] as f32 * inv).round() as u8,
                    (sp[2] as f32 * a + dp[2] as f32 * inv).round() as u8,
                    255,
                ];
                out.put_pixel(dx, dy, Rgba(mix));
            }
        }
    }

    // 4. 叠加 1px 玻璃高光边框
    if let Some(mut border_layer) = Pixmap::new(out_w, out_h)
        && let Some(path) = rounded_rect_path(
            pad as f32 + 0.5,
            pad as f32 + 0.5,
            sw_f - 1.0,
            sh_f - 1.0,
            r,
        )
    {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.35).unwrap_or(Color::WHITE));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.5,
            ..Stroke::default()
        };
        border_layer.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        let bdata = border_layer.data();
        let raw = out.as_mut();
        for i in (0..bdata.len()).step_by(4) {
            let a = bdata[i + 3] as u32;
            if a == 0 {
                continue;
            }
            let inv = 255 - a;
            raw[i] = (bdata[i] as u32 + (raw[i] as u32 * inv + 127) / 255).min(255) as u8;
            raw[i + 1] =
                (bdata[i + 1] as u32 + (raw[i + 1] as u32 * inv + 127) / 255).min(255) as u8;
            raw[i + 2] =
                (bdata[i + 2] as u32 + (raw[i + 2] as u32 * inv + 127) / 255).min(255) as u8;
        }
    }

    out
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.552_284_8; // 三次贝塞尔逼近四分之一圆
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn rounded_rect_coverage(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = if px < r {
        r - px
    } else if px > w - r {
        px - (w - r)
    } else {
        0.0
    };
    let cy = if py < r {
        r - py
    } else if py > h - r {
        py - (h - r)
    } else {
        0.0
    };
    if cx == 0.0 || cy == 0.0 {
        return 1.0;
    }
    let dist = (cx * cx + cy * cy).sqrt();
    (r + 0.5 - dist).clamp(0.0, 1.0)
}

fn pixmap_to_rgba(pixmap: &Pixmap) -> RgbaImage {
    let mut out = RgbaImage::new(pixmap.width(), pixmap.height());
    let src = pixmap.data();
    let dst = out.as_mut();
    for i in (0..src.len()).step_by(4) {
        let a = src[i + 3];
        if a == 255 || a == 0 {
            dst[i] = src[i];
            dst[i + 1] = src[i + 1];
            dst[i + 2] = src[i + 2];
            dst[i + 3] = 255;
        } else {
            let af = a as f32 / 255.0;
            dst[i] = (src[i] as f32 / af).min(255.0) as u8;
            dst[i + 1] = (src[i + 1] as f32 / af).min(255.0) as u8;
            dst[i + 2] = (src[i + 2] as f32 / af).min(255.0) as u8;
            dst[i + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beautify_expands_canvas_and_preserves_center() {
        let src = RgbaImage::from_pixel(120, 80, Rgba([20, 200, 120, 255]));
        let styled = beautify_image(&src, BeautifyPreset::Ocean, Some(30));
        assert_eq!(styled.width(), 180);
        assert_eq!(styled.height(), 140);
        assert_eq!(styled.get_pixel(90, 70), &Rgba([20, 200, 120, 255]));
        assert_ne!(styled.get_pixel(5, 5), &Rgba([20, 200, 120, 255]));
    }
}
