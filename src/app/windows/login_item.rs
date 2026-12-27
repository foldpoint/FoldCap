//! Windows 登录时启动：读写当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。

use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

use super::to_wide;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "FoldCap";

pub fn is_enabled() -> bool {
    let subkey = to_wide(RUN_SUBKEY);
    let name = to_wide(VALUE_NAME);
    let mut hkey: HKEY = null_mut();
    // SAFETY: 参数为 NUL 结尾 UTF-16 字符串，仅只读查询当前用户 Run 项。
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }
        let mut kind: u32 = 0;
        let mut len: u32 = 0;
        let status = RegQueryValueExW(hkey, name.as_ptr(), null(), &mut kind, null_mut(), &mut len);
        RegCloseKey(hkey);
        status == ERROR_SUCCESS && kind == REG_SZ && len > 2
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let name = to_wide(VALUE_NAME);

    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径: {e}"))?;
        let command = format_run_command(&exe);
        let wide_cmd = to_wide(&command);
        let bytes = (wide_cmd.len() * std::mem::size_of::<u16>()) as u32;

        let mut hkey: HKEY = null_mut();
        // SAFETY: 写入当前用户 HKCU\...\Run，无需管理员权限。
        let status = unsafe {
            let open = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut hkey,
                null_mut(),
            );
            if open != ERROR_SUCCESS {
                return Err(format!("无法打开启动项注册表（错误码 {open}）"));
            }
            let set = RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                wide_cmd.as_ptr() as *const u8,
                bytes,
            );
            RegCloseKey(hkey);
            set
        };
        if status != ERROR_SUCCESS {
            return Err(format!("无法写入启动项注册表（错误码 {status}）"));
        }
        Ok(())
    } else {
        let mut hkey: HKEY = null_mut();
        // SAFETY: 删除当前用户 HKCU\...\Run 下的 FoldCap 键值。
        let status = unsafe {
            let open = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey);
            if open == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if open != ERROR_SUCCESS {
                return Err(format!("无法打开启动项注册表（错误码 {open}）"));
            }
            let del = RegDeleteValueW(hkey, name.as_ptr());
            RegCloseKey(hkey);
            del
        };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(format!("无法移除启动项注册表（错误码 {status}）"));
        }
        Ok(())
    }
}

fn format_run_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    format!("\"{trimmed}\" app")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_command_quotes_spaces_and_strips_verbatim_prefix() {
        let p = Path::new(r"\\?\C:\Program Files\FoldCap\FoldCap.exe");
        assert_eq!(
            format_run_command(p),
            r#""C:\Program Files\FoldCap\FoldCap.exe" app"#
        );
    }
}
