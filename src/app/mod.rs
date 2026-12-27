//! 常驻应用：菜单栏 / 系统托盘图标、全局快捷键与设置窗口。
//!
//! 截图在独立子进程（`foldcap gui`）中完成，与 Sidecar 集成走同一条路径：
//! 常驻进程保持轻量，截图内存用完即还，截图异常也不会带走托盘图标。

mod hotkey;
#[cfg(target_os = "macos")]
mod macos;
mod settings;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::run;
#[cfg(target_os = "windows")]
pub use windows::run;

/// 无命令行参数直接启动时，是否应进入常驻桌面应用而不是立即截图。
/// - macOS：从 `FoldCap.app/Contents/MacOS` 启动时进入常驻菜单栏应用。
/// - Windows：直接双击 `FoldCap.exe` 启动时进入常驻系统托盘应用（终端代理无参数会显式传入 `gui`）。
pub fn launched_as_app() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::env::current_exe().is_ok_and(|exe| {
            exe.parent()
                .is_some_and(|dir| dir.ends_with("Contents/MacOS"))
        })
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
}
