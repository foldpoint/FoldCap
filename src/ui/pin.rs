use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;
use image::imageops::FilterType;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId, WindowLevel};

use crate::core::capture::{
    AppError, OutputFormat, TempFileGuard, create_private_temp_file, encode_image,
};
use crate::core::clipboard;
use crate::platform;

/// 等比例计算初始逻辑尺寸，确保超宽/超长截图保持原始宽高比不拉伸变形。
pub fn compute_proportional_fit_size(
    img_w: u32,
    img_h: u32,
    scale: f64,
    max_w: f64,
    max_h: f64,
) -> (f64, f64) {
    let s = scale.max(1.0);
    let nat_w = (img_w as f64 / s).max(1.0);
    let nat_h = (img_h as f64 / s).max(1.0);
    let fit = (max_w / nat_w).min(max_h / nat_h).min(1.0);
    let mut w = nat_w * fit;
    let mut h = nat_h * fit;
    // 若整体过小（长边不足 48px），按统一缩放系数同比例放大，避免破坏极端宽高比。
    let min_long_side = 48.0;
    if w.max(h) < min_long_side {
        let boost = min_long_side / w.max(h);
        w *= boost;
        h *= boost;
    }
    (w.round().max(1.0), h.round().max(1.0))
}

struct PinApp {
    source: RgbaImage,
    base_logical_w: f64,
    base_logical_h: f64,
    initial_pos: Option<(i32, i32)>,
    zoom: f64,
    modifiers: ModifiersState,
    last_click: Option<Instant>,

    window: Option<Arc<Window>>,
    _context: Option<Context<Arc<Window>>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    cached_size: (u32, u32),
    cached_xrgb: Vec<u32>,
    error: Option<AppError>,
}

impl PinApp {
    fn apply_zoom(&mut self, next_zoom: f64) {
        let clamped = next_zoom.clamp(0.25, 3.0);
        if (clamped - self.zoom).abs() < 0.01 {
            return;
        }
        self.zoom = clamped;
        if let Some(win) = &self.window {
            // 使用统一有效缩放系数，保证极端宽高比缩放时绝不分别截断导致拉伸变形。
            let long_side = self.base_logical_w.max(self.base_logical_h).max(1.0);
            let min_zoom = (48.0 / long_side).min(1.0);
            let eff_zoom = self.zoom.max(min_zoom);
            let lw = (self.base_logical_w * eff_zoom).round().max(1.0);
            let lh = (self.base_logical_h * eff_zoom).round().max(1.0);
            let _ = win.request_inner_size(LogicalSize::new(lw, lh));
            win.request_redraw();
        }
    }

