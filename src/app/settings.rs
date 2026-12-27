//! 常驻应用的设置，以 JSON 存放在用户配置目录。

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::hotkey;

pub const FORMATS: [(&str, &str, &str); 3] = [
    ("png", "PNG", "png"),
    ("jpeg", "JPEG", "jpg"),
    ("webp", "WebP", "webp"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    /// 截图始终复制到剪贴板；开启后另存一份到 `folder`。
    pub save_to_folder: bool,
    pub folder: PathBuf,
    pub format: String,
    pub beautify: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: hotkey::DEFAULT.into(),
            save_to_folder: false,
            folder: default_pictures_dir().join("FoldCap"),
            format: "png".into(),
            beautify: false,
        }
    }
}

fn home() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(profile);
        }
        if let (Some(drive), Some(path)) =
            (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
            && !drive.is_empty()
            && !path.is_empty()
        {
            let mut combined = drive;
            combined.push(path);
            return PathBuf::from(combined);
        }
        std::env::temp_dir()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(std::env::temp_dir, PathBuf::from)
    }
}

fn default_pictures_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(dir) = windows_pictures_dir() {
            return dir;
        }
    }
    home().join("Pictures")
}

#[cfg(target_os = "windows")]
fn windows_pictures_dir() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::MAX_PATH;
    use windows_sys::Win32::UI::Shell::{CSIDL_MYPICTURES, SHGFP_TYPE_CURRENT, SHGetFolderPathW};

    let mut buf = [0u16; MAX_PATH as usize];
    // SAFETY: 传入固定长度的可写 UTF-16 缓冲区，调用 Win7+ 原生 SHGetFolderPathW。
    let hr = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_MYPICTURES as i32,
            std::ptr::null_mut(),
            SHGFP_TYPE_CURRENT as u32,
            buf.as_mut_ptr(),
        )
    };
    if hr < 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&buf[..len])))
}

impl Settings {
    pub fn default_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            let base = std::env::var_os("APPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join("AppData").join("Roaming"));
            base.join("FoldCap").join("settings.json")
        }
        #[cfg(not(target_os = "windows"))]
        {
            home().join("Library/Application Support/FoldCap/settings.json")
        }
    }

    /// 文件不存在时返回 `None`（首次启动）；内容损坏时使用默认值。
    pub fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut settings: Self = serde_json::from_str(&text).unwrap_or_default();
        if !FORMATS.iter().any(|(id, _, _)| *id == settings.format) {
            settings.format = Self::default().format;
        }
        Some(settings)
    }

    /// 先写临时文件再改名，避免中途退出留下半个文件。
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }

    /// 截图子进程的参数。`stamp` 为本地时间，用于文件名。
    pub fn capture_args(&self, stamp: &str) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["gui", "--json", "--format", &self.format]
            .map(OsString::from)
            .into();
        if self.beautify {
            args.push("--beautify".into());
        }
        if self.save_to_folder {
            args.push("--output".into());
            args.push(self.next_file(stamp).into());
        }
        args
    }

    /// 同一秒内多次截图时追加序号，不覆盖已有文件。
    fn next_file(&self, stamp: &str) -> PathBuf {
        let ext = FORMATS
            .iter()
            .find(|(id, _, _)| *id == self.format)
            .map_or("png", |(_, _, ext)| ext);
        (1..)
            .map(|n| {
                let suffix = if n == 1 {
                    String::new()
                } else {
                    format!(" {n}")
                };
                self.folder.join(format!("FoldCap {stamp}{suffix}.{ext}"))
            })
            .find(|p| !p.exists())
            .expect("总能找到未占用的文件名")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("foldcap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn settings_round_trip_and_tolerate_damage() {
        let dir = temp_dir("settings");
        let path = dir.join("nested/settings.json");
        assert_eq!(Settings::load(&path), None);

        let custom = Settings {
            hotkey: "control+shift+KeyX".into(),
            save_to_folder: true,
            folder: dir.join("截图"),
            format: "webp".into(),
            beautify: true,
        };
        custom.save(&path).unwrap();
        assert_eq!(Settings::load(&path), Some(custom));

        // 旧版本缺少字段、格式写错时仍可启动
        std::fs::write(&path, r#"{"beautify":true,"format":"bmp"}"#).unwrap();
        let partial = Settings::load(&path).unwrap();
        assert!(partial.beautify);
        assert_eq!(partial.format, "png");
        assert_eq!(partial.hotkey, hotkey::DEFAULT);

        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(Settings::load(&path), Some(Settings::default()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn capture_args_follow_settings_and_never_overwrite() {
        let dir = temp_dir("args");
        std::fs::create_dir_all(&dir).unwrap();
        let mut settings = Settings {
            folder: dir.clone(),
            ..Settings::default()
        };
        assert_eq!(
            settings.capture_args("t"),
            ["gui", "--json", "--format", "png"]
        );

        settings.save_to_folder = true;
        settings.beautify = true;
        settings.format = "jpeg".into();
        let first = dir.join("FoldCap 2026-01-02 03.04.05.jpg");
        let args = settings.capture_args("2026-01-02 03.04.05");
        assert!(args.contains(&"--beautify".into()));
        assert_eq!(args.last().unwrap(), first.as_os_str());

        std::fs::write(&first, b"").unwrap();
        let args = settings.capture_args("2026-01-02 03.04.05");
        assert_eq!(
            args.last().unwrap(),
            dir.join("FoldCap 2026-01-02 03.04.05 2.jpg").as_os_str()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
