use std::fs::OpenOptions;
use std::io::{Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use image::imageops::FilterType;
use image::{ImageEncoder, RgbaImage};
use serde::{Deserialize, Serialize};
use xcap::{Monitor, Window};

use super::beautify::{BeautifyPreset, beautify_image};
use super::geometry::{Rect, SnapWindow, is_system_chrome_window};
use crate::platform;

/// 跨模块结构化错误码，方便宿主程序和 MCP 客户端精确区分权限、参数、越界与运行故障。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    PermissionDenied,
    InvalidArgument,
    OutOfBounds,
    NotFound,
    IoError,
    CaptureFailed,
    Timeout,
}

#[derive(Debug, Clone)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn permission(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::PermissionDenied, msg)
    }

    pub fn invalid_arg(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, msg)
    }

    pub fn out_of_bounds(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::OutOfBounds, msg)
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, msg)
    }

    pub fn io(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::IoError, msg)
    }

    pub fn capture(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::CaptureFailed, msg)
    }

    pub fn timeout(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::Timeout, msg)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

impl From<String> for AppError {
    fn from(message: String) -> Self {
        Self::capture(message)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u32,
    pub pid: u32,
    pub app_name: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub z: i32,
    pub is_minimized: bool,
    pub is_focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
}

impl OutputFormat {
    pub fn try_parse(s: &str) -> Result<Self, AppError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpeg),
            "webp" => Ok(Self::Webp),
            other => Err(AppError::invalid_arg(format!(
                "不支持的图片格式 '{other}'，可选值: png, jpeg, webp"
            ))),
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaptureTimings {
    pub grab_ms: u64,
    pub windows_ms: u64,
    pub process_ms: u64,
    pub encode_ms: u64,
    pub total_ms: u64,
}

#[derive(Debug, Clone)]
pub struct FrozenMonitor {
    pub info: MonitorInfo,
    pub image: RgbaImage,
    pub snap_windows: Vec<SnapWindow>,
}

/// 抓屏前先校验系统录屏权限；避免 macOS 未授权时静默返回仅有壁纸的伪成功画面。
pub fn ensure_screen_recording_permission() -> Result<(), AppError> {
    let perm = platform::check_permissions();
    if perm.screen_recording_granted == Some(false) {
        return Err(AppError::permission(format!(
            "缺少系统录屏权限。{}",
            perm.hint.unwrap_or_default()
        )));
    }
    Ok(())
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>, AppError> {
    let monitors = Monitor::all().map_err(|e| AppError::capture(format!("枚举显示器失败: {e}")))?;
    let mut out = Vec::with_capacity(monitors.len());
    for (index, m) in monitors.into_iter().enumerate() {
        out.push(MonitorInfo {
            id: m.id().unwrap_or(index as u32),
            index,
            name: m
                .friendly_name()
                .or_else(|_| m.name())
                .unwrap_or_else(|_| format!("Monitor #{index}")),
            x: m.x().unwrap_or(0),
            y: m.y().unwrap_or(0),
            width: m.width().unwrap_or(0),
            height: m.height().unwrap_or(0),
            scale_factor: m.scale_factor().unwrap_or(1.0),
            is_primary: m.is_primary().unwrap_or(index == 0),
        });
    }
    Ok(out)
}

pub fn list_windows(include_minimized: bool) -> Result<Vec<WindowInfo>, AppError> {
    if !include_minimized && let Some(fast) = platform::list_windows_fast() {
        return fast.map_err(AppError::capture);
    }
    let windows = Window::all().map_err(|e| AppError::capture(format!("枚举窗口失败: {e}")))?;
    let total = windows.len() as i32;
    let mut out = Vec::with_capacity(windows.len());
    for (idx, w) in windows.into_iter().enumerate() {
        let is_minimized = w.is_minimized().unwrap_or(false);
        if is_minimized && !include_minimized {
            continue;
        }
        let width = w.width().unwrap_or(0);
        let height = w.height().unwrap_or(0);
        if width < 24 || height < 24 {
            continue;
        }
        let app_name = w.app_name().unwrap_or_default();
        let title = w.title().unwrap_or_default();
        if is_system_chrome_window(&app_name, &title) {
            continue;
        }
        // 使用 Window::all 的前到后枚举顺序作为 Z 序，避免在 Windows 上逐窗调用 w.z() 触发 O(N²) EnumWindows。
        let z = total - idx as i32;
        out.push(WindowInfo {
            id: w.id().unwrap_or(idx as u32),
            pid: w.pid().unwrap_or(0),
            app_name,
            title,
            x: w.x().unwrap_or(0),
            y: w.y().unwrap_or(0),
            width,
            height,
            z,
            is_minimized,
            is_focused: w.is_focused().unwrap_or(false),
        });
    }
    Ok(out)
}

/// 一次性冻结所有显示器画面并预构建各屏智能吸边窗口列表（先校验权限、建遮罩前抓图）。
pub fn freeze_all_monitors() -> Result<(Vec<FrozenMonitor>, u64, u64), AppError> {
    ensure_screen_recording_permission()?;

    let t_win = Instant::now();
    #[cfg(windows)]
    let all_windows = platform::windows_snap::list_snap_windows();
    #[cfg(not(windows))]
    let all_windows: Vec<_> = list_windows(false)
        .unwrap_or_default()
        .into_iter()
        .map(|w| SnapWindow {
            id: w.id,
            pid: w.pid,
            app_name: w.app_name,
            title: w.title,
            rect: Rect::new(w.x, w.y, w.width, w.height),
            z_order: w.z,
        })
        .collect();
    let windows_ms = t_win.elapsed().as_millis() as u64;

    let t_grab = Instant::now();
    let monitors = Monitor::all().map_err(|e| AppError::capture(format!("枚举显示器失败: {e}")))?;
    if monitors.is_empty() {
        return Err(AppError::not_found("没有检测到可用显示器"));
    }

    let logical_coords = platform::monitor_coords_are_logical();
    let mut frozen = Vec::with_capacity(monitors.len());

    for (index, m) in monitors.into_iter().enumerate() {
        let info = MonitorInfo {
            id: m.id().unwrap_or(index as u32),
            index,
            name: m
                .friendly_name()
                .or_else(|_| m.name())
                .unwrap_or_else(|_| format!("Monitor #{index}")),
            x: m.x().unwrap_or(0),
            y: m.y().unwrap_or(0),
            width: m.width().unwrap_or(0),
            height: m.height().unwrap_or(0),
            scale_factor: m.scale_factor().unwrap_or(1.0),
            is_primary: m.is_primary().unwrap_or(index == 0),
        };
        let image = m.capture_image().map_err(format_capture_err)?;

        let mon_rect = Rect::new(info.x, info.y, info.width, info.height);
        let scale_x = if logical_coords && info.width > 0 {
            image.width() as f64 / info.width as f64
        } else {
            1.0
        };
        let scale_y = if logical_coords && info.height > 0 {
            image.height() as f64 / info.height as f64
        } else {
            1.0
        };

        let mut snap_windows = Vec::new();
        for w in &all_windows {
            if let Some(inter) = mon_rect.intersect(&w.rect) {
                let rel_x = ((inter.x - info.x) as f64 * scale_x).round() as i32;
                let rel_y = ((inter.y - info.y) as f64 * scale_y).round() as i32;
                let rel_w = (inter.width as f64 * scale_x).round().max(1.0) as u32;
                let rel_h = (inter.height as f64 * scale_y).round().max(1.0) as u32;
                snap_windows.push(SnapWindow {
                    rect: Rect::new(rel_x, rel_y, rel_w, rel_h)
                        .clamp_to(image.width(), image.height()),
                    ..w.clone()
                });
            }
        }

        frozen.push(FrozenMonitor {
            info,
            image,
            snap_windows,
        });
    }

    let grab_ms = t_grab.elapsed().as_millis() as u64;
    Ok((frozen, grab_ms, windows_ms))
}

pub fn capture_monitor_image(
    monitor_index: Option<usize>,
) -> Result<(RgbaImage, MonitorInfo), AppError> {
    ensure_screen_recording_permission()?;
    let monitors = Monitor::all().map_err(|e| AppError::capture(format!("枚举显示器失败: {e}")))?;
    if monitors.is_empty() {
        return Err(AppError::not_found("没有检测到可用显示器"));
    }
    let idx = match monitor_index {
        Some(i) if i < monitors.len() => i,
        Some(i) => {
            return Err(AppError::out_of_bounds(format!(
                "显示器索引 {i} 越界（共 {} 块显示器）",
                monitors.len()
            )));
        }
        None => monitors
            .iter()
            .position(|m| m.is_primary().unwrap_or(false))
            .unwrap_or(0),
    };
    let m = &monitors[idx];
    let info = MonitorInfo {
        id: m.id().unwrap_or(idx as u32),
        index: idx,
        name: m
            .friendly_name()
            .or_else(|_| m.name())
            .unwrap_or_else(|_| format!("Monitor #{idx}")),
        x: m.x().unwrap_or(0),
        y: m.y().unwrap_or(0),
        width: m.width().unwrap_or(0),
        height: m.height().unwrap_or(0),
        scale_factor: m.scale_factor().unwrap_or(1.0),
        is_primary: m.is_primary().unwrap_or(idx == 0),
    };
    let img = m.capture_image().map_err(format_capture_err)?;
    Ok((img, info))
}

pub fn capture_window_image(
    window_id: Option<u32>,
    app_contains: Option<&str>,
    title_contains: Option<&str>,
) -> Result<(RgbaImage, WindowInfo), AppError> {
    ensure_screen_recording_permission()?;
    let app_q = app_contains.map(|s| s.trim().to_ascii_lowercase());
    let title_q = title_contains.map(|s| s.trim().to_ascii_lowercase());
    if let Some(ref q) = app_q
        && q.is_empty()
    {
        return Err(AppError::invalid_arg("app_name 不能为空字符串"));
    }
    if let Some(ref q) = title_q
        && q.is_empty()
    {
        return Err(AppError::invalid_arg("title_contains 不能为空字符串"));
    }
    if window_id.is_none() && app_q.is_none() && title_q.is_none() {
        return Err(AppError::invalid_arg(
            "请至少提供 window_id、app_name 或 title_contains 之一",
        ));
    }

    let windows = Window::all().map_err(|e| AppError::capture(format!("枚举窗口失败: {e}")))?;
    let total = windows.len() as i32;

    for (idx, w) in windows.into_iter().enumerate() {
        let id = w.id().unwrap_or(idx as u32);
        let app_name = w.app_name().unwrap_or_default();
        let title = w.title().unwrap_or_default();
        let minimized = w.is_minimized().unwrap_or(false);
        if minimized && window_id.is_none() {
            continue;
        }
        let matched = if let Some(target_id) = window_id {
            id == target_id
        } else {
            let app_ok = app_q
                .as_ref()
                .map(|q| app_name.to_ascii_lowercase().contains(q))
                .unwrap_or(true);
            let title_ok = title_q
                .as_ref()
                .map(|q| title.to_ascii_lowercase().contains(q))
                .unwrap_or(true);
            app_ok && title_ok
        };
        if matched {
            let info = WindowInfo {
                id,
                pid: w.pid().unwrap_or(0),
                app_name,
                title,
                x: w.x().unwrap_or(0),
                y: w.y().unwrap_or(0),
                width: w.width().unwrap_or(0),
                height: w.height().unwrap_or(0),
                z: total - idx as i32,
                is_minimized: minimized,
                is_focused: w.is_focused().unwrap_or(false),
            };
            let img = w.capture_image().map_err(format_capture_err)?;
            return Ok((img, info));
        }
    }
    Err(AppError::not_found("未找到匹配的可见窗口"))
}

/// 严格区域裁剪：越界或无交集直接报错，并返回实际生效的裁剪矩形，避免伪成功返回 1x1 透明图。
pub fn crop_rgba(img: &RgbaImage, rect: Rect) -> Result<(RgbaImage, Rect), AppError> {
    if rect.is_empty() {
        return Err(AppError::invalid_arg("裁剪区域宽高必须大于 0"));
    }
    let bounds = Rect::new(0, 0, img.width(), img.height());
    let Some(clamped) = rect.intersect(&bounds) else {
        return Err(AppError::out_of_bounds(format!(
            "裁剪区域 ({}, {}, {}x{}) 超出画面边界 ({}x{})",
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            img.width(),
            img.height()
        )));
    };
    let cropped = image::imageops::crop_imm(
        img,
        clamped.x as u32,
        clamped.y as u32,
        clamped.width,
        clamped.height,
    )
    .to_image();
    Ok((cropped, clamped))
}

/// 仅执行一次可选美化与可选缩放，返回处理后的 RgbaImage 与耗时，避免剪贴板/Pin 与编码重复计算美化。
pub fn apply_beautify_and_scale(
    img: RgbaImage,
    beautify: Option<BeautifyPreset>,
    max_width: Option<u32>,
) -> (RgbaImage, RgbaImage, u64) {
    let t_proc = Instant::now();
    let full_styled = if let Some(preset) = beautify {
        beautify_image(&img, preset, None)
    } else {
        img
    };
    let export_img = if let Some(limit) = max_width {
        if limit > 0 && full_styled.width() > limit {
            let new_h = ((full_styled.height() as u64 * limit as u64) / full_styled.width() as u64)
                .max(1) as u32;
            image::imageops::resize(&full_styled, limit, new_h, FilterType::Triangle)
        } else {
            full_styled.clone()
        }
    } else {
        full_styled.clone()
    };
    let process_ms = t_proc.elapsed().as_millis() as u64;
    (full_styled, export_img, process_ms)
}

/// 面向无头与 MCP 的一次性处理 + 编码入口（无冗余克隆）。
pub fn postprocess_and_encode(
    img: RgbaImage,
    beautify: Option<BeautifyPreset>,
    max_width: Option<u32>,
    format: OutputFormat,
    quality: u8,
) -> Result<(Vec<u8>, u32, u32, u64, u64), AppError> {
    let t_proc = Instant::now();
    let mut current = if let Some(preset) = beautify {
        beautify_image(&img, preset, None)
    } else {
        img
    };
    if let Some(limit) = max_width
        && limit > 0
        && current.width() > limit
    {
        let new_h =
            ((current.height() as u64 * limit as u64) / current.width() as u64).max(1) as u32;
        current = image::imageops::resize(&current, limit, new_h, FilterType::Triangle);
    }
    let width = current.width();
    let height = current.height();
    let process_ms = t_proc.elapsed().as_millis() as u64;

    let t_enc = Instant::now();
    let bytes = encode_image(&current, format, quality)?;
    let encode_ms = t_enc.elapsed().as_millis() as u64;
    Ok((bytes, width, height, process_ms, encode_ms))
}

pub fn encode_image(
    img: &RgbaImage,
    format: OutputFormat,
    quality: u8,
) -> Result<Vec<u8>, AppError> {
    let mut cursor = Cursor::new(Vec::new());
    match format {
        OutputFormat::Png => {
            use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
            let encoder =
                PngEncoder::new_with_quality(&mut cursor, CompressionType::Fast, PngFilter::Sub);
            encoder
                .write_image(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| AppError::capture(format!("PNG 编码失败: {e}")))?;
        }
        OutputFormat::Jpeg => {
            // 直接把 RGBA 切片转紧致 RGB，省掉额外整图克隆
            let raw = img.as_raw();
            let mut rgb = Vec::with_capacity((img.width() as usize) * (img.height() as usize) * 3);
            for &[r, g, b, _] in raw.as_chunks::<4>().0 {
                rgb.push(r);
                rgb.push(g);
                rgb.push(b);
            }
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut cursor,
                quality.clamp(20, 100),
            );
            encoder
                .write_image(
                    &rgb,
                    img.width(),
                    img.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|e| AppError::capture(format!("JPEG 编码失败: {e}")))?;
        }
        OutputFormat::Webp => {
            let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut cursor);
            encoder
                .write_image(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| AppError::capture(format!("WebP 编码失败: {e}")))?;
        }
    }
    Ok(cursor.into_inner())
}

