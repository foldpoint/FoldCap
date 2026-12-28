<div align="center">

<img src="https://cdn.jsdelivr.net/gh/foldpoint/FoldCap@dbe0dd894fd00ad645c32ff4f455154c7d961d84/assets/readme-banner.jpg" alt="FoldCap — Native Cross-Platform Screenshot Engine by Foldpoint" width="100%" />

<br />

# FoldCap

**面向个人、桌面应用 Sidecar 与 AI Agent 的跨平台原生轻量截图引擎**  
零 WebView · 零 Qt · 纯 Rust 单二进制 · 窗口与控件吸边 · 矢量与中文 IME 标注 · 圆角阴影美化 · 悬浮钉图 · 内置 MCP Server

<p>
  <img alt="Version" src="https://img.shields.io/badge/version-0.1.0--alpha.4-df4b2a?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-1f232b?style=flat-square" />
  <img alt="Language" src="https://img.shields.io/badge/built%20with-Rust-df4b2a?style=flat-square" />
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%2012.3%2B%20%7C%20Win7--11%20(x64%2Fx86)%20%7C%20Linux-1f232b?style=flat-square" />
  <img alt="MCP" src="https://img.shields.io/badge/AI-MCP%20Ready-2d333b?style=flat-square" />
</p>

<p>
  <a href="README.md">English</a> | <strong>简体中文</strong>
</p>

<sub><strong>Foldpoint</strong> 出品（`foldpoint/FoldCap`） · 早期预览版（`v0.1.0-alpha.4`）</sub>

</div>

---

## 为什么做 FoldCap？

桌面端截图在个人工具、桌面客户端集成与 AI 智能体场景下长期存在三个痛点：

1. **体验优秀的原生工具大多闭源且锁死单平台**：不少手感出色的桌面截图工具仅支持单一系统，无法跨平台统一体验，也不能作为子进程被其他桌面应用嵌入。
2. **宽松协议、轻体量的可嵌入开源引擎稀缺**：Flameshot、Snow Shot 等成熟开源工具大多采用 GPLv3 或依赖较重的 Qt / WebView 运行时，不便于需要 Apache-2.0 宽松许可与清晰进程契约的桌面应用集成。
3. **跨端自研与 AI 视觉接入成本高**：同时维护 macOS Retina、Windows 7–11（含 32 位 `x86`）与 Linux 多屏 DPI 兼容，再为 AI Agent 补齐安全可控的无头抓屏和人机协同框选，往往导致重复造轮子。

**FoldCap** 将**原生交互截图**、**版本化 Sidecar CLI 协议**与 **AI Agent MCP Server** 收敛进同一个纯 Rust 单二进制中：

| 维度 | 闭源原生截图工具 | 开源桌面截图工具（Flameshot / Snow Shot） | WebView 自研覆盖窗 | **FoldCap (`v0.1.0-alpha.4`)** |
|---|---|---|---|---|
| **开源协议** | 闭源付费 | 多为 **GPLv3** | 内部私有 | **Apache-2.0（宽松许可 + 专利授权）** |
| **目标平台** | 多为单平台 | Flameshot: Win/Mac/Linux；Snow Shot: Win/macOS 15+ | 各端割裂维护 | **macOS 12.3+、Windows 7–11（x64/x86）、Linux** |
| **运行依赖** | 原生 App | Qt / WebView 运行时 | 依赖浏览器内核 | **单二进制（macOS arm64 仅 3.0 MB，0 第三方动态库）** |
| **宿主 Sidecar 契约** | 多无统一协议 | 有限 CLI | 需自行封装 | **版本化 JSON（`schema_version: 1`）+ 明确退出码（`0/1/2/10/11`）** |
| **AI MCP 支持** | 少见 | Snow Shot 已支持 MCP | 无 | **内置 stdio MCP Server（默认禁写盘，支持 `--interactive-only` 隐私模式）** |

---

## 平台支持

当前版本为 `v0.1.0-alpha.4`，各平台支持状态与边界如下：

