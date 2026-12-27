//! Windows 托盘与窗口图标：优先读取嵌入 PE 资源的 AppIcon.ico，缺失时由 tiny-skia 绘制回退图标。

use std::ptr::{null, null_mut};

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
};

/// 嵌入 PE 资源的应用图标 ID，与 `build.rs` 生成的 `.rc` 保持一致。
pub const APP_ICON_RES_ID: usize = 1;

pub struct OwnedIcon(HICON);

impl OwnedIcon {
    pub fn raw(&self) -> HICON {
        self.0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 该图标由 LoadImageW(独立副本) 或 CreateIconIndirect 创建，归本对象独占释放。
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

/// 加载指定像素尺寸的图标；优先从 PE 嵌入资源按目标尺寸提取，开发态无资源时用矢量绘制回退。
pub fn load_icon(size_px: i32) -> Option<OwnedIcon> {
    let size = size_px.max(16);
    if let Some(icon) = load_embedded_icon(size) {
        return Some(icon);
    }
    render_fallback_icon(size as u32)
}

fn load_embedded_icon(size_px: i32) -> Option<OwnedIcon> {
    // SAFETY: GetModuleHandleW(null) 返回当前 exe 模块句柄；MAKEINTRESOURCEW(1) 按整数 ID 查找。
    unsafe {
        let hinst = GetModuleHandleW(null());
        if hinst.is_null() {
            return None;
        }
        let handle = LoadImageW(
            hinst,
            APP_ICON_RES_ID as *const u16,
            IMAGE_ICON,
            size_px,
            size_px,
            LR_DEFAULTCOLOR,
        );
        if handle.is_null() {
            None
        } else {
            Some(OwnedIcon(handle as HICON))
        }
    }
}

fn render_fallback_icon(side: u32) -> Option<OwnedIcon> {
    let mut pm = Pixmap::new(side, side)?;
    let scale = side as f32 / 18.0;
    let to_pixels = Transform::from_scale(scale, scale);

    // 深色圆角底板 + 橙红折角品牌识别色，在浅色与深色任务栏上都清晰可辨
    let mut bg_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    bg_paint.set_color_rgba8(31, 35, 43, 255);
    let mut bg = PathBuilder::new();
    bg.push_rect(tiny_skia::Rect::from_xywh(1.0, 1.0, 16.0, 16.0)?);
    pm.fill_path(&bg.finish()?, &bg_paint, FillRule::Winding, to_pixels, None);

    let mut frame_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    frame_paint.set_color(Color::WHITE);
    let stroke = Stroke {
        width: 1.5,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let mut frame = PathBuilder::new();
    let (lo, hi) = (3.5, 14.5);
    for line in [
        [(lo, 7.2), (lo, lo), (7.2, lo)],
        [(hi, 10.8), (hi, hi), (10.8, hi)],
        [(7.2, hi), (lo, hi), (lo, 10.8)],
    ] {
        frame.move_to(line[0].0, line[0].1);
        frame.line_to(line[1].0, line[1].1);
        frame.line_to(line[2].0, line[2].1);
    }
    pm.stroke_path(&frame.finish()?, &frame_paint, &stroke, to_pixels, None);

    let mut fold_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    fold_paint.set_color_rgba8(223, 75, 42, 255);
    let mut fold = PathBuilder::new();
    fold.move_to(9.8, 3.0);
    fold.line_to(15.0, 8.2);
    fold.line_to(9.8, 8.2);
    fold.close();
    pm.fill_path(
        &fold.finish()?,
        &fold_paint,
        FillRule::Winding,
        to_pixels,
        None,
    );

    pixmap_to_hicon(&pm)
}

fn pixmap_to_hicon(pm: &Pixmap) -> Option<OwnedIcon> {
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    // 负高度表示自顶向下 DIB，与 tiny-skia 行序一致
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    unsafe {
        let hdc = GetDC(null_mut());
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color_bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !hdc.is_null() {
            ReleaseDC(null_mut(), hdc);
        }
        if color_bmp.is_null() || bits.is_null() {
            if !color_bmp.is_null() {
                DeleteObject(color_bmp);
            }
            return None;
        }

        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        let src = pm.data();
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            // tiny-skia 存的是预乘 RGBA，Windows 32-bit HICON 需要 BGRA
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }

        let mask_bmp = CreateBitmap(w, h, 1, 1, null());
        let icon = if mask_bmp.is_null() {
            null_mut()
        } else {
            let info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask_bmp,
                hbmColor: color_bmp,
            };
            let hicon = CreateIconIndirect(&info);
            DeleteObject(mask_bmp);
            hicon
        };
        DeleteObject(color_bmp);

        if icon.is_null() {
            None
        } else {
            Some(OwnedIcon(icon))
        }
    }
}
