use std::ffi::c_void;
use std::ptr;

use objc2_app_kit::{NSView, NSWindowCollectionBehavior};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFNumberType, CFString, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::Window;

use crate::core::capture::WindowInfo;
use crate::core::geometry::{Rect, is_system_chrome_window};

use super::{ControlHit, PermissionStatus};

// 按 macOS SDK 头文件定义：CGPreflightScreenCaptureAccess 返回 C bool；
// AX 接口的 Boolean 为 unsigned char (u8)，AXValueType 为 UInt32 (u32)。
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, timeout_in_seconds: f32) -> i32;
    fn AXUIElementCopyElementAtPosition(
        application: *const c_void,
        x: f32,
        y: f32,
        element: *mut *const c_void,
    ) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: *const c_void, value_type: u32, value_ptr: *mut c_void) -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
}

const K_AX_ERROR_SUCCESS: i32 = 0;
const K_AX_VALUE_CGPOINT_TYPE: u32 = 1;
const K_AX_VALUE_CGSIZE_TYPE: u32 = 2;

/// RAII 包装 CoreFoundation / AXUIElement 拥有权句柄，确保任意返回路径自动 CFRelease。
struct OwnedCf(*const c_void);

impl OwnedCf {
    fn new(ptr: *const c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for OwnedCf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// 请求录屏权限；首次调用会弹出系统授权提示，并把当前应用加入授权列表。
pub fn request_screen_recording() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

/// 请求辅助功能权限，同时把当前应用加入授权列表。
pub fn request_accessibility() -> bool {
    // SAFETY: 系统导出的常量键；字典在调用期间存活。
    unsafe {
        let options =
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(ptr::from_ref(&*options).cast()) != 0
    }
}

/// 截图遮罩与钉图不占用程序坞，也不出现在应用切换器里。
pub fn event_loop() -> Result<EventLoop<()>, EventLoopError> {
    EventLoop::builder()
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
}

pub fn check_permissions() -> PermissionStatus {
    let screen_ok = unsafe { CGPreflightScreenCaptureAccess() };
    let ax_ok = unsafe { AXIsProcessTrusted() != 0 };
    let hint = match (screen_ok, ax_ok) {
        (false, false) => Some(
            "请在「系统设置 → 隐私与安全性」中开启「录屏与系统录音」（必需）和「辅助功能」（可选，用于控件级吸边），然后重启进程。"
                .to_string(),
        ),
        (false, true) => Some(
            "请在「系统设置 → 隐私与安全性 → 录屏与系统录音」中允许当前终端或应用，然后重启进程。"
                .to_string(),
        ),
        (true, false) => Some(
            "录屏权限已就绪；如需控件级智能吸边，可在「隐私与安全性 → 辅助功能」中授权当前进程。"
                .to_string(),
        ),
        (true, true) => None,
    };
    PermissionStatus {
        platform: "macos",
        screen_recording_granted: Some(screen_ok),
        accessibility_granted: Some(ax_ok),
        hint,
    }
}

/// 通过底层目标窗口 PID 直接查询 AXUIElement 树，穿透冻结覆盖窗识别子控件；
/// 显式设置短超时（0.08s），防止目标应用无响应拖垮交互界面。
pub fn hit_test_control(pid: u32, global_x: f32, global_y: f32) -> Option<ControlHit> {
    if pid == 0 {
        return None;
    }
    unsafe {
        if AXIsProcessTrusted() == 0 {
            return None;
        }
        let app_ax = OwnedCf::new(AXUIElementCreateApplication(pid as i32))?;
        let _ = AXUIElementSetMessagingTimeout(app_ax.as_ptr(), 0.08);

        let mut raw_elem: *const c_void = ptr::null();
        let err =
            AXUIElementCopyElementAtPosition(app_ax.as_ptr(), global_x, global_y, &mut raw_elem);
        if err != K_AX_ERROR_SUCCESS {
            return None;
        }
        let elem = OwnedCf::new(raw_elem)?;
        let _ = AXUIElementSetMessagingTimeout(elem.as_ptr(), 0.08);

        let pos = ax_copy_cgpoint(elem.as_ptr(), "AXPosition")?;
        let size = ax_copy_cgsize(elem.as_ptr(), "AXSize")?;
        let role = ax_copy_string(elem.as_ptr(), "AXRole").unwrap_or_default();
        let title = ax_copy_string(elem.as_ptr(), "AXTitle")
            .filter(|s| !s.is_empty())
            .or_else(|| ax_copy_string(elem.as_ptr(), "AXDescription"))
            .unwrap_or_default();

        let w = size.width.round() as i64;
        let h = size.height.round() as i64;
        if w < 16 || h < 16 || w > 16000 || h > 16000 {
            return None;
        }
        if matches!(role.as_str(), "AXApplication" | "AXWindow" | "") {
            return None;
        }
        let readable_role = role.strip_prefix("AX").unwrap_or(&role).to_string();
        Some(ControlHit {
            role: readable_role,
            title,
            rect: Rect::new(
                pos.x.round() as i32,
                pos.y.round() as i32,
                w as u32,
                h as u32,
            ),
        })
    }
}

unsafe fn ax_copy_attr(elem: *const c_void, name: &str) -> Option<OwnedCf> {
    let key = CFString::from_str(name);
    let mut out: *const c_void = ptr::null();
    let err = unsafe {
        AXUIElementCopyAttributeValue(elem, (key.as_ref() as *const CFString).cast(), &mut out)
    };
    if err == K_AX_ERROR_SUCCESS {
        OwnedCf::new(out)
    } else {
        None
    }
}

unsafe fn ax_copy_cgpoint(elem: *const c_void, name: &str) -> Option<CGPoint> {
    let val = unsafe { ax_copy_attr(elem, name)? };
    if unsafe { CFGetTypeID(val.as_ptr()) != AXValueGetTypeID() } {
        return None;
    }
    let mut pt = CGPoint::default();
    let ok = unsafe {
        AXValueGetValue(
            val.as_ptr(),
            K_AX_VALUE_CGPOINT_TYPE,
            (&mut pt as *mut CGPoint).cast(),
        ) != 0
    };
    ok.then_some(pt)
}

unsafe fn ax_copy_cgsize(elem: *const c_void, name: &str) -> Option<CGSize> {
    let val = unsafe { ax_copy_attr(elem, name)? };
    if unsafe { CFGetTypeID(val.as_ptr()) != AXValueGetTypeID() } {
        return None;
    }
    let mut sz = CGSize::default();
    let ok = unsafe {
        AXValueGetValue(
            val.as_ptr(),
            K_AX_VALUE_CGSIZE_TYPE,
            (&mut sz as *mut CGSize).cast(),
        ) != 0
    };
    ok.then_some(sz)
}

unsafe fn ax_copy_string(elem: *const c_void, name: &str) -> Option<String> {
    let val = unsafe { ax_copy_attr(elem, name)? };
    if unsafe { CFGetTypeID(val.as_ptr()) != CFStringGetTypeID() } {
        return None;
    }
    let cf_str = val.as_ptr() as *const CFString;
    Some(unsafe { (*cf_str).to_string() })
}

/// 单次 O(N) 调用 CGWindowListCopyWindowInfo 枚举窗口，并对所有 CFDictionary 字段做 CFGetTypeID 校验。
pub fn list_windows_fast() -> Option<Result<Vec<WindowInfo>, String>> {
    unsafe {
        let Some(cf_array) = CGWindowListCopyWindowInfo(
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
            0,
        ) else {
            return Some(Err("CGWindowListCopyWindowInfo 返回空".to_string()));
        };

        let count = cf_array.count();
        let mut out = Vec::with_capacity(count as usize);

        for i in 0..count {
            let dict_ptr = cf_array.value_at_index(i);
            if dict_ptr.is_null() || CFGetTypeID(dict_ptr) != CFDictionaryGetTypeID() {
                continue;
            }
            let dict = &*(dict_ptr as *const CFDictionary);

            let layer = cf_dict_i32(dict, "kCGWindowLayer").unwrap_or(-1);
            if layer != 0 {
                continue;
            }
            let alpha = cf_dict_f64(dict, "kCGWindowAlpha").unwrap_or(1.0);
            if alpha <= 0.01 {
                continue;
            }
            let Some(rect) = cf_dict_rect(dict, "kCGWindowBounds") else {
                continue;
            };
            let w = rect.size.width.round() as i64;
            let h = rect.size.height.round() as i64;
            if w < 24 || h < 24 {
                continue;
            }

            let app_name = cf_dict_string(dict, "kCGWindowOwnerName").unwrap_or_default();
            let title = cf_dict_string(dict, "kCGWindowName").unwrap_or_default();
            if is_system_chrome_window(&app_name, &title) {
                continue;
            }

            let id = cf_dict_i32(dict, "kCGWindowNumber").unwrap_or(0) as u32;
            let pid = cf_dict_i32(dict, "kCGWindowOwnerPID").unwrap_or(0) as u32;

            out.push(WindowInfo {
                id,
                pid,
                app_name,
                title,
                x: rect.origin.x.round() as i32,
                y: rect.origin.y.round() as i32,
                width: w as u32,
                height: h as u32,
                z: (count - i) as i32,
                is_minimized: false,
                // Z 序首窗不等于键盘焦点，避免误导调用方
                is_focused: false,
            });
        }

        Some(Ok(out))
    }
}

unsafe fn cf_dict_value(dict: &CFDictionary, key: &str) -> Option<*const c_void> {
    let k = CFString::from_str(key);
    let val = unsafe { dict.value((k.as_ref() as *const CFString).cast()) };
    if val.is_null() { None } else { Some(val) }
}

unsafe fn cf_dict_i32(dict: &CFDictionary, key: &str) -> Option<i32> {
    let ptr = unsafe { cf_dict_value(dict, key)? };
    if unsafe { CFGetTypeID(ptr) != CFNumberGetTypeID() } {
        return None;
    }
    let mut val: i32 = 0;
    let ok = unsafe {
        (*(ptr as *const CFNumber)).value(CFNumberType::IntType, (&mut val as *mut i32).cast())
    };
    ok.then_some(val)
}

unsafe fn cf_dict_f64(dict: &CFDictionary, key: &str) -> Option<f64> {
    let ptr = unsafe { cf_dict_value(dict, key)? };
    if unsafe { CFGetTypeID(ptr) != CFNumberGetTypeID() } {
        return None;
    }
    let mut val: f64 = 0.0;
    let ok = unsafe {
        (*(ptr as *const CFNumber)).value(CFNumberType::Float64Type, (&mut val as *mut f64).cast())
    };
    ok.then_some(val)
}

unsafe fn cf_dict_string(dict: &CFDictionary, key: &str) -> Option<String> {
    let ptr = unsafe { cf_dict_value(dict, key)? };
    if unsafe { CFGetTypeID(ptr) != CFStringGetTypeID() } {
        return None;
    }
    Some(unsafe { (*(ptr as *const CFString)).to_string() })
}

unsafe fn cf_dict_rect(dict: &CFDictionary, key: &str) -> Option<CGRect> {
    let ptr = unsafe { cf_dict_value(dict, key)? };
    if unsafe { CFGetTypeID(ptr) != CFDictionaryGetTypeID() } {
        return None;
    }
    let mut rect = CGRect::default();
    let ok = unsafe {
        CGRectMakeWithDictionaryRepresentation(Some(&*(ptr as *const CFDictionary)), &mut rect)
    };
    ok.then_some(rect)
}

/// 将 winit 窗口对应的 NSWindow 提升到 ScreenSaver 层级（1000），覆盖菜单栏、Dock 与所有全屏空间。
pub fn elevate_overlay_window(window: &Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let ns_view_ptr = appkit.ns_view.as_ptr();
    unsafe {
        let ns_view: &NSView = &*(ns_view_ptr as *const NSView);
        if let Some(ns_window) = ns_view.window() {
            ns_window.setLevel(1000);
            ns_window.setHasShadow(false);
            let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle;
            ns_window.setCollectionBehavior(behavior);
        }
    }
}

/// 悬浮钉图（Pin）窗口配置：NSFloatingWindowLevel(3) 置顶、跨空间可见且带原生细腻阴影。
pub fn configure_pin_window(window: &Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let ns_view_ptr = appkit.ns_view.as_ptr();
    unsafe {
        let ns_view: &NSView = &*(ns_view_ptr as *const NSView);
        if let Some(ns_window) = ns_view.window() {
            ns_window.setLevel(3);
            ns_window.setHasShadow(true);
            let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary;
            ns_window.setCollectionBehavior(behavior);
        }
    }
}
