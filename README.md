<div align="center">

<img src="assets/readme-banner.jpg" alt="FoldCap — Native Cross-Platform Screenshot Engine by Foldpoint" width="100%" />

<br />

# FoldCap

**面向人类、桌面应用 Sidecar 与 AI Agent 的原生轻量截图引擎**  
零 WebView · 零 Qt · 纯 Rust 单二进制 · 原生窗口/控件吸边 · 矢量与中文 IME 标注 · 圆角阴影美化 · 悬浮钉图 · 内置 MCP Server

<p>
  <img alt="Version" src="https://img.shields.io/badge/version-0.1.0--alpha.1-df4b2a?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-1f232b?style=flat-square" />
  <img alt="Language" src="https://img.shields.io/badge/built%20with-Rust-df4b2a?style=flat-square" />
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%2012.3%2B%20%7C%20Win7--11%20(x64%2Fx86)%20%7C%20Linux-1f232b?style=flat-square" />
  <img alt="MCP" src="https://img.shields.io/badge/AI-MCP%20Ready-2d333b?style=flat-square" />
</p>

<sub>A debut open-source project by <strong>Foldpoint</strong> (`foldpoint/FoldCap`) · Early Preview (`v0.1.0-alpha.1`)</sub>

</div>

---

## 为什么做 FoldCap？

桌面端截图在个人工具、桌面软件集成与 AI 智能体场景下长期存在三个痛点：

1. **体验优秀的工具往往闭源或锁定单平台**：很多桌面端原生体验极佳的截图工具仅支持单一系统，无法跨平台统一交互，也难以作为子进程被其他桌面软件集成。
2. **不少成熟开源工具难以直接嵌入商业/桌面客户端**：例如 Flameshot、Snow Shot 等基于 GPLv3 或较重的桌面运行时，对需要 Apache-2.0 宽松许可、低包体与明确 Sidecar 进程契约的宿主应用并不友好。
3. **跨端应用自研 WebView 截图维护成本高**：多屏混杂 DPI、老旧 Windows 7 32/64 位环境与系统权限处理容易各端割裂；同时 AI Agent 也需要安全可控的无头抓屏 + 人机协同框选接口。

**FoldCap** 尝试将**个人交互截图**、**桌面应用 Sidecar 集成协议**与 **AI Agent MCP Server** 收敛到同一个纯 Rust 单二进制中：

| 维度 | 闭源原生截图工具（如 macOS 专有工具） | 开源桌面截图工具（Flameshot / Snow Shot 等） | WebView 自研覆盖窗 | **FoldCap (`v0.1.0-alpha.1`)** |
|---|---|---|---|---|
| **开源协议** | 闭源付费 | 多为 **GPLv3** | 内部私有 | **Apache-2.0（宽松许可 + 专利授权，便于商业/桌面应用集成）** |
| **目标平台** | 多为单平台 | Flameshot: Win/Mac/Linux；Snow Shot: Win/macOS 15+ | 各端割裂维护 | **macOS 12.3+（主力）、Win 7–11 x64/x86（预览/兼容线）、Linux（实验）** |
| **运行依赖** | 原生 App | Qt / WebView 运行时 | 依赖浏览器内核 | **单二进制（macOS 仅链接系统框架，无需外部运行时）** |
| **宿主 Sidecar 契约** | 多无统一协议 | 部分有 CLI | 需自行封装 | **版本化 JSON 协议（`schema_version: 1`）+ 明确退出码（`0/1/2/10/11`）** |
| **AI MCP 支持** | 少见 | Snow Shot 已支持 MCP | 无 | **内置 stdio MCP Server（默认禁用静默写盘，支持 `--interactive-only`）** |

---

## 平台支持矩阵（实事求是口径）

> 当前版本为 **`v0.1.0-alpha.1`**，下表严格区分「已验证」与「CI 构建/待真机验收」状态：

