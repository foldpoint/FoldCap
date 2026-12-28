use std::ptr;

use windows_sys::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};

use super::{SnapWindow, eligible_window, window_bounds};

pub(crate) fn list_snap_windows() -> Vec<SnapWindow> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // EnumWindows 同步回调，向量在枚举结束前一直有效。
        let windows = unsafe { &mut *(data as *mut Vec<SnapWindow>) };
        if let Some(window) = candidate(hwnd) {
            windows.push(window);
        }
        1
    }

    let mut windows = Vec::<SnapWindow>::new();
    if unsafe { EnumWindows(Some(collect), ptr::addr_of_mut!(windows) as LPARAM) } == 0 {
        return Vec::new();
    }
    for (i, w) in windows.iter_mut().rev().enumerate() {
        w.z_order = i as i32 + 1;
    }
    windows
}

fn candidate(hwnd: HWND) -> Option<SnapWindow> {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        // Win7 不支持 DWMWA_CLOAKED，查询失败时仍可吸附。
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            ptr::addr_of_mut!(cloaked).cast(),
            size_of::<u32>() as u32,
        ) >= 0
            && cloaked != 0
        {
            return None;
        }

        let mut bounds: RECT = std::mem::zeroed();
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            ptr::addr_of_mut!(bounds).cast(),
            size_of::<RECT>() as u32,
        );
        let edges = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let rect = window_bounds((hr >= 0).then(|| edges(bounds)), || {
            (GetWindowRect(hwnd, &mut bounds) != 0).then(|| edges(bounds))
        })?;

        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return None;
        }
        let mut class = [0u16; 256];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16(&class[..len as usize]).ok()?;
        let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        let own = pid == std::process::id();
        // 读本进程标题可能同步等待另一个 UI 线程。遮罩由独立子进程启动。
        let title = if own {
            String::new()
        } else {
            window_title(hwnd)
        };
        if !eligible_window(&class, tool, own, &title) {
            return None;
        }
        Some(SnapWindow {
            id: hwnd as u32,
            pid,
            app_name: String::new(),
            title,
            rect,
            z_order: 0,
        })
    }
}

fn window_title(hwnd: HWND) -> String {
    let mut short = [0u16; 256];
    let copied = unsafe { GetWindowTextW(hwnd, short.as_mut_ptr(), short.len() as i32) } as usize;
    if copied < short.len() - 1 {
        return String::from_utf16(&short[..copied]).unwrap_or_default();
    }
    let len = unsafe { GetWindowTextLengthW(hwnd) }.saturating_add(1);
    let mut buf = vec![0; len as usize];
    let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), len) };
    String::from_utf16(&buf[..copied as usize]).unwrap_or_default()
}

pub(crate) fn app_name(pid: u32) -> String {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
    }
    version_name(&path).unwrap_or_else(|| {
        let filename = path[..len as usize]
            .rsplit(|&c| c == b'\\' as u16)
            .next()
            .unwrap_or_default();
        String::from_utf16_lossy(filename)
    })
}

fn version_name(path: &[u16]) -> Option<String> {
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u16; (size as usize).div_ceil(2)];
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }

    // VerQueryValueW 返回缓冲区内的地址。Translation 长度以字节计，字符串以 UTF-16 单元计。
    let query = |key: &str, translation: bool| {
        let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let mut value = ptr::null_mut();
        let mut len = 0;
        if unsafe { VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut value, &mut len) } == 0
        {
            return None;
        }
        let bytes = (value as usize).checked_sub(data.as_ptr() as usize)?;
        if bytes % 2 != 0 {
            return None;
        }
        let units = if translation { len / 2 } else { len };
        data.get(bytes / 2..)?.get(..units as usize)
    };

    let translations = query(r"\VarFileInfo\Translation", true)?;
    for field in [
        "FileDescription",
        "ProductName",
        "ProductShortName",
        "InternalName",
        "OriginalFilename",
    ] {
        for pair in translations.chunks_exact(2) {
            let key = format!(r"\StringFileInfo\{:04x}{:04x}\{field}", pair[0], pair[1]);
            if let Some(value) = query(&key, false) {
                let text = String::from_utf16_lossy(value);
                let name = text.trim_end_matches('\0').trim();
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}
