use std::sync::OnceLock;

use fontdue::{Font, FontSettings};
use tiny_skia::{Color, Pixmap};

static SYSTEM_FONT: OnceLock<Option<Font>> = OnceLock::new();

fn load_system_font() -> Option<&'static Font> {
    SYSTEM_FONT
        .get_or_init(|| {
            let candidates: &[&str] = if cfg!(target_os = "macos") {
                &[
                    "/System/Library/Fonts/PingFang.ttc",
                    "/System/Library/Fonts/Hiragino Sans GB.ttc",
                    "/System/Library/Fonts/SFNS.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                    "/System/Library/Fonts/Supplemental/Arial.ttf",
                ]
            } else if cfg!(target_os = "windows") {
                &[
                    r"C:\Windows\Fonts\msyh.ttc",
                    r"C:\Windows\Fonts\msyh.ttf",
                    r"C:\Windows\Fonts\simhei.ttf",
                    r"C:\Windows\Fonts\segoeui.ttf",
                    r"C:\Windows\Fonts\arial.ttf",
                ]
            } else {
                &[
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                ]
            };

            for path in candidates {
                if let Ok(bytes) = std::fs::read(path)
                    && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
                {
                    return Some(font);
                }
            }
            None
        })
        .as_ref()
}

/// 测量单行文字的绘制宽高（像素）。使用 fontdue metrics() 避免无谓光栅化，无字体时回退内置点阵。
pub fn measure_text(text: &str, px: f32) -> (f32, f32) {
    if let Some(font) = load_system_font() {
        let mut width = 0.0_f32;
        for ch in text.chars() {
            width += font.metrics(ch, px).advance_width;
        }
        (width.ceil(), (px * 1.2).ceil())
    } else {
        let scale = (px / 8.0).max(1.0).round();
        let w = text.chars().count() as f32 * 6.0 * scale;
        (w, 8.0 * scale)
    }
}

/// 将文字渲染到 tiny-skia Pixmap（左上角起点 `(x, y)`），支持中文与 Retina 缩放。
pub fn draw_text(pixmap: &mut Pixmap, text: &str, x: f32, y: f32, px: f32, color: Color) {
    if let Some(font) = load_system_font() {
        draw_text_fontdue(pixmap, font, text, x, y, px, color);
    } else {
        draw_text_fallback(pixmap, text, x, y, px, color);
    }
}

fn draw_text_fontdue(
    pixmap: &mut Pixmap,
    font: &Font,
    text: &str,
    x: f32,
    y: f32,
    px: f32,
    color: Color,
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    let cr = (color.red() * 255.0).round() as u32;
    let cg = (color.green() * 255.0).round() as u32;
    let cb = (color.blue() * 255.0).round() as u32;
    let ca = (color.alpha() * 255.0).round() as u32;

    let baseline = y + px * 0.85;
    let mut cursor_x = x;

    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, px);
        let gx0 = cursor_x.round() as i32 + metrics.xmin;
        let gy0 = baseline.round() as i32 - metrics.height as i32 - metrics.ymin;

        for row in 0..metrics.height {
            let dy = gy0 + row as i32;
            if dy < 0 || dy >= ph {
                continue;
            }
            for col in 0..metrics.width {
                let dx = gx0 + col as i32;
                if dx < 0 || dx >= pw {
                    continue;
                }
                let cov = bitmap[row * metrics.width + col] as u32;
                if cov == 0 {
                    continue;
                }
                let alpha = (cov * ca + 127) / 255;
                if alpha == 0 {
                    continue;
                }
                let idx = ((dy as usize) * (pw as usize) + (dx as usize)) * 4;
                blend_premul_pixel(&mut data[idx..idx + 4], cr, cg, cb, alpha);
            }
        }
        cursor_x += metrics.advance_width;
    }
}

fn blend_premul_pixel(dst: &mut [u8], r: u32, g: u32, b: u32, a: u32) {
    let sr = (r * a + 127) / 255;
    let sg = (g * a + 127) / 255;
    let sb = (b * a + 127) / 255;
    let inv = 255 - a;
    dst[0] = (sr + (dst[0] as u32 * inv + 127) / 255).min(255) as u8;
    dst[1] = (sg + (dst[1] as u32 * inv + 127) / 255).min(255) as u8;
    dst[2] = (sb + (dst[2] as u32 * inv + 127) / 255).min(255) as u8;
    dst[3] = (a + (dst[3] as u32 * inv + 127) / 255).min(255) as u8;
}

/// 零外部依赖 5x7 ASCII/数字内置回退点阵，确保无系统字体环境仍清晰可读。
fn draw_text_fallback(pixmap: &mut Pixmap, text: &str, x: f32, y: f32, px: f32, color: Color) {
    let scale = (px / 8.0).max(1.0).round() as i32;
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let cr = (color.red() * 255.0).round() as u32;
    let cg = (color.green() * 255.0).round() as u32;
    let cb = (color.blue() * 255.0).round() as u32;
    let ca = (color.alpha() * 255.0).round() as u32;

    let mut cx = x.round() as i32;
    let cy = y.round() as i32;

    for ch in text.chars() {
        let glyph = fallback_glyph(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 0 {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let dx = cx + col * scale + sx;
                        let dy = cy + (row as i32) * scale + sy;
                        if dx >= 0 && dx < pw && dy >= 0 && dy < ph {
                            let idx = ((dy as usize) * (pw as usize) + (dx as usize)) * 4;
                            blend_premul_pixel(&mut data[idx..idx + 4], cr, cg, cb, ca);
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

fn fallback_glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'X' | '×' => [0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x00],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        ' ' => [0x00; 7],
        _ => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F],
    }
}
