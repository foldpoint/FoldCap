use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke,
    Transform,
};

use crate::core::annotate::draw_arrow;
use crate::core::beautify::rounded_rect_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Select,
    Rect,
    Ellipse,
    Arrow,
    Brush,
    Mosaic,
    Stripe,
    StepBadge,
    Text,
    ColorDot,
    Beautify,
    Pin,
    Undo,
    Cancel,
    Confirm,
}

/// 在以 `(cx, cy)` 为中心、尺寸 `size` 的区域内用 tiny-skia 绘制高清矢量图标（Retina 无损）。
pub fn draw_icon(pixmap: &mut Pixmap, kind: IconKind, cx: f32, cy: f32, size: f32, color: Color) {
    let r = size * 0.36;
    let sw = (size * 0.065).max(1.5);
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: sw,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    match kind {
        IconKind::Select => {
            // 鼠标指针轮廓
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.6, cy - r * 0.95);
            pb.line_to(cx - r * 0.6, cy + r * 0.62);
            pb.line_to(cx - r * 0.18, cy + r * 0.24);
            pb.line_to(cx + r * 0.12, cy + r * 0.95);
            pb.line_to(cx + r * 0.42, cy + r * 0.82);
            pb.line_to(cx + r * 0.12, cy + r * 0.14);
            pb.line_to(cx + r * 0.7, cy + r * 0.14);
            pb.close();
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Rect => {
            if let Some(rect) = SkRect::from_xywh(cx - r, cy - r * 0.78, r * 2.0, r * 1.56) {
                let path = PathBuilder::from_rect(rect);
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Ellipse => {
            if let Some(rect) = SkRect::from_xywh(cx - r, cy - r * 0.82, r * 2.0, r * 1.64)
                && let Some(path) = PathBuilder::from_oval(rect)
            {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Arrow => {
            draw_arrow(
                pixmap,
                cx - r,
                cy + r * 0.85,
                cx + r,
                cy - r * 0.85,
                color,
                sw,
            );
        }
        IconKind::Brush => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r, cy + r * 0.6);
            pb.cubic_to(
                cx - r * 0.3,
                cy - r * 0.9,
                cx + r * 0.3,
                cy + r * 0.9,
                cx + r,
                cy - r * 0.6,
            );
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Mosaic => {
            let cell = r * 0.65;
            let start_x = cx - cell * 1.5;
            let start_y = cy - cell * 1.5;
            for row in 0..3 {
                for col in 0..3 {
                    let alpha = if (row + col) % 2 == 0 { 0.95 } else { 0.35 };
                    paint.set_color(
                        Color::from_rgba(color.red(), color.green(), color.blue(), alpha)
                            .unwrap_or(color),
                    );
                    if let Some(rect) = SkRect::from_xywh(
                        start_x + col as f32 * cell + 0.5,
                        start_y + row as f32 * cell + 0.5,
                        (cell - 1.0).max(1.0),
                        (cell - 1.0).max(1.0),
                    ) {
                        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
                    }
                }
            }
        }
        IconKind::Stripe => {
            let side = r * 0.82;
            if let Some(path) =
                rounded_rect_path(cx - side, cy - side, side * 2.0, side * 2.0, r * 0.28)
            {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
            // 45° 斜线，端点落在边框上
            let mut pb = PathBuilder::new();
            for offset in [-0.9_f32, 0.0, 0.9] {
                let (near, far) = ((offset - 1.0).max(-1.0), (offset + 1.0).min(1.0));
                pb.move_to(cx + near * side, cy + (offset - near) * side);
                pb.line_to(cx + far * side, cy + (offset - far) * side);
            }
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::StepBadge => {
            if let Some(circle) = PathBuilder::from_circle(cx, cy, r * 0.95) {
                pixmap.stroke_path(&circle, &paint, &stroke, Transform::identity(), None);
            }
            // 数字用描边绘制，居中且粗细与其他图标一致，不依赖字体
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.22, cy - r * 0.26);
            pb.line_to(cx + r * 0.06, cy - r * 0.46);
            pb.line_to(cx + r * 0.06, cy + r * 0.46);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Text => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.8, cy - r * 0.78);
            pb.line_to(cx + r * 0.8, cy - r * 0.78);
            pb.move_to(cx, cy - r * 0.78);
            pb.line_to(cx, cy + r * 0.85);
            pb.move_to(cx - r * 0.35, cy + r * 0.85);
            pb.line_to(cx + r * 0.35, cy + r * 0.85);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Pin => {
            // 正立图钉：钉帽、钉身、底座与钉针
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.5, cy - r * 0.95);
            pb.line_to(cx + r * 0.5, cy - r * 0.95);
            pb.move_to(cx - r * 0.3, cy - r * 0.95);
            pb.line_to(cx - r * 0.3, cy - r * 0.2);
            pb.line_to(cx - r * 0.68, cy + r * 0.25);
            pb.line_to(cx + r * 0.68, cy + r * 0.25);
            pb.line_to(cx + r * 0.3, cy - r * 0.2);
            pb.line_to(cx + r * 0.3, cy - r * 0.95);
            pb.move_to(cx, cy + r * 0.25);
            pb.line_to(cx, cy + r * 1.0);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::ColorDot => {
            if let Some(outer) = PathBuilder::from_circle(cx, cy, r * 0.95) {
                let mut ring = Paint::default();
                ring.set_color(Color::WHITE);
                ring.anti_alias = true;
                pixmap.fill_path(
                    &outer,
                    &ring,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            if let Some(inner) = PathBuilder::from_circle(cx, cy, r * 0.72) {
                pixmap.fill_path(
                    &inner,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        IconKind::Beautify => {
            // 四角星芒图标，代表一键美化（圆角+阴影+渐变背景）
            let mut pb = PathBuilder::new();
            let inner = r * 0.32;
            pb.move_to(cx, cy - r);
            pb.quad_to(cx + inner * 0.4, cy - inner * 0.4, cx + r, cy);
            pb.quad_to(cx + inner * 0.4, cy + inner * 0.4, cx, cy + r);
            pb.quad_to(cx - inner * 0.4, cy + inner * 0.4, cx - r, cy);
            pb.quad_to(cx - inner * 0.4, cy - inner * 0.4, cx, cy - r);
            pb.close();
            if let Some(path) = pb.finish() {
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        IconKind::Undo => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.8, cy - r * 0.15);
            pb.line_to(cx + r * 0.25, cy - r * 0.15);
            pb.cubic_to(
                cx + r * 0.95,
                cy - r * 0.15,
                cx + r * 0.95,
                cy + r * 0.75,
                cx + r * 0.15,
                cy + r * 0.75,
            );
            pb.line_to(cx - r * 0.35, cy + r * 0.75);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
            let mut arrow = PathBuilder::new();
            arrow.move_to(cx - r * 0.35, cy - r * 0.6);
            arrow.line_to(cx - r * 0.85, cy - r * 0.15);
            arrow.line_to(cx - r * 0.35, cy + r * 0.3);
            if let Some(path) = arrow.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Cancel => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.75, cy - r * 0.75);
            pb.line_to(cx + r * 0.75, cy + r * 0.75);
            pb.move_to(cx + r * 0.75, cy - r * 0.75);
            pb.line_to(cx - r * 0.75, cy + r * 0.75);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        IconKind::Confirm => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.85, cy + r * 0.05);
            pb.line_to(cx - r * 0.2, cy + r * 0.7);
            pb.line_to(cx + r * 0.9, cy - r * 0.65);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }
}
