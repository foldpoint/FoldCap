<div align="center">

<img src="https://cdn.jsdelivr.net/gh/foldpoint/FoldCap@dbe0dd894fd00ad645c32ff4f455154c7d961d84/assets/readme-banner.jpg" alt="FoldCap — Native Cross-Platform Screenshot Engine by Foldpoint" width="100%" />

<br />

# FoldCap

**A lightweight, native cross-platform screenshot engine for humans, desktop apps, and AI agents.**  
Zero WebView · Zero Qt · Single Rust binary · Smart window & UI snapping · Vector & IME text annotations · Beautify · Floating Pin · Built-in MCP Server

<p>
  <img alt="Version" src="https://img.shields.io/badge/version-0.1.0--alpha.4-df4b2a?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-1f232b?style=flat-square" />
  <img alt="Language" src="https://img.shields.io/badge/built%20with-Rust-df4b2a?style=flat-square" />
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%2012.3%2B%20%7C%20Win7--11%20(x64%2Fx86)%20%7C%20Linux-1f232b?style=flat-square" />
  <img alt="MCP" src="https://img.shields.io/badge/AI-MCP%20Ready-2d333b?style=flat-square" />
</p>

<p>
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
</p>

<sub>Built by <strong>Foldpoint</strong> (`foldpoint/FoldCap`) · Early Preview (`v0.1.0-alpha.4`)</sub>

</div>

---

## Why FoldCap?

Desktop screenshot tooling is fragmented across personal utilities, embedded desktop apps, and AI workflows:

1. **Polished native tools are usually closed-source or single-platform**: Most fast, native screenshot tools are locked to one OS and cannot be embedded as a sidecar by other desktop software.
2. **Permissive, low-footprint embedding is hard to find**: Many mature open-source tools ship under GPLv3 or depend on heavy Qt / WebView runtimes, making them awkward to bundle inside Apache/MIT or commercial desktop clients.
3. **WebView overlays struggle across heterogeneous displays and AI pipelines**: Maintaining separate screenshot stacks across macOS Retina, Windows 7–11 (including 32-bit `x86`), and Linux—while also exposing safe headless and human-in-the-loop capture to AI agents—creates unnecessary duplication.

**FoldCap** unifies **interactive desktop capture**, a **versioned Sidecar CLI protocol**, and a **built-in stdio MCP server** inside one pure-Rust binary:

| Dimension | Closed-Source Native Tools | Open-Source GUI Tools (Flameshot / Snow Shot) | Custom WebView Overlays | **FoldCap (`v0.1.0-alpha.4`)** |
|---|---|---|---|---|
| **License** | Proprietary | Mostly **GPLv3** | Internal | **Apache-2.0 (permissive + patent grant)** |
| **Target Platforms** | Usually single-OS | Flameshot: Win/Mac/Linux; Snow Shot: Win/macOS 15+ | Per-OS glue code | **macOS 12.3+, Windows 7–11 (x64 & x86), Linux** |
| **Runtime Footprint** | Native app | Qt / WebView runtime | Embedded browser | **Single native binary (3.0 MB on macOS arm64, 0 third-party dylibs)** |
| **Sidecar Contract** | Rarely standardized | Limited CLI | Custom per app | **Versioned JSON (`schema_version: 1`) + explicit exit codes (`0/1/2/10/11`)** |
| **AI MCP Integration** | Rare | Snow Shot supports MCP | None | **Built-in stdio MCP server (no disk writes by default, `--interactive-only` privacy mode)** |

---

## Platform Support

FoldCap is currently at `v0.1.0-alpha.4`. Current platform maturity and boundaries:

