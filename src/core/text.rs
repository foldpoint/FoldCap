use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::sync::{LazyLock, Mutex};

use ab_glyph::{Font, FontRef, GlyphId};
use memmap2::Mmap;
use tiny_skia::{Color, Pixmap};

struct Renderer<'a> {
    font: FontRef<'a>,
    cache: Mutex<GlyphCache>,
}

fn load_system_font() -> Option<&'static Renderer<'static>> {
    // Keep the backing storage alive for the borrowed face, without leaking
    // rejected candidates or manufacturing a 'static reference with unsafe.
    static DATA: LazyLock<Option<Mmap>> = LazyLock::new(find_font);
    static SYSTEM: LazyLock<Option<Renderer<'static>>> = LazyLock::new(|| {
        Some(Renderer {
            font: FontRef::try_from_slice(DATA.as_deref()?).ok()?,
            cache: Mutex::default(),
        })
    });
    SYSTEM.as_ref()
}

fn find_font() -> Option<Mmap> {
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

    candidates.iter().find_map(|path| {
        let file = File::open(path).ok()?;
        // SAFETY: Only fixed, OS-managed system fonts are mapped. We rely on
        // their contents not being modified in place during this process.
        let data = unsafe { Mmap::map(&file) }.ok()?;
        FontRef::try_from_slice(&data).ok()?.units_per_em()?;
        Some(data)
    })
}

// One face per renderer. Preserve fractional DPI sizes exactly.
type Key = (GlyphId, u32);
const MAX_GLYPHS: usize = 1024;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct GlyphCache {
    masks: HashMap<Key, GlyphMask>,
    fifo: VecDeque<Key>,
    bytes: usize,
}

impl GlyphCache {
    fn get_or_insert(&mut self, key: Key, make: impl FnOnce() -> GlyphMask) -> &GlyphMask {
        if !self.masks.contains_key(&key) {
            let mask = make();
            while self.masks.len() >= MAX_GLYPHS || self.bytes + mask.data.len() > MAX_BYTES {
                let oldest = self.fifo.pop_front().unwrap();
                self.bytes -= self.masks.remove(&oldest).unwrap().data.len();
            }
            self.bytes += mask.data.len();
            self.fifo.push_back(key);
            self.masks.insert(key, mask);
        }
        &self.masks[&key]
    }
}

#[derive(Default)]
struct GlyphMask {
    left: i32,
    top: i32,
    width: usize,
    data: Vec<u8>,
}

impl Renderer<'_> {
    // FoldCap sizes refer to the EM square. ab_glyph scales by font height.
    fn layout(&self, text: &str, px: f32, mut visit: impl FnMut(GlyphId, f32)) -> f32 {
        let scale = px / self.font.units_per_em().unwrap();
        let mut cursor = 0.0;
        for ch in text.chars() {
            let id = self.font.glyph_id(ch);
            visit(id, cursor);
            cursor += scale * self.font.h_advance_unscaled(id);
        }
        cursor
    }

    fn rasterize(&self, id: GlyphId, px: f32) -> GlyphMask {
        let height = px * self.font.height_unscaled() / self.font.units_per_em().unwrap();
        let Some(outline) = self.font.outline_glyph(id.with_scale(height)) else {
            return GlyphMask::default();
        };
        let bounds = outline.px_bounds();
        let width = bounds.width() as usize;
        let height = bounds.height() as usize;
        // Bound the rasterizer's scratch space even on 32-bit builds.
        let Some(len) = width
            .checked_mul(height)
            .filter(|n| (1..=MAX_BYTES).contains(n))
        else {
            return GlyphMask::default();
        };
        let mut data = vec![0; len];
        outline.draw(|x, y, coverage| {
            data[y as usize * width + x as usize] = (coverage * 255.0).round() as u8;
        });
        GlyphMask {
            left: bounds.min.x as i32,
            top: bounds.min.y as i32,
            width,
            data,
        }
    }
}

/// 测量单行文字的绘制宽高（像素）。只查询字宽，不光栅化。
pub fn measure_text(text: &str, px: f32) -> (f32, f32) {
    if let Some(font) = load_system_font() {
        let width = font.layout(text, px, |_, _| {});
        (width.ceil(), (px * 1.2).ceil())
    } else {
        measure_fallback(text, px)
    }
}

fn measure_fallback(text: &str, px: f32) -> (f32, f32) {
    let scale = (px / 8.0).max(1.0).round();
    (text.chars().count() as f32 * 6.0 * scale, 8.0 * scale)
}

