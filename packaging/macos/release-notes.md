
---

### Install / 安装

```bash
brew install --cask fanbuz/tap/foldcap
```

Or download the dmg below and drag FoldCap to Applications. 也可下载下方 dmg，把 FoldCap 拖进「应用程序」。

macOS blocks the first launch because the app is not notarized. Try to open it once, then choose **Open Anyway** in **System Settings → Privacy & Security**. 应用未经公证，首次打开会被系统拦截：先尝试打开一次，再到「系统设置 → 隐私与安全性」点「仍要打开」。

If macOS says the app is damaged, check the SHA-256 first, then run / 如果提示「已损坏」，请先核对 SHA-256，再执行：

```bash
xattr -rd com.apple.quarantine /Applications/FoldCap.app
```