| Platform | Status | Architectures | Notes |
|---|---|---|---|
| **macOS 12.3+** | **Primary (Alpha)** | Apple Silicon / Intel | Captures via CoreGraphics (`CGWindowListCreateImage`) and links `ScreenCaptureKit` (setting the 12.3+ runtime floor; replacing deprecated capture APIs is scheduled for `v0.1.0`). Supports window snapping, `AXUIElement` control snapping, vector & IME text annotations, beautify, and floating Pin windows. Requires **Screen Recording** permission; **Accessibility** permission is optional for control-level snapping. |
| **Windows 10 / 11** | **Preview** | `x86_64` / `i686` | Native Win32 GDI capture and `softbuffer` rendering, built and tested in CI; interactive hardware QA is underway. Window snapping is included; `IUIAutomation` control-level snapping is planned for `v0.2.0`. |
| **Windows 7 SP1** | **Compat Build** | **`x86_64` & 32-bit `i686`** | Enable `--features win7` (`thunk-rs` with VC-LTL5 + YY-Thunks; `/LARGEADDRESSAWARE` automatically enabled on `i686`). CI verifies SHA-256 checksums for thunk archives and runs `dumpbin /imports` PE static-import audits blocking Win8/10-only and WinRT symbols. Includes Win7 CJK font fallbacks (`msyh.ttf`, `simhei.ttf`). Clean Win7 VM interactive QA is scheduled for `v0.1.0`. |
| **Linux (X11)** | **Experimental** | `x86_64` | Built and tested in CI; interactive desktop QA pending. Clipboard persistence after process exit relies on a desktop clipboard manager. |
| **Linux (Wayland)** | **Headless Only** | `x86_64` | Headless capture via PipeWire/Portal. `winit` cannot position or pin global overlay windows on Wayland; native `wlr-layer-shell` overlay support is not yet implemented. |

---

## Desktop Apps (macOS & Windows)

### macOS App

FoldCap.app lives in the menu bar. Press `⌥A` in any app to capture. The hotkey, save folder, image format, default beautify style and launch at login can be changed in the settings window. 

```bash
brew install --cask fanbuz/tap/foldcap
```

