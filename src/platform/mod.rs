#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod other;
mod process_time;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(any(windows, test))]
pub(crate) mod windows_snap;

pub(crate) use process_time::process_age_ms;
use serde::Serialize;
use winit::window::Window;

use crate::core::geometry::Rect;

#[derive(Debug, Clone, Serialize)]
pub struct PermissionStatus {
    pub platform: &'static str,
    pub screen_recording_granted: Option<bool>,
    pub accessibility_granted: Option<bool>,
    pub hint: Option<String>,
}

/// 控件级智能吸边命中结果（坐标与显示器坐标系一致：macOS 为全局逻辑点，Windows 为物理像素）。
#[derive(Debug, Clone)]
pub struct ControlHit {
    pub role: String,
    pub title: String,
    pub rect: Rect,
}

/// 在进程启动最早期初始化平台 DPI 感知等全局状态。
pub fn init_process() {
    #[cfg(target_os = "windows")]
    windows::init_dpi_awareness();
}

/// Windows GUI 子系统主程序带命令行参数启动时，若标准输出未重定向则尝试附着父控制台。
pub fn attach_parent_console_if_needed() {
    #[cfg(target_os = "windows")]
    windows::attach_parent_console_if_needed();
}

/// 清除当前进程标准流句柄的可继承标志（Windows 拉起分离钉图进程前调用，防止管道泄漏挂死宿主）。
pub fn disable_stdio_inheritance() {
    #[cfg(target_os = "windows")]
    windows::disable_stdio_inheritance();
}

#[cfg(target_os = "macos")]
pub use macos::{request_accessibility, request_screen_recording};

/// 创建截图遮罩与钉图使用的事件循环。
pub fn event_loop() -> Result<winit::event_loop::EventLoop<()>, winit::error::EventLoopError> {
    #[cfg(target_os = "macos")]
    {
        macos::event_loop()
    }
    #[cfg(not(target_os = "macos"))]
    {
        winit::event_loop::EventLoop::new()
    }
}

/// 查询当前系统的截屏与无障碍（控件吸边）权限状态。
pub fn check_permissions() -> PermissionStatus {
    #[cfg(target_os = "macos")]
    {
        macos::check_permissions()
    }
    #[cfg(target_os = "windows")]
    {
        windows::check_permissions()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        other::check_permissions()
    }
}

/// 平台专用 O(N) 窗口枚举（若返回 None 则由上层回退到 xcap::Window::all）。
pub fn list_windows_fast() -> Option<Result<Vec<crate::core::capture::WindowInfo>, String>> {
    #[cfg(target_os = "macos")]
    {
        macos::list_windows_fast()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// 在目标应用窗口内做控件级命中测试（macOS 走 AXUIElement，无权限时静默返回 None）。
pub fn hit_test_control(pid: u32, global_x: f32, global_y: f32) -> Option<ControlHit> {
    #[cfg(target_os = "macos")]
    {
        macos::hit_test_control(pid, global_x, global_y)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, global_x, global_y);
        None
    }
}

/// 将交互式截图覆盖窗提升到系统最高层级（macOS 覆盖菜单栏/Dock，Windows 锁定 HWND_TOPMOST）。
pub fn elevate_overlay_window(window: &Window, x: i32, y: i32, width: u32, height: u32) {
    #[cfg(target_os = "macos")]
    {
        let _ = (x, y, width, height);
        macos::elevate_overlay_window(window);
    }
    #[cfg(target_os = "windows")]
    {
        windows::elevate_overlay_window(window, x, y, width, height);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (window, x, y, width, height);
    }
}

/// 配置悬浮钉图（Pin）窗口：置顶悬浮、跨桌面空间可见并保留原生窗口阴影。
pub fn configure_pin_window(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        macos::configure_pin_window(window);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
    }
}

/// 按当前编译目标平台返回真实能力列表，避免虚标未实现的平台能力。
pub fn supported_capabilities() -> Vec<&'static str> {
    let mut caps = vec![
        "native_zero_webview_overlay",
        "smart_window_snap",
        "pixel_magnifier_color_picker",
        "vector_annotations_rect_ellipse_arrow_brush_mosaic_step_badge_text_ime",
        "beautify_gradient_rounded_shadow",
        "floating_pin_window",
        "headless_screen_window_region_capture",
        "sidecar_json_protocol",
        "mcp_stdio_server_with_human_in_loop",
    ];
    if cfg!(target_os = "macos") {
        caps.push("ax_control_level_snap");
    }
    if cfg!(all(target_os = "windows", feature = "win7")) {
        caps.push("win7_yy_thunks_compat");
    }
    caps
}

/// 判断 xcap 报告的显示器坐标是否为逻辑点（macOS 为逻辑点，Windows 为物理像素）。
pub fn monitor_coords_are_logical() -> bool {
    cfg!(target_os = "macos")
}
