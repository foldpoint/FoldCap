# FoldCap Windows 真机验收

从可信 CI 运行的 Artifacts 下载对应的 `foldcap-bench-*`，完整解压到可写的新目录。32 位 Windows 用 x86，64 位优先 x64。保留 `build.txt` 和 `SHA256SUMS.txt`。不要混用不同机器、版本、架构、布局或安全策略的结果目录。

## 运行

在解压目录打开 cmd。核对清单中的 SHA-256（下例为主程序，脚本和 C# 文件同理），仅在组织策略允许时运行经核对的本地脚本。命令中的 RemoteSigned 仅对本次进程生效，若组织策略或下载来源标记阻止运行，请记录并联系管理员。无需管理员、Node 或 Python。脚本用 Windows PowerShell 2.0+ 和系统自带的 .NET 编译采样助手。

```bat
certutil -hashfile foldcap.exe SHA256
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\Measure-FoldCap.ps1 -Runs 11
```

1. 使用无敏感内容的桌面。重启后等后台稳定，先做一次校验，再重启进行正式冷测，测前不要打开程序。每轮提示后自动启动，看到遮罩立即拖同样大小的框，确认跟手，停两秒按 Esc。不要确认、保存或钉图。每轮都是新进程，间隔两秒。
2. 同一配置每次重启后运行一次脚本，建议至少三次。首轮 `first` 只有在此前未启动时才算冷测，后十轮 `repeat` 测连续调用。仅汇总可加 `-SummaryOnly`，换配置用新的 `-Results case02` 子目录。不要把试跑算进正式结果。
3. 查看 `results` 下逐批 CSV 和累计 `summary.txt`（有效次数、中位数、最大值）。启动失败、60 秒超时（终止本轮子进程）、非预期退出、缺标记或缺内存会中止本批，保留异常行，查明原因再重测。手工记录遮罩虽出现但无法拖动等异常，隔离该批。工具不保存截图、账号、主机名或网络信息。

## 指标

- `readyMs = (readyTicks - startTicks) × 1000 / frequency`。startUtc 供核对防护日志。父进程在 Start 前取高精度计数，子进程在每屏至少成功提交一帧时取同一系统计数，含进程启动。仅 `FOLDCAP_BENCH=1` 时向 stderr 写数字标记。原 GUI JSON 的 `overlay_ready_ms` 从进入截图函数到首屏提交，取消时缺失。两者都不能证明显示器已经显示或鼠标已经响应。
- `peakWorkingSetBytes` 为各次读取的系统工作集高水位最大值，`maxPrivateBytes` 为 PrivateUsage 采样最大值。仅计子进程，从启动到 Esc 退出，目标间隔 20 ms，可能漏掉退出前或短时峰值。除以 1048576 得 MiB。
- `os/sp/bits` 为系统版本、服务包和系统位数。`layout` 每屏按序号、物理 x、y、宽、高、窗口缩放百分比、主屏标记（1 为主）排列，冒号分字段，竖线分屏。和显示设置核对，偏差也要记录。

## 人工检查

- 单屏分别试 100%、125%、150%。扩展桌面把副屏移到左边和上方，确认 x 或 y 为负。Win10/11 再试主副屏 100/125、100/150、125/150 并交换主屏。Win7 按系统统一缩放逐档测试，按提示注销，不能配置的项记 N/A。
- 在各屏四角、中心和接缝两侧放无敏感内容的方格图。单独运行 `foldcap.exe gui`，逐屏拖框、检查光标和选框是否贴合，再按 Enter 粘贴到画图核对边缘和尺寸（会改剪贴板）。记录偏移方向和像素、黑屏、漏屏、首次拖动失效、Esc 能否退出。
- 保持防护开启，分别记录下载、解压、脚本编译、直接启动 exe、脚本启动、框选时的产品/版本、提示名、动作及隔离历史。区分 SmartScreen 信誉提示、脚本策略和杀软拦截。遇阻停止，不加白、不绕过。未装防护或无法查看历史记未验证。

交回构建号、匿名机器编号、CPU/内存、显示设置、CSV、摘要和上述人工结果。不要交回桌面图片或包含个人路径的日志。

## 随附许可

FoldCap 见 LICENSE。Windows 兼容组件由 Chuyu-Team 提供，随附上游许可全文。

- [VC-LTL5 v5.2.2 源码](https://github.com/Chuyu-Team/VC-LTL5/tree/v5.2.2) 可按 EPL-2.0 获取和使用，见 licenses/VC-LTL5.txt。
- [YY-Thunks v1.1.7 源码](https://github.com/Chuyu-Team/YY-Thunks/tree/v1.1.7) 采用 MIT，见 licenses/YY-Thunks.txt。
