# Changelog

## v0.1.0-alpha.4

Windows startup and Windows 7 preview for real-machine testing. 面向真机测试的 Windows 启动与 Win7 兼容预览版。

- Windows overlay snapping queries each window's frame once and looks up app names on hover after the first frame, caching them by process. Windows 遮罩吸边只查询一次各窗口的 DWM 边界，首帧提交后再按悬停需要读取应用名，并按进程缓存。
- Window snapping falls back to `GetWindowRect` when DWM bounds are unavailable or empty, including on Windows 7 with desktop composition disabled. DWM 边界不可用或为空时，窗口吸边改用 `GetWindowRect`，兼容关闭桌面合成的 Windows 7。
- Redo annotation edits with `Ctrl/Cmd+Shift+Z` or `Ctrl/Cmd+Y`. 新增标注重做快捷键 `Ctrl/Cmd+Shift+Z` 和 `Ctrl/Cmd+Y`。
- Successful `gui --json` captures add `process_start_to_overlay_ms` from OS process creation to the first overlay frame, or `null` when unavailable. `gui --json` 截图成功时新增从系统创建进程到遮罩首帧的耗时，无法测量时返回 `null`。`overlay_ready_ms` 含义不变，协议版本仍为 1。
- `foldcap gui --instant` confirms a valid drag or snapped click on release and skips annotation. 新增 `foldcap gui --instant`，框选有效区域或单击吸附目标后松开左键即完成，跳过标注。
- Release notices now include Rust standard library notices, missing crate licenses and the Windows 7 compatibility libraries when enabled. Packaging fails on missing license text. 发行包补充 Rust 标准库声明、缺失的 crate 许可和按需启用的 Windows 7 兼容库声明。缺少许可原文时打包失败。

Windows interaction and overlay startup time have not been verified on real machines, including Windows 7 SP1. Windows 交互和遮罩启动耗时尚未经真机验证，包括 Windows 7 SP1。

## v0.1.0-alpha.3

First Windows preview. 首个 Windows 预览版。

- Windows tray app: lives in the system tray, captures on `Alt+A` or tray click, and configures hotkey, save folder, image format, default beautify style and launch at login (`HKCU\...\Run`). 新增 Windows 常驻托盘应用，支持 `Alt+A` 全局快捷键与单击托盘截图，可在原生设置窗口配置快捷键、保存目录、图片格式、默认美化和登录时启动。
- Windows release packaging: embeds `AppIcon.ico`, version info and Common Controls v6 / DPI manifest, ships portable `x64` and `x86` Win7–11 zip archives with a console CLI proxy (`bin\foldcap.exe`) in GitHub Releases. 补齐 Windows 图标、版本信息与高 DPI 清单嵌入，并在 GitHub Release 中同步发布兼容 Win7–11 的 64 位与 32 位便携压缩包（含命令行代理 `bin\foldcap.exe`）。

Windows desktop interaction testing is still pending, including on Windows 7 SP1. Windows 桌面交互尚待实机验证，包括 Windows 7 SP1。

## v0.1.0-alpha.1

First public preview. 首个公开预览版。

**macOS app / Mac 应用**

- Lives in the menu bar and captures on `⌥A` from any app. 常驻菜单栏，在任何应用中按 `⌥A` 截图。
- Hotkey, save folder, image format, default beautify style and launch at login are configurable. 快捷键、保存文件夹、图片格式、默认美化和登录时启动均可设置。

**Capture and annotate / 截图与标注**

- Snaps to windows and UI controls, with a pixel magnifier and color picker. 窗口与控件自动吸附，带放大镜和取色。
- Rectangle, ellipse, arrow, brush, mosaic, step badges and text with IME input. 矩形、椭圆、箭头、画笔、马赛克、步骤序号和支持中文输入的文字。
- Annotations stay editable: recolor, resize, move, delete and undo. The selection can still be moved and resized after drawing. 标注画完仍可改颜色、改大小、移动、删除和撤销，选区也能继续移动和缩放。
- Beautify with rounded corners, shadow and gradient; pin a capture on top of other windows. 圆角、阴影与渐变美化，截图可钉在桌面最前。

**For apps and AI agents / 面向应用与 AI**

- The same binary offers a JSON sidecar CLI and an MCP server. 同一个程序提供 JSON 命令行接口和 MCP Server。

**Known limits / 已知限制**

- Prebuilt for Apple silicon Macs only (macOS 12.3 or later). Windows builds still need testing on real machines and are not included. 仅提供 Apple 芯片 Mac 版（macOS 12.3 及以上）；Windows 版尚待真机验证，未包含在本次发布中。
- Ad-hoc signed and not notarized by Apple. See the install notes below. 使用临时签名，未经 Apple 公证，安装方法见下文。