    fn render(&mut self) {
        let (Some(win), Some(surface)) = (&self.window, &mut self.surface) else {
            return;
        };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if self.cached_size != (size.width, size.height) {
            let resized =
                if self.source.width() == size.width && self.source.height() == size.height {
                    std::borrow::Cow::Borrowed(&self.source)
                } else {
                    std::borrow::Cow::Owned(image::imageops::resize(
                        &self.source,
                        size.width,
                        size.height,
                        FilterType::Triangle,
                    ))
                };
            let count = (size.width as usize) * (size.height as usize);
            self.cached_xrgb.resize(count, 0);
            let raw = resized.as_raw();
            // 对半透明 PNG 按深灰底 (#1E293B) 正确混合 Alpha，避免透明像素退化为黑块。
            const BG_R: u32 = 30;
            const BG_G: u32 = 41;
            const BG_B: u32 = 59;
            for i in 0..count {
                let r = raw[i * 4] as u32;
                let g = raw[i * 4 + 1] as u32;
                let b = raw[i * 4 + 2] as u32;
                let a = raw[i * 4 + 3] as u32;
                let (or, og, ob) = if a == 255 {
                    (r, g, b)
                } else {
                    let inv = 255 - a;
                    (
                        (r * a + BG_R * inv + 127) / 255,
                        (g * a + BG_G * inv + 127) / 255,
                        (b * a + BG_B * inv + 127) / 255,
                    )
                };
                self.cached_xrgb[i] = (or << 16) | (og << 8) | ob;
            }
            let w = size.width as usize;
            let h = size.height as usize;
            let border = 0x00475569;
            for x in 0..w {
                self.cached_xrgb[x] = border;
                self.cached_xrgb[(h - 1) * w + x] = border;
            }
            for y in 0..h {
                self.cached_xrgb[y * w] = border;
                self.cached_xrgb[y * w + (w - 1)] = border;
            }
            self.cached_size = (size.width, size.height);
        }

        let (Some(nw), Some(nh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        if surface.resize(nw, nh).is_err() {
            return;
        }
        if let Ok(mut buffer) = surface.buffer_mut() {
            if buffer.len() == self.cached_xrgb.len() {
                buffer.copy_from_slice(&self.cached_xrgb);
            }
            let _ = buffer.present();
        }
    }
}

impl ApplicationHandler for PinApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = WindowAttributes::default()
            .with_title("FoldCap Pin")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(self.base_logical_w, self.base_logical_h));
        if let Some((px, py)) = self.initial_pos {
            if platform::monitor_coords_are_logical() {
                attrs = attrs.with_position(LogicalPosition::new(px as f64, py as f64));
            } else {
                attrs = attrs.with_position(PhysicalPosition::new(px, py));
            }
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                self.error = Some(AppError::capture(format!("创建钉图窗口失败: {err}")));
                event_loop.exit();
                return;
            }
        };
        platform::configure_pin_window(&window);
        window.set_cursor(CursorIcon::Grab);

        let scale = window.scale_factor().max(1.0);
        let (lw, lh) = compute_proportional_fit_size(
            self.source.width(),
            self.source.height(),
            scale,
            1400.0,
            900.0,
        );
        self.base_logical_w = lw;
        self.base_logical_h = lh;
        let _ = window.request_inner_size(LogicalSize::new(lw, lh));

        let context = match Context::new(window.clone()) {
            Ok(c) => c,
            Err(err) => {
                self.error = Some(AppError::capture(format!("初始化钉图上下文失败: {err}")));
                event_loop.exit();
                return;
            }
        };
        let surface = match Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(err) => {
                self.error = Some(AppError::capture(format!("创建钉图帧缓冲失败: {err}")));
                event_loop.exit();
                return;
            }
        };
        window.request_redraw();
        self.window = Some(window);
        self._context = Some(context);
        self.surface = Some(surface);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Resized(_) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.render(),
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64 * 0.1,
                    MouseScrollDelta::PixelDelta(pos) => pos.y * 0.004,
                };
                if dy.abs() > 0.001 {
                    self.apply_zoom(self.zoom + dy);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if state != ElementState::Pressed {
                    return;
                }
                match button {
                    MouseButton::Right => event_loop.exit(),
                    MouseButton::Left => {
                        let now = Instant::now();
                        if self
                            .last_click
                            .map(|t| now.duration_since(t) < Duration::from_millis(320))
                            .unwrap_or(false)
                        {
                            event_loop.exit();
                            return;
                        }
                        self.last_click = Some(now);
                        if let Some(w) = &self.window {
                            let _ = w.drag_window();
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let cmd = self.modifiers.super_key() || self.modifiers.control_key();
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Character(ref ch) => match ch.to_ascii_lowercase().as_str() {
                        "c" if cmd => {
                            let _ = clipboard::copy_image(&self.source);
                        }
                        "s" if cmd => {
                            if let Ok(bytes) = encode_image(&self.source, OutputFormat::Png, 90) {
                                let _ = create_private_temp_file(
                                    "foldcap-pin-save",
                                    "png",
                                    Some(&bytes),
                                );
                            }
                        }
                        "+" | "=" => self.apply_zoom(self.zoom + 0.1),
                        "-" => self.apply_zoom(self.zoom - 0.1),
                        "0" => self.apply_zoom(1.0),
                        _ => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// 启动原生悬浮钉图窗口（支持任意处拖拽移动、滚轮/+/-缩放、0重置、Cmd/Ctrl+C 复制、双击/右键/Esc 关闭）。
pub fn run_pin_image(source: RgbaImage, initial_pos: Option<(i32, i32)>) -> Result<(), AppError> {
    let event_loop =
        EventLoop::new().map_err(|e| AppError::capture(format!("无法创建钉图事件循环: {e}")))?;
    let (init_w, init_h) =
        compute_proportional_fit_size(source.width(), source.height(), 1.0, 1200.0, 800.0);
    let mut app = PinApp {
        source,
        base_logical_w: init_w,
        base_logical_h: init_h,
        initial_pos,
        zoom: 1.0,
        modifiers: ModifiersState::empty(),
        last_click: None,
        window: None,
        _context: None,
        surface: None,
        cached_size: (0, 0),
        cached_xrgb: Vec::new(),
        error: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| AppError::capture(format!("钉图窗口事件循环异常: {e}")))?;
    if let Some(err) = app.error {
        return Err(err);
    }
    Ok(())
}

pub fn run_pin_from_file(
    path: &Path,
    initial_pos: Option<(i32, i32)>,
    delete_after_load: bool,
) -> Result<(), AppError> {
    // 若开启 delete_after_load，即使解码失败也通过 RAII 守卫清理临时截图，避免残留。
    let _guard = delete_after_load.then(|| TempFileGuard::new(path.to_path_buf()));
    let img = image::open(path)
        .map_err(|e| AppError::io(format!("加载钉图文件失败 ({}): {e}", path.display())))?
        .to_rgba8();
    drop(_guard);
    run_pin_image(img, initial_pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_fit_preserves_aspect_ratio_for_wide_images() {
        let (w, h) = compute_proportional_fit_size(4000, 500, 1.0, 1400.0, 900.0);
        assert_eq!(w, 1400.0);
        assert_eq!(h, 175.0);

        // 极端细长图（4000x50）不应被独立下限拉伸变形
        let (w2, h2) = compute_proportional_fit_size(4000, 50, 1.0, 1400.0, 900.0);
        assert_eq!(w2, 1400.0);
        assert_eq!(h2, 18.0);
    }
}