| 平台 | 当前状态 | 架构 / 范围 | 说明与已知边界 |
|---|---|---|---|
| **macOS 12.3+** | **主力验证（Alpha）** | Apple Silicon / Intel | 当前截图走 CoreGraphics（`CGWindowListCreateImage`），并链接 `ScreenCaptureKit`（决定运行下限为 12.3+，M1 计划替换已弃用抓屏 API）。支持整窗吸边、`AXUIElement` 控件吸边、矢量与中文 IME 标注、圆角美化、悬浮钉图。需授予「录屏与系统录音」权限（必需）与「辅助功能」权限（可选）。 |
| **Windows 10 / 11** | **预览（待真机验收）** | `x86_64` / `i686` | 原生 Win32 GDI 抓屏与 `softbuffer` 渲染；已配置 GitHub Actions 构建与单测（待首次推送实跑）。当前支持整窗吸边，控件级吸边（`IUIAutomation`）排入后续版本。 |
| **Windows 7 SP1** | **兼容构建线（待 VM 验收）** | **64 位 `x86_64` & 32 位 `i686`** | 启用 `--features win7` 通过 `thunk-rs`（VC-LTL5 + YY-Thunks）兼容 Rust 标准库的 Win8/10 API，32 位同时开启 `/LARGEADDRESSAWARE`；已配置 CI 对 32/64 位产物执行 SHA-256 校验与 `dumpbin /imports` PE 静态导入审计（阻断 `ProcessPrng`、`WaitOnAddress`、`GetSystemTimePreciseAsFileTime`、`Shcore.dll`、`combase.dll` 等符号）；字体回退支持 Win7 `msyh.ttf` / `simhei.ttf`。 |
| **Linux (X11)** | **实验性（待实机验收）** | `x86_64` | 已配置 CI 构建与单测（待首次推送实跑）；X11 下退出后保留剪贴板内容依赖桌面环境剪贴板管理器。 |
| **Linux (Wayland)** | **仅无头抓屏** | `x86_64` | 依赖 PipeWire/Portal 抓屏。`winit` 在 Wayland 上无法定位/置顶全局遮罩窗，交互遮罩需 `wlr-layer-shell`（暂未实现）。 |

---

## 核心场景：一套引擎，三种用法

### 1. 原生交互截图与悬浮钉图

```bash
# 启动全屏原生交互遮罩
foldcap gui

# 将本地图片以无边框悬浮置顶窗口钉在桌面上（支持拖拽、滚轮缩放 25%~300%、Cmd/Ctrl+C 复制）
foldcap pin --file ./screenshot.png
# 支持副屏负坐标定位：
foldcap pin --file ./screenshot.png --x=-1200 --y=120
```

| 快捷键 | 能力说明 |
|---|---|
| **悬停 + 单击 / 拖拽** | 实时高亮目标控件或窗口，单击锁定选区，拖拽自由框选 |
| **`Tab`**（选区前） | 在 **控件级吸边（macOS AXUIElement）** 与 **整窗吸边** 之间切换 |
| **`C`**（选区前） | 放大镜拾色，复制光标所在屏幕像素的 `#RRGGBB` 色值并退出 |
| **`1` ~ `6` / `T` (`7`)** | 矩形 / 椭圆 / 箭头 / 画笔 / 马赛克 / 自动递增步骤序号 `①②③` / **多行文字（仅编辑态开启 IME + 支持 `Cmd/Ctrl+V` 粘贴）** |
| **`R` / `[` `]`** | 切换标注颜色 / 调整线宽 |
| **`P` / `Shift+P`** | 开关 **圆角渐变阴影美化** / 切换 `Ocean · Sunset · Aurora · Slate` 主题 |
| **`F`** | 确认并将截图原位**悬浮钉图（Pin）**，分离的子进程不阻塞主程序与宿主管道 |
| **`Z` / `Cmd+Z` / 右键** | 撤销上一步标注（无标注时右键重选或取消） |
| **`Enter` / 双击 / `Esc`** | 确认输出并退出（`0`） / 取消（退出码 `10`） |

---

### 2. 桌面应用 Sidecar 协议集成

