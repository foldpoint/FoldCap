//! Windows 控制台代理（打包为 `bin\foldcap.exe`）。
//!
//! 主程序 `FoldCap.exe` 采用 Windows GUI 子系统，确保桌面双击与开机自启零黑框闪烁；
//! 本轻量 Console 子系统代理用于加入 `PATH` 在 cmd / PowerShell / 批处理中同步执行 CLI、
//! Sidecar 与 MCP 命令，并完整透传标准流与退出码（0 / 1 / 2 / 10 / 11）。

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

fn locate_main_exe() -> Option<PathBuf> {
    let self_exe = std::env::current_exe().ok()?;
    let self_dir = self_exe.parent()?;

    #[cfg(target_os = "windows")]
    let candidates = [
        self_dir.parent().map(|p| p.join("FoldCap.exe")),
        Some(self_dir.join("FoldCap.exe")),
        Some(self_dir.join("foldcap.exe")),
    ];
    #[cfg(not(target_os = "windows"))]
    let candidates = [
        self_dir.parent().map(|p| p.join("foldcap")),
        Some(self_dir.join("foldcap")),
    ];

    let self_canon = std::fs::canonicalize(&self_exe).ok();
    for candidate in candidates.into_iter().flatten() {
        if !candidate.is_file() {
            continue;
        }
        if let (Some(a), Some(b)) = (&self_canon, std::fs::canonicalize(&candidate).ok())
            && a == &b
        {
            continue;
        }
        return Some(candidate);
    }
    None
}

fn forward_args() -> Vec<OsString> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        // 终端直接敲 `foldcap` 无参数时立刻启动交互截图；双击 `FoldCap.exe` 则进入托盘常驻
        vec![OsString::from("gui")]
    } else {
        args
    }
}

fn main() -> ExitCode {
    let Some(target) = locate_main_exe() else {
        eprintln!("错误：未找到主程序 FoldCap.exe，请确保保留解压目录结构。");
        return ExitCode::from(1);
    };
    let args = forward_args();
    run_proxy(&target, &args)
}

#[cfg(target_os = "windows")]
fn run_proxy(target: &PathBuf, args: &[OsString]) -> ExitCode {
    use std::io::{self, Read, Write};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_CHAR, GetFileType};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    fn is_console(kind: u32) -> bool {
        unsafe {
            let h = GetStdHandle(kind);
            !h.is_null() && h != INVALID_HANDLE_VALUE && GetFileType(h) == FILE_TYPE_CHAR
        }
    }

    let pipe_out = is_console(STD_OUTPUT_HANDLE);
    let pipe_err = is_console(STD_ERROR_HANDLE);
    let pipe_in =
        is_console(STD_INPUT_HANDLE) && args.first().and_then(|s| s.to_str()) == Some("mcp");

    let mut cmd = Command::new(target);
    cmd.args(args)
        .stdin(if pipe_in {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stdout(if pipe_out {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stderr(if pipe_err {
            Stdio::piped()
        } else {
            Stdio::inherit()
        });

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("启动 FoldCap 失败: {err}");
            return ExitCode::from(1);
        }
    };

    if let Some(mut child_stdin) = child.stdin.take() {
        std::thread::spawn(move || {
            let mut src = io::stdin().lock();
            let mut buf = [0u8; 8192];
            while let Ok(n) = src.read(&mut buf) {
                if n == 0 || child_stdin.write_all(&buf[..n]).is_err() {
                    break;
                }
                let _ = child_stdin.flush();
            }
        });
    }

    let out_thread = child.stdout.take().map(|mut child_stdout| {
        std::thread::spawn(move || {
            let mut dst = io::stdout().lock();
            let mut buf = [0u8; 8192];
            while let Ok(n) = child_stdout.read(&mut buf) {
                if n == 0 || dst.write_all(&buf[..n]).is_err() {
                    break;
                }
                let _ = dst.flush();
            }
        })
    });

    let err_thread = child.stderr.take().map(|mut child_stderr| {
        std::thread::spawn(move || {
            let mut dst = io::stderr().lock();
            let mut buf = [0u8; 8192];
            while let Ok(n) = child_stderr.read(&mut buf) {
                if n == 0 || dst.write_all(&buf[..n]).is_err() {
                    break;
                }
                let _ = dst.flush();
            }
        })
    });

    let status = match child.wait() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("等待 FoldCap 退出失败: {err}");
            return ExitCode::from(1);
        }
    };

    if let Some(handle) = out_thread {
        let _ = handle.join();
    }
    if let Some(handle) = err_thread {
        let _ = handle.join();
    }

    ExitCode::from(status.code().unwrap_or(1) as u8)
}

#[cfg(not(target_os = "windows"))]
fn run_proxy(target: &PathBuf, args: &[OsString]) -> ExitCode {
    match Command::new(target)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(err) => {
            eprintln!("启动 FoldCap 失败: {err}");
            ExitCode::from(1)
        }
    }
}