| 平台 | 状态 | 架构 | 说明 |
|---|---|---|---|
| **macOS 12.3+** | **主力（Alpha）** | Apple Silicon / Intel | 当前抓屏走 CoreGraphics（`CGWindowListCreateImage`），并链接 `ScreenCaptureKit`（决定运行下限为 12.3+；替换已弃用抓屏 API 排入 `v0.1.0`）。支持整窗吸边、`AXUIElement` 控件吸边、矢量与中文 IME 标注、圆角美化、悬浮钉图。需授予「录屏与系统录音」权限（必需）与「辅助功能」权限（可选）。 |
| **Windows 10 / 11** | **预览** | `x86_64` / `i686` | 原生 Win32 GDI 抓屏与 `softbuffer` 渲染，已纳入 CI 编译与单测，实体机交互验收进行中。当前支持整窗吸边，`IUIAutomation` 控件级吸边计划在 `v0.2.0` 补齐。 |
| **Windows 7 SP1** | **兼容构建线** | **64 位 `x86_64` & 32 位 `i686`** | 启用 `--features win7`（基于 `thunk-rs` 链接 VC-LTL5 + YY-Thunks，32 位自动启用 `/LARGEADDRESSAWARE`）；CI 对垫片压缩包执行 SHA-256 校验，并通过 `dumpbin /imports` 审计静态导入表，阻断 Win8/10 专用与 WinRT 符号；内置 Win7 中文字体回退（`msyh.ttf`、`simhei.ttf`）。Win7 虚拟机交互验收排入 `v0.1.0`。 |
| **Linux (X11)** | **实验性** | `x86_64` | 已纳入 CI 编译与单测，待桌面环境实机验收。X11 进程退出后保留剪贴板内容依赖桌面环境的剪贴板管理器。 |
| **Linux (Wayland)** | **仅无头抓屏** | `x86_64` | 通过 PipeWire / Portal 抓屏。`winit` 在 Wayland 下无法自由定位或置顶全局遮罩窗，基于 `wlr-layer-shell` 的原生交互遮罩暂未实现。 |

---

## 桌面应用（macOS & Windows）

### macOS 应用

FoldCap.app 常驻菜单栏，在任何应用中按 `⌥A` 即可截图。快捷键、保存文件夹、图片格式、默认美化和登录时启动都可在设置窗口中修改。

```bash
brew install --cask fanbuz/tap/foldcap
```

