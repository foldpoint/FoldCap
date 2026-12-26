use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::beautify::BeautifyPreset;
use crate::core::capture::{
    AppError, OutputFormat, TempFileGuard, capture_monitor_image, capture_window_image,
    create_private_temp_file, crop_rgba, list_monitors, list_windows, postprocess_and_encode,
    write_bytes_restricted,
};
use crate::core::geometry::Rect;
use crate::platform;

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];
const MAX_LINE_BYTES: usize = 2 * 1024 * 1024; // 2 MiB 单条 JSON-RPC 输入上限
const MAX_BATCH_SIZE: usize = 32;
const MAX_IMAGE_RESPONSE_BYTES: usize = 12 * 1024 * 1024; // 12 MiB 编码前图像字节上限（Base64 后约 16 MiB）
const MAX_SUBPROCESS_PIPE_CAPTURE: usize = 256 * 1024; // 256 KiB 子进程输出留存上限（超出仍持续排空防死锁）
const MAX_HINT_CHARS: usize = 512;

#[derive(Debug, Clone, Default)]
pub struct McpConfig {
    /// 显式授权的写入目录；None 表示 MCP 模式禁止 save_path 写盘，防任意路径覆盖。
    pub allow_write_dir: Option<PathBuf>,
    /// 隐私模式：仅暴露并允许人类交互式截图（capture_interactive），禁用所有无头抓屏与窗口/显示器枚举。
    pub interactive_only: bool,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

enum ToolDispatchError {
    InvalidParams(String),
    Execution(AppError),
}

impl From<AppError> for ToolDispatchError {
    fn from(e: AppError) -> Self {
        Self::Execution(e)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LineRead {
    Eof,
    Line(Vec<u8>),
    TooLong,
}

/// 按字节精确限长读取一行：
/// - 绝不在多字节 UTF-8 字符中间硬切导致服务崩溃；
/// - 一旦超限，持续丢弃剩余字节直到遇到换行符或 EOF，防止尾部残片被当成下一条请求执行。
fn read_line_limited<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<LineRead> {
    let mut buf = Vec::new();
    let mut too_long = false;
    let mut saw_any = false;

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if !saw_any {
                return Ok(LineRead::Eof);
            }
            return Ok(if too_long {
                LineRead::TooLong
            } else {
                LineRead::Line(buf)
            });
        }
        saw_any = true;

        let newline_pos = available.iter().position(|&b| b == b'\n');
        let (chunk, found_nl, consume_len) = match newline_pos {
            Some(idx) => (&available[..idx], true, idx + 1),
            None => (available, false, available.len()),
        };

        if !too_long {
            if buf.len().saturating_add(chunk.len()) > max_bytes {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(chunk);
            }
        }
        reader.consume(consume_len);

        if found_nl {
            return Ok(if too_long {
                LineRead::TooLong
            } else {
                LineRead::Line(buf)
            });
        }
    }
}

pub fn run_stdio_server(config: McpConfig) -> Result<(), AppError> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());

    loop {
        match read_line_limited(&mut reader, MAX_LINE_BYTES)
            .map_err(|e| AppError::io(format!("读取 stdin 失败: {e}")))?
        {
            LineRead::Eof => break,
            LineRead::TooLong => {
                let err = err_response(
                    Value::Null,
                    -32600,
                    "Request line exceeds 2 MiB limit".into(),
                );
                write_json_line(&mut writer, &serde_json::to_value(err).unwrap())?;
            }
            LineRead::Line(bytes) => {
                let line = match String::from_utf8(bytes) {
                    Ok(s) => s,
                    Err(e) => {
                        let err = err_response(
                            Value::Null,
                            -32700,
                            format!("Parse error: invalid UTF-8 sequence ({e})"),
                        );
                        write_json_line(&mut writer, &serde_json::to_value(err).unwrap())?;
                        continue;
                    }
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(resp) = handle_raw_message_with_config(trimmed, &config) {
                    write_json_line(&mut writer, &resp)?;
                }
            }
        }
    }
    Ok(())
}

fn write_json_line<W: Write>(writer: &mut W, value: &Value) -> Result<(), AppError> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| AppError::io(format!("序列化 MCP 响应失败: {e}")))?;
    writeln!(writer, "{encoded}").map_err(|e| AppError::io(format!("写入 stdout 失败: {e}")))?;
    writer
        .flush()
        .map_err(|e| AppError::io(format!("刷新 stdout 失败: {e}")))?;
    Ok(())
}