无论宿主是 **Go（mygo / Wails）**、**Electron**、**Tauri** 还是 **Qt**，均可通过同一套 CLI + JSON + 退出码契约集成：

```bash
foldcap gui --json --output /tmp/capture.png
# 或直接返回 Base64，不写临时文件：
foldcap gui --json --base64
# 探测当前运行平台真实能力、坐标系与权限状态：
foldcap info
```

#### 明确退出码约定（`schema_version: 1`）

| 退出码 | 含义 | 说明 |
|---|---|---|
| `0` | 成功 | 截图完成，或取色结果已返回 |
| `1` | 运行时错误 | 编码失败、IO 失败、无匹配窗口等 |
| `2` | CLI 参数错误 | 参数拼写错误、格式/范围非法（与用户取消彻底解耦） |
| `10` | 用户取消 | 用户按 `Esc` 或右键退出交互遮罩 |
| `11` | 缺少系统权限 | 如 macOS 未授予「录屏与系统录音」权限 |

#### 结构化 JSON 输出示例

```json
{
  "schema_version": 1,
  "status": "ok",
  "width": 1280,
  "height": 720,
  "bytes": 93539,
  "format": "png",
  "mime": "image/png",
  "monitor_index": 0,
  "region": { "x": 120, "y": 80, "width": 1280, "height": 720 },
  "copied_to_clipboard": true,
  "clipboard_error": null,
  "beautified": false,
  "pinned": false,
  "pin_error": null,
  "path": "/tmp/capture.png",
  "overlay_ready_ms": 268,
  "timings_ms": { "grab_ms": 42, "windows_ms": 2, "process_ms": 0, "encode_ms": 11, "total_ms": 1840 }
}
```

错误时同样返回结构化 JSON（当启用 `--json`）：

```json
{
  "schema_version": 1,
  "status": "error",
  "error_code": "permission_denied",
  "error": "缺少 macOS 录屏权限..."
}
```

<details>
<summary><strong>查看 Node / Electron 与 Go 宿主接入示例</strong></summary>

```ts
// Electron / Node.js Sidecar 调用示例
import { execFile } from 'node:child_process';

export function invokeFoldCap(binPath: string, outPath: string) {
  return new Promise((resolve, reject) => {
    execFile(binPath, ['gui', '--json', '--output', outPath], (err, stdout) => {
      const code = (err as any)?.code;
      if (code === 10) return resolve({ status: 'cancelled' });
      if (code === 11) return resolve(JSON.parse(stdout.trim())); // permission_denied
      if (err) return reject(err);
      resolve(JSON.parse(stdout.trim()));
    });
  });
}
```

```go
// Go (mygo / Wails) Sidecar 调用示例
cmd := exec.CommandContext(ctx, foldcapBin, "gui", "--json", "--output", outPath)
out, err := cmd.Output()
// exit code 10 => 用户取消；exit code 11 => 缺少权限；exit code 2 => 参数错误；exit code 0 => 成功
```

</details>

---

### 3. AI Agent 内置 MCP Server（安全默认关闭）

直接通过 stdio 挂载到 Claude Desktop、Cursor、T3 Code 或自建智能体框架：

```json
{
  "mcpServers": {
    "foldcap": {
      "command": "/path/to/foldcap",
      "args": ["mcp"]
    }
  }
}
```

#### 安全与隐私控制

- **默认禁止写盘**：未传 `--allow-write-dir <DIR>` 时，任何工具调用传入 `save_path` 都会被拒绝；授权后也仅允许在该根目录下直接创建单一非符号链接新文件（Unix 通过 `openat + O_NOFOLLOW + O_EXCL` 消除路径穿越、覆盖与目录竞态）。
- **隐私模式（`--interactive-only`）**：仅暴露并放行 `capture_interactive`，彻底禁用无头抓屏以及显示器/窗口标题枚举。
- **不污染剪贴板与临时文件安全**：`capture_interactive` 默认向子进程传 `--no-clipboard`，并发排空子进程管道防止阻塞，使用 `0o600` 私有临时文件并在读取后清理，不向 AI 返回已失效路径；支持 `timeout_secs` 超时自动回收子进程。
- **严格协议校验**：校验 JSON-RPC 2.0 请求与 Batch 结构、按字节限长防超长行/UTF-8 崩溃、MCP 协议版本白名单（`2025-03-26`、`2024-11-05`）、未知参数拒绝（`deny_unknown_fields`）及 12 MiB 编码前单图字节上限（Base64 后约 16 MiB）。

