# Changelog

## Unreleased

- Mosaics can cover a rectangle or an ellipse, in a pixel or striped style. Both can be changed after drawing. 马赛克支持矩形和椭圆区域，以及方格和斜纹两种样式，画完也能改。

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