pub fn handle_raw_message(raw: &str) -> Option<Value> {
    handle_raw_message_with_config(raw, &McpConfig::default())
}

/// 严格按 JSON-RPC 2.0 + MCP 2025-03-26 校验单条或 Batch 请求。
pub fn handle_raw_message_with_config(raw: &str, config: &McpConfig) -> Option<Value> {
    let parsed: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(err) => {
            return serde_json::to_value(err_response(
                Value::Null,
                -32700,
                format!("Parse error: {err}"),
            ))
            .ok();
        }
    };

    match parsed {
        Value::Array(items) => {
            if items.is_empty() {
                return serde_json::to_value(err_response(
                    Value::Null,
                    -32600,
                    "Invalid Request: empty batch array".into(),
                ))
                .ok();
            }
            if items.len() > MAX_BATCH_SIZE {
                return serde_json::to_value(err_response(
                    Value::Null,
                    -32600,
                    format!("Invalid Request: batch size exceeds limit ({MAX_BATCH_SIZE})"),
                ))
                .ok();
            }
            let responses: Vec<Value> = items
                .iter()
                .filter_map(|item| handle_single_value(item, config))
                .collect();
            if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses))
            }
        }
        other => handle_single_value(&other, config),
    }
}

fn is_valid_mcp_request_id(v: &Value) -> bool {
    match v {
        Value::String(_) => true,
        Value::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

fn handle_single_value(parsed: &Value, config: &McpConfig) -> Option<Value> {
    let Some(obj) = parsed.as_object() else {
        return serde_json::to_value(err_response(
            Value::Null,
            -32600,
            "Invalid Request: expected JSON object".into(),
        ))
        .ok();
    };

    let id_opt = obj.get("id");
    if let Some(id_val) = id_opt
        && !is_valid_mcp_request_id(id_val)
    {
        return serde_json::to_value(err_response(
            Value::Null,
            -32600,
            "Invalid Request: id must be a string or integer (not null/float/bool)".into(),
        ))
        .ok();
    }

    let jsonrpc_ok = obj.get("jsonrpc").and_then(|v| v.as_str()) == Some("2.0");
    let method_opt = obj
        .get("method")
        .and_then(|v| v.as_str())
        .filter(|m| !m.is_empty());

    if !jsonrpc_ok || method_opt.is_none() {
        let resp_id = id_opt.cloned().unwrap_or(Value::Null);
        return serde_json::to_value(err_response(
            resp_id,
            -32600,
            "Invalid Request: require jsonrpc='2.0' and non-empty string method".into(),
        ))
        .ok();
    }

    // 无 id 字段属于 JSON-RPC Notification，规范要求不返回响应。
    let id = id_opt?.clone();
    let method = method_opt.unwrap();

    let params = match obj.get("params") {
        None => json!({}),
        Some(p) if p.is_object() => p.clone(),
        Some(_) => {
            return serde_json::to_value(err_response(
                id,
                -32602,
                "Invalid params: expected JSON object".into(),
            ))
            .ok();
        }
    };

    let resp = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(|v| v.as_str());
            let negotiated = requested
                .and_then(|v| {
                    SUPPORTED_PROTOCOL_VERSIONS
                        .iter()
                        .copied()
                        .find(|&s| s == v)
                })
                .unwrap_or(SUPPORTED_PROTOCOL_VERSIONS[0]);
            ok_response(
                id,
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "foldcap",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
        }
        "ping" => ok_response(id, json!({})),
        "tools/list" => ok_response(id, json!({ "tools": tool_definitions(config) })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                return serde_json::to_value(err_response(
                    id,
                    -32602,
                    "Invalid params: missing tool name".into(),
                ))
                .ok();
            };
            let args = match params.get("arguments") {
                None => json!({}),
                Some(a) if a.is_object() => a.clone(),
                Some(_) => {
                    return serde_json::to_value(err_response(
                        id,
                        -32602,
                        "Invalid params: tool arguments must be a JSON object".into(),
                    ))
                    .ok();
                }
            };
            match dispatch_tool(name, &args, config) {
                Ok(result) => ok_response(id, result),
                Err(ToolDispatchError::InvalidParams(msg)) => err_response(id, -32602, msg),
                Err(ToolDispatchError::Execution(err)) => ok_response(
                    id,
                    json!({
                        "isError": true,
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "error_code": err.code,
                                "error": err.message
                            })).unwrap_or(err.message)
                        }]
                    }),
                ),
            }
        }
        other => err_response(id, -32601, format!("Method not found: {other}")),
    };

    serde_json::to_value(resp).ok()
}