pub fn write_bytes_to_path(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(format!("创建目录失败: {e}")))?;
    }
    std::fs::write(path, bytes).map_err(|e| AppError::io(format!("写入文件失败: {e}")))
}

/// 受控目录落盘（供 MCP 使用）：仅允许在授权根目录下创建单个非符号链接新文件，
/// 禁止路径穿越、多级目录创建、覆盖已有文件与符号链接逃逸（Unix 使用 openat + O_NOFOLLOW 消除 TOCTOU）。
pub fn write_bytes_restricted(
    raw_path: &Path,
    bytes: &[u8],
    allowed_dir: &Path,
) -> Result<PathBuf, AppError> {
    if raw_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(AppError::invalid_arg(
            "save_path 不允许包含 '..' 路径穿越段",
        ));
    }
    let canon_root = std::fs::canonicalize(allowed_dir).map_err(|e| {
        AppError::io(format!(
            "授权写入目录不可用 ({}): {e}",
            allowed_dir.display()
        ))
    })?;
    if !canon_root.is_dir() {
        return Err(AppError::io(format!(
            "授权写入路径不是有效目录 ({})",
            canon_root.display()
        )));
    }

    // 限定仅允许在授权根目录下创建直接子文件，彻底消除多级祖先目录创建时的竞态窗口。
    let file_name = if raw_path.is_relative() {
        let mut normals = Vec::new();
        for comp in raw_path.components() {
            match comp {
                Component::Normal(seg) => normals.push(seg),
                _ => {
                    return Err(AppError::invalid_arg(
                        "save_path 必须是授权目录内的单一文件名",
                    ));
                }
            }
        }
        if normals.len() != 1 {
            return Err(AppError::invalid_arg(
                "save_path 必须是授权目录内的单一文件名（暂不支持嵌套子目录）",
            ));
        }
        normals[0].to_os_string()
    } else {
        let parent = raw_path
            .parent()
            .ok_or_else(|| AppError::invalid_arg("save_path 必须包含有效文件名"))?;
        let canon_parent = std::fs::canonicalize(parent)
            .map_err(|e| AppError::io(format!("解析 save_path 父目录失败: {e}")))?;
        if canon_parent != canon_root {
            return Err(AppError::permission(format!(
                "拒绝写入授权目录之外的路径（仅允许直接写入 {}）",
                canon_root.display()
            )));
        }
        raw_path
            .file_name()
            .ok_or_else(|| AppError::invalid_arg("save_path 必须包含有效文件名"))?
            .to_os_string()
    };

    let name_str = file_name.to_string_lossy();
    if name_str.is_empty()
        || name_str == "."
        || name_str == ".."
        || name_str.contains('/')
        || name_str.contains('\\')
        || name_str.contains('\0')
    {
        return Err(AppError::invalid_arg("save_path 包含非法文件名"));
    }

    let final_path = canon_root.join(&file_name);
    write_new_file_in_dir(&canon_root, &file_name, bytes)?;
    Ok(final_path)
}

