use core::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SetProcessDPIAware, SetWindowPos,
};
use winit::window::Window;

use super::PermissionStatus;

type SetProcessDpiAwarenessContextFn = unsafe extern "system" fn(*mut c_void) -> i32;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: *mut c_void = -4_isize as *mut c_void;

/// 动态探测 Win10 1703+ 的 SetProcessDpiAwarenessContext（指针类型签名），
/// 避免 Win7（32/64 位）静态导入缺失入口点；不可用时回退到 Win7 原生 SetProcessDPIAware。
pub fn init_dpi_awareness() {
    unsafe {
        let user32 = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        if !user32.is_null()
            && let Some(proc_ptr) =
                GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr().cast())
        {
            let func: SetProcessDpiAwarenessContextFn = core::mem::transmute(proc_ptr);
            if func(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 {
                return;
            }
        }
        let _ = SetProcessDPIAware();
    }
}

/// 若以命令行参数直接运行 GUI 子系统主程序且 stdout 未被管道/文件重定向，
/// 尝试附着到父控制台，方便用户在目录中直接执行 `FoldCap.exe info` 查看输出。
pub fn attach_parent_console_if_needed() {
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let has_valid_out =
            !out.is_null() && out != INVALID_HANDLE_VALUE && GetFileType(out) != FILE_TYPE_UNKNOWN;
        if !has_valid_out {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// 清除当前进程标准句柄的可继承位，避免 Windows `CreateProcessW(bInheritHandles=TRUE)`
/// 在拉起分离钉图子进程时把父宿主的 stdout/stderr 管道泄漏给子进程导致宿主挂死。
pub fn disable_stdio_inheritance() {
    unsafe {
        for kind in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(kind);
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                let _ = SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        platform: "windows",
        screen_recording_granted: Some(true),
        accessibility_granted: None,
        hint: None,
    }
}

/// 锁定窗口到物理像素边界并置顶，规避跨屏 WM_DPICHANGED 尺寸偏移。
pub fn elevate_overlay_window(window: &Window, x: i32, y: i32, width: u32, height: u32) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut c_void;
    unsafe {
        for _ in 0..2 {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                width as i32,
                height as i32,
                SWP_NOACTIVATE,
            );
        }
    }
}
