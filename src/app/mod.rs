//! 常驻应用：菜单栏图标、全局快捷键与设置窗口。
//!
//! 截图在独立子进程（`foldcap gui`）中完成，与 Sidecar 集成走同一条路径：
//! 常驻进程保持轻量，截图内存用完即还，截图异常也不会带走菜单栏图标。

mod hotkey;
mod macos;
mod settings;

pub use macos::run;

/// 从访达双击启动时没有命令行参数，此时应进入常驻应用而不是立即截图。
pub fn launched_from_bundle() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.parent()
            .is_some_and(|dir| dir.ends_with("Contents/MacOS"))
    })
}