You can also download the dmg from [Releases](https://github.com/foldpoint/FoldCap/releases) (Apple silicon only for now) or build it with `./scripts/package-macos.sh`. Installing with Homebrew also puts the `foldcap` command on your `PATH`.

> **First launch**: the app is ad-hoc signed and not notarized by Apple, so macOS blocks it the first time. Try to open it once, then choose **Open Anyway** in **System Settings → Privacy & Security**. If macOS says the app is damaged and you trust the source, run `xattr -rd com.apple.quarantine /Applications/FoldCap.app`.
>
> **After an update**: an ad-hoc signature changes with every build, so macOS may stop honoring the earlier Screen Recording grant. Turn FoldCap off and on again in System Settings.

### Windows App (Windows 7 SP1 – Windows 11)

Download the portable archive `FoldCap-*-windows-x64.zip` (64-bit) or `FoldCap-*-windows-x86.zip` (32-bit) from [Releases](https://github.com/foldpoint/FoldCap/releases), or build it locally with `pwsh -File ./scripts/package-windows.ps1`.

- Extract the zip and double-click `FoldCap.exe` to run quietly in the system tray (no console window flash). Press `Alt+A` or click the tray icon to capture, and right-click the tray icon to open the native settings window (hotkey, save folder, image format, default beautify style, launch at login).
- To use the CLI, Sidecar, or MCP server from cmd / PowerShell, add the extracted `bin` directory to your `PATH` and run `foldcap` (`bin\foldcap.exe` is a lightweight console proxy that synchronously forwards stdio and exit codes).

> **First launch**: binaries are not Authenticode-signed yet, so Windows SmartScreen may warn on the first run. Verify the published SHA-256 first, then choose **More info → Run anyway**.

---

## One Engine, Three Workflows

### 1. Interactive Screenshot Overlay & Floating Pin

```bash
# Launch native fullscreen screenshot overlay
foldcap gui

# Pin any local image as an always-on-top borderless floating window
foldcap pin --file ./screenshot.png

# Negative coordinates are supported for secondary monitors placed left/above the primary display
foldcap pin --file ./screenshot.png --x=-1200 --y=120
```

| Shortcut | Action |
|---|---|
| **Hover + Click / Drag** | Live window or control highlight; click to snap or drag to select freely |
| **`Tab`** (before selection) | Toggle between **control-level snap (macOS AXUIElement)** and **window-level snap** |
| **`C`** (before selection) | Pixel magnifier color picker — copies `#RRGGBB` under the cursor and exits |
| **`1` – `6` / `T` (`7`)** | Rectangle / Ellipse / Arrow / Freehand brush / Mosaic / Auto-incrementing step badge `①②③` / **Multiline text (IME enabled only while editing, `Cmd/Ctrl+V` paste)** |
| **`V`** | Select & move: drag an annotation to move it, or an empty area to move the selection |
| **Drag border / handles** | Move or resize the selection with any tool active; annotations stay on the content they mark |
| **`R` / `[` `]`** | Cycle color / adjust size of the selected annotation, or of the next one if none is selected |
| **Double-click text / `Delete`** | Edit text again / delete the selected annotation |
| **`P` / `Shift+P`** | Toggle **rounded gradient & multi-layer shadow beautify** / cycle `Ocean · Sunset · Aurora · Slate` presets |
| **`F`** | Confirm and **Pin** the capture in place as a detached floating window (non-blocking for host pipes) |
| **`Z` / `Ctrl/Cmd+Z` / Right-click** | Undo the last add, edit, move or delete (right-click with nothing to undo resets the selection or cancels) |
| **`Ctrl/Cmd+Shift+Z` / `Ctrl/Cmd+Y`** | Redo the last undone annotation edit |
| **`Enter` / Double-click selection** | Confirm & output (`exit 0`) |
| **`Esc`** | While annotating, return to moving the selection; press again to cancel (`exit 10`) |

---

### 2. Desktop App Sidecar Protocol

Integrate FoldCap into **Go (mygo / Wails)**, **Electron**, **Tauri**, or **Qt** apps via one cross-platform CLI + JSON contract:

```bash
# Interactive capture writing to a file
foldcap gui --json --output /tmp/capture.png

# Confirm on release, skipping annotation
foldcap gui --instant --json --output /tmp/capture.png

# Or return Base64 inline without writing to disk
foldcap gui --json --base64

# Inspect runtime capabilities, coordinate space, exit codes, and permissions
foldcap info
```

With `foldcap gui --instant`, release the left mouse button to confirm a drag or click a highlighted target to capture it. A click uses the existing snap target (control first when available, then window). Without the flag, the selection stays open for annotation.

- Movement of at most 4 overlay pixels on both axes counts as a click. A click without a target or a drag ending below 2 pixels in either dimension lets you try again. A tiny drag never falls back to the window after crossing the drag threshold.
- `Esc` cancels (exit `10`). Before a selection, `C` still returns `color_copied` (exit `0`). Neither action exports or pins an image.
- The usual confirmation path handles the file, clipboard, Base64, JSON and exit codes. `--beautify` applies the chosen preset. `--pin` also pins the full-size result, including any beautification, even if `--max-width` reduces the export.

#### Exit Codes (`schema_version: 1`)

| Exit Code | Meaning | Notes |
|---|---|---|
| `0` | Success | Image captured or color value copied |
| `1` | Runtime error | Encoding failure, I/O error, window not found, etc. |
| `2` | Invalid arguments | Invalid CLI flag, format, or parameter range (distinct from user cancel) |
| `10` | User cancelled | User pressed `Esc` or right-clicked to cancel |
| `11` | Permission denied | Missing OS permission (e.g., macOS Screen Recording) |

#### Structured JSON Output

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

Successful `gui --json` captures report two durations in whole milliseconds. Both stop at the first successful overlay frame submission on any monitor. They exclude time spent selecting or annotating.

- `overlay_ready_ms` still starts when interactive capture begins, before the screens are frozen.
- `process_start_to_overlay_ms` starts at the OS creation time of the process displaying the overlay. On Windows this is the main executable, excluding the console proxy. The source is `proc_pidinfo` on macOS, `GetProcessTimes` on Windows, or field 22 of `/proc/self/stat` with `CLOCK_BOOTTIME` on Linux. Precision depends on the system clock and, on Linux, the kernel's reported clock ticks.

The new field is `null` on other platforms, when the OS time is unavailable or when the end time precedes creation. The schema stays at version 1. Cancellation, color picking and error responses are unchanged.

Structured error response when `--json` is enabled:

```json
{
  "schema_version": 1,
  "status": "error",
  "error_code": "permission_denied",
  "error": "..."
}
```

<details>
<summary><strong>Node / Electron & Go Sidecar Examples</strong></summary>

```ts
// Electron / Node.js Sidecar invocation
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
// Go (mygo / Wails) Sidecar invocation
cmd := exec.CommandContext(ctx, foldcapBin, "gui", "--json", "--output", outPath)
out, err := cmd.Output()
// exit 10 => cancelled; exit 11 => permission_denied; exit 2 => invalid_args; exit 0 => ok
```

</details>

---

### 3. Built-in AI Agent MCP Server

Mount the exact same binary over stdio in Claude Desktop, Cursor, T3 Code, or custom agent runtimes:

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

#### Security & Privacy Controls

- **Disk writes disabled by default**: `save_path` is rejected unless `--allow-write-dir <DIR>` is passed at startup. When enabled, writes are restricted to a single new non-symlink filename directly inside that directory (enforced on Unix via `openat` with `O_NOFOLLOW | O_EXCL` to eliminate symlink escape and directory TOCTOU races).
- **Privacy mode (`--interactive-only`)**: Exposes and permits **only** `capture_interactive`, completely hiding and blocking all headless capture tools as well as monitor/window enumeration.
- **Clipboard & temp-file hygiene**: `capture_interactive` passes `--no-clipboard`, concurrently drains subprocess pipes to prevent pipe-buffer deadlocks, stores intermediate output in `0o600` private temp files with RAII cleanup, never returns deleted temp paths, and terminates timed-out sessions automatically.
- **Strict protocol enforcement**: Validates JSON-RPC 2.0 single & batch requests, enforces a byte-exact 2 MiB line cap without splitting UTF-8 characters, negotiates MCP protocol versions against an explicit whitelist (`2025-03-26`, `2024-11-05`), rejects unknown tool arguments (`deny_unknown_fields`), and caps encoded image payloads at 12 MiB (~16 MiB Base64).

| MCP Tool | Purpose | Notes |
|---|---|---|
| `list_monitors` | List monitors, DPI, coordinate space, and permissions | Disabled under `--interactive-only` |
| `list_windows` | List visible windows, app names, titles, and bounds | `logical_points` on macOS, `physical_pixels` on Windows; disabled under `--interactive-only` |
| `capture_screen` | Headless capture of primary or target monitor | Defaults to `max_width=1600` + JPEG; disabled under `--interactive-only` |
| `capture_window` | Capture a window by `window_id`, `app_name`, or `title_contains` | Requires at least one non-empty selector; disabled under `--interactive-only` |
| `capture_region` | Crop a rectangle in target monitor **physical pixels** | Errors if fully out of bounds; returns actual intersection if partially overlapping; disabled under `--interactive-only` |
| `capture_interactive` | **Human-in-the-loop capture**: opens overlay for user selection & annotation | Supports `hint` and `timeout_secs` (default `120s`, range `5–300s`) |

---

## Architecture & Benchmarks

```text
+------------------------------------------------------------------------+
| FoldCap Single Binary (Apache-2.0 · Rust 2024 · MSRV 1.89)             |
+-------------------------+-------------------------+--------------------+
| Interactive Overlay/Pin | Host Sidecar Protocol   | AI MCP Server      |
| winit + softbuffer      | schema_version: 1       | JSON-RPC 2.0 stdio |
| tiny-skia + ab_glyph    | Exit codes 0/1/2/10/11  | 6 Tools + Guard    |
+-------------------------+-------------------------+--------------------+
| Platform & Core Layer                                                  |
| · Capture: xcap 0.11 (macOS CG / Win32 GDI / Linux X11 & PipeWire)     |
| · macOS: O(N) CGWindowList + AXUIElement (80ms timeout) + Level 1000   |
| · Windows: Dynamic Per-Monitor DPI + Win7 YY-Thunks (x64 & 32-bit x86) |
| · Rendering: tiny-skia vector/mosaic, single-pass beautify, fast codec |
+------------------------------------------------------------------------+
```

### Measurements (macOS arm64 · Apple Silicon · 3024×1964 Retina · Release LTO)

| Metric | Measured | Method / Notes |
|---|---|---|
| macOS arm64 release size | **3.0 MB** | `ls -lh target/release/foldcap` (`strip=true`, `lto=true`, `opt-level="z"`, rendering code at `3`) |
| macOS dynamic dependencies | **0 third-party dylibs** | `otool -L` links Apple system frameworks only (Linux links system X11/PipeWire libs) |
| 3K Retina headless grab + PNG | **~99 ms** | `foldcap capture --json` (`grab ~77 ms` + `encode ~22 ms`) |
| Overlay frame while dragging (3024×1964) | **~2 ms** move or resize, **~5–6 ms** drawing with 10 annotations | Synthetic frames on Apple M4 Pro, compose plus submit; the 120 Hz budget is 8.3 ms |
| MCP `capture_screen` (1280px JPEG) | **~109 ms** | `grab ~42 ms` + resize & JPEG encode (~29 KB) |
| Native window list (`windows`) | **~35 ms** | Cold process end-to-end (`CGWindowListCopyWindowInfo`) |
| Overlay CJK hint (16 px) | **0.034 ms load, 0.218 ms first draw** | **10.39 MiB** peak process RSS through first draw. Previously 262.32 ms load, 0.139 ms first draw and 313.06 MiB peak |

Run `cargo run --release --example text_bench -- sample.png` without screen recording access. Text results are medians of five fresh macOS arm64 processes using `Hiragino Sans GB.ttc` without flushing the OS file cache. Measuring an empty string initializes the font, then the example draws one line. Process RSS before loading, after loading and after drawing was 9.33, 9.56 and 10.39 MiB. The example measures RSS on macOS only and saves the sample after profiling.

### Known Limitations (`v0.1.0-alpha.4`)

1. **Font memory and latency**: The read-only mapping still needs a contiguous virtual address range the size of the font file on 32-bit systems. Each glyph is rasterized synchronously at first use per size. The cache holds up to 1,024 glyphs and 2 MiB of coverage data. Font timing and memory on Windows (including Win7 x86/x64) and Linux remain unmeasured.
2. **Overlay architecture**: `src/ui/overlay.rs` currently redraws full surfaces per event; `v0.1.0` splits out a pure state machine with dirty-region caching and unit tests.
3. **Coordinate spaces**: `list_windows` (logical points on macOS) and `capture_region` (monitor physical pixels) are not yet unified into one cross-display coordinate system.
4. **Hardware QA coverage**: Windows 10/11, Windows 7 SP1 (`x64`/`i686`), and Linux X11 are covered by CI builds, unit tests, and PE static-import audits, with physical/VM interactive QA scheduled for `v0.1.0`.

---

## Building from Source

```bash
# macOS / Linux / Windows 10+ (MSRV 1.89)
cargo test --all-targets
cargo build --release

# Windows 7 SP1 compatibility builds (must run on a Windows host with MSVC;
# set pre-verified VC_LTL / YY_THUNKS env vars or have curl + 7z in PATH)
# 64-bit:
cargo build --release --target x86_64-pc-windows-msvc --features win7

# 32-bit x86 (automatically links /LARGEADDRESSAWARE):
cargo build --release --target i686-pc-windows-msvc --features win7

# Package portable Windows zip archives (runs Win7 PE import audit, path-leak check, and writes .zip + .sha256):
pwsh -File ./scripts/package-windows.ps1 -Target x86_64-pc-windows-msvc -Arch x64
pwsh -File ./scripts/package-windows.ps1 -Target i686-pc-windows-msvc -Arch x86

# Generate app icon bundle (PNG / .icns / .ico) from assets/foldcap-icon-dark.jpg
cargo run --example pack_icons
```

[Third-party notices](THIRD_PARTY_NOTICES) describe how to generate the full license list and where to find it in each release. Windows packages built with `--features win7` statically link [VC-LTL5](https://github.com/Chuyu-Team/VC-LTL5) (EPL-2.0) and [YY-Thunks](https://github.com/Chuyu-Team/YY-Thunks) (MIT).

> **macOS permissions**:
> - **Screen & System Audio Recording** (required): System Settings → Privacy & Security → Screen & System Audio Recording → allow your terminal or host app, then restart it.
> - **Accessibility** (optional): enables `AXUIElement` control-level snapping; falls back smoothly to window snapping when disabled.

---

## Roadmap

- [x] **`v0.1.0-alpha.1`** · Core macOS capture & overlay loop (snapping, magnifier, vector/IME annotations, beautify, floating Pin), versioned Sidecar protocol & exit codes, hardened MCP server, Windows 7 `x64`/`i686` compatibility pipeline & CI PE import audit
- [x] **`v0.1.0-alpha.3`** · Windows tray app, embedded icon and manifest, CLI proxy and x64 / x86 portable ZIPs
- [x] **`v0.1.0-alpha.4`** · Lighter Windows overlay startup, Win7 snapping without desktop composition, redo and `gui --instant`
- [ ] **`v0.1.0`** · Pure overlay state machine + dirty-region caching, async AX worker thread, unified coordinate space, Windows 10/11 & Win7 `x64`/`x86` physical/VM QA
- [ ] **`v0.2.0`** · Windows `IUIAutomation` control snapping, user configuration file, Linux X11 interactive QA, official Rust MCP SDK adoption
- [ ] **`v0.3.0`** · Windows installer, scrolling long screenshots
- [ ] **`v0.4.0`** · Optional system / offline OCR and lightweight screen recording / GIF export

---

<div align="center">

Crafted by **Foldpoint** · Licensed under **[Apache-2.0](LICENSE)**  
<sub>Brand icons and banner under `assets/` were created for Foldpoint with AI-assisted visual design and retain their original provenance metadata.</sub>

</div>
