#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use clap::{Parser, Subcommand};
use serde_json::json;

use foldcap::core::beautify::BeautifyPreset;
use foldcap::core::capture::{
    AppError, ErrorCode, OutputFormat, apply_beautify_and_scale, capture_monitor_image,
    capture_window_image, crop_rgba, encode_image, list_monitors, list_windows,
    write_bytes_to_path,
};
use foldcap::core::clipboard;
use foldcap::core::geometry::Rect;
use foldcap::mcp::server::{McpConfig, run_stdio_server};
use foldcap::platform;
use foldcap::ui::overlay::{InteractiveOptions, InteractiveOutcome, run_interactive_capture};
use foldcap::ui::pin::run_pin_from_file;

/// Sidecar 协议版本与明确退出码约定：
/// 0 = 成功，1 = 运行错误，2 = CLI 参数错误，10 = 用户取消，11 = 缺少系统权限。
const SCHEMA_VERSION: u32 = 1;
const EXIT_RUNTIME_ERR: u8 = 1;
const EXIT_INVALID_ARGS: u8 = 2;
const EXIT_CANCELLED: u8 = 10;
const EXIT_PERMISSION_DENIED: u8 = 11;

#[derive(Parser)]
#[command(
    name = "foldcap",
    version,
    about = "FoldCap by Foldpoint — 跨平台原生轻量截图引擎（零 WebView）：面向桌面应用集成与 AI MCP 调用"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// 启动原生交互式截图遮罩（窗口/控件吸边、放大镜取色、矢量与中文 IME 文字标注、圆角阴影美化、悬浮钉图）
    Gui {
        /// 保存输出文件路径
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 图片格式: png / jpeg / webp
        #[arg(short, long, default_value = "png")]
        format: String,
        /// JPEG 质量 (20-100)
        #[arg(long, default_value_t = 90)]
        quality: u8,
        /// 限制输出最大宽度（0 表示不缩放）
        #[arg(long)]
        max_width: Option<u32>,
        /// 禁用写入系统剪贴板
        #[arg(long)]
        no_clipboard: bool,
        /// 默认开启圆角渐变阴影美化
        #[arg(long)]
        beautify: bool,
        /// 美化主题: ocean / sunset / aurora / slate
        #[arg(long, default_value = "ocean")]
        preset: String,
        /// 确认截图后自动以悬浮钉图（Pin）浮置在桌面上
        #[arg(long)]
        pin: bool,
        /// 有效框选或单击吸附后松开左键即确认，跳过标注
        #[arg(long)]
        instant: bool,
        /// 屏幕顶部自定义提示文案（如 AI 协同框选说明）
        #[arg(long)]
        hint: Option<String>,
        /// 以结构化 JSON 输出结果（面向桌面应用 Sidecar 集成协议）
        #[arg(long)]
        json: bool,
        /// 在 JSON 输出中附带 Base64 图像字节（避免宿主写临时文件）
        #[arg(long)]
        base64: bool,
    },
    /// 无头截屏（全屏、指定显示器、指定窗口或指定坐标区域）
    Capture {
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        monitor: Option<usize>,
        #[arg(long)]
        window_id: Option<u32>,
        #[arg(long)]
        app: Option<String>,
        #[arg(long)]
        title: Option<String>,
        /// 区域裁剪格式: X,Y,W,H（物理像素，支持负坐标前加 = 如 --region=-10,0,800,600）
        #[arg(long, allow_hyphen_values = true)]
        region: Option<String>,
        #[arg(short, long, default_value = "png")]
        format: String,
        #[arg(long, default_value_t = 88)]
        quality: u8,
        #[arg(long)]
        max_width: Option<u32>,
        #[arg(long)]
        beautify: bool,
        #[arg(long, default_value = "ocean")]
        preset: String,
        #[arg(long)]
        clipboard: bool,
        #[arg(long)]
        base64: bool,
        #[arg(long)]
        json: bool,
    },
    /// 将本地图片以悬浮置顶窗口（Pin）贴在桌面上（支持副屏负坐标）
    Pin {
        #[arg(short, long)]
        file: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        x: Option<i32>,
        #[arg(long, allow_hyphen_values = true)]
        y: Option<i32>,
        /// 加载入内存后自动删除临时文件（失败同样清理）
        #[arg(long)]
        delete_after_load: bool,
    },
    /// 常驻菜单栏 / 系统托盘，用全局快捷键截图（双击应用时自动进入）
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    App,
    /// 枚举当前所有显示器（JSON）
    Monitors,
    /// 枚举当前桌面可见窗口（JSON）
    Windows {
        #[arg(long)]
        include_minimized: bool,
    },
    /// 查看品牌、运行平台、权限状态与当前平台真实能力清单
    Info,
    /// 启动标准 MCP Server（JSON-RPC 2.0 over stdio），供 Claude / Cursor / AI Agent 调用
    Mcp {
        /// 显式授权 MCP 写入本地文件的根目录（默认不传则禁止 save_path 写盘）
        #[arg(long)]
        allow_write_dir: Option<PathBuf>,
        /// 隐私保护模式：仅开放人机协同截屏（capture_interactive），禁用无头静默抓屏
        #[arg(long)]
        interactive_only: bool,
    },
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_app() -> ExitCode {
    match foldcap::app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            #[cfg(target_os = "windows")]
            show_windows_fatal_error(&err);
            ExitCode::from(EXIT_RUNTIME_ERR)
        }
    }
}