fn ok_response(id: Value, result: Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(result),
        error: None,
    }
}

fn err_response(id: Value, code: i32, message: String) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: None,
        error: Some(JsonRpcError { code, message }),
    }
}

pub fn tool_definitions(config: &McpConfig) -> Value {
    let mut tools = Vec::new();

    if !config.interactive_only {
        tools.push(json!({
            "name": "list_monitors",
            "description": "列出当前机器所有显示器的坐标、分辨率、缩放比（DPI）与主屏状态，以及系统录屏权限诊断。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "list_windows",
            "description": "列出当前桌面上可见应用窗口的 ID、应用名、标题、坐标与 Z 层级（macOS 为逻辑点坐标，Windows 为物理像素）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_minimized": { "type": "boolean", "description": "是否包含最小化窗口（默认 false；macOS 仅枚举在屏窗口）。" }
                },
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "capture_screen",
            "description": "无头抓取全屏或指定显示器画面，默认限制宽度并 JPEG 压缩以节省多模态 Token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "monitor_index": { "type": "integer", "minimum": 0 },
                    "format": { "type": "string", "enum": ["png", "jpeg", "webp"], "default": "jpeg" },
                    "quality": { "type": "integer", "minimum": 20, "maximum": 100, "default": 82 },
                    "max_width": { "type": "integer", "minimum": 0, "default": 1600, "description": "0 表示不缩放，否则须 >= 100。" },
                    "beautify": { "type": "boolean", "default": false },
                    "preset": { "type": "string", "enum": ["ocean", "sunset", "aurora", "slate"], "default": "ocean" },
                    "save_path": { "type": "string", "description": "仅在启动 mcp 时配置了 --allow-write-dir 时允许写入该目录下的单一新文件名（禁止覆盖与符号链接）。" }
                },
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "capture_window",
            "description": "按 window_id 或非空 app_name / title_contains 抓取单个可见应用窗口。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window_id": { "type": "integer", "minimum": 0 },
                    "app_name": { "type": "string", "minLength": 1 },
                    "title_contains": { "type": "string", "minLength": 1 },
                    "format": { "type": "string", "enum": ["png", "jpeg", "webp"], "default": "png" },
                    "quality": { "type": "integer", "minimum": 20, "maximum": 100, "default": 88 },
                    "max_width": { "type": "integer", "minimum": 0, "default": 1600, "description": "0 表示不缩放，否则须 >= 100。" },
                    "beautify": { "type": "boolean", "default": false },
                    "preset": { "type": "string", "enum": ["ocean", "sunset", "aurora", "slate"], "default": "ocean" },
                    "save_path": { "type": "string" }
                },
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "capture_region",
            "description": "抓取指定显示器上的矩形区域（物理像素坐标；完全越界报错，部分越界返回实际裁剪区域）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer", "minimum": 1 },
                    "height": { "type": "integer", "minimum": 1 },
                    "monitor_index": { "type": "integer", "minimum": 0 },
                    "format": { "type": "string", "enum": ["png", "jpeg", "webp"], "default": "png" },
                    "quality": { "type": "integer", "minimum": 20, "maximum": 100, "default": 88 },
                    "max_width": { "type": "integer", "minimum": 0, "description": "0 表示不缩放，否则须 >= 100。" },
                    "beautify": { "type": "boolean", "default": false },
                    "preset": { "type": "string", "enum": ["ocean", "sunset", "aurora", "slate"], "default": "ocean" },
                    "save_path": { "type": "string" }
                },
                "required": ["x", "y", "width", "height"],
                "additionalProperties": false
            }
        }));
    }

    tools.push(json!({
        "name": "capture_interactive",
        "description": "【人机协同截屏】弹出原生遮罩让用户框选并标注屏幕内容后回传给 AI（默认不覆盖用户剪贴板，带超时自动回收）。",
        "inputSchema": {
            "type": "object",
            "properties": {
                "hint": { "type": "string", "maxLength": 512 },
                "format": { "type": "string", "enum": ["png", "jpeg", "webp"], "default": "png" },
                "max_width": { "type": "integer", "minimum": 0, "default": 1920, "description": "0 表示不缩放，否则须 >= 100。" },
                "beautify": { "type": "boolean", "default": false },
                "timeout_secs": { "type": "integer", "minimum": 5, "maximum": 300, "default": 120 },
                "save_path": { "type": "string" }
            },
            "additionalProperties": false
        }
    }));

    Value::Array(tools)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListWindowsArgs {
    #[serde(default)]
    include_minimized: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureScreenArgs {
    monitor_index: Option<usize>,
    format: Option<String>,
    quality: Option<u8>,
    max_width: Option<u32>,
    #[serde(default)]
    beautify: bool,
    preset: Option<String>,
    save_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureWindowArgs {
    window_id: Option<u32>,
    app_name: Option<String>,
    title_contains: Option<String>,
    format: Option<String>,
    quality: Option<u8>,
    max_width: Option<u32>,
    #[serde(default)]
    beautify: bool,
    preset: Option<String>,
    save_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureRegionArgs {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    monitor_index: Option<usize>,
    format: Option<String>,
    quality: Option<u8>,
    max_width: Option<u32>,
    #[serde(default)]
    beautify: bool,
    preset: Option<String>,
    save_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureInteractiveArgs {
    hint: Option<String>,
    format: Option<String>,
    max_width: Option<u32>,
    #[serde(default)]
    beautify: bool,
    timeout_secs: Option<u64>,
    save_path: Option<String>,
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: &Value) -> Result<T, ToolDispatchError> {
    if !args.is_object() {
        return Err(ToolDispatchError::InvalidParams(
            "Invalid tool arguments: expected JSON object".into(),
        ));
    }
    serde_json::from_value(args.clone())
        .map_err(|e| ToolDispatchError::InvalidParams(format!("Invalid tool arguments: {e}")))
}

fn validate_quality(q: Option<u8>, default_val: u8) -> Result<u8, ToolDispatchError> {
    let val = q.unwrap_or(default_val);
    if !(20..=100).contains(&val) {
        return Err(ToolDispatchError::InvalidParams(
            "quality 必须在 20..=100 之间".into(),
        ));
    }
    Ok(val)
}

fn validate_max_width(
    mw: Option<u32>,
    default_val: Option<u32>,
) -> Result<Option<u32>, ToolDispatchError> {
    match mw {
        Some(0) => Ok(None),
        Some(v) if v < 100 => Err(ToolDispatchError::InvalidParams(
            "max_width 为非零时必须 >= 100".into(),
        )),
        Some(v) => Ok(Some(v)),
        None => Ok(default_val),
    }
}

fn validate_beautify(
    enabled: bool,
    preset: Option<&str>,
) -> Result<Option<BeautifyPreset>, ToolDispatchError> {
    if !enabled {
        return Ok(None);
    }
    match preset {
        Some(p) => BeautifyPreset::try_parse(p)
            .map(Some)
            .map_err(ToolDispatchError::InvalidParams),
        None => Ok(Some(BeautifyPreset::Ocean)),
    }
}

fn validate_hint(raw: Option<&str>) -> Result<Option<&str>, ToolDispatchError> {
    let Some(hint) = raw else {
        return Ok(None);
    };
    if hint.chars().count() > MAX_HINT_CHARS {
        return Err(ToolDispatchError::InvalidParams(format!(
            "hint 长度不能超过 {MAX_HINT_CHARS} 个字符"
        )));
    }
    if hint.contains('\0') || hint.contains('\n') || hint.contains('\r') {
        return Err(ToolDispatchError::InvalidParams(
            "hint 不允许包含控制字符或换行符".into(),
        ));
    }
    Ok(Some(hint))
}

fn save_if_requested(
    save_path: Option<&str>,
    bytes: &[u8],
    config: &McpConfig,
) -> Result<Option<PathBuf>, ToolDispatchError> {
    let Some(raw) = save_path else {
        return Ok(None);
    };
    let Some(allowed_dir) = config.allow_write_dir.as_deref() else {
        return Err(ToolDispatchError::Execution(AppError::permission(
            "MCP 默认禁止落盘写入；如需启用 save_path，请使用 `foldcap mcp --allow-write-dir <目录>` 启动",
        )));
    };
    let saved = write_bytes_restricted(Path::new(raw), bytes, allowed_dir)?;
    Ok(Some(saved))
}

fn dispatch_tool(name: &str, args: &Value, config: &McpConfig) -> Result<Value, ToolDispatchError> {
    // 隐私模式统一拦截：在工具分发最前门禁止除 capture_interactive 以外的任何工具（包括窗口/显示器枚举）。
    if config.interactive_only && name != "capture_interactive" {
        return match name {
            "list_monitors" | "list_windows" | "capture_screen" | "capture_window"
            | "capture_region" => Err(ToolDispatchError::Execution(AppError::permission(
                "当前 MCP 运行在 --interactive-only 隐私模式，仅允许调用 capture_interactive",
            ))),
            other => Err(ToolDispatchError::InvalidParams(format!(
                "Unknown tool: {other}"
            ))),
        };
    }

    match name {
        "list_monitors" => {
            let _: EmptyArgs = parse_args(args)?;
            let monitors = list_monitors()?;
            let permissions = platform::check_permissions();
            let payload = json!({
                "coordinate_space": if platform::monitor_coords_are_logical() { "logical_points" } else { "physical_pixels" },
                "permissions": permissions,
                "monitors": monitors
            });
            Ok(json!({
                "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }]
            }))
        }
        "list_windows" => {
            let parsed: ListWindowsArgs = parse_args(args)?;
            let windows = list_windows(parsed.include_minimized)?;
            let payload = json!({
                "coordinate_space": if platform::monitor_coords_are_logical() { "logical_points" } else { "physical_pixels" },
                "windows": windows
            });
            Ok(json!({
                "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }]
            }))
        }
        "capture_screen" => {
            let parsed: CaptureScreenArgs = parse_args(args)?;
            let format = match parsed.format.as_deref() {
                Some(s) => OutputFormat::try_parse(s)
                    .map_err(|e| ToolDispatchError::InvalidParams(e.message))?,
                None => OutputFormat::Jpeg,
            };
            let quality = validate_quality(parsed.quality, 82)?;
            let max_width = validate_max_width(parsed.max_width, Some(1600))?;
            let beautify = validate_beautify(parsed.beautify, parsed.preset.as_deref())?;

            let t0 = Instant::now();
            let (img, info) = capture_monitor_image(parsed.monitor_index)?;
            let grab_ms = t0.elapsed().as_millis() as u64;
            let (bytes, w, h, process_ms, encode_ms) =
                postprocess_and_encode(img, beautify, max_width, format, quality)?;
            let saved_path = save_if_requested(parsed.save_path.as_deref(), &bytes, config)?;
            let meta = json!({
                "monitor": info,
                "width": w,
                "height": h,
                "bytes": bytes.len(),
                "format": format,
                "save_path": saved_path,
                "timings_ms": { "grab_ms": grab_ms, "process_ms": process_ms, "encode_ms": encode_ms, "total_ms": t0.elapsed().as_millis() as u64 }
            });
            image_tool_result(&bytes, format.mime(), &meta)
        }
        "capture_window" => {
            let parsed: CaptureWindowArgs = parse_args(args)?;
            if parsed.window_id.is_none()
                && parsed.app_name.is_none()
                && parsed.title_contains.is_none()
            {
                return Err(ToolDispatchError::InvalidParams(
                    "请至少提供 window_id、app_name 或 title_contains 之一".into(),
                ));
            }
            if parsed
                .app_name
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
            {
                return Err(ToolDispatchError::InvalidParams(
                    "app_name 不能为空字符串".into(),
                ));
            }
            if parsed
                .title_contains
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
            {
                return Err(ToolDispatchError::InvalidParams(
                    "title_contains 不能为空字符串".into(),
                ));
            }
            let format = match parsed.format.as_deref() {
                Some(s) => OutputFormat::try_parse(s)
                    .map_err(|e| ToolDispatchError::InvalidParams(e.message))?,
                None => OutputFormat::Png,
            };
            let quality = validate_quality(parsed.quality, 88)?;
            let max_width = validate_max_width(parsed.max_width, Some(1600))?;
            let beautify = validate_beautify(parsed.beautify, parsed.preset.as_deref())?;

            let t0 = Instant::now();
            let (img, info) = capture_window_image(
                parsed.window_id,
                parsed.app_name.as_deref(),
                parsed.title_contains.as_deref(),
            )?;
            let grab_ms = t0.elapsed().as_millis() as u64;
            let (bytes, w, h, process_ms, encode_ms) =
                postprocess_and_encode(img, beautify, max_width, format, quality)?;
            let saved_path = save_if_requested(parsed.save_path.as_deref(), &bytes, config)?;
            let meta = json!({
                "window": info,
                "width": w,
                "height": h,
                "bytes": bytes.len(),
                "format": format,
                "save_path": saved_path,
                "timings_ms": { "grab_ms": grab_ms, "process_ms": process_ms, "encode_ms": encode_ms, "total_ms": t0.elapsed().as_millis() as u64 }
            });
            image_tool_result(&bytes, format.mime(), &meta)
        }
        "capture_region" => {
            let parsed: CaptureRegionArgs = parse_args(args)?;
            if parsed.width == 0 || parsed.height == 0 {
                return Err(ToolDispatchError::InvalidParams(
                    "width 与 height 必须大于 0".into(),
                ));
            }
            let format = match parsed.format.as_deref() {
                Some(s) => OutputFormat::try_parse(s)
                    .map_err(|e| ToolDispatchError::InvalidParams(e.message))?,
                None => OutputFormat::Png,
            };
            let quality = validate_quality(parsed.quality, 88)?;
            let max_width = validate_max_width(parsed.max_width, None)?;
            let beautify = validate_beautify(parsed.beautify, parsed.preset.as_deref())?;

            let t0 = Instant::now();
            let (full, info) = capture_monitor_image(parsed.monitor_index)?;
            let grab_ms = t0.elapsed().as_millis() as u64;
            let (cropped, actual_rect) = crop_rgba(
                &full,
                Rect::new(parsed.x, parsed.y, parsed.width, parsed.height),
            )?;
            let (bytes, w, h, process_ms, encode_ms) =
                postprocess_and_encode(cropped, beautify, max_width, format, quality)?;
            let saved_path = save_if_requested(parsed.save_path.as_deref(), &bytes, config)?;
            let meta = json!({
                "monitor": info,
                "region": actual_rect,
                "width": w,
                "height": h,
                "bytes": bytes.len(),
                "format": format,
                "save_path": saved_path,
                "timings_ms": { "grab_ms": grab_ms, "process_ms": process_ms, "encode_ms": encode_ms, "total_ms": t0.elapsed().as_millis() as u64 }
            });
            image_tool_result(&bytes, format.mime(), &meta)
        }
        "capture_interactive" => {
            let parsed: CaptureInteractiveArgs = parse_args(args)?;
            run_interactive_via_subprocess(&parsed, config)
        }
        other => Err(ToolDispatchError::InvalidParams(format!(
            "Unknown tool: {other}"
        ))),
    }
}

/// 并发有界排空子进程管道：保留前 `max_keep` 字节，超出部分持续读取丢弃直至 EOF，
/// 彻底防止子进程因 OS 管道缓冲区写满而与父进程 `try_wait` 互相死锁。
fn drain_bounded_stream<R: Read>(mut reader: R, max_keep: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if kept.len() < max_keep {
                    let take_n = n.min(max_keep - kept.len());
                    kept.extend_from_slice(&chunk[..take_n]);
                }
            }
        }
    }
    kept
}

/// 通过子进程调起自身 `gui --json --no-clipboard`，使用 0o600 私有临时文件 + 并发排空管道 + 超时强杀回收。
fn run_interactive_via_subprocess(
    args: &CaptureInteractiveArgs,
    config: &McpConfig,
) -> Result<Value, ToolDispatchError> {
    let exe = std::env::current_exe()
        .map_err(|e| AppError::io(format!("无法定位当前可执行文件: {e}")))?;
    let format = match args.format.as_deref() {
        Some(s) => {
            OutputFormat::try_parse(s).map_err(|e| ToolDispatchError::InvalidParams(e.message))?
        }
        None => OutputFormat::Png,
    };
    let max_width = validate_max_width(args.max_width, Some(1920))?;
    let hint = validate_hint(args.hint.as_deref())?;
    let timeout_secs = args.timeout_secs.unwrap_or(120);
    if !(5..=300).contains(&timeout_secs) {
        return Err(ToolDispatchError::InvalidParams(
            "timeout_secs 必须在 5..=300 秒之间".into(),
        ));
    }

    // 提前校验写盘权限，避免用户框选标注完才发现未授权写盘。
    if args.save_path.is_some() && config.allow_write_dir.is_none() {
        return Err(ToolDispatchError::Execution(AppError::permission(
            "MCP 默认禁止落盘写入；如需启用 save_path，请使用 `foldcap mcp --allow-write-dir <目录>` 启动",
        )));
    }

    let tmp_path = create_private_temp_file("foldcap-mcp", format.ext(), None)?;
    let _temp_guard = TempFileGuard::new(tmp_path.clone());

    let mut cmd = Command::new(exe);
    cmd.arg("gui")
        .arg("--json")
        .arg("--no-clipboard")
        .arg("--output")
        .arg(&tmp_path)
        .arg("--format")
        .arg(match format {
            OutputFormat::Png => "png",
            OutputFormat::Jpeg => "jpeg",
            OutputFormat::Webp => "webp",
        })
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    if let Some(h) = hint {
        // 使用 `--hint=...` 单参数形式，避免以 `-` 开头的提示文案触发 CLI 参数解析。
        cmd.arg(format!("--hint={h}"));
    }
    if let Some(mw) = max_width {
        cmd.arg("--max-width").arg(mw.to_string());
    }
    if args.beautify {
        cmd.arg("--beautify");
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::capture(format!("调起交互截图子进程失败: {e}")))?;

    // spawn 后立即并发排空 stdout 与 stderr，防止管道缓冲区满导致子进程永久阻塞。
    let stdout_handle = child
        .stdout
        .take()
        .map(|s| std::thread::spawn(move || drain_bounded_stream(s, MAX_SUBPROCESS_PIPE_CAPTURE)));
    let stderr_handle = child
        .stderr
        .take()
        .map(|s| std::thread::spawn(move || drain_bounded_stream(s, MAX_SUBPROCESS_PIPE_CAPTURE)));

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let wait_res = loop {
        match child.try_wait() {
            Ok(Some(_status)) => break Ok(()),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(ToolDispatchError::Execution(AppError::timeout(format!(
                        "交互截图超过 {timeout_secs}s 未完成，已自动终止并清理临时文件"
                    ))));
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(ToolDispatchError::Execution(AppError::capture(format!(
                    "等待交互截图子进程失败: {e}"
                ))));
            }
        }
    };

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    wait_res?;

    let stdout_buf = String::from_utf8_lossy(&stdout_bytes);
    let stderr_buf = String::from_utf8_lossy(&stderr_bytes);

    let mut parsed: Value = serde_json::from_str(stdout_buf.trim()).unwrap_or_else(|_| {
        json!({
            "status": "error",
            "error": stderr_buf.trim()
        })
    });

    let status = parsed
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("error");
    if status == "cancelled" || status == "color_copied" {
        return Ok(json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&parsed).unwrap_or_default() }]
        }));
    }
    if status != "ok" {
        let err_msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("交互截图未完成")
            .to_string();
        return Err(ToolDispatchError::Execution(AppError::capture(err_msg)));
    }

    let bytes =
        std::fs::read(&tmp_path).map_err(|e| AppError::io(format!("读取交互截图结果失败: {e}")))?;

    let saved_path = save_if_requested(args.save_path.as_deref(), &bytes, config)?;
    // 清理内部临时文件路径，绝不向 AI 返回已删除的悬空临时路径。
    if let Some(obj) = parsed.as_object_mut() {
        obj.remove("path");
        obj.insert("save_path".into(), json!(saved_path));
    }
    image_tool_result(&bytes, format.mime(), &parsed)
}

