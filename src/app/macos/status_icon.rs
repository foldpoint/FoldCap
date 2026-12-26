//! 菜单栏图标：选框加右上折角，与应用图标同形。

use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use objc2_foundation::{NSData, NSSize};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

const POINTS: f32 = 18.0;
const SCALE: f32 = 2.0;

/// 模板图只有形状，系统会按菜单栏深浅自动着色。
pub fn template_image() -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(&draw()?.encode_png().ok()?);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    image.setSize(NSSize::new(POINTS as f64, POINTS as f64));
    image.setTemplate(true);
    Some(image)
}

fn draw() -> Option<Pixmap> {
    let side = (POINTS * SCALE) as u32;
    let mut pm = Pixmap::new(side, side)?;
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(Color::BLACK);
    let stroke = Stroke {
        width: 1.6,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let to_pixels = Transform::from_scale(SCALE, SCALE);

    // 四边中段断开，呈选框的虚线感
    let mut frame = PathBuilder::new();
    let (lo, hi) = (3.0, 15.0);
    for line in [
        [(lo, 7.0), (lo, lo), (7.0, lo)],
        [(hi, 11.0), (hi, hi), (11.0, hi)],
        [(7.0, hi), (lo, hi), (lo, 11.0)],
    ] {
        frame.move_to(line[0].0, line[0].1);
        frame.line_to(line[1].0, line[1].1);
        frame.line_to(line[2].0, line[2].1);
    }
    pm.stroke_path(&frame.finish()?, &paint, &stroke, to_pixels, None);

    let mut fold = PathBuilder::new();
    fold.move_to(10.2, 2.6);
    fold.line_to(15.4, 7.8);
    fold.line_to(10.2, 7.8);
    fold.close();
    pm.fill_path(&fold.finish()?, &paint, FillRule::Winding, to_pixels, None);
    Some(pm)
}