/// 将文字渲染到 tiny-skia Pixmap（左上角起点 `(x, y)`），支持中文与 Retina 缩放。
pub fn draw_text(pixmap: &mut Pixmap, text: &str, x: f32, y: f32, px: f32, color: Color) {
    if let Some(font) = load_system_font() {
        draw_text_system(pixmap, font, text, x, y, px, color);
    } else {
        draw_text_fallback(pixmap, text, x, y, px, color);
    }
}

fn draw_text_system(
    pixmap: &mut Pixmap,
    font: &Renderer<'_>,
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
    let mut cache = font.cache.lock().unwrap_or_else(|e| e.into_inner());
    font.layout(text, px, |id, offset| {
        let mask = cache.get_or_insert((id, px.to_bits()), || font.rasterize(id, px));
        let gx0 = (x + offset).round() as i32 + mask.left;
        let gy0 = baseline.round() as i32 + mask.top;

        for (row, pixels) in mask.data.chunks(mask.width.max(1)).enumerate() {
            let dy = gy0 + row as i32;
            if dy < 0 || dy >= ph {
                continue;
            }
            for (col, &value) in pixels.iter().enumerate() {
                let dx = gx0 + col as i32;
                if dx < 0 || dx >= pw {
                    continue;
                }
                let cov = value as u32;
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
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_text_scales_and_preedit_starts_at_measured_advance() {
        // Original test-only rectangles, EM 1000, line height 1200.
        // Advances for A, space, 1 and 中 are 500, 250, 600 and 1000.
        let font = Renderer {
            font: FontRef::try_from_slice(include_bytes!("../../tests/fixtures/rectangles.ttf"))
                .unwrap(),
            cache: Mutex::default(),
        };
        for scale in [1, 2] {
            let px = (20 * scale) as f32;
            let offset = font.layout("A 1", px, |_, _| {});
            assert_eq!(offset, (27 * scale) as f32);
            assert_eq!(font.layout("A 1中", px, |_, _| {}), (47 * scale) as f32);
            assert_eq!(font.cache.lock().unwrap().masks.len(), 4 * (scale - 1));
            let mut canvas = Pixmap::new(100, 50).unwrap();
            draw_text_system(&mut canvas, &font, "A 1中", 0., 0., px, Color::WHITE);
            let mut split = Pixmap::new(100, 50).unwrap();
            draw_text_system(&mut split, &font, "A 1", 0., 0., px, Color::WHITE);
            draw_text_system(&mut split, &font, "中", offset, 0., px, Color::WHITE);
            assert_eq!(canvas.data(), split.data());
            let ink = |x: usize, y: usize| canvas.pixels()[y * 100 + x].alpha();
            assert_eq!(ink(0, 3 * scale - 1), 0);
            assert_eq!(ink(0, 3 * scale), 255);
            assert_eq!(ink(12 * scale, 10 * scale), 0);
            assert_eq!(ink(47 * scale - 1, 17 * scale - 1), 255);
            assert_eq!(ink(47 * scale, 17 * scale - 1), 0);
            assert_eq!(font.cache.lock().unwrap().masks.len(), 4 * scale);
        }
    }

    #[test]
    fn cache_reuses_masks_and_bounds_even_empty_glyphs() {
        let mut cache = GlyphCache::default();
        for i in 0..=MAX_GLYPHS {
            let key = (GlyphId(i as u16), 14.5_f32.to_bits());
            cache.get_or_insert(key, GlyphMask::default);
            cache.get_or_insert(key, || panic!("repeated rasterization"));
        }
        assert_eq!(cache.masks.len(), MAX_GLYPHS);
        assert!(!cache.masks.contains_key(&(GlyphId(0), 14.5_f32.to_bits())));
        for px in [14.25_f32, 14.75] {
            cache.get_or_insert((GlyphId(1), px.to_bits()), || GlyphMask {
                data: vec![0; MAX_BYTES / 2 + 1],
                ..Default::default()
            });
        }
        assert_eq!(cache.bytes, MAX_BYTES / 2 + 1);
        assert_eq!(cache.masks.len(), 1);
    }

    #[test]
    fn bitmap_fallback_scales_and_clips_without_a_font() {
        assert_eq!(measure_fallback("A1中", 16.), (36., 16.));
        let mut canvas = Pixmap::new(36, 16).unwrap();
        draw_text_fallback(&mut canvas, "A1中", -2., 0., 16., Color::WHITE);
        assert_eq!(canvas.pixel(0, 0).unwrap().alpha(), 255);
        assert_eq!(canvas.pixel(31, 13).unwrap().alpha(), 255);
        assert_eq!(canvas.pixel(32, 13).unwrap().alpha(), 0);
    }
}