| MCP Tool | 用途 | 备注 |
|---|---|---|
| `list_monitors` | 列出显示器分辨率、DPI、坐标系与权限状态 | `--interactive-only` 下隐藏并拒绝 |
| `list_windows` | 列出可见窗口 ID、应用名、标题与矩形 | macOS 为 `logical_points`，Windows 为 `physical_pixels`；`--interactive-only` 下隐藏并拒绝 |
| `capture_screen` | 无头抓取全屏或指定显示器 | 默认 `max_width=1600` + JPEG 压缩；`--interactive-only` 下隐藏并拒绝 |
| `capture_window` | 按 `window_id` / `app_name` / `title_contains` 抓窗 | 至少提供一项定位条件；`--interactive-only` 下隐藏并拒绝 |
| `capture_region` | 按目标显示器**物理像素** `(x, y, width, height)` 裁剪 | 完全越界报错，部分越界返回实际裁剪区域；`--interactive-only` 下隐藏并拒绝 |
| `capture_interactive` | **人机协同截屏**：弹起遮罩由人类框选标注后回传 | 支持 `hint` 与 `timeout_secs`（默认 `120s`，范围 `5~300s`） |

---

## 架构概览与已知限制

```text
+------------------------------------------------------------------------+
| FoldCap 单二进制入口（Apache-2.0 · Rust 2024 · MSRV 1.89）               |
+-------------------------+-------------------------+--------------------+
| 交互式原生覆盖窗 / 钉图  | 宿主 Sidecar 协议        | AI MCP Server      |
| winit + softbuffer      | schema_version: 1       | JSON-RPC 2.0 stdio |
| tiny-skia + fontdue IME | 退出码 0/1/2/10/11      | 6 Tools + 安全边界  |
+-------------------------+-------------------------+--------------------+
| 平台与核心层                                                            |
| · 抓屏引擎：xcap 0.11（macOS CG / Win32 GDI / Linux X11·PipeWire）        |
| · macOS：O(N) CGWindowList + AXUIElement（80ms 超时）+ NSWindow 1000    |
| · Windows：动态 Per-Monitor DPI + Win7 YY-Thunks（x64 & 32-bit x86）    |
| · 图像与矢量：tiny-skia 标注、单次圆角阴影美化、快速 PNG/JPEG/WebP 编码   |
+------------------------------------------------------------------------+
```

### 本机实测数据（macOS arm64 · Apple Silicon · 3024×1964 Retina · `cargo build --release`）

| 指标 | 实测值 | 测试方式与说明 |
|---|---|---|
| macOS arm64 Release 体积 | **1.8 MB** | `ls -lh target/release/foldcap`（`strip=true`、`lto=true`、`opt-level="z"`） |
| macOS 动态库依赖 | **0 第三方 dylib** | `otool -L target/release/foldcap` 仅依赖系统框架（Linux 需系统 X11/PipeWire 库） |
| 3K Retina 无头抓取 + PNG | **~99 ms** | `foldcap capture --json`（`grab ~77 ms` + `encode ~22 ms`） |
| MCP `capture_screen`（1280px JPEG） | **~109 ms** | `grab ~42 ms` + 缩放 JPEG 编码（约 29 KB） |
| 窗口列表枚举 | **~35 ms** | `foldcap windows` 冷进程端到端（单次 `CGWindowListCopyWindowInfo`） |
| 交互遮罩首次文字加载开销 | **~250–280 ms / ~300 MB RSS** | 当前首帧提示文案会同步解析完整中文字体（`PingFang.ttc`），**已排入 M1 异步/按需字体加载优化** |