#[cfg(unix)]
fn write_new_file_in_dir(
    canon_root: &Path,
    file_name: &std::ffi::OsStr,
    bytes: &[u8],
) -> Result<(), AppError> {
    use std::ffi::CString;
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    let c_dir = CString::new(canon_root.as_os_str().as_bytes())
        .map_err(|_| AppError::invalid_arg("授权目录路径包含非法 NUL 字节"))?;
    let c_name = CString::new(file_name.as_bytes())
        .map_err(|_| AppError::invalid_arg("save_path 文件名包含非法 NUL 字节"))?;

    let dir_raw = unsafe {
        libc::open(
            c_dir.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if dir_raw < 0 {
        let err = std::io::Error::last_os_error();
        return Err(AppError::permission(format!(
            "无法以安全目录句柄打开授权目录: {err}"
        )));
    }
    let dir_fd = unsafe { OwnedFd::from_raw_fd(dir_raw) };

    let file_raw = unsafe {
        libc::openat(
            dir_fd.as_raw_fd(),
            c_name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600 as libc::c_uint,
        )
    };
    if file_raw < 0 {
        let err = std::io::Error::last_os_error();
        let raw_errno = err.raw_os_error();
        if raw_errno == Some(libc::EEXIST) || raw_errno == Some(libc::ELOOP) {
            return Err(AppError::invalid_arg(
                "目标文件已存在或为符号链接，MCP 模式禁止覆盖",
            ));
        }
        return Err(AppError::io(format!("创建输出文件失败: {err}")));
    }
    let mut file = unsafe { File::from_raw_fd(file_raw) };
    file.write_all(bytes)
        .map_err(|e| AppError::io(format!("写入文件失败: {e}")))?;
    Ok(())
}

#[cfg(not(unix))]
fn write_new_file_in_dir(
    canon_root: &Path,
    file_name: &std::ffi::OsStr,
    bytes: &[u8],
) -> Result<(), AppError> {
    let dir_meta = std::fs::symlink_metadata(canon_root)
        .map_err(|e| AppError::io(format!("校验授权目录失败: {e}")))?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(AppError::permission("授权写入目录不能为符号链接或重解析点"));
    }
    let final_path = canon_root.join(file_name);
    if std::fs::symlink_metadata(&final_path).is_ok() {
        return Err(AppError::invalid_arg(
            "目标文件已存在或为符号链接，MCP 模式禁止覆盖",
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&final_path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::invalid_arg("目标文件已存在或为符号链接，MCP 模式禁止覆盖")
            } else {
                AppError::io(format!("创建输出文件失败: {e}"))
            }
        })?;
    file.write_all(bytes)
        .map_err(|e| AppError::io(format!("写入文件失败: {e}")))?;
    Ok(())
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 创建独占的私有临时文件（Unix 上强制 0o600 权限），返回路径供 RAII 或受控传递。
pub fn create_private_temp_file(
    prefix: &str,
    ext: &str,
    initial_bytes: Option<&[u8]>,
) -> Result<PathBuf, AppError> {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..16 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("{prefix}-{pid}-{nanos}-{seq}.{ext}"));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                if let Some(data) = initial_bytes
                    && let Err(e) = file.write_all(data)
                {
                    let _ = std::fs::remove_file(&path);
                    return Err(AppError::io(format!("写入私有临时文件失败: {e}")));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(AppError::io(format!("创建私有临时文件失败: {e}"))),
        }
    }
    Err(AppError::io("多次重试仍无法创建唯一临时文件"))
}

