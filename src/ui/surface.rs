//! 覆盖窗的帧缓冲：借出一帧像素（`0x00RRGGBB`，行间无填充），画完后提交到窗口。
//!
//! macOS 上 softbuffer 0.4 每次提交都要把整屏 `CGImage` 拷贝给 QuartzCore，Retina 屏约 11 ms，
//! 赶不上刷新率；这里改用 `IOSurface` 直接交给合成器。其他平台沿用 softbuffer。

#[cfg(target_os = "macos")]
pub use macos::{Frame, WindowSurface};
#[cfg(not(target_os = "macos"))]
pub use portable::{Frame, WindowSurface};

#[cfg(not(target_os = "macos"))]
mod portable {
    use std::num::NonZeroU32;
    use std::ops::{Deref, DerefMut};
    use std::sync::Arc;

    use softbuffer::{Buffer, Context, Surface};
    use winit::window::Window;

    type Handle = Arc<Window>;

    pub struct WindowSurface {
        surface: Surface<Handle, Handle>,
        _context: Context<Handle>,
    }

    impl WindowSurface {
        pub fn new(window: &Arc<Window>) -> Result<Self, String> {
            let context = Context::new(window.clone()).map_err(|e| e.to_string())?;
            let surface = Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            Ok(Self {
                surface,
                _context: context,
            })
        }