### 当前 Alpha 已知限制（将在后续里程碑解决）

1. **首帧字体加载偏重**：首次启动交互遮罩时同步加载完整系统 CJK 字体会带来 ~250–280 ms 启动开销与 ~300 MB 瞬时内存，M1 改为系统字体子集/按需加载。
2. **交互模块待拆解**：`src/ui/overlay.rs` 当前仍为单体实现且整屏重绘，M1 拆分为纯状态机 + 脏区重绘缓存并补充交互状态机单测。
3. **坐标系待统一**：`list_windows`（macOS 逻辑点）与 `capture_region`（显示器物理像素）尚未完全统一为跨屏逻辑坐标，M1 将统一协议坐标语义。
4. **非 macOS 实机验收待补**：Windows 10/11、Windows 7 SP1（32/64 位）与 Linux X11 已配置 GitHub Actions 构建与 PE 导入审计，但仍需物理机 / VM 交互实测。

---

## 从源码构建

```bash
# macOS / Linux / Windows 10+
cargo test --all-targets
cargo build --release

# Windows 7 SP1 兼容构建（须在 Windows 主机 + MSVC 下执行，需预先准备并校验 VC_LTL / YY_THUNKS 目录，或在 PATH 中具备 curl 与 7z）
# 64 位：
cargo build --release --target x86_64-pc-windows-msvc --features win7

# 32 位 x86（自动附加 /LARGEADDRESSAWARE）：
cargo build --release --target i686-pc-windows-msvc --features win7

# 图标资产打包（从 assets/foldcap-icon-dark.jpg 生成透明 PNG / .icns / .ico）
cargo run --example pack_icons
```

> **第三方许可提示**：源码仓采用 Apache-2.0；若启用 `--features win7` 分发 Windows 7 预编译产物，最终二进制会静态链接 [VC-LTL5](https://github.com/Chuyu-Team/VC-LTL5)（EPL-2.0）与 [YY-Thunks](https://github.com/Chuyu-Team/YY-Thunks)（MIT），分发二进制时请随附第三方许可声明。

> **macOS 权限说明**：
> - **录屏与系统录音**（必需）：系统设置 → 隐私与安全性 → 录屏与系统录音 → 允许终端或宿主应用后重启。
> - **辅助功能**（可选，推荐）：开启后启用 `AXUIElement` 控件级智能吸边；未开启时平滑降级为整窗吸边。

---

## 演进路线图

- [x] **M0 (`v0.1.0-alpha.1`)** · macOS 核心原型闭环（抓屏、交互遮罩、矢量/IME 标注、圆角美化、悬浮钉图）、Sidecar v1 协议与退出码、MCP 安全收敛、Windows 7 x64/x86 兼容构建线与 CI PE 导入审计
- [ ] **M1 (`v0.1.0`)** · 拆分 `overlay.rs` 纯状态机与脏区重绘、消除首帧字体 250ms/300MB 开销、异步 AX 控件查询、统一跨屏坐标系、Windows 10/11 & Win7 32/64 位真机交互验收与图标/清单嵌入（解决 GUI 拉起闪黑窗）
- [ ] **M2 (`v0.2.0`)** · Windows `IUIAutomation` 控件吸边、用户配置文件、标注二次编辑与重做、Linux X11 实机验收、MCP 接入官方 Rust SDK
- [ ] **M3 (`v0.3.0`)** · 全局快捷键后台常驻模式（单实例 + IPC）与滚动长截图
- [ ] **M4 (`v0.4.0`)** · 可选系统 OCR / 离线 OCR 插件与轻量化录屏 / GIF 导出

---

<div align="center">

Crafted by **Foldpoint** · Licensed under **[Apache-2.0](LICENSE)**  
<sub>Brand icons and banner in `assets/` were created for Foldpoint with AI-assisted visual design and retain their original provenance metadata.</sub>

</div>