/// 临时文件 RAII 守卫：Drop 时自动删除，防止错误/取消/panic 遗留敏感截图。
pub struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub fn path(&self) -> &Path {
        self.path.as_deref().expect("guard path exists")
    }

    pub fn disarm(mut self) -> PathBuf {
        self.path.take().expect("guard path exists")
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn format_capture_err(err: xcap::XCapError) -> AppError {
    let perm = platform::check_permissions();
    if perm.screen_recording_granted == Some(false) {
        AppError::permission(format!(
            "截屏失败（缺少录屏权限）: {err}。{}",
            perm.hint.unwrap_or_default()
        ))
    } else {
        AppError::capture(format!("截屏失败: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn max_width_downscales_proportionally_and_encodes_jpeg() {
        let img = RgbaImage::from_pixel(2000, 1000, Rgba([60, 120, 200, 255]));
        let (bytes, w, h, _, _) =
            postprocess_and_encode(img, None, Some(1000), OutputFormat::Jpeg, 80).unwrap();
        assert_eq!((w, h), (1000, 500));
        assert!(bytes.starts_with(&[0xFF, 0xD8]));
    }

    #[test]
    fn fast_png_encodes_valid_signature() {
        let img = RgbaImage::from_pixel(64, 48, Rgba([255, 100, 50, 255]));
        let (bytes, w, h, _, _) = postprocess_and_encode(
            img,
            Some(BeautifyPreset::Sunset),
            None,
            OutputFormat::Png,
            90,
        )
        .unwrap();
        assert!(w > 64 && h > 48);
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn invalid_format_is_rejected_not_silently_png() {
        let err = OutputFormat::try_parse("bmp").unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn crop_out_of_bounds_returns_error() {
        let img = RgbaImage::from_pixel(100, 100, Rgba([10, 20, 30, 255]));
        let err = crop_rgba(&img, Rect::new(200, 200, 50, 50)).unwrap_err();
        assert_eq!(err.code, ErrorCode::OutOfBounds);
    }

    #[test]
    fn restricted_write_blocks_traversal_subpaths_symlinks_and_overwrite() {
        let base = std::env::temp_dir().join(format!("foldcap-write-test-{}", std::process::id()));
        let dir = base.join("allowed");
        let outside = base.join("outside.txt");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&outside, b"secret").unwrap();

        let err = write_bytes_restricted(Path::new("../escape.png"), b"x", &dir).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);

        let nested = write_bytes_restricted(Path::new("sub/a.png"), b"x", &dir).unwrap_err();
        assert_eq!(nested.code, ErrorCode::InvalidArgument);

        let saved = write_bytes_restricted(Path::new("a.png"), b"hello", &dir).unwrap();
        assert!(saved.exists());

        let dup = write_bytes_restricted(Path::new("a.png"), b"new", &dir).unwrap_err();
        assert_eq!(dup.code, ErrorCode::InvalidArgument);

        #[cfg(unix)]
        {
            let link_path = dir.join("evil.png");
            std::os::unix::fs::symlink(&outside, &link_path).unwrap();
            let sym_err =
                write_bytes_restricted(Path::new("evil.png"), b"pwned", &dir).unwrap_err();
            assert_eq!(sym_err.code, ErrorCode::InvalidArgument);
            assert_eq!(std::fs::read(&outside).unwrap(), b"secret");
        }

        let _ = std::fs::remove_dir_all(&base);
    }
}
