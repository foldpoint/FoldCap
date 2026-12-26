use super::geometry::Rect;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke,
    Transform,
};

use super::text::{draw_text, measure_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Select,
    Rect,
    Ellipse,
    Arrow,
    Brush,
    Mosaic,
    StepBadge,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const RED: Self = Self {
        r: 245,
        g: 34,
        b: 45,
        a: 255,
    };
    pub const ORANGE: Self = Self {
        r: 250,
        g: 140,
        b: 22,
        a: 255,
    };
    pub const GREEN: Self = Self {
        r: 34,
        g: 197,
        b: 94,
        a: 255,
    };
    pub const BLUE: Self = Self {
        r: 37,
        g: 99,
        b: 235,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub fn to_skia(self) -> Color {
        Color::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

/// 坐标全部使用「相对选区左上角、归一化像素」存储，方便预览与最终导出共用同一套矢量。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Annotation {
    Rect {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: RgbaColor,
        stroke_width: f32,
    },
    Ellipse {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: RgbaColor,
        stroke_width: f32,
    },
    Arrow {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: RgbaColor,
        stroke_width: f32,
    },
    Brush {
        points: Vec<(f32, f32)>,
        color: RgbaColor,
        stroke_width: f32,
    },
    Mosaic {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        block_size: u32,
    },
    StepBadge {
        cx: f32,
        cy: f32,
        number: u32,
        color: RgbaColor,
        radius: f32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        color: RgbaColor,
        font_size: f32,
    },
}

#[derive(Debug, Default, Clone)]
pub struct AnnotationStack {
    pub items: Vec<Annotation>,
}

impl AnnotationStack {
    pub fn push(&mut self, item: Annotation) {
        self.items.push(item);
    }

    pub fn undo(&mut self) -> Option<Annotation> {
        self.items.pop()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn next_step_number(&self) -> u32 {
        self.items
            .iter()
            .filter_map(|a| match a {
                Annotation::StepBadge { number, .. } => Some(*number),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1
    }
    /// 预览与导出共用同一块大小语义：block_size 以 surface 物理像素存储，
    /// 预览时按 scale=1.0 直接使用，导出时按 image/surface 比例缩放，确保 Retina 与普屏完全一致。
    pub fn mosaic_block_size_for_scale(scale: f32) -> u32 {
        (12.0 * scale.max(1.0)).round().max(6.0) as u32
    }
}

/// 将所有标注按顺序合成到裁剪后的底图上（先马赛克像素块，再叠加抗锯齿矢量层）。
pub fn render_annotations_onto_image(
    base: &RgbaImage,
    annotations: &[Annotation],
    scale_x: f32,
    scale_y: f32,
) -> RgbaImage {
    let mut out = base.clone();
    if annotations.is_empty() {
        return out;
    }

    // 1. 先应用隐私马赛克（直接对底图做块状像素平均，避免矢量覆盖顺序问题）。
    for item in annotations {
        if let Annotation::Mosaic {
            x0,
            y0,
            x1,
            y1,
            block_size,
        } = item
        {
            apply_mosaic(
                &mut out,
                (*x0 * scale_x).round() as i32,
                (*y0 * scale_y).round() as i32,
                (*x1 * scale_x).round() as i32,
                (*y1 * scale_y).round() as i32,
                ((*block_size as f32) * scale_x.max(scale_y))
                    .round()
                    .max(4.0) as u32,
            );
        }
    }

    // 2. 用 tiny-skia 绘制矢量标注层并合并到底图。
    let Some(mut layer) = Pixmap::new(out.width(), out.height()) else {
        return out;
    };
    draw_vector_annotations(&mut layer, annotations, scale_x, scale_y);
    composite_premul_pixmap_onto_rgba(&mut out, &layer);
    out
}

/// 仅绘制矢量标注（供交互遮罩实时预览；马赛克用虚线框或底图渲染分别处理）。
pub fn draw_vector_annotations(
    pixmap: &mut Pixmap,
    annotations: &[Annotation],
    scale_x: f32,
    scale_y: f32,
) {
    let scale = (scale_x + scale_y) * 0.5;
    for item in annotations {
        match item {
            Annotation::Rect {
                x0,
                y0,
                x1,
                y1,
                color,
                stroke_width,
            } => {
                let left = x0.min(*x1) * scale_x;
                let top = y0.min(*y1) * scale_y;
                let w = (x1 - x0).abs() * scale_x;
                let h = (y1 - y0).abs() * scale_y;
                if w < 1.0 || h < 1.0 {
                    continue;
                }
                if let Some(rect) = SkRect::from_xywh(left, top, w, h) {
                    let path = PathBuilder::from_rect(rect);
                    let mut paint = Paint::default();
                    paint.set_color(color.to_skia());
                    paint.anti_alias = true;
                    let stroke = Stroke {
                        width: (stroke_width * scale).max(1.5),
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
            Annotation::Ellipse {
                x0,
                y0,
                x1,
                y1,
                color,
                stroke_width,
            } => {
                let left = x0.min(*x1) * scale_x;
                let top = y0.min(*y1) * scale_y;
                let w = (x1 - x0).abs() * scale_x;
                let h = (y1 - y0).abs() * scale_y;
                if w < 2.0 || h < 2.0 {
                    continue;
                }
                if let Some(rect) = SkRect::from_xywh(left, top, w, h)
                    && let Some(path) = PathBuilder::from_oval(rect)
                {
                    let mut paint = Paint::default();
                    paint.set_color(color.to_skia());
                    paint.anti_alias = true;
                    let stroke = Stroke {
                        width: (stroke_width * scale).max(1.5),
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
            Annotation::Arrow {
                x0,
                y0,
                x1,
                y1,
                color,
                stroke_width,
            } => {
                draw_arrow(
                    pixmap,
                    *x0 * scale_x,
                    *y0 * scale_y,
                    *x1 * scale_x,
                    *y1 * scale_y,
                    color.to_skia(),
                    (stroke_width * scale).max(2.0),
                );
            }
            Annotation::Brush {
                points,
                color,
                stroke_width,
            } => {
                if points.len() < 2 {
                    continue;
                }
                let mut pb = PathBuilder::new();
                pb.move_to(points[0].0 * scale_x, points[0].1 * scale_y);
                for &(px, py) in &points[1..] {
                    pb.line_to(px * scale_x, py * scale_y);
                }
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(color.to_skia());
                    paint.anti_alias = true;
                    let stroke = Stroke {
                        width: (stroke_width * scale).max(2.0),
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
            Annotation::Mosaic { .. } => {}
            Annotation::StepBadge {
                cx,
                cy,
                number,
                color,
                radius,
            } => {
                draw_step_badge(
                    pixmap,
                    *cx * scale_x,
                    *cy * scale_y,
                    *number,
                    color.to_skia(),
                    (radius * scale).max(11.0),
                );
            }
            Annotation::Text {
                x,
                y,
                text,
                color,
                font_size,
            } => {
                draw_multiline_text_annotation(
                    pixmap,
                    *x * scale_x,
                    *y * scale_y,
                    text,
                    color.to_skia(),
                    (*font_size * scale).max(12.0),
                );
            }
        }
    }
}

/// 绘制带柔和暗影的多行文字标注，确保浅色或深色截图背景下都清晰易读。
pub fn draw_multiline_text_annotation(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    text: &str,
    color: Color,
    font_px: f32,
) {
    let line_h = (font_px * 1.32).ceil();
    let shadow = Color::from_rgba(0.0, 0.0, 0.0, 0.55).unwrap_or(Color::BLACK);
    let offset = (font_px * 0.06).clamp(1.0, 2.5);
    for (idx, line) in text.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let ly = y + idx as f32 * line_h;
        draw_text(pixmap, line, x + offset, ly + offset, font_px, shadow);
        draw_text(pixmap, line, x, ly, font_px, color);
    }
}

pub fn measure_multiline_text(text: &str, font_px: f32) -> (f32, f32) {
    let line_h = (font_px * 1.32).ceil();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut max_w = font_px * 1.5;
    for line in &lines {
        let (w, _) = measure_text(line, font_px);
        if w > max_w {
            max_w = w;
        }
    }
    (max_w.ceil(), (lines.len().max(1) as f32 * line_h).ceil())
}

pub fn draw_arrow(
    pixmap: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: Color,
    stroke_width: f32,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 4.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let max_head = (len * 0.65).max(3.0);
    let head_len = (stroke_width * 4.5).min(max_head).max(3.0);
    let head_half_w = head_len * 0.48;
    let neck_x = x1 - ux * head_len * 0.72;
    let neck_y = y1 - uy * head_len * 0.72;

    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;

    let mut shaft = PathBuilder::new();
    shaft.move_to(x0, y0);
    shaft.line_to(neck_x, neck_y);
    if let Some(path) = shaft.finish() {
        let stroke = Stroke {
            width: stroke_width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    let base_x = x1 - ux * head_len;
    let base_y = y1 - uy * head_len;
    let px = -uy * head_half_w;
    let py = ux * head_half_w;

    let mut head = PathBuilder::new();
    head.move_to(x1, y1);
    head.line_to(base_x + px, base_y + py);
    head.line_to(neck_x, neck_y);
    head.line_to(base_x - px, base_y - py);
    head.close();
    if let Some(path) = head.finish() {
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_step_badge(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    number: u32,
    color: Color,
    radius: f32,
) {
    if let Some(outer) = PathBuilder::from_circle(cx, cy, radius + 1.8) {
        let mut white = Paint::default();
        white.set_color(Color::WHITE);
        white.anti_alias = true;
        pixmap.fill_path(
            &outer,
            &white,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some(inner) = PathBuilder::from_circle(cx, cy, radius) {
        let mut fill = Paint::default();
        fill.set_color(color);
        fill.anti_alias = true;
        pixmap.fill_path(
            &inner,
            &fill,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let label = number.to_string();
    let font_px = radius * 1.25;
    let (tw, th) = measure_text(&label, font_px);
    draw_text(
        pixmap,
        &label,
        cx - tw * 0.5,
        cy - th * 0.52,
        font_px,
        Color::WHITE,
    );
}

pub fn apply_mosaic(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, block_size: u32) {
    let (w, h) = (img.width(), img.height());
    let (pixels, _) = img.as_chunks_mut::<4>();
    mosaic_pixels(
        pixels,
        w as usize,
        (w, h),
        [x0, y0, x1, y1],
        block_size,
        |p| [p[0], p[1], p[2]].map(u32::from),
        |[r, g, b]| [r as u8, g as u8, b as u8, 255],
    );
}

/// 直接在 `0x00RRGGBB` 帧缓冲的 `area` 内打码，坐标相对 `area` 左上角；取色与导出完全一致。
pub fn apply_mosaic_xrgb(
    frame: &mut [u32],
    stride: usize,
    area: Rect,
    corners: [i32; 4],
    block_size: u32,
) {
    let start = area.y as usize * stride + area.x as usize;
    let Some(pixels) = frame.get_mut(start..) else {
        return;
    };
    mosaic_pixels(
        pixels,
        stride,
        (area.width, area.height),
        corners,
        block_size,
        |p| [(p >> 16) & 0xff, (p >> 8) & 0xff, p & 0xff],
        |[r, g, b]| (r << 16) | (g << 8) | b,
    );
}

fn mosaic_pixels<T: Copy>(
    pixels: &mut [T],
    stride: usize,
    (w, h): (u32, u32),
    [x0, y0, x1, y1]: [i32; 4],
    block_size: u32,
    unpack: impl Fn(T) -> [u32; 3],
    pack: impl Fn([u32; 3]) -> T,
) {
    let left = x0.min(x1).clamp(0, w as i32) as usize;
    let right = x0.max(x1).clamp(0, w as i32) as usize;
    let top = y0.min(y1).clamp(0, h as i32) as usize;
    let bottom = y0.max(y1).clamp(0, h as i32) as usize;
    let block = block_size.max(4) as usize;

    for by in (top..bottom).step_by(block) {
        let y_end = (by + block).min(bottom);
        for bx in (left..right).step_by(block) {
            let x_end = (bx + block).min(right);
            let mut sum = [0u64; 3];
            for y in by..y_end {
                for &p in &pixels[y * stride + bx..y * stride + x_end] {
                    for (total, channel) in sum.iter_mut().zip(unpack(p)) {
                        *total += u64::from(channel);
                    }
                }
            }
            let count = ((y_end - by) * (x_end - bx)) as u64;
            let average = pack(sum.map(|total| (total / count) as u32));
            for y in by..y_end {
                pixels[y * stride + bx..y * stride + x_end].fill(average);
            }
        }
    }
}

fn composite_premul_pixmap_onto_rgba(dst: &mut RgbaImage, layer: &Pixmap) {
    let w = dst.width().min(layer.width());
    let h = dst.height().min(layer.height());
    let src = layer.data();
    let stride = layer.width() as usize;
    let dst_stride = dst.width() as usize;
    let dst_raw = dst.as_mut();

    for y in 0..h as usize {
        for x in 0..w as usize {
            let si = (y * stride + x) * 4;
            let sa = src[si + 3] as u32;
            if sa == 0 {
                continue;
            }
            let di = (y * dst_stride + x) * 4;
            if sa == 255 {
                dst_raw[di] = src[si];
                dst_raw[di + 1] = src[si + 1];
                dst_raw[di + 2] = src[si + 2];
                dst_raw[di + 3] = 255;
            } else {
                let inv = 255 - sa;
                dst_raw[di] =
                    (src[si] as u32 + (dst_raw[di] as u32 * inv + 127) / 255).min(255) as u8;
                dst_raw[di + 1] = (src[si + 1] as u32 + (dst_raw[di + 1] as u32 * inv + 127) / 255)
                    .min(255) as u8;
                dst_raw[di + 2] = (src[si + 2] as u32 + (dst_raw[di + 2] as u32 * inv + 127) / 255)
                    .min(255) as u8;
                dst_raw[di + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn frame_mosaic_matches_export_mosaic_and_stays_inside_the_area() {
        let (fw, fh) = (90u32, 70u32);
        let area = Rect::new(13, 9, 61, 47);
        let color = |x: u32, y: u32| [(x * 7) as u8, (y * 5) as u8, (x * y) as u8];
        let mut frame: Vec<u32> = (0..fw * fh)
            .map(|i| {
                let [r, g, b] = color(i % fw, i / fw).map(u32::from);
                (r << 16) | (g << 8) | b
            })
            .collect();
        let before = frame.clone();
        let mut export = RgbaImage::from_fn(area.width, area.height, |x, y| {
            let [r, g, b] = color(x + area.x as u32, y + area.y as u32);
            image::Rgba([r, g, b, 255])
        });
        // 反向拖拽且两端超出选区
        let corners = [200, 40, -5, 6];
        let [x0, y0, x1, y1] = corners;
        apply_mosaic_xrgb(&mut frame, fw as usize, area, corners, 12);
        apply_mosaic(&mut export, x0, y0, x1, y1, 12);
        for y in 0..fh as i32 {
            for x in 0..fw as i32 {
                let got = frame[(y * fw as i32 + x) as usize];
                if area.contains(x, y) {
                    let p = export.get_pixel((x - area.x) as u32, (y - area.y) as u32).0;
                    let want = u32::from_be_bytes([0, p[0], p[1], p[2]]);
                    assert_eq!(got, want, "{x},{y}");
                } else {
                    assert_eq!(got, before[(y * fw as i32 + x) as usize], "{x},{y}");
                }
            }
        }
    }

    #[test]
    fn mosaic_averages_pixels_in_region() {
        let mut img = RgbaImage::from_fn(20, 20, |x, _| {
            if x < 10 {
                Rgba([200, 0, 0, 255])
            } else {
                Rgba([0, 200, 0, 255])
            }
        });
        apply_mosaic(&mut img, 0, 0, 20, 20, 20);
        let p = img.get_pixel(5, 5).0;
        assert_eq!(p, [100, 100, 0, 255]);
    }

    #[test]
    fn step_badge_increments_and_renders_pixels() {
        let mut stack = AnnotationStack::default();
        assert_eq!(stack.next_step_number(), 1);
        stack.push(Annotation::StepBadge {
            cx: 40.0,
            cy: 40.0,
            number: 1,
            color: RgbaColor::RED,
            radius: 14.0,
        });
        assert_eq!(stack.next_step_number(), 2);

        let base = RgbaImage::from_pixel(100, 100, Rgba([255, 255, 255, 255]));
        let rendered = render_annotations_onto_image(&base, &stack.items, 1.0, 1.0);
        // 不同平台字体字形中心落点不同，按圆形徽章区域内非白色像素总量断言渲染生效。
        let changed = rendered
            .pixels()
            .filter(|p| p.0 != [255, 255, 255, 255])
            .count();
        assert!(
            changed > 200,
            "expected rendered step badge pixels, got {changed}"
        );
    }

    #[test]
    fn text_annotation_renders_multiline_pixels() {
        let ann = vec![Annotation::Text {
            x: 8.0,
            y: 8.0,
            text: "Foldpoint\nFoldCap".to_string(),
            color: RgbaColor::RED,
            font_size: 18.0,
        }];
        let base = RgbaImage::from_pixel(200, 100, Rgba([255, 255, 255, 255]));
        let rendered = render_annotations_onto_image(&base, &ann, 1.0, 1.0);
        let changed = rendered
            .pixels()
            .filter(|p| p.0 != [255, 255, 255, 255])
            .count();
        assert!(changed > 30, "expected rendered text pixels, got {changed}");
    }

    #[test]
    fn arrow_short_and_long_drags_never_panic() {
        let base = RgbaImage::from_pixel(120, 120, Rgba([255, 255, 255, 255]));
        for dx in [0.0_f32, 1.0, 4.1, 6.0, 10.0, 18.0, 19.0, 80.0] {
            let ann = vec![Annotation::Arrow {
                x0: 20.0,
                y0: 20.0,
                x1: 20.0 + dx,
                y1: 20.0,
                color: RgbaColor::RED,
                stroke_width: 3.0,
            }];
            let _ = render_annotations_onto_image(&base, &ann, 1.0, 1.0);
        }
    }

    #[test]
    fn retina_mosaic_preview_and_export_block_sizes_match() {
        // 模拟 Retina 2x 屏幕：surface 尺寸 == 抓取物理像素尺寸（scale_x == 1.0, scale == 2.0）
        let bs = AnnotationStack::mosaic_block_size_for_scale(2.0);
        assert_eq!(bs, 24);
        let base = RgbaImage::from_fn(48, 48, |x, _| {
            if x < 12 {
                Rgba([240, 0, 0, 255])
            } else {
                Rgba([0, 240, 0, 255])
            }
        });
        let ann = vec![Annotation::Mosaic {
            x0: 0.0,
            y0: 0.0,
            x1: 48.0,
            y1: 48.0,
            block_size: bs,
        }];
        let exported = render_annotations_onto_image(&base, &ann, 1.0, 1.0);
        let mut preview = base.clone();
        apply_mosaic(&mut preview, 0, 0, 48, 48, bs);
        assert_eq!(exported.as_raw(), preview.as_raw());
    }
}