fn image_tool_result(bytes: &[u8], mime: &str, meta: &Value) -> Result<Value, ToolDispatchError> {
    if bytes.len() > MAX_IMAGE_RESPONSE_BYTES {
        return Err(ToolDispatchError::Execution(AppError::invalid_arg(
            format!(
                "编码后图像大小 ({} bytes) 超过 MCP 响应上限 ({MAX_IMAGE_RESPONSE_BYTES} bytes)，请降低 max_width 或改用 jpeg 格式",
                bytes.len()
            ),
        )));
    }
    Ok(json!({
        "content": [
            {
                "type": "image",
                "data": BASE64.encode(bytes),
                "mimeType": mime
            },
            {
                "type": "text",
                "text": serde_json::to_string_pretty(meta).unwrap_or_default()
            }
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_negotiates_whitelist_version() {
        let init_ok = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        )
        .expect("initialize must respond");
        assert_eq!(init_ok["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(init_ok["result"]["serverInfo"]["name"], "foldcap");

        let init_future = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2099-12-31"}}"#,
        )
        .expect("initialize must respond");
        assert_eq!(init_future["result"]["protocolVersion"], "2025-03-26");
    }

    #[test]
    fn mcp_rejects_malformed_jsonrpc_structures() {
        // 数组位置式结构作为 batch 元素也必须被拒（逐项返回 -32600）
        let arr = handle_raw_message(r#"["2.0",8,"ping",{}]"#).unwrap();
        let arr_items = arr.as_array().unwrap();
        assert_eq!(arr_items.len(), 4);
        assert!(arr_items.iter().all(|v| v["error"]["code"] == -32600));

        // 空 batch 必须被拒
        let empty_batch = handle_raw_message(r#"[]"#).unwrap();
        assert_eq!(empty_batch["error"]["code"], -32600);

        // 非 2.0 jsonrpc 必须被拒
        let v1 = handle_raw_message(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#).unwrap();
        assert_eq!(v1["error"]["code"], -32600);

        // bool / null / 小数 id 必须被拒
        for bad_id_msg in [
            r#"{"jsonrpc":"2.0","id":false,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#,
        ] {
            let r = handle_raw_message(bad_id_msg).unwrap();
            assert_eq!(r["error"]["code"], -32600, "failed on {bad_id_msg}");
        }

        // 原始类型 params 必须被拒
        let bad_params =
            handle_raw_message(r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":123}"#).unwrap();
        assert_eq!(bad_params["error"]["code"], -32602);

        // 位置数组 arguments 必须在反序列化前被拒
        let array_args = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_windows","arguments":[false]}}"#,
        )
        .unwrap();
        assert_eq!(array_args["error"]["code"], -32602);

        // 空对象返回 -32600 而非 -32700
        let empty = handle_raw_message(r#"{}"#).unwrap();
        assert_eq!(empty["error"]["code"], -32600);
    }

    #[test]
    fn mcp_supports_valid_jsonrpc_batch_and_filters_notifications() {
        let batch = handle_raw_message(
            r#"[{"jsonrpc":"2.0","method":"notifications/initialized"},{"jsonrpc":"2.0","id":"req-1","method":"ping"}]"#,
        )
        .unwrap();
        let arr = batch.as_array().expect("batch response must be array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["id"], "req-1");
        assert!(arr[0]["result"].is_object());

        // 纯 notification batch 不应产生响应
        let notif_only =
            handle_raw_message(r#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#);
        assert!(notif_only.is_none());
    }

    #[test]
    fn mcp_read_line_limited_drains_oversized_utf8_line_without_crash_or_split() {
        // 构造一条超长含中文多字节 UTF-8 的行，后面紧跟合法 ping 行
        let mut payload = "中文".repeat(200); // 1200 bytes
        payload.push('\n');
        payload.push_str(r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
        payload.push('\n');

        let mut cursor = io::BufReader::new(payload.as_bytes());
        // 故意将上限设为落在一个 3 字节中文字符中间
        let first = read_line_limited(&mut cursor, 100).unwrap();
        assert_eq!(first, LineRead::TooLong);

        // 第二行必须完整读到合法的 ping，而不是第一行的残片
        let second = read_line_limited(&mut cursor, 100).unwrap();
        let LineRead::Line(bytes) = second else {
            panic!("expected second line");
        };
        let resp = handle_raw_message(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(resp["id"], 9);
        assert!(resp["result"].is_object());
    }

    #[test]
    fn mcp_rejects_unknown_tool_and_invalid_schema_args() {
        let unk = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(unk["error"]["code"], -32602);

        // 负数 monitor_index 必须报错，绝不静默回退主屏
        let neg_mon = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"capture_screen","arguments":{"monitor_index":-1}}}"#,
        )
        .unwrap();
        assert_eq!(neg_mon["error"]["code"], -32602);

        // 未知字段必须被 deny_unknown_fields 拒绝（含已移除的 overwrite）
        let extra = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"capture_screen","arguments":{"overwrite":true}}}"#,
        )
        .unwrap();
        assert_eq!(extra["error"]["code"], -32602);

        // 空 app_name 必须被拒
        let empty_app = handle_raw_message(
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"capture_window","arguments":{"app_name":""}}}"#,
        )
        .unwrap();
        assert_eq!(empty_app["error"]["code"], -32602);
    }

    #[test]
    fn mcp_interactive_only_exposes_and_allows_only_capture_interactive() {
        let cfg = McpConfig {
            allow_write_dir: None,
            interactive_only: true,
        };
        let list = handle_raw_message_with_config(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#,
            &cfg,
        )
        .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(names, vec!["capture_interactive"]);

        // 直接调用 list_windows / list_monitors / capture_screen 均必须被拒绝
        for blocked in ["list_windows", "list_monitors", "capture_screen"] {
            let msg = format!(
                r#"{{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{{"name":"{blocked}","arguments":{{}}}}}}"#
            );
            let resp = handle_raw_message_with_config(&msg, &cfg).unwrap();
            assert_eq!(
                resp["result"]["isError"], true,
                "interactive_only must reject {blocked}"
            );
        }
    }

    #[test]
    fn mcp_bounded_pipe_reader_drains_large_stream_without_truncating_eof() {
        let big = vec![b'A'; 512 * 1024];
        let mut cursor = io::Cursor::new(big);
        let kept = drain_bounded_stream(&mut cursor, 4096);
        assert_eq!(kept.len(), 4096);
        // 整个 512 KiB 流必须被完整读至 EOF，保证写端不会阻塞
        assert_eq!(cursor.position(), 512 * 1024);
    }
}