        pub fn frame(&mut self, width: u32, height: u32) -> Option<Frame<'_>> {
            self.surface
                .resize(NonZeroU32::new(width)?, NonZeroU32::new(height)?)
                .ok()?;
            self.surface.buffer_mut().ok().map(Frame)
        }
    }

    pub struct Frame<'a>(Buffer<'a, Handle, Handle>);

    impl Frame<'_> {
        #[must_use]
        pub fn present(self) -> bool {
            self.0.present().is_ok()
        }
    }

    impl Deref for Frame<'_> {
        type Target = [u32];
        fn deref(&self) -> &[u32] {
            &self.0
        }
    }

    impl DerefMut for Frame<'_> {
        fn deref_mut(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::ops::{Deref, DerefMut};
    use std::ptr;
    use std::sync::Arc;

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::NSView;
    use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_graphics::CGColorSpace;
    use objc2_io_surface::{
        IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace,
        kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
    };
    use objc2_quartz_core::{CALayer, CATransaction};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    /// `kCVPixelFormatType_32BGRA`
    const PIXEL_FORMAT_BGRA: i32 = i32::from_be_bytes(*b"BGRA");
    /// 前台、合成器正在读取、待绘制各一块；都被占用时最多再加一块。
    const MAX_BUFFERS: usize = 4;

    pub struct WindowSurface {
        root: Retained<CALayer>,
        layer: Retained<CALayer>,
        /// 按提交先后排列，末尾是当前显示的一块。
        buffers: Vec<CFRetained<IOSurfaceRef>>,
        canvas: Vec<u32>,
        size: (u32, u32),
        // 图层属于窗口视图，窗口须活得比图层久
        _window: Arc<Window>,
    }

    impl WindowSurface {
        pub fn new(window: &Arc<Window>) -> Result<Self, String> {
            let handle = window.window_handle().map_err(|e| e.to_string())?;
            let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                return Err("需要 AppKit 窗口".into());
            };
            // SAFETY: 句柄来自存活的 winit 窗口，且 winit 只在主线程发放该句柄。
            let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
            view.setWantsLayer(true);
            let root = view.layer().ok_or("视图没有图层")?;
            let layer = CALayer::new();
            layer.setOpaque(true);
            root.addSublayer(&layer);
            Ok(Self {
                root,
                layer,
                buffers: Vec::new(),
                canvas: Vec::new(),
                size: (0, 0),
                _window: window.clone(),
            })
        }

        pub fn frame(&mut self, width: u32, height: u32) -> Option<Frame<'_>> {
            if width == 0 || height == 0 {
                return None;
            }
            if self.size != (width, height) {
                self.size = (width, height);
                self.buffers.clear();
                self.canvas = vec![0; width as usize * height as usize];
            }
            Some(Frame(self))
        }

        /// 取一块合成器没在读的缓冲；当前显示的一块永远不复用。
        fn take_free_buffer(&mut self) -> Option<CFRetained<IOSurfaceRef>> {
            let reusable = self.buffers.len().saturating_sub(1);
            if let Some(idx) = (0..reusable).find(|&i| !self.buffers[i].is_in_use()) {
                return Some(self.buffers.remove(idx));
            }
            if self.buffers.len() < MAX_BUFFERS {
                return create_buffer(self.size.0, self.size.1);
            }
            Some(self.buffers.remove(0))
        }

        fn present(&mut self) -> bool {
            let Some(buffer) = self.take_free_buffer() else {
                return false;
            };
            if !copy_opaque(&self.canvas, self.size.0 as usize, &buffer) {
                return false;
            }

            CATransaction::begin();
            // 关闭 contents 与 frame 变化自带的淡入动画
            CATransaction::setDisableActions(true);
            self.layer.setFrame(self.root.bounds());
            self.layer.setContentsScale(self.root.contentsScale());
            let surface: &IOSurfaceRef = &buffer;
            // SAFETY: IOSurfaceRef 与 IOSurface 对象免费桥接，是 CALayer.contents 接受的类型。
            unsafe {
                let object = &*ptr::from_ref(surface).cast::<AnyObject>();
                self.layer.setContents(Some(object));
            }
            CATransaction::commit();
            self.buffers.push(buffer);
            true
        }
    }

    impl Drop for WindowSurface {
        fn drop(&mut self) {
            self.layer.removeFromSuperlayer();
        }
    }

    fn create_buffer(width: u32, height: u32) -> Option<CFRetained<IOSurfaceRef>> {
        // SAFETY: 读取系统导出的常量字符串。
        let keys: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let values = [width as i32, height as i32, 4, PIXEL_FORMAT_BGRA].map(CFNumber::new_i32);
        let values: Vec<&CFNumber> = values.iter().map(|v| &**v).collect();
        let properties = CFDictionary::from_slices(&keys, &values);
        // SAFETY: 字典的键与值类型符合 IOSurfaceCreate 的约定。
        let surface = unsafe { IOSurfaceRef::new(properties.as_opaque()) }?;
        // 与截图像素一致按设备色彩空间显示，避免合成器另作转换导致偏色
        if let Some(space) = CGColorSpace::new_device_rgb()
            && let Some(plist) = CGColorSpace::property_list(&space)
        {
            let plist: &CFType = &plist;
            // SAFETY: kIOSurfaceColorSpace 的值即色彩空间的 property list。
            unsafe { surface.set_value(kIOSurfaceColorSpace, plist) };
        }
        Some(surface)
    }

    /// 逐行拷入缓冲并补上不透明 alpha；IOSurface 的行宽可能大于画面宽度。
    fn copy_opaque(canvas: &[u32], width: usize, buffer: &IOSurfaceRef) -> bool {
        let options = IOSurfaceLockOptions::empty();
        // SAFETY: seed 允许为空；加锁成功后才访问内存，并在返回前解锁。
        if unsafe { buffer.lock(options, ptr::null_mut()) } != 0 {
            return false;
        }
        let base = buffer.base_address().cast::<c_void>().as_ptr().cast::<u8>();
        let stride = buffer.bytes_per_row();
        for (y, src) in canvas.chunks_exact(width).take(buffer.height()).enumerate() {
            // SAFETY: 缓冲按 width × height × 4 创建，stride 不小于一行像素，首地址按页对齐。
            let dst = unsafe {
                std::slice::from_raw_parts_mut(base.add(y * stride).cast::<u32>(), width)
            };
            for (d, s) in dst.iter_mut().zip(src) {
                *d = *s | 0xFF00_0000;
            }
        }
        // SAFETY: 与上面的加锁配对。
        unsafe { buffer.unlock(options, ptr::null_mut()) == 0 }
    }

    pub struct Frame<'a>(&'a mut WindowSurface);

    impl Frame<'_> {
        #[must_use]
        pub fn present(self) -> bool {
            self.0.present()
        }
    }

    impl Deref for Frame<'_> {
        type Target = [u32];
        fn deref(&self) -> &[u32] {
            &self.0.canvas
        }
    }

    impl DerefMut for Frame<'_> {
        fn deref_mut(&mut self) -> &mut [u32] {
            &mut self.0.canvas
        }
    }
}