也可以从 [Releases](https://github.com/foldpoint/FoldCap/releases) 下载 dmg（目前仅 Apple 芯片），或自行构建：`./scripts/package-macos.sh`。通过 Homebrew 安装后，终端里可以直接使用 `foldcap` 命令。

> **首次打开**：应用使用 ad-hoc 临时签名，未经 Apple 公证，首次打开会被系统拦截，请先尝试打开一次，再到「系统设置 → 隐私与安全性」点「仍要打开」。如果提示「已损坏」，确认来源可信后执行 `xattr -rd com.apple.quarantine /Applications/FoldCap.app`。
>
> **更新后重新授权**：临时签名随每次构建变化，更新后系统可能不再认可之前的录屏授权，需在系统设置中把 FoldCap 的开关关闭再打开。

### Windows 应用（Win7 SP1 – Win11）

从 [Releases](https://github.com/foldpoint/FoldCap/releases) 下载便携压缩包 `FoldCap-*-windows-x64.zip`（64 位）或 `FoldCap-*-windows-x86.zip`（32 位），或自行构建：`pwsh -File ./scripts/package-windows.ps1`。

- 解压后双击根目录的 `FoldCap.exe` 即可静默常驻系统托盘（无控制台黑框），默认按 `Alt+A` 或单击托盘图标截图，右键托盘图标可打开原生设置窗口（快捷键、自动保存目录、图片格式、默认美化、登录时启动）。
- 如需在 cmd / PowerShell 中使用 CLI、Sidecar 或 MCP Server，将解压目录下的 `bin` 加入 `PATH`，即可直接运行 `foldcap`（由轻量控制台代理 `bin\foldcap.exe` 同步透传输出与退出码）。

> **首次运行**：安装包尚未进行 Authenticode 商业代码签名，首次运行可能弹出 SmartScreen 提示，请先核对发布页提供的 SHA-256，再点击「更多信息 → 仍要运行」。

---

## 一套引擎，三种用法

### 1. 原生交互截图与悬浮钉图

```bash
# 启动全屏原生交互遮罩
foldcap gui

# 将本地图片以无边框悬浮置顶窗口钉在桌面上
foldcap pin --file ./screenshot.png

# 支持副屏（位于主屏左侧或上方）的负坐标定位
foldcap pin --file ./screenshot.png --x=-1200 --y=120
```

| 快捷键 | 功能说明 |
|---|---|
| **悬停 + 单击 / 拖拽** | 实时高亮目标控件或窗口；单击锁定选区，拖拽自由框选 |
| **`Tab`**（选区前） | 在 **控件级吸边（macOS AXUIElement）** 与 **整窗吸边** 之间切换 |
| **`C`**（选区前） | 放大镜拾色，复制光标所在屏幕像素的 `#RRGGBB` 色值并退出 |
| **`1` ~ `6` / `T` (`7`)** | 矩形 / 椭圆 / 箭头 / 画笔 / 马赛克 / 自动递增步骤序号 `①②③` / **多行文字（仅编辑态开启 IME，支持 `Cmd/Ctrl+V` 粘贴）** |
| **`V`** | 选择与移动：拖标注可移动，拖空白处移动选区 |
| **拖边框 / 控制点** | 任何工具下都能移动或缩放选区，已有标注留在原来的画面内容上 |
| **`R` / `[` `]`** | 切换颜色 / 调整粗细与大小；有选中的标注时直接改它，否则作用于下一笔 |
| **双击文字 / `Delete`** | 重新编辑文字 / 删除选中的标注 |
| **`P` / `Shift+P`** | 开关 **圆角渐变阴影美化** / 切换 `Ocean · Sunset · Aurora · Slate` 主题 |
| **`F`** | 确认并将截图原位**悬浮钉图（Pin）**，分离的子进程不阻塞主程序与宿主管道 |
| **`Z` / `Ctrl/Cmd+Z` / 右键** | 撤销上一步，包括新增、修改、移动和删除标注（无可撤销时右键重选或取消） |
| **`Ctrl/Cmd+Shift+Z` / `Ctrl/Cmd+Y`** | 重做上一次撤销的标注操作 |
| **`Enter` / 双击选区** | 确认输出（退出码 `0`） |
| **`Esc`** | 标注时先返回移动选区，再按一次取消（退出码 `10`） |

---

### 2. 桌面应用 Sidecar 协议集成

无论宿主是 **Go（mygo / Wails）**、**Electron**、**Tauri** 还是 **Qt**，全平台只需对接同一套 CLI + JSON + 退出码契约：

```bash
# 交互截图并落盘
foldcap gui --json --output /tmp/capture.png

# 松开鼠标即完成，跳过标注
foldcap gui --instant --json --output /tmp/capture.png

# 或直接返回 Base64，不落地临时文件
foldcap gui --json --base64

# 查询当前平台能力、坐标系、退出码约定与权限状态
foldcap info
```

使用 `foldcap gui --instant` 时，拖动框选或单击高亮目标，松开左键即确认。单击沿用现有吸附顺序，优先命中可用的控件，其次是窗口。省略该参数时，选区仍会保留以便标注。

- 两轴位移都不超过 4 个遮罩像素时按单击处理。单击未命中目标，或拖动结束时宽、高任一不足 2 像素，都会留在遮罩中等待重选。越过拖动阈值后，即使选区过小也不会改截整窗。
- `Esc` 取消（退出码 `10`），尚无选区时按 `C` 仍返回 `color_copied`（退出码 `0`）。这两种操作都不导出图片或钉图。
- 文件、剪贴板、Base64、JSON 和退出码都沿用原有确认流程。`--beautify` 按所选主题美化，`--pin` 额外钉住原尺寸结果。两者同时启用时钉住美化后的图片，`--max-width` 只缩小导出图。

#### 退出码约定（`schema_version: 1`）

| 退出码 | 含义 | 说明 |
|---|---|---|
| `0` | 成功 | 截图完成，或取色结果已返回 |
| `1` | 运行时错误 | 编码失败、IO 失败、未找到目标窗口等 |
| `2` | CLI 参数错误 | 参数拼写错误、格式或范围非法（与用户取消彻底解耦） |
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
  "process_start_to_overlay_ms": 315,
  "timings_ms": { "grab_ms": 42, "windows_ms": 2, "process_ms": 0, "encode_ms": 11, "total_ms": 1840 }
}
```

`gui --json` 截图成功时返回两项整数毫秒耗时，终点都是任一显示器上的遮罩首帧首次提交成功，不计入后续框选和标注时间。

- `overlay_ready_ms` 仍从进入交互截图流程、冻结屏幕之前开始计时。
- `process_start_to_overlay_ms` 从操作系统创建显示遮罩的进程时开始计时。Windows 计入主程序的启动时间，命令行代理的启动时间不计入。macOS 通过 `proc_pidinfo` 获取创建时间，Windows 使用 `GetProcessTimes`，Linux 使用 `/proc/self/stat` 的第 22 项和 `CLOCK_BOOTTIME`。精度取决于系统时钟，Linux 的创建时间精度受内核报告的时钟节拍限制。

其他平台、系统时间不可用或终点早于创建时间时，新字段返回 `null`。`schema_version` 保持为 1，取消、取色和错误响应保持原样。

启用 `--json` 时，错误同样返回结构化 JSON：

```json
{
  "schema_version": 1,
  "status": "error",
  "error_code": "permission_denied",
  "error": "缺少系统录屏权限..."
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
// exit 10 => 用户取消；exit 11 => 缺少权限；exit 2 => 参数错误；exit 0 => 成功
```

</details>

---

### 3. AI Agent 内置 MCP Server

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

- **默认禁止写盘**：未传 `--allow-write-dir <DIR>` 时拒绝所有 `save_path` 写入；授权后仅允许在该根目录下直接创建单一非符号链接新文件（Unix 通过 `openat + O_NOFOLLOW + O_EXCL` 消除路径穿越、覆盖与目录竞态）。
- **隐私模式（`--interactive-only`）**：仅暴露并放行 `capture_interactive`，彻底隐藏并拦截无头抓屏以及显示器/窗口枚举工具。
- **剪贴板与临时文件隔离**：`capture_interactive` 默认传 `--no-clipboard`，并发排空子进程管道防止阻塞，中间文件采用 `0o600` 私有权限与 RAII 自动清理，不向 AI 返回失效路径，超时自动终止并回收子进程。
- **严格协议校验**：支持 JSON-RPC 2.0 单条与 Batch 请求、按字节限长（2 MiB）防超长行与 UTF-8 截断崩溃、MCP 协议版本白名单（`2025-03-26`、`2024-11-05`）、未知字段拒绝（`deny_unknown_fields`）及 12 MiB 编码前单图上限（Base64 后约 16 MiB）。

| MCP Tool | 用途 | 备注 |
|---|---|---|
| `list_monitors` | 列出显示器分辨率、DPI、坐标系与权限状态 | `--interactive-only` 下隐藏并拒绝 |
| `list_windows` | 列出可见窗口 ID、应用名、标题与矩形 | macOS 为 `logical_points`，Windows 为 `physical_pixels`；`--interactive-only` 下隐藏并拒绝 |
| `capture_screen` | 无头抓取全屏或指定显示器 | 默认 `max_width=1600` + JPEG 压缩；`--interactive-only` 下隐藏并拒绝 |
| `capture_window` | 按 `window_id` / `app_name` / `title_contains` 抓窗 | 至少提供一项非空定位条件；`--interactive-only` 下隐藏并拒绝 |
| `capture_region` | 按目标显示器**物理像素** `(x, y, width, height)` 裁剪 | 完全越界报错，部分越界返回实际交集；`--interactive-only` 下隐藏并拒绝 |
| `capture_interactive` | **人机协同截屏**：弹起遮罩由人类框选标注后回传 | 支持 `hint` 与 `timeout_secs`（默认 `120s`，范围 `5~300s`） |

---

## 架构与实测数据

```text
+------------------------------------------------------------------------+
| FoldCap 单二进制入口（Apache-2.0 · Rust 2024 · MSRV 1.89）               |
+-------------------------+-------------------------+--------------------+
| 交互式原生覆盖窗 / 钉图  | 宿主 Sidecar 协议        | AI MCP Server      |
| winit + softbuffer      | schema_version: 1       | JSON-RPC 2.0 stdio |
| tiny-skia + ab_glyph    | 退出码 0/1/2/10/11      | 6 Tools + 安全边界  |
+-------------------------+-------------------------+--------------------+
| 平台与核心层                                                            |
| · 抓屏引擎：xcap 0.11（macOS CG / Win32 GDI / Linux X11·PipeWire）        |
| · macOS：O(N) CGWindowList + AXUIElement（80ms 超时）+ NSWindow 1000    |
| · Windows：动态 Per-Monitor DPI + Win7 YY-Thunks（x64 & 32-bit x86）    |
| · 图像与矢量：tiny-skia 标注、单次圆角阴影美化、快速 PNG/JPEG/WebP 编码   |
+------------------------------------------------------------------------+
```

### 实测指标（macOS arm64 · Apple Silicon · 3024×1964 Retina · Release LTO）

| 指标 | 实测值 | 测试方式与说明 |
|---|---|---|
| macOS arm64 Release 体积 | **3.0 MB** | `ls -lh target/release/foldcap`（`strip=true`、`lto=true`、`opt-level="z"`，绘制相关代码为 `3`） |
| macOS 动态库依赖 | **0 第三方 dylib** | `otool -L` 仅依赖系统框架（Linux 需系统 X11/PipeWire 库） |
| 3K Retina 无头抓取 + PNG | **~99 ms** | `foldcap capture --json`（`grab ~77 ms` + `encode ~22 ms`） |
| 拖拽时的遮罩单帧耗时（3024×1964） | 移动或拉伸选区 **~2 ms**，已有 10 个标注时绘制 **~5–6 ms** | Apple M4 Pro 上的合成画面实测，含绘制与提交；120 Hz 的预算为 8.3 ms |
| MCP `capture_screen`（1280px JPEG） | **~109 ms** | `grab ~42 ms` + 缩放 JPEG 编码（约 29 KB） |
| 窗口列表枚举（`windows`） | **~35 ms** | 冷进程端到端（`CGWindowListCopyWindowInfo`） |
| 遮罩中文提示（16 px） | **加载 0.034 ms，首绘 0.218 ms** | 首绘时进程峰值 RSS **10.39 MiB**。原实现加载 262.32 ms，首绘 0.139 ms，峰值 313.06 MiB |

运行 `cargo run --release --example text_bench -- sample.png`，无需录屏权限。以上为 macOS arm64 上 5 个新进程的中位数，使用 `Hiragino Sans GB.ttc`，未清理系统文件缓存。空串测量触发加载，随后绘制一行中文提示。RSS 在加载前、加载后、首绘后分别为 9.33、9.56、10.39 MiB。示例只在 macOS 采集 RSS，首绘后才生成对比图。

### 已知限制（`v0.1.0-alpha.4`）

1. **字体与内存**：首次使用时只读映射系统字体，32 位进程仍需预留与文件等大的连续虚拟地址空间。首次绘制每个字号的字形时同步光栅化，最多缓存 1,024 个字形、2 MiB 覆盖率数据。Windows（含 Win7 x86/x64）和 Linux 的耗时与内存尚未实测。
2. **交互模块重绘开销**：`src/ui/overlay.rs` 当前仍为单体实现且整屏重绘，`v0.1.0` 将拆出纯状态机、补充脏区重绘缓存与交互回归单测。
3. **跨屏坐标系未统一**：`list_windows`（macOS 逻辑点）与 `capture_region`（目标显示器物理像素）尚未完全统一，将在 `v0.1.0` 统一协议坐标语义。
4. **实机交互验收范围**：Windows 10/11、Windows 7 SP1（32/64 位）与 Linux X11 已覆盖 CI 编译、单测与 PE 静态导入审计，实体机 / 虚拟机交互验收排入 `v0.1.0`。

---

## 从源码构建

```bash
# macOS / Linux / Windows 10+（MSRV 1.89）
cargo test --all-targets
cargo build --release

# Windows 7 SP1 兼容构建（须在 Windows 主机 + MSVC 下执行；
# 可通过预先校验的 VC_LTL / YY_THUNKS 环境变量指定目录，或在 PATH 中准备 curl 与 7z）
# 64 位：
cargo build --release --target x86_64-pc-windows-msvc --features win7

# 32 位 x86（自动启用 /LARGEADDRESSAWARE）：
cargo build --release --target i686-pc-windows-msvc --features win7

# 打包 Windows 便携压缩包（自动执行 PE 静态导入审计、路径脱敏检查并生成 .zip 与 .sha256）：
pwsh -File ./scripts/package-windows.ps1 -Target x86_64-pc-windows-msvc -Arch x64
pwsh -File ./scripts/package-windows.ps1 -Target i686-pc-windows-msvc -Arch x86

# 图标资产打包（从 assets/foldcap-icon-dark.jpg 生成透明 PNG / .icns / .ico）
cargo run --example pack_icons
```

[第三方声明](THIRD_PARTY_NOTICES)列出了各平台完整声明的生成方式和包内位置。启用 `--features win7` 的 Windows 包静态链接 [VC-LTL5](https://github.com/Chuyu-Team/VC-LTL5)（EPL-2.0）与 [YY-Thunks](https://github.com/Chuyu-Team/YY-Thunks)（MIT）。

> **macOS 权限说明**：
> - **录屏与系统录音**（必需）：系统设置 → 隐私与安全性 → 录屏与系统录音 → 允许终端或宿主应用后重启。
> - **辅助功能**（可选）：开启后启用 `AXUIElement` 控件级智能吸边；未开启时平滑降级为整窗吸边。

---

## 路线图

- [x] **`v0.1.0-alpha.1`** · macOS 核心原型闭环（抓屏、交互遮罩、矢量与中文 IME 标注、圆角美化、悬浮钉图）、版本化 Sidecar 协议与退出码、安全加固 MCP Server、Windows 7 `x64`/`i686` 兼容构建线与 CI PE 静态导入审计
- [x] **`v0.1.0-alpha.3`** · Windows 托盘应用、图标与清单嵌入、命令行代理和 x64 / x86 便携包
- [x] **`v0.1.0-alpha.4`** · 精简 Windows 遮罩启动、兼容 Win7 关闭桌面合成时的吸边、重做与 `gui --instant`
- [ ] **`v0.1.0`** · 拆分 `overlay.rs` 纯状态机与脏区重绘、异步 AX 控件查询、统一跨屏坐标系、Windows 10/11 & Win7 32/64 位实机/VM 交互验收
- [ ] **`v0.2.0`** · Windows `IUIAutomation` 控件吸边、用户配置文件、Linux X11 实机验收、MCP 接入官方 Rust SDK
- [ ] **`v0.3.0`** · Windows 安装包、滚动长截图
- [ ] **`v0.4.0`** · 可选系统 OCR / 离线 OCR 与轻量化录屏 / GIF 导出

---

<div align="center">

Crafted by **Foldpoint** · Licensed under **[Apache-2.0](LICENSE)**  
<sub>Brand icons and banner in `assets/` were created for Foldpoint with AI-assisted visual design and retain their original provenance metadata.</sub>

</div>