#[cfg(target_os = "windows")]
fn show_windows_fatal_error(message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let title: Vec<u16> = OsStr::new("FoldCap 启动失败")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let body: Vec<u16> = OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn exit_code_for_error(err: &AppError) -> ExitCode {
    match err.code {
        ErrorCode::PermissionDenied => ExitCode::from(EXIT_PERMISSION_DENIED),
        ErrorCode::InvalidArgument => ExitCode::from(EXIT_INVALID_ARGS),
        _ => ExitCode::from(EXIT_RUNTIME_ERR),
    }
}

fn emit_error(err: &AppError, json_mode: bool) -> ExitCode {
    if json_mode {
        println!(
            "{}",
            json!({
                "schema_version": SCHEMA_VERSION,
                "status": "error",
                "error_code": err.code,
                "error": err.message,
            })
        );
    } else {
        eprintln!("[{:?}] {}", err.code, err.message);
    }
    exit_code_for_error(err)
}

fn main() -> ExitCode {
    platform::init_process();
    if std::env::args_os().len() > 1 {
        platform::attach_parent_console_if_needed();
    }
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(err) => {
            if err.use_stderr() {
                let want_json = std::env::args().any(|a| a == "--json");
                if want_json {
                    println!(
                        "{}",
                        json!({
                            "schema_version": SCHEMA_VERSION,
                            "status": "error",
                            "error_code": ErrorCode::InvalidArgument,
                            "error": err.to_string().trim(),
                        })
                    );
                } else {
                    let _ = err.print();
                }
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
            let _ = err.print();
            return ExitCode::SUCCESS;
        }
    };

    match cli.command {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        None if foldcap::app::launched_as_app() => run_app(),
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        Some(Commands::App) => run_app(),
        None => run_gui(
            None,
            "png".into(),
            90,
            None,
            false,
            false,
            "ocean".into(),
            false,
            false,
            None,
            false,
            false,
        ),
        Some(Commands::Gui {
            output,
            format,
            quality,
            max_width,
            no_clipboard,
            beautify,
            preset,
            pin,
            instant,
            hint,
            json: json_mode,
            base64: include_b64,
        }) => run_gui(
            output,
            format,
            quality,
            max_width,
            no_clipboard,
            beautify,
            preset,
            pin,
            instant,
            hint,
            json_mode,
            include_b64,
        ),
        Some(Commands::Capture {
            output,
            monitor,
            window_id,
            app,
            title,
            region,
            format,
            quality,
            max_width,
            beautify,
            preset,
            clipboard: copy_clip,
            base64: include_b64,
            json: json_mode,
        }) => run_headless_capture(
            output,
            monitor,
            window_id,
            app,
            title,
            region,
            format,
            quality,
            max_width,
            beautify,
            preset,
            copy_clip,
            include_b64,
            json_mode,
        ),
        Some(Commands::Pin {
            file,
            x,
            y,
            delete_after_load,
        }) => {
            let pos = match (x, y) {
                (Some(px), Some(py)) => Some((px, py)),
                _ => None,
            };
            match run_pin_from_file(&file, pos, delete_after_load) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => emit_error(&err, false),
            }
        }
        Some(Commands::Monitors) => match list_monitors() {
            Ok(list) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).unwrap_or_default()
                );
                ExitCode::SUCCESS
            }
            Err(err) => emit_error(&err, false),
        },
        Some(Commands::Windows { include_minimized }) => match list_windows(include_minimized) {
            Ok(list) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).unwrap_or_default()
                );
                ExitCode::SUCCESS
            }
            Err(err) => emit_error(&err, false),
        },
        Some(Commands::Info) => {
            let payload = json!({
                "schema_version": SCHEMA_VERSION,
                "studio": "Foldpoint",
                "name": "FoldCap",
                "binary": "foldcap",
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "coordinate_space": if platform::monitor_coords_are_logical() { "logical_points" } else { "physical_pixels" },
                "exit_codes": {
                    "ok": 0,
                    "runtime_error": EXIT_RUNTIME_ERR,
                    "invalid_args": EXIT_INVALID_ARGS,
                    "cancelled": EXIT_CANCELLED,
                    "permission_denied": EXIT_PERMISSION_DENIED
                },
                "permissions": platform::check_permissions(),
                "capabilities": platform::supported_capabilities(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Some(Commands::Mcp {
            allow_write_dir,
            interactive_only,
        }) => {
            let cfg = McpConfig {
                allow_write_dir,
                interactive_only,
            };
            match run_stdio_server(cfg) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => emit_error(&err, false),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_gui(
    output: Option<PathBuf>,
    format: String,
    quality: u8,
    max_width: Option<u32>,
    no_clipboard: bool,
    beautify: bool,
    preset: String,
    pin_on_confirm: bool,
    instant: bool,
    hint: Option<String>,
    json_mode: bool,
    include_b64: bool,
) -> ExitCode {
    let fmt = match OutputFormat::try_parse(&format) {
        Ok(f) => f,
        Err(err) => return emit_error(&err, json_mode),
    };
    if !(20..=100).contains(&quality) {
        return emit_error(
            &AppError::invalid_arg("quality 必须在 20..=100 之间"),
            json_mode,
        );
    }
    let beautify_preset = match BeautifyPreset::try_parse(&preset) {
        Ok(p) => p,
        Err(msg) => return emit_error(&AppError::invalid_arg(msg), json_mode),
    };
    let opts = InteractiveOptions {
        output_path: output,
        format: fmt,
        quality,
        copy_to_clipboard: !no_clipboard,
        beautify,
        beautify_preset,
        pin_on_confirm,
        instant,
        max_width: max_width.filter(|&w| w > 0),
        hint,
    };

    match run_interactive_capture(opts) {
        Ok(InteractiveOutcome::Captured {
            bytes,
            width,
            height,
            region,
            monitor_index,
            copied_to_clipboard,
            clipboard_error,
            beautified,
            pinned,
            pin_error,
            output_path,
            overlay_ready_ms,
            process_start_to_overlay_ms,
            timings,
        }) => {
            if json_mode {
                let mut payload = json!({
                    "schema_version": SCHEMA_VERSION,
                    "status": "ok",
                    "width": width,
                    "height": height,
                    "bytes": bytes.len(),
                    "format": fmt,
                    "mime": fmt.mime(),
                    "monitor_index": monitor_index,
                    "region": region,
                    "copied_to_clipboard": copied_to_clipboard,
                    "clipboard_error": clipboard_error,
                    "beautified": beautified,
                    "pinned": pinned,
                    "pin_error": pin_error,
                    "path": output_path,
                    "timings_ms": timings,
                });
                add_overlay_timings(&mut payload, overlay_ready_ms, process_start_to_overlay_ms);
                if include_b64 {
                    payload["base64"] = json!(BASE64.encode(&bytes));
                }
                println!("{payload}");
            } else {
                println!(
                    "截图完成: {width}x{height} ({} KB), 覆盖窗就绪 {overlay_ready_ms}ms, 剪贴板={}, 钉图={}, 保存={:?}",
                    bytes.len() / 1024,
                    copied_to_clipboard,
                    pinned,
                    output_path
                );
            }
            ExitCode::SUCCESS
        }
        Ok(InteractiveOutcome::ColorCopied {
            hex,
            copied_to_clipboard,
        }) => {
            if json_mode {
                println!(
                    "{}",
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "status": "color_copied",
                        "hex": hex,
                        "copied_to_clipboard": copied_to_clipboard
                    })
                );
            } else {
                println!("色值: {hex}（剪贴板={copied_to_clipboard}）");
            }
            ExitCode::SUCCESS
        }
        Ok(InteractiveOutcome::Cancelled) => {
            if json_mode {
                println!(
                    "{}",
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "status": "cancelled"
                    })
                );
            }
            ExitCode::from(EXIT_CANCELLED)
        }
        Err(err) => emit_error(&err, json_mode),
    }
}

fn add_overlay_timings(
    payload: &mut serde_json::Value,
    overlay_ready_ms: u64,
    process_start_to_overlay_ms: Option<u64>,
) {
    payload["overlay_ready_ms"] = json!(overlay_ready_ms);
    payload["process_start_to_overlay_ms"] = json!(process_start_to_overlay_ms);
}

#[allow(clippy::too_many_arguments)]
fn run_headless_capture(
    output: Option<PathBuf>,
    monitor: Option<usize>,
    window_id: Option<u32>,
    app: Option<String>,
    title: Option<String>,
    region: Option<String>,
    format: String,
    quality: u8,
    max_width: Option<u32>,
    beautify: bool,
    preset: String,
    copy_clip: bool,
    include_b64: bool,
    json_mode: bool,
) -> ExitCode {
    let t0 = Instant::now();
    let fmt = match OutputFormat::try_parse(&format) {
        Ok(f) => f,
        Err(err) => return emit_error(&err, json_mode),
    };
    if !(20..=100).contains(&quality) {
        return emit_error(
            &AppError::invalid_arg("quality 必须在 20..=100 之间"),
            json_mode,
        );
    }
    let beautify_opt = if beautify {
        match BeautifyPreset::try_parse(&preset) {
            Ok(p) => Some(p),
            Err(msg) => return emit_error(&AppError::invalid_arg(msg), json_mode),
        }
    } else {
        None
    };

    let captured = if window_id.is_some() || app.is_some() || title.is_some() {
        capture_window_image(window_id, app.as_deref(), title.as_deref())
            .map(|(img, info)| (img, json!({ "target": "window", "window": info })))
    } else {
        capture_monitor_image(monitor).and_then(|(img, info)| {
            if let Some(reg_str) = &region {
                let rect = parse_region(reg_str)?;
                let (cropped, actual_rect) = crop_rgba(&img, rect)?;
                Ok((
                    cropped,
                    json!({ "target": "region", "monitor": info, "region": actual_rect }),
                ))
            } else {
                Ok((img, json!({ "target": "monitor", "monitor": info })))
            }
        })
    };

    let (img, target_meta) = match captured {
        Ok(v) => v,
        Err(err) => return emit_error(&err, json_mode),
    };
    let grab_ms = t0.elapsed().as_millis() as u64;

    let (full_styled, export_img, process_ms) =
        apply_beautify_and_scale(img, beautify_opt, max_width.filter(|&v| v > 0));

    let (copied_to_clipboard, clipboard_error) = if copy_clip {
        match clipboard::copy_image(&full_styled) {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        }
    } else {
        (false, None)
    };

    let t_enc = Instant::now();
    let bytes = match encode_image(&export_img, fmt, quality) {
        Ok(b) => b,
        Err(err) => return emit_error(&err, json_mode),
    };
    let encode_ms = t_enc.elapsed().as_millis() as u64;
    let w = export_img.width();
    let h = export_img.height();

    if let Some(path) = &output
        && let Err(err) = write_bytes_to_path(path, &bytes)
    {
        return emit_error(&err, json_mode);
    }

    let total_ms = t0.elapsed().as_millis() as u64;
    if json_mode {
        let mut payload = json!({
            "schema_version": SCHEMA_VERSION,
            "status": "ok",
            "width": w,
            "height": h,
            "bytes": bytes.len(),
            "format": fmt,
            "mime": fmt.mime(),
            "path": output,
            "copied_to_clipboard": copied_to_clipboard,
            "clipboard_error": clipboard_error,
            "beautified": beautify,
            "meta": target_meta,
            "timings_ms": {
                "grab_ms": grab_ms,
                "process_ms": process_ms,
                "encode_ms": encode_ms,
                "total_ms": total_ms
            }
        });
        if include_b64 {
            payload["base64"] = json!(BASE64.encode(&bytes));
        }
        println!("{payload}");
    } else {
        println!(
            "截屏成功: {w}x{h} ({} KB), grab={grab_ms}ms, encode={encode_ms}ms, total={total_ms}ms, path={:?}",
            bytes.len() / 1024,
            output
        );
    }
    ExitCode::SUCCESS
}

fn parse_region(raw: &str) -> Result<Rect, AppError> {
    let parts: Vec<&str> = raw.split(',').map(|s| s.trim()).collect();
    if parts.len() != 4 {
        return Err(AppError::invalid_arg(
            "region 格式必须为 X,Y,W,H（例如 100,100,800,600）",
        ));
    }
    let x: i32 = parts[0]
        .parse()
        .map_err(|_| AppError::invalid_arg("无效的 region.x"))?;
    let y: i32 = parts[1]
        .parse()
        .map_err(|_| AppError::invalid_arg("无效的 region.y"))?;
    let w: u32 = parts[2]
        .parse()
        .map_err(|_| AppError::invalid_arg("无效的 region.w"))?;
    let h: u32 = parts[3]
        .parse()
        .map_err(|_| AppError::invalid_arg("无效的 region.h"))?;
    if w == 0 || h == 0 {
        return Err(AppError::invalid_arg("region 宽高必须大于 0"));
    }
    Ok(Rect::new(x, y, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_overlay_timings_keep_schema_and_distinguish_zero_from_unavailable() {
        for age in [Some(315), Some(0), None] {
            let mut payload = json!({"schema_version": SCHEMA_VERSION, "status": "ok"});
            add_overlay_timings(&mut payload, 268, age);
            assert_eq!(payload["schema_version"], 1);
            assert_eq!(payload["overlay_ready_ms"], 268);
            assert_eq!(
                payload.get("process_start_to_overlay_ms"),
                Some(&json!(age))
            );
        }
    }

    #[test]
    fn instant_is_opt_in_and_only_for_gui() {
        let parse = |args: &[&str]| Cli::try_parse_from(args).unwrap().command;
        assert!(matches!(
            parse(&["foldcap", "gui"]),
            Some(Commands::Gui { instant: false, .. })
        ));
        assert!(matches!(
            parse(&[
                "foldcap",
                "gui",
                "--instant",
                "--pin",
                "--beautify",
                "--json"
            ]),
            Some(Commands::Gui {
                instant: true,
                pin: true,
                beautify: true,
                json: true,
                ..
            })
        ));
        assert!(Cli::try_parse_from(["foldcap", "capture", "--instant"]).is_err());
    }
}
