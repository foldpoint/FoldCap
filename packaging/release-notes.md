
---

### Install / 安装

#### macOS (Apple silicon)

```bash
brew install --cask fanbuz/tap/foldcap
```

Or download the `.dmg` below and drag FoldCap to Applications. 也可下载下方 `.dmg`，把 FoldCap 拖进「应用程序」。

macOS blocks the first launch because the app is not notarized. Try to open it once, then choose **Open Anyway** in **System Settings → Privacy & Security**. 应用未经公证，首次打开会被系统拦截：先尝试打开一次，再到「系统设置 → 隐私与安全性」点「仍要打开」。

If macOS says the app is damaged, check the SHA-256 first, then run / 如果提示「已损坏」，请先核对 SHA-256，再执行：

```bash
xattr -rd com.apple.quarantine /Applications/FoldCap.app
```

#### Windows (Windows 7 SP1 – Windows 11, x64 / x86)

Download `FoldCap-*-windows-x64.zip` (64-bit) or `FoldCap-*-windows-x86.zip` (32-bit), extract to a folder, and double-click `FoldCap.exe`. It lives in the system tray and captures on `Alt+A`. 下载下方 `windows-x64.zip`（64 位）或 `windows-x86.zip`（32 位），解压后双击 `FoldCap.exe` 即可常驻系统托盘，默认按 `Alt+A` 截图。

To use the CLI or MCP server in cmd / PowerShell, add the extracted `bin` folder to your `PATH` and run `foldcap`. 如需在命令行使用 CLI 或 MCP Server，将解压目录中的 `bin` 加入 `PATH` 即可运行 `foldcap`。

Windows SmartScreen may warn on the first launch because the binary is not Authenticode-signed. Verify the SHA-256 first, then choose **More info → Run anyway**. 安装包尚未进行 Authenticode 商业签名，首次运行可能触发 SmartScreen 提示：请先核对 SHA-256，再点击「更多信息 → 仍要运行」。
