use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::RgbaImage;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke, Transform};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId, WindowLevel};

use crate::core::annotate::{
    Annotation, AnnotationStack, RgbaColor, SIZE_DEFAULT, SIZE_MAX, SIZE_MIN, ToolKind,
    apply_mosaic_xrgb, draw_multiline_text_annotation, draw_vector_annotations,
    measure_multiline_text, mosaic_block_size, render_annotations_onto_image, step_badge_radius,
    text_font_size,
};
use crate::core::beautify::{BeautifyPreset, rounded_rect_path};
use crate::core::capture::{
    AppError, CaptureTimings, FrozenMonitor, OutputFormat, TempFileGuard, apply_beautify_and_scale,
    create_private_temp_file, crop_rgba, encode_image, freeze_all_monitors, write_bytes_to_path,
};
use crate::core::clipboard;
use crate::core::geometry::{
    Point, Rect, ResizeHandle, SnapWindow, find_snap_window, map_rect_to_image,
};
use crate::core::text::{draw_text, measure_text};
use crate::platform;
use crate::ui::editing::{EditContext, PressTarget};
use crate::ui::surface::WindowSurface;
use crate::ui::toolbar::{ToolbarAction, ToolbarCache, ToolbarLayout, ToolbarState};

#[derive(Debug, Clone)]
pub struct InteractiveOptions {
    pub output_path: Option<PathBuf>,
    pub format: OutputFormat,
    pub quality: u8,
    pub copy_to_clipboard: bool,
    pub beautify: bool,
    pub beautify_preset: BeautifyPreset,
    pub pin_on_confirm: bool,
    pub instant: bool,
    pub max_width: Option<u32>,
    pub hint: Option<String>,
}

impl Default for InteractiveOptions {
    fn default() -> Self {
        Self {
            output_path: None,
            format: OutputFormat::Png,
            quality: 90,
            copy_to_clipboard: true,
            beautify: false,
            beautify_preset: BeautifyPreset::Ocean,
            pin_on_confirm: false,
            instant: false,
            max_width: None,
            hint: None,
        }
    }
}

#[derive(Debug)]
pub enum InteractiveOutcome {
    Captured {
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        region: Rect,
        monitor_index: usize,
        copied_to_clipboard: bool,
        clipboard_error: Option<String>,
        beautified: bool,
        pinned: bool,
        pin_error: Option<String>,
        output_path: Option<PathBuf>,
        overlay_ready_ms: u64,
        process_start_to_overlay_ms: Option<u64>,
        timings: CaptureTimings,
    },
    ColorCopied {
        hex: String,
        copied_to_clipboard: bool,
    },
    Cancelled,
}

fn valid_selection(rect: &Rect) -> bool {
    rect.width >= 2 && rect.height >= 2
}

// 拖动超过阈值后只认最终矩形，过小也不能回退到按下时的整窗。
fn instant_selection(moved: bool, selection: Option<Rect>, snap: Option<Rect>) -> Option<Rect> {
    (if moved { selection } else { snap }).filter(valid_selection)
}

fn is_redo_shortcut(key: &Key, cmd: bool, shift: bool) -> bool {
    cmd && matches!(key, Key::Character(ch) if
        (shift && ch.eq_ignore_ascii_case("z")) || (!shift && ch.eq_ignore_ascii_case("y")))
}

#[derive(Debug, Clone)]
struct TextEditState {
    x: f32,
    y: f32,
    text: String,
    preedit: String,
    font_size: f32,
    /// 正在重新编辑的已有文字标注
    replaces: Option<usize>,
}

#[derive(Debug, Clone)]
enum DragMode {
    NewSelection {
        window_id: WindowId,
        start: Point,
        moved: bool,
        snap_fallback: Option<Rect>,
    },
    MoveSelection {
        window_id: WindowId,
        start_cursor: Point,
        start_rect: Rect,
    },
    ResizeSelection {
        window_id: WindowId,
        handle: ResizeHandle,
        start_cursor: Point,
        start_rect: Rect,
    },
    DrawShape {
        window_id: WindowId,
        tool: ToolKind,
        start: (f32, f32),
        current: (f32, f32),
    },
    DrawBrush {
        window_id: WindowId,
        points: Vec<(f32, f32)>,
    },
    /// 拖动功能条上的粗细滑块；保留按下时的布局用于换算。
    StrokeWidth {
        window_id: WindowId,
        toolbar: ToolbarLayout,
        /// 本次拖动是否已为选中标注记过撤销点
        checkpointed: bool,
    },
    /// 拖动标注整体，或拖动它的某个控制点
    EditAnnotation {
        window_id: WindowId,
        index: usize,
        handle: Option<usize>,
        last: Point,
        /// 移动超过阈值才算拖动，避免单击选中时抖动
        moved: bool,
    },
}

impl DragMode {
    fn window_id(&self) -> WindowId {
        match self {
            Self::NewSelection { window_id, .. }
            | Self::MoveSelection { window_id, .. }
            | Self::ResizeSelection { window_id, .. }
            | Self::DrawShape { window_id, .. }
            | Self::DrawBrush { window_id, .. }
            | Self::StrokeWidth { window_id, .. }
            | Self::EditAnnotation { window_id, .. } => *window_id,
        }
    }
}

struct MonitorPane {
    monitor_index: usize,
    frozen: FrozenMonitor,
    window: Arc<Window>,
    surface: WindowSurface,
    surf_w: u32,
    surf_h: u32,
    scale: f32,
    bright_xrgb: Vec<u32>,
    dim_xrgb: Vec<u32>,
    snap_windows_surf: Vec<SnapWindow>,
}

impl MonitorPane {
    fn sync_buffers(&mut self, w: u32, h: u32) {
        if w == 0
            || h == 0
            || (self.surf_w == w && self.surf_h == h && !self.bright_xrgb.is_empty())
        {
            return;
        }
        self.surf_w = w;
        self.surf_h = h;
        let img = &self.frozen.image;
        let iw = img.width();
        let ih = img.height();

        let resized: std::borrow::Cow<'_, RgbaImage> = if iw == w && ih == h {
            std::borrow::Cow::Borrowed(img)
        } else {
            std::borrow::Cow::Owned(image::imageops::resize(
                img,
                w,
                h,
                image::imageops::FilterType::Triangle,
            ))
        };

        let count = (w as usize) * (h as usize);
        self.bright_xrgb.resize(count, 0);
        self.dim_xrgb.resize(count, 0);
        let raw = resized.as_raw();
        for i in 0..count {
            let r = raw[i * 4] as u32;
            let g = raw[i * 4 + 1] as u32;
            let b = raw[i * 4 + 2] as u32;
            self.bright_xrgb[i] = (r << 16) | (g << 8) | b;
            let dr = (r * 118) >> 8;
            let dg = (g * 118) >> 8;
            let db = (b * 118) >> 8;
            self.dim_xrgb[i] = (dr << 16) | (dg << 8) | db;
        }

        self.snap_windows_surf = self
            .frozen
            .snap_windows
            .iter()
            .map(|sw| {
                let mut cloned = sw.clone();
                cloned.rect = map_rect_to_image(sw.rect, iw, ih, w, h);
                cloned
            })
            .collect();
    }

    fn pixel_rgb(&self, x: i32, y: i32) -> (u8, u8, u8) {
        sample_xrgb(&self.bright_xrgb, self.surf_w, self.surf_h, x, y)
    }

    fn surface_to_global(&self, pt: Point) -> (f32, f32) {
        let sx = self.frozen.info.width as f32 / self.surf_w.max(1) as f32;
        let sy = self.frozen.info.height as f32 / self.surf_h.max(1) as f32;
        (
            self.frozen.info.x as f32 + pt.x as f32 * sx,
            self.frozen.info.y as f32 + pt.y as f32 * sy,
        )
    }

    fn global_rect_to_surface(&self, r: Rect) -> Option<Rect> {
        let mon = Rect::new(
            self.frozen.info.x,
            self.frozen.info.y,
            self.frozen.info.width,
            self.frozen.info.height,
        );
        let inter = mon.intersect(&r)?;
        let sx = self.surf_w as f64 / self.frozen.info.width.max(1) as f64;
        let sy = self.surf_h as f64 / self.frozen.info.height.max(1) as f64;
        let rx = ((inter.x - mon.x) as f64 * sx).round() as i32;
        let ry = ((inter.y - mon.y) as f64 * sy).round() as i32;
        let rw = (inter.width as f64 * sx).round().max(1.0) as u32;
        let rh = (inter.height as f64 * sy).round().max(1.0) as u32;
        Some(Rect::new(rx, ry, rw, rh).clamp_to(self.surf_w, self.surf_h))
    }
}

struct OverlayApp {
    options: InteractiveOptions,
    frozen_monitors: Vec<FrozenMonitor>,
    grab_ms: u64,
    windows_ms: u64,
    started_at: Instant,
    overlay_ready_ms: Option<u64>,
    process_start_to_overlay_ms: Option<u64>,

    panes: HashMap<WindowId, MonitorPane>,
    #[cfg(windows)]
    presented: std::collections::HashSet<WindowId>,
    #[cfg(windows)]
    bench: bool,
    #[cfg(windows)]
    app_names: HashMap<u32, String>,
    owner: Option<WindowId>,
    selection: Option<Rect>,
    hovered_window: Option<(WindowId, SnapWindow)>,
    hovered_control: Option<(WindowId, Rect, String)>,
    control_snap_enabled: bool,
    last_ax_probe: (Instant, Point),
    cursor_window: Option<WindowId>,
    cursor_pos: Point,

    tool: ToolKind,
    color_idx: usize,
    /// 线条、文字、序号、马赛克各自的大小档位，互不影响
    sizes: [f32; 4],
    beautify_enabled: bool,
    beautify_preset: BeautifyPreset,
    annotations: AnnotationStack,
    /// 选中的标注：调颜色和粗细、拖动、删除都作用于它
    selected: Option<usize>,
    text_edit: Option<TextEditState>,
    drag: Option<DragMode>,
    modifiers: ModifiersState,
    last_click: Option<(Instant, Point, WindowId)>,
    hovered_toolbar_btn: Option<usize>,
    toolbar_cache: ToolbarCache,

    outcome: Option<InteractiveOutcome>,
    error: Option<AppError>,
}

const PALETTE: [RgbaColor; 5] = [
    RgbaColor::RED,
    RgbaColor::ORANGE,
    RgbaColor::GREEN,
    RgbaColor::BLUE,
    RgbaColor::WHITE,
];

impl OverlayApp {
    fn active_color(&self) -> RgbaColor {
        PALETTE[self.color_idx % PALETTE.len()]
    }

    fn owner_scale(&self) -> f32 {
        self.owner
            .and_then(|wid| self.panes.get(&wid))
            .map(|p| p.scale)
            .unwrap_or(1.0)
    }

    fn set_owner_ime_allowed(&self, allowed: bool) {
        if let Some(wid) = self.owner
            && let Some(pane) = self.panes.get(&wid)
        {
            pane.window.set_ime_allowed(allowed);
        }
    }

    fn commit_text_edit(&mut self) {
        let Some(mut edit) = self.text_edit.take() else {
            return;
        };
        edit.text.push_str(&edit.preedit);
        let new = (!edit.text.trim().is_empty()).then(|| Annotation::Text {
            x: edit.x,
            y: edit.y,
            text: edit.text,
            color: self.active_color(),
            font_size: edit.font_size,
        });
        self.selected = match (edit.replaces, new) {
            (Some(idx), Some(new)) => {
                if self.annotations.items[idx] != new {
                    self.annotations.checkpoint();
                    self.annotations.items[idx] = new;
                }
                Some(idx)
            }
            (Some(idx), None) => {
                self.annotations.remove(idx);
                None
            }
            (None, Some(new)) => Some(self.annotations.push(new)),
            (None, None) => None,
        };
        // 退出文字输入态后立即关闭 IME，避免中文输入法吃掉后续单键快捷键。
        self.set_owner_ime_allowed(false);
    }

    fn begin_text_edit(&mut self, window_id: WindowId, edit: TextEditState) {
        self.selected = None;
        self.text_edit = Some(edit);
        self.set_owner_ime_allowed(true);
        self.sync_ime_cursor(window_id);
    }

    /// 重新编辑已有文字标注；不是文字则不处理。
    fn reopen_text(&mut self, window_id: WindowId, idx: usize) -> bool {
        let Some(Annotation::Text {
            x,
            y,
            text,
            font_size,
            ..
        }) = self.annotations.items.get(idx)
        else {
            return false;
        };
        let edit = TextEditState {
            x: *x,
            y: *y,
            text: text.clone(),
            preedit: String::new(),
            font_size: *font_size,
            replaces: Some(idx),
        };
        self.select_annotation(idx);
        self.begin_text_edit(window_id, edit);
        true
    }

    /// 颜色与粗细当前作用的对象：选中的标注 > 正在输入的文字 > 当前工具。
    fn active_kind(&self) -> ToolKind {
        self.selected
            .and_then(|i| self.annotations.items.get(i))
            .map(Annotation::tool)
            .or(self.text_edit.as_ref().map(|_| ToolKind::Text))
            .unwrap_or(self.tool)
    }

    fn size_slot(kind: ToolKind) -> usize {
        match kind {
            ToolKind::Text => 1,
            ToolKind::StepBadge => 2,
            ToolKind::Mosaic => 3,
            _ => 0,
        }
    }

    fn size_for(&self, kind: ToolKind) -> f32 {
        self.sizes[Self::size_slot(kind)]
    }

    /// 选中标注，并让功能条显示它的颜色和粗细。
    fn select_annotation(&mut self, idx: usize) {
        let scale = self.owner_scale();
        let Some(a) = self.annotations.items.get(idx) else {
            return;
        };
        self.sizes[Self::size_slot(a.tool())] = a.size_level(scale);
        if let Some(color) = a.color()
            && let Some(i) = PALETTE.iter().position(|c| *c == color)
        {
            self.color_idx = i;
        }
        self.selected = Some(idx);
    }

    fn set_color(&mut self, idx: usize) {
        self.color_idx = idx % PALETTE.len();
        let color = self.active_color();
        if let Some(i) = self.selected
            && self.annotations.items[i]
                .color()
                .is_some_and(|c| c != color)
        {
            self.annotations.checkpoint();
            self.annotations.items[i].set_color(color);
        }
        self.request_redraw_all();
    }

    /// 返回是否改动了选中的标注；`checkpoint` 为假时并入上一个撤销步骤。
    fn set_size(&mut self, level: f32, checkpoint: bool) -> bool {
        let level = level.clamp(SIZE_MIN, SIZE_MAX);
        let scale = self.owner_scale();
        let slot = Self::size_slot(self.active_kind());
        if self.sizes[slot] == level {
            return false;
        }
        self.sizes[slot] = level;
        if let Some(edit) = self.text_edit.as_mut() {
            edit.font_size = text_font_size(level, scale);
        }
        let Some(i) = self.selected else {
            return false;
        };
        if checkpoint {
            self.annotations.checkpoint();
        }
        self.annotations.items[i].set_size_level(level, scale);
        true
    }

    fn delete_selected(&mut self) {
        if let Some(idx) = self.selected.take() {
            self.drag = None;
            self.annotations.remove(idx);
            self.request_redraw_all();
        }
    }

    fn undo(&mut self) {
        self.commit_text_edit();
        self.selected = None;
        self.drag = None;
        self.annotations.undo();
        self.request_redraw_all();
    }

    fn redo(&mut self) {
        // 拖动中的草稿在松键时才入栈，不能中途替换标注列表或打断框选。
        if self.drag.is_some() {
            return;
        }
        self.commit_text_edit();
        if self.annotations.redo() {
            self.selected = None;
        }
        self.request_redraw_all();
    }

    /// 移动或缩放选区，已有标注留在原来的画面内容上。
    fn set_frame(&mut self, new: Rect) {
        if let Some(old) = self.selection {
            self.annotations
                .translate_all((old.x - new.x) as f32, (old.y - new.y) as f32);
        }
        self.selection = Some(new);
    }

    fn press_target(&self, pt: Point) -> Option<PressTarget> {
        let ctx = EditContext {
            frame: self.selection?,
            scale: self.owner_scale(),
            tool: self.tool,
            annotations: &self.annotations.items,
            selected: self.selected,
        };
        Some(ctx.target_at(pt))
    }

    fn sync_ime_cursor(&self, window_id: WindowId) {
        let (Some(pane), Some(sel), Some(edit)) = (
            self.panes.get(&window_id),
            self.selection,
            self.text_edit.as_ref(),
        ) else {
            return;
        };
        let combined = format!("{}{}", edit.text, edit.preedit);
        let lines: Vec<&str> = combined.split('\n').collect();
        let last_line = lines.last().copied().unwrap_or("");
        let line_h = (edit.font_size * 1.32).ceil();
        let (lw, _) = measure_text(last_line, edit.font_size);
        let px = (sel.x as f32 + edit.x + lw).round() as i32;
        let py = (sel.y as f32 + edit.y + lines.len() as f32 * line_h).round() as i32;
        pane.window.set_ime_cursor_area(
            PhysicalPosition::new(px, py),
            PhysicalSize::new((160.0 * pane.scale) as u32, (28.0 * pane.scale) as u32),
        );
    }

    fn toolbar_state(&self, pane: &MonitorPane, sel: Rect) -> ToolbarState<'static> {
        let img = map_rect_to_image(
            sel.clamp_to(pane.surf_w, pane.surf_h),
            pane.surf_w,
            pane.surf_h,
            pane.frozen.image.width(),
            pane.frozen.image.height(),
        );
        ToolbarState {
            scale: pane.scale,
            surface: (pane.surf_w, pane.surf_h),
            selection: sel,
            image_size: (img.width, img.height),
            tool: self.tool,
            palette: &PALETTE,
            color_idx: self.color_idx,
            stroke_width: self.size_for(self.active_kind()),
            beautify: self.beautify_enabled.then_some(self.beautify_preset),
            can_undo: self.annotations.can_undo(),
        }
    }

    /// 正在框选或拉伸选区时收起功能条，避免它跟着选区跳动。
    fn toolbar_visible(&self) -> bool {
        !matches!(
            self.drag,
            Some(DragMode::NewSelection { moved: true, .. } | DragMode::ResizeSelection { .. })
        )
    }

    fn draft_annotation(&self, scale: f32) -> Option<Annotation> {
        match &self.drag {
            Some(DragMode::DrawShape {
                tool,
                start: (x0, y0),
                current: (x1, y1),
                ..
            }) => {
                if (x1 - x0).hypot(y1 - y0) < 2.0 {
                    return None;
                }
                match tool {
                    ToolKind::Rect => Some(Annotation::Rect {
                        x0: *x0,
                        y0: *y0,
                        x1: *x1,
                        y1: *y1,
                        color: self.active_color(),
                        stroke_width: self.size_for(ToolKind::Brush),
                    }),
                    ToolKind::Ellipse => Some(Annotation::Ellipse {
                        x0: *x0,
                        y0: *y0,
                        x1: *x1,
                        y1: *y1,
                        color: self.active_color(),
                        stroke_width: self.size_for(ToolKind::Brush),
                    }),
                    ToolKind::Arrow => Some(Annotation::Arrow {
                        x0: *x0,
                        y0: *y0,
                        x1: *x1,
                        y1: *y1,
                        color: self.active_color(),
                        stroke_width: self.size_for(ToolKind::Brush),
                    }),
                    ToolKind::Mosaic => Some(Annotation::Mosaic {
                        x0: *x0,
                        y0: *y0,
                        x1: *x1,
                        y1: *y1,
                        block_size: mosaic_block_size(self.size_for(ToolKind::Mosaic), scale),
                    }),
                    _ => None,
                }
            }
            Some(DragMode::DrawBrush { points, .. }) if points.len() >= 2 => {
                Some(Annotation::Brush {
                    points: points.clone(),
                    color: self.active_color(),
                    stroke_width: self.size_for(ToolKind::Brush),
                })
            }
            _ => None,
        }
    }

    /// 预览与导出共用同一份有效标注快照，确保按住拖拽马赛克/图形时按 Enter/F 不会漏掉正在预览的内容。
    fn effective_annotations(&self, scale: f32) -> Vec<Annotation> {
        // 重新编辑中的文字由输入框代为显示
        let editing = self.text_edit.as_ref().and_then(|e| e.replaces);
        let mut list: Vec<Annotation> = self
            .annotations
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != editing)
            .map(|(_, a)| a.clone())
            .collect();
        if let Some(draft) = self.draft_annotation(scale) {
            list.push(draft);
        }
        list
    }

    fn finish_capture(&mut self, event_loop: &ActiveEventLoop, pin: bool) {
        self.commit_text_edit();
        let scale = self.owner_scale();
        // 若用户按住鼠标拖动马赛克/图形期间直接按 Enter/F，先提交当前草稿确保所见即所得。
        if let Some(draft) = self.draft_annotation(scale) {
            self.annotations.push(draft);
            self.drag = None;
        }

        let (Some(owner_id), Some(sel)) = (self.owner, self.selection) else {
            self.outcome = Some(InteractiveOutcome::Cancelled);
            event_loop.exit();
            return;
        };
        let Some(pane) = self.panes.get(&owner_id) else {
            self.outcome = Some(InteractiveOutcome::Cancelled);
            event_loop.exit();
            return;
        };
        if !valid_selection(&sel) {
            self.outcome = Some(InteractiveOutcome::Cancelled);
            event_loop.exit();
            return;
        }

        let pin_pos = {
            let (gx, gy) = pane.surface_to_global(Point { x: sel.x, y: sel.y });
            (gx.round() as i32, gy.round() as i32)
        };

        let img_rect = map_rect_to_image(
            sel,
            pane.surf_w,
            pane.surf_h,
            pane.frozen.image.width(),
            pane.frozen.image.height(),
        );
        let (cropped, actual_rect) = match crop_rgba(&pane.frozen.image, img_rect) {
            Ok(v) => v,
            Err(err) => {
                self.error = Some(err);
                event_loop.exit();
                return;
            }
        };
        let scale_x = actual_rect.width as f32 / sel.width.max(1) as f32;
        let scale_y = actual_rect.height as f32 / sel.height.max(1) as f32;
        let annotated =
            render_annotations_onto_image(&cropped, &self.annotations.items, scale_x, scale_y);

        // 美化仅计算一次，结果同时复用于剪贴板、Pin 和编码输出，避免双倍耗时与峰值内存。
        let beautify_preset = self.beautify_enabled.then_some(self.beautify_preset);
        let (full_styled, export_img, process_ms) =
            apply_beautify_and_scale(annotated, beautify_preset, self.options.max_width);

        let t_enc = Instant::now();
        let bytes = match encode_image(&export_img, self.options.format, self.options.quality) {
            Ok(b) => b,
            Err(err) => {
                self.error = Some(err);
                event_loop.exit();
                return;
            }
        };
        let encode_ms = t_enc.elapsed().as_millis() as u64;
        let width = export_img.width();
        let height = export_img.height();

        let (copied_to_clipboard, clipboard_error) = if self.options.copy_to_clipboard {
            match clipboard::copy_image(&full_styled) {
                Ok(()) => (true, None),
                Err(e) => (false, Some(e)),
            }
        } else {
            (false, None)
        };

        if let Some(path) = &self.options.output_path
            && let Err(err) = write_bytes_to_path(path, &bytes)
        {
            self.error = Some(err);
            event_loop.exit();
            return;
        }

        let do_pin = pin || self.options.pin_on_confirm;
        let (pinned, pin_error) = if do_pin {
            match encode_image(&full_styled, OutputFormat::Png, 90)
                .and_then(|png| spawn_detached_pin(&png, pin_pos.0, pin_pos.1))
            {
                Ok(()) => (true, None),
                Err(e) => (false, Some(e.message)),
            }
        } else {
            (false, None)
        };

        self.outcome = Some(InteractiveOutcome::Captured {
            bytes,
            width,
            height,
            region: actual_rect,
            monitor_index: pane.monitor_index,
            copied_to_clipboard,
            clipboard_error,
            beautified: self.beautify_enabled,
            pinned,
            pin_error,
            output_path: self.options.output_path.clone(),
            overlay_ready_ms: self.overlay_ready_ms.unwrap_or_default(),
            process_start_to_overlay_ms: self.process_start_to_overlay_ms,
            timings: CaptureTimings {
                grab_ms: self.grab_ms,
                windows_ms: self.windows_ms,
                process_ms,
                encode_ms,
                total_ms: self.started_at.elapsed().as_millis() as u64,
            },
        });
        event_loop.exit();
    }

    /// 鼠标移动只影响所在屏幕；换屏或选区易主时，其他屏幕的旧高亮也要清掉。
    fn redraw_after_move(&self, window_id: WindowId, affects_others: bool) {
        if affects_others {
            self.request_redraw_all();
        } else if let Some(pane) = self.panes.get(&window_id) {
            pane.window.request_redraw();
        }
    }

    fn request_redraw_all(&self) {
        for pane in self.panes.values() {
            pane.window.request_redraw();
        }
    }

    fn refresh_hover_snap(&mut self, window_id: WindowId, pt: Point, force_ax: bool) {
        // 鼠标事件可能早于重绘请求。先提交各屏首帧，以免快速单击时选中尚未按应用名过滤的窗口。
        #[cfg(windows)]
        if self.presented.len() < self.panes.len() {
            let pending: Vec<_> = self
                .panes
                .keys()
                .copied()
                .filter(|id| !self.presented.contains(id))
                .collect();
            for id in pending {
                self.render_pane(id);
            }
        }

        let hit_win = self.panes.get(&window_id).and_then(|p| {
            #[cfg(windows)]
            if self.presented.len() == self.panes.len() {
                return platform::windows_snap::hover_window(
                    &p.snap_windows_surf,
                    pt.x,
                    pt.y,
                    &mut self.app_names,
                    platform::windows_snap::app_name,
                );
            }
            find_snap_window(&p.snap_windows_surf, pt.x, pt.y).cloned()
        });
        self.hovered_window = hit_win.clone().map(|sw| (window_id, sw));

        if !self.control_snap_enabled {
            self.hovered_control = None;
            return;
        }
        let Some(sw) = hit_win else {
            self.hovered_control = None;
            return;
        };

        // 如果节流尚未到期，且旧的控件矩形已不包含当前光标，先清掉陈旧控件避免错点。
        if let Some((wid, rect, _)) = &self.hovered_control
            && (*wid != window_id || !rect.contains(pt.x, pt.y))
        {
            self.hovered_control = None;
        }

        let now = Instant::now();
        let moved_enough = (pt.x - self.last_ax_probe.1.x).abs() >= 4
            || (pt.y - self.last_ax_probe.1.y).abs() >= 4;
        if !force_ax
            && !moved_enough
            && now.duration_since(self.last_ax_probe.0) < Duration::from_millis(35)
        {
            return;
        }
        if !force_ax && now.duration_since(self.last_ax_probe.0) < Duration::from_millis(28) {
            return;
        }
        self.last_ax_probe = (now, pt);

        let control = self.panes.get(&window_id).and_then(|p| {
            let (gx, gy) = p.surface_to_global(pt);
            let hit = platform::hit_test_control(sw.pid, gx, gy)?;
            let mapped = p.global_rect_to_surface(hit.rect)?;
            let clipped = mapped.intersect(&sw.rect)?;
            if clipped.width >= 16
                && clipped.height >= 16
                && clipped.contains(pt.x, pt.y)
                && clipped.area() * 100 < sw.rect.area() * 95
            {
                let label = if hit.title.is_empty() {
                    format!("{} · {}", sw.app_name, hit.role)
                } else {
                    let short: String = hit.title.chars().take(18).collect();
                    format!("{} · {} ({short})", sw.app_name, hit.role)
                };
                Some((window_id, clipped, label))
            } else {
                None
            }
        });
        self.hovered_control = control;
    }

    fn render_pane(&mut self, window_id: WindowId) {
        let active_owner = self.owner;
        let sel = self.selection;
        let hovered_win = self.hovered_window.clone();
        let hovered_ctrl = self.hovered_control.clone();
        let cursor_win = self.cursor_window;
        let cursor_pos = self.cursor_pos;
        let active_color = self.active_color();
        let beautify_enabled = self.beautify_enabled;
        let beautify_preset = self.beautify_preset;
        let hovered_btn = self.hovered_toolbar_btn;
        let hint_text = self.options.hint.clone();
        let text_edit_snapshot = self.text_edit.clone();
        let tool = self.tool;
        // 正在画下一笔时不显示上一个标注的选中框
        let drawing = matches!(
            self.drag,
            Some(DragMode::DrawShape { .. } | DragMode::DrawBrush { .. })
        );
        let selected_annotation = self
            .selected
            .filter(|_| !drawing)
            .and_then(|i| self.annotations.items.get(i).cloned());
        let owner_scale = self.owner_scale();
        let all_annotations = self.effective_annotations(owner_scale);
        let is_dragging_selection = matches!(
            self.drag,
            Some(DragMode::NewSelection { .. } | DragMode::ResizeSelection { .. })
        );

        let toolbar_info = if active_owner == Some(window_id) && self.toolbar_visible() {
            sel.and_then(|r| {
                let state = self.toolbar_state(self.panes.get(&window_id)?, r);
                Some((ToolbarLayout::new(&state), state))
            })
        } else {
            None
        };

        let Some(pane) = self.panes.get_mut(&window_id) else {
            return;
        };

        let size = pane.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        pane.sync_buffers(size.width, size.height);
        let Some(mut buffer) = pane.surface.frame(size.width, size.height) else {
            return;
        };

        let w = size.width as usize;
        let h = size.height as usize;
        let expected = w.saturating_mul(h);
        if buffer.len() != expected
            || pane.dim_xrgb.len() != expected
            || pane.bright_xrgb.len() != expected
        {
            return;
        }

        // 1. 极速 memcpy 暗化背景
        buffer.copy_from_slice(&pane.dim_xrgb);

        // 2. 亮区（已有选区 > 控件级吸边 > 整窗吸边）
        let is_control_hover = active_owner.is_none()
            && hovered_ctrl
                .as_ref()
                .map(|(wid, _, _)| *wid == window_id)
                .unwrap_or(false);
        let active_rect = if active_owner == Some(window_id) {
            sel
        } else if is_control_hover {
            hovered_ctrl.as_ref().map(|(_, r, _)| *r)
        } else if active_owner.is_none() {
            hovered_win
                .as_ref()
                .filter(|(wid, _)| *wid == window_id)
                .map(|(_, sw)| sw.rect)
        } else {
            None
        };

        if let Some(r) = active_rect {
            let clamped = r.clamp_to(size.width, size.height);
            let x0 = clamped.x as usize;
            let y0 = clamped.y as usize;
            let rw = clamped.width as usize;
            let rh = clamped.height as usize;
            for row in y0..(y0 + rh) {
                let start = row * w + x0;
                buffer[start..start + rw].copy_from_slice(&pane.bright_xrgb[start..start + rw]);
            }

            // 3. 选区内马赛克（与导出使用完全相同的 block_size）、矢量标注与文字编辑框
            if active_owner == Some(window_id) && rw > 0 && rh > 0 {
                for a in &all_annotations {
                    if let Annotation::Mosaic {
                        x0,
                        y0,
                        x1,
                        y1,
                        block_size,
                    } = a
                    {
                        let corners = [x0, y0, x1, y1].map(|v| v.round() as i32);
                        apply_mosaic_xrgb(&mut buffer, w, clamped, corners, *block_size);
                    }
                }

                if (!all_annotations.is_empty() || text_edit_snapshot.is_some())
                    && let Some(mut ann_pm) = Pixmap::new(clamped.width, clamped.height)
                {
                    draw_vector_annotations(&mut ann_pm, &all_annotations, 1.0, 1.0);
                    if let Some(edit) = &text_edit_snapshot {
                        draw_active_text_editor(
                            &mut ann_pm,
                            edit,
                            active_color.to_skia(),
                            pane.scale,
                        );
                    }
                    blit_pixmap(&mut buffer, w, h, &ann_pm, clamped.x, clamped.y);
                }
            }

            // 4. 选区高亮边框与 8 控制点
            let border_color = if active_owner == Some(window_id) {
                if beautify_enabled {
                    0x00A855F7
                } else {
                    0x0038BDF8
                }
            } else if is_control_hover {
                0x0010B981
            } else {
                0x003B82F6
            };
            let thickness = (2.0 * pane.scale).round().max(2.0) as i32;
            draw_rect_outline_xrgb(&mut buffer, w, h, clamped, thickness, border_color);

            if active_owner == Some(window_id) {
                let hr = (4.0 * pane.scale).round().max(4.0) as i32;
                for handle in ResizeHandle::ALL {
                    let pt = handle.anchor_point(clamped);
                    fill_rect_xrgb(
                        &mut buffer,
                        w,
                        h,
                        Rect::new(
                            pt.x - hr - 1,
                            pt.y - hr - 1,
                            (hr * 2 + 2) as u32,
                            (hr * 2 + 2) as u32,
                        ),
                        border_color,
                    );
                    fill_rect_xrgb(
                        &mut buffer,
                        w,
                        h,
                        Rect::new(
                            pt.x - hr + 1,
                            pt.y - hr + 1,
                            (hr * 2 - 2).max(2) as u32,
                            (hr * 2 - 2).max(2) as u32,
                        ),
                        0x00FFFFFF,
                    );
                }
            }

            if active_owner == Some(window_id)
                && let Some(a) = &selected_annotation
            {
                draw_annotation_outline(&mut buffer, w, h, clamped, a, pane.scale);
            }

            // 5. 选区顶部尺寸/应用/控件胶囊标签
            let label = if active_owner == Some(window_id) {
                let img_r = map_rect_to_image(
                    clamped,
                    pane.surf_w,
                    pane.surf_h,
                    pane.frozen.image.width(),
                    pane.frozen.image.height(),
                );
                if beautify_enabled {
                    format!(
                        "{} × {} · 美化({:?})",
                        img_r.width, img_r.height, beautify_preset
                    )
                } else {
                    format!("{} × {}", img_r.width, img_r.height)
                }
            } else if is_control_hover {
                let tag = hovered_ctrl
                    .as_ref()
                    .map(|(_, _, s)| s.as_str())
                    .unwrap_or("控件");
                format!(
                    "{tag} · {} × {} · [Tab 切整窗]",
                    clamped.width, clamped.height
                )
            } else if let Some((_, sw)) = hovered_win.as_ref().filter(|(wid, _)| *wid == window_id)
            {
                let title = if sw.app_name.is_empty() {
                    "窗口".to_string()
                } else {
                    sw.app_name.clone()
                };
                format!("{title} · {} × {}", clamped.width, clamped.height)
            } else {
                format!("{} × {}", clamped.width, clamped.height)
            };
            // 功能条可见时尺寸已在副条显示，不再重复画顶部标签
            if toolbar_info.is_none() {
                draw_pill_badge(
                    &mut buffer,
                    w,
                    h,
                    &label,
                    clamped.x,
                    clamped.y - (32.0 * pane.scale).round() as i32,
                    pane.scale,
                );
            }
        }

        // 6. 顶部提示条
        if cursor_win == Some(window_id) || (cursor_win.is_none() && pane.frozen.info.is_primary) {
            let banner = if self.options.instant {
                hint_text
                    .as_deref()
                    .unwrap_or("拖动框选或单击吸边 · 松开即完成 · C 取色 · Esc 取消")
            } else if text_edit_snapshot.is_some() {
                "文字标注中（支持中文输入法 / Cmd+V 粘贴）· Enter 完成 · Shift+Enter 换行 · Esc 结束"
            } else if selected_annotation.is_some() {
                "已选中标注 · 拖动可移动 · 可改颜色和粗细 · Delete 删除 · Esc 返回移动选区"
            } else if active_owner == Some(window_id) && tool != ToolKind::Select {
                "拖动绘制 · 拖边框移动选区 · 拖控制点缩放 · V 或 Esc 返回移动选区"
            } else {
                hint_text.as_deref().unwrap_or(
                    "单击吸边 · Tab 切控件/窗口 · C 取色 · 1-7 标注 · V 移动 · P 美化 · F 钉图 · Enter 确认",
                )
            };
            let font_px = 13.0 * pane.scale;
            let (tw, _) = measure_text(banner, font_px);
            let bx = ((w as f32 - tw - 28.0 * pane.scale) * 0.5).round() as i32;
            draw_pill_badge(
                &mut buffer,
                w,
                h,
                banner,
                bx,
                (18.0 * pane.scale).round() as i32,
                pane.scale,
            );
        }

        // 7. 放大镜 + 实时拾色器
        if cursor_win == Some(window_id) && (active_owner.is_none() || is_dragging_selection) {
            draw_magnifier(
                &mut buffer,
                w,
                h,
                &pane.bright_xrgb,
                pane.surf_w,
                pane.surf_h,
                pane.scale,
                cursor_pos,
            );
        }

        // 8. 悬浮功能条与按钮提示
        if let Some((layout, state)) = toolbar_info {
            if let Some((pm, x, y)) = self.toolbar_cache.render(&layout, &state, hovered_btn) {
                blit_pixmap(&mut buffer, w, h, pm, x, y);
            }
            if let Some(idx) = hovered_btn
                && let Some((x, y)) = layout.tooltip_origin(idx, &state)
            {
                let tooltip = layout.items[idx].tooltip;
                draw_pill_badge(&mut buffer, w, h, tooltip, x, y, pane.scale);
            }
        }

        if !buffer.present() {
            return;
        }
        // 首次成功提交后只记录一次，0 ms 和取不到进程时间都是有效结果。
        if self.overlay_ready_ms.is_none() {
            self.overlay_ready_ms = Some(self.started_at.elapsed().as_millis() as u64);
            self.process_start_to_overlay_ms = platform::process_age_ms();
        }
        // The launcher shares the Windows performance counter. Timestamp before
        // formatting or pipe delivery, even when the user later cancels.
        #[cfg(windows)]
        if self.presented.insert(window_id)
            && self.presented.len() == self.panes.len()
            && self.bench
        {
            let mut ticks = 0;
            if unsafe {
                windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut ticks)
            } != 0
            {
                let mut layout = self
                    .panes
                    .values()
                    .map(|p| {
                        let m = &p.frozen.info;
                        format!(
                            "{}:{}:{}:{}:{}:{:.0}:{}",
                            m.index,
                            m.x,
                            m.y,
                            m.width,
                            m.height,
                            p.scale * 100.0,
                            u8::from(m.is_primary)
                        )
                    })
                    .collect::<Vec<_>>();
                layout.sort();
                eprintln!("FOLDCAP_READY {ticks} {}", layout.join("|"));
            }
        }
    }
}

impl ApplicationHandler for OverlayApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.panes.is_empty() {
            return;
        }
        let logical_coords = platform::monitor_coords_are_logical();
        let monitors = std::mem::take(&mut self.frozen_monitors);

        for (idx, frozen) in monitors.into_iter().enumerate() {
            let mut attrs = WindowAttributes::default()
                .with_title(format!("FoldCap Overlay #{idx}"))
                .with_decorations(false)
                .with_resizable(false)
                .with_window_level(WindowLevel::AlwaysOnTop)
                .with_visible(false);

            if logical_coords {
                attrs = attrs
                    .with_position(LogicalPosition::new(
                        frozen.info.x as f64,
                        frozen.info.y as f64,
                    ))
                    .with_inner_size(LogicalSize::new(
                        frozen.info.width as f64,
                        frozen.info.height as f64,
                    ));
            } else {
                attrs = attrs
                    .with_position(PhysicalPosition::new(frozen.info.x, frozen.info.y))
                    .with_inner_size(PhysicalSize::new(frozen.info.width, frozen.info.height));
            }

            let window = match event_loop.create_window(attrs) {
                Ok(w) => Arc::new(w),
                Err(err) => {
                    self.error = Some(AppError::capture(format!("创建原生覆盖窗失败: {err}")));
                    event_loop.exit();
                    return;
                }
            };

            platform::elevate_overlay_window(
                &window,
                frozen.info.x,
                frozen.info.y,
                frozen.info.width,
                frozen.info.height,
            );
            // 默认关闭 IME，仅在进入文字标注编辑框时按需开启，避免拼音输入法吃掉快捷键。
            window.set_ime_allowed(false);
            window.set_cursor(CursorIcon::Crosshair);

            let surface = match WindowSurface::new(&window) {
                Ok(s) => s,
                Err(err) => {
                    self.error = Some(AppError::capture(format!("创建帧缓冲失败: {err}")));
                    event_loop.exit();
                    return;
                }
            };

            let scale = window.scale_factor() as f32;
            let win_id = window.id();
            window.set_visible(true);
            if frozen.info.is_primary {
                window.focus_window();
            }

            let mut pane = MonitorPane {
                monitor_index: frozen.info.index,
                frozen,
                window,
                surface,
                surf_w: 0,
                surf_h: 0,
                scale: scale.max(1.0),
                bright_xrgb: Vec::new(),
                dim_xrgb: Vec::new(),
                snap_windows_surf: Vec::new(),
            };
            let inner = pane.window.inner_size();
            pane.sync_buffers(inner.width, inner.height);
            pane.window.request_redraw();
            self.panes.insert(win_id, pane);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // 退出前可能仍收到松键事件，不能覆盖已完成的取色或取消结果。
        if self.options.instant && (self.outcome.is_some() || self.error.is_some()) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.outcome = Some(InteractiveOutcome::Cancelled);
                event_loop.exit();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(pane) = self.panes.get_mut(&window_id) {
                    pane.scale = (scale_factor as f32).max(1.0);
                    pane.surf_w = 0;
                    pane.surf_h = 0;
                    pane.window.request_redraw();
                }
            }
            WindowEvent::Resized(_) => {
                if let Some(pane) = self.panes.get(&window_id) {
                    pane.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_pane(window_id);
            }
            WindowEvent::Ime(ime_ev) => {
                if let Some(edit) = self.text_edit.as_mut() {
                    match ime_ev {
                        Ime::Preedit(text, _) => {
                            edit.preedit = text;
                            self.sync_ime_cursor(window_id);
                            self.request_redraw_all();
                        }
                        Ime::Commit(text) => {
                            edit.preedit.clear();
                            edit.text.push_str(&text);
                            self.sync_ime_cursor(window_id);
                            self.request_redraw_all();
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // 拖拽期间忽略其他屏幕的鼠标移动事件，防止覆盖光标状态或跨屏局部坐标串屏。
                if self
                    .drag
                    .as_ref()
                    .is_some_and(|d| d.window_id() != window_id)
                {
                    return;
                }
                let pt = Point {
                    x: position.x.round() as i32,
                    y: position.y.round() as i32,
                };
                let entered = self.cursor_window.replace(window_id) != Some(window_id);
                self.cursor_pos = pt;
                let prev_owner = self.owner;

                if let Some(mut drag) = self.drag.take() {
                    if let Some(pane) = self.panes.get(&window_id) {
                        let (sw, sh) = (pane.surf_w, pane.surf_h);
                        let slop = (3.0 * pane.scale) as i32;
                        match &mut drag {
                            DragMode::NewSelection { start, moved, .. } => {
                                if (pt.x - start.x).abs() > 4 || (pt.y - start.y).abs() > 4 {
                                    if !*moved {
                                        self.annotations.clear();
                                        self.selected = None;
                                        self.tool = ToolKind::Select;
                                    }
                                    *moved = true;
                                }
                                if *moved {
                                    self.owner = Some(window_id);
                                    self.selection =
                                        Some(Rect::from_points(*start, pt).clamp_to(sw, sh));
                                }
                            }
                            DragMode::MoveSelection {
                                start_cursor,
                                start_rect,
                                ..
                            } => {
                                let dx = pt.x - start_cursor.x;
                                let dy = pt.y - start_cursor.y;
                                let nx = (start_rect.x + dx)
                                    .clamp(0, (sw as i32 - start_rect.width as i32).max(0));
                                let ny = (start_rect.y + dy)
                                    .clamp(0, (sh as i32 - start_rect.height as i32).max(0));
                                self.set_frame(Rect::new(
                                    nx,
                                    ny,
                                    start_rect.width,
                                    start_rect.height,
                                ));
                            }
                            DragMode::ResizeSelection {
                                handle,
                                start_cursor,
                                start_rect,
                                ..
                            } => {
                                let dx = pt.x - start_cursor.x;
                                let dy = pt.y - start_cursor.y;
                                self.set_frame(handle.apply_drag(*start_rect, dx, dy, sw, sh));
                            }
                            DragMode::StrokeWidth {
                                toolbar,
                                checkpointed,
                                ..
                            } => {
                                *checkpointed |=
                                    self.set_size(toolbar.stroke_at(pt.x), !*checkpointed);
                            }
                            DragMode::EditAnnotation {
                                index,
                                handle,
                                last,
                                moved,
                                ..
                            } => {
                                let (dx, dy) = (pt.x - last.x, pt.y - last.y);
                                if !*moved && (dx.abs() > slop || dy.abs() > slop) {
                                    self.annotations.checkpoint();
                                    *moved = true;
                                }
                                if *moved
                                    && let Some(sel) = self.selection
                                    && let Some(a) = self.annotations.items.get_mut(*index)
                                {
                                    match handle {
                                        Some(h) => a.move_handle(
                                            *h,
                                            (
                                                (pt.x - sel.x).clamp(0, sel.width as i32) as f32,
                                                (pt.y - sel.y).clamp(0, sel.height as i32) as f32,
                                            ),
                                        ),
                                        None => a.translate(dx as f32, dy as f32),
                                    }
                                    *last = pt;
                                }
                            }
                            DragMode::DrawShape { current, .. } => {
                                if let Some(sel) = self.selection {
                                    *current = (
                                        (pt.x - sel.x).clamp(0, sel.width as i32) as f32,
                                        (pt.y - sel.y).clamp(0, sel.height as i32) as f32,
                                    );
                                }
                            }
                            DragMode::DrawBrush { points, .. } => {
                                if let Some(sel) = self.selection {
                                    let p = (
                                        (pt.x - sel.x).clamp(0, sel.width as i32) as f32,
                                        (pt.y - sel.y).clamp(0, sel.height as i32) as f32,
                                    );
                                    if points
                                        .last()
                                        .map(|&(lx, ly)| (lx - p.0).hypot(ly - p.1) >= 2.0)
                                        .unwrap_or(true)
                                    {
                                        points.push(p);
                                    }
                                }
                            }
                        }
                    }
                    self.drag = Some(drag);
                    self.redraw_after_move(window_id, entered || self.owner != prev_owner);
                    return;
                }

                if self.owner.is_none() {
                    self.refresh_hover_snap(window_id, pt, false);
                    self.redraw_after_move(window_id, entered);
                    return;
                }

                if self.owner == Some(window_id)
                    && let (Some(sel), Some(pane)) = (self.selection, self.panes.get(&window_id))
                {
                    let toolbar = ToolbarLayout::new(&self.toolbar_state(pane, sel));
                    let prev = self.hovered_toolbar_btn;
                    self.hovered_toolbar_btn = toolbar.item_at(pt.x, pt.y);
                    let cursor = if self.hovered_toolbar_btn.is_some() {
                        CursorIcon::Pointer
                    } else if toolbar.covers(pt.x, pt.y) {
                        CursorIcon::Default
                    } else {
                        match self.press_target(pt) {
                            Some(PressTarget::AnnotationHandle(..)) => CursorIcon::Pointer,
                            Some(PressTarget::Annotation(_) | PressTarget::MoveFrame) => {
                                CursorIcon::Move
                            }
                            Some(PressTarget::FrameHandle(h)) => handle_cursor(h),
                            Some(PressTarget::Draw) if self.tool == ToolKind::Text => {
                                CursorIcon::Text
                            }
                            Some(PressTarget::Draw) => CursorIcon::Crosshair,
                            Some(PressTarget::Outside) if self.annotations.is_empty() => {
                                CursorIcon::Crosshair
                            }
                            _ => CursorIcon::Default,
                        }
                    };
                    pane.window.set_cursor(cursor);
                    if prev != self.hovered_toolbar_btn {
                        pane.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pt = self.cursor_pos;
                if button == MouseButton::Right && state == ElementState::Pressed {
                    if self.text_edit.is_some() {
                        self.commit_text_edit();
                        self.request_redraw_all();
                    } else if self.annotations.can_undo() {
                        self.undo();
                    } else if self.selection.is_some() {
                        self.owner = None;
                        self.selection = None;
                        self.annotations.clear();
                        self.selected = None;
                        self.tool = ToolKind::Select;
                        self.drag = None;
                        self.request_redraw_all();
                    } else {
                        self.outcome = Some(InteractiveOutcome::Cancelled);
                        event_loop.exit();
                    }
                    return;
                }
                if button != MouseButton::Left {
                    return;
                }

                match state {
                    ElementState::Pressed => {
                        // A. 工具条点击
                        if self.owner == Some(window_id)
                            && let (Some(sel), Some(pane)) =
                                (self.selection, self.panes.get(&window_id))
                        {
                            let toolbar = ToolbarLayout::new(&self.toolbar_state(pane, sel));
                            if let Some(idx) = toolbar.item_at(pt.x, pt.y) {
                                if toolbar.items[idx].action == ToolbarAction::DragStroke {
                                    let checkpointed = self.set_size(toolbar.stroke_at(pt.x), true);
                                    self.drag = Some(DragMode::StrokeWidth {
                                        window_id,
                                        toolbar,
                                        checkpointed,
                                    });
                                    self.request_redraw_all();
                                    return;
                                }
                                self.handle_toolbar_action(toolbar.items[idx].action, event_loop);
                                return;
                            }
                            if toolbar.covers(pt.x, pt.y) {
                                return;
                            }
                        }

                        // B. 已有选区
                        if self.owner == Some(window_id)
                            && let Some(sel) = self.selection
                        {
                            let now = Instant::now();
                            let is_double = self
                                .last_click
                                .map(|(t, p, wid)| {
                                    wid == window_id
                                        && now.duration_since(t) < Duration::from_millis(320)
                                        && (p.x - pt.x).abs() <= 6
                                        && (p.y - pt.y).abs() <= 6
                                })
                                .unwrap_or(false);
                            self.last_click = Some((now, pt, window_id));

                            // 点到输入框外先结束输入，文字保持选中，可接着调整
                            if self.text_edit.is_some() {
                                self.commit_text_edit();
                                self.request_redraw_all();
                                return;
                            }

                            let scale = self.owner_scale();
                            let rel = ((pt.x - sel.x) as f32, (pt.y - sel.y) as f32);
                            let edit_drag = |index, handle, moved| {
                                Some(DragMode::EditAnnotation {
                                    window_id,
                                    index,
                                    handle,
                                    last: pt,
                                    moved,
                                })
                            };
                            match self.press_target(pt).unwrap_or(PressTarget::Outside) {
                                PressTarget::AnnotationHandle(idx, handle) => {
                                    self.drag = edit_drag(idx, Some(handle), false);
                                }
                                PressTarget::Annotation(idx) => {
                                    if !(is_double && self.reopen_text(window_id, idx)) {
                                        self.select_annotation(idx);
                                        self.drag = edit_drag(idx, None, false);
                                    }
                                }
                                PressTarget::FrameHandle(handle) => {
                                    self.drag = Some(DragMode::ResizeSelection {
                                        window_id,
                                        handle,
                                        start_cursor: pt,
                                        start_rect: sel,
                                    });
                                }
                                PressTarget::MoveFrame => {
                                    if is_double && self.tool == ToolKind::Select {
                                        self.finish_capture(event_loop, false);
                                        return;
                                    }
                                    self.selected = None;
                                    self.drag = Some(DragMode::MoveSelection {
                                        window_id,
                                        start_cursor: pt,
                                        start_rect: sel,
                                    });
                                }
                                PressTarget::Draw => match self.tool {
                                    ToolKind::Text => {
                                        let size = self.size_for(ToolKind::Text);
                                        self.begin_text_edit(
                                            window_id,
                                            TextEditState {
                                                x: rel.0.max(4.0),
                                                y: rel.1.max(4.0),
                                                text: String::new(),
                                                preedit: String::new(),
                                                font_size: text_font_size(size, scale),
                                                replaces: None,
                                            },
                                        );
                                    }
                                    ToolKind::StepBadge => {
                                        let size = self.size_for(ToolKind::StepBadge);
                                        let idx = self.annotations.push(Annotation::StepBadge {
                                            cx: rel.0,
                                            cy: rel.1,
                                            number: self.annotations.next_step_number(),
                                            color: self.active_color(),
                                            radius: step_badge_radius(size, scale),
                                        });
                                        self.selected = Some(idx);
                                        // 按住不放可直接拖到位，与落点同属一个撤销步骤
                                        self.drag = edit_drag(idx, None, true);
                                    }
                                    ToolKind::Brush => {
                                        self.drag = Some(DragMode::DrawBrush {
                                            window_id,
                                            points: vec![rel],
                                        });
                                    }
                                    tool => {
                                        self.drag = Some(DragMode::DrawShape {
                                            window_id,
                                            tool,
                                            start: rel,
                                            current: rel,
                                        });
                                    }
                                },
                                PressTarget::Outside if self.annotations.is_empty() => {
                                    self.start_new_selection(window_id, pt);
                                }
                                // 已有标注时不允许在外面重新框选，以免误清
                                PressTarget::Outside => self.selected = None,
                            }
                            self.request_redraw_all();
                            return;
                        }

                        // C. 新选区
                        self.commit_text_edit();
                        if self.annotations.is_empty() {
                            self.start_new_selection(window_id, pt);
                            self.request_redraw_all();
                        }
                    }
                    ElementState::Released => {
                        if self
                            .drag
                            .as_ref()
                            .is_some_and(|d| d.window_id() != window_id)
                        {
                            return;
                        }
                        let scale = self.owner_scale();
                        let draft_before_drop = self.draft_annotation(scale);
                        let Some(drag) = self.drag.take() else {
                            return;
                        };
                        match drag {
                            DragMode::NewSelection {
                                moved,
                                snap_fallback,
                                ..
                            } if self.options.instant => {
                                self.selection =
                                    instant_selection(moved, self.selection, snap_fallback);
                                self.owner = self.selection.map(|_| window_id);
                                if self.selection.is_some() {
                                    self.finish_capture(event_loop, false);
                                    return;
                                }
                                self.refresh_hover_snap(window_id, pt, true);
                            }
                            DragMode::NewSelection {
                                moved: false,
                                snap_fallback: Some(rect),
                                ..
                            } => {
                                self.owner = Some(window_id);
                                self.selection = Some(rect);
                            }
                            DragMode::NewSelection { moved: false, .. } => {
                                // 未拖动时保留已有选区；仅当原本无选区时保持空闲。
                                if self.owner.is_none() {
                                    self.selection = None;
                                }
                            }
                            DragMode::DrawShape {
                                start: (x0, y0),
                                current: (x1, y1),
                                ..
                            } => {
                                if (x1 - x0).hypot(y1 - y0) >= 4.0
                                    && let Some(a) = draft_before_drop
                                {
                                    self.selected = Some(self.annotations.push(a));
                                } else {
                                    self.click_select(self.cursor_pos);
                                }
                            }
                            DragMode::DrawBrush { .. } => match draft_before_drop {
                                Some(a) => self.selected = Some(self.annotations.push(a)),
                                None => self.click_select(self.cursor_pos),
                            },
                            _ => {}
                        }
                        self.request_redraw_all();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let cmd = self.modifiers.super_key() || self.modifiers.control_key();
                let active_cursor_wid = self.cursor_window.unwrap_or(window_id);

                if is_redo_shortcut(&event.logical_key, cmd, self.modifiers.shift_key()) {
                    self.redo();
                    return;
                }

                if self.text_edit.is_some() {
                    match event.logical_key {
                        Key::Named(NamedKey::Escape) => {
                            self.commit_text_edit();
                            self.request_redraw_all();
                            return;
                        }
                        Key::Named(NamedKey::Enter) => {
                            if self.modifiers.shift_key() {
                                if let Some(edit) = self.text_edit.as_mut() {
                                    edit.text.push('\n');
                                }
                                self.sync_ime_cursor(window_id);
                            } else {
                                self.commit_text_edit();
                            }
                            self.request_redraw_all();
                            return;
                        }
                        Key::Named(NamedKey::Backspace) => {
                            if let Some(edit) = self.text_edit.as_mut()
                                && edit.preedit.is_empty()
                            {
                                edit.text.pop();
                            }
                            self.sync_ime_cursor(window_id);
                            self.request_redraw_all();
                            return;
                        }
                        Key::Character(ref ch) if cmd && ch.eq_ignore_ascii_case("v") => {
                            if let Some(pasted) = clipboard::read_text() {
                                if let Some(edit) = self.text_edit.as_mut() {
                                    edit.text.push_str(&pasted.replace("\r\n", "\n"));
                                }
                                self.sync_ime_cursor(window_id);
                                self.request_redraw_all();
                            }
                            return;
                        }
                        _ => {
                            if !cmd && let Some(txt) = &event.text {
                                let printable: String =
                                    txt.chars().filter(|c| !c.is_control()).collect();
                                if !printable.is_empty() {
                                    if let Some(edit) = self.text_edit.as_mut()
                                        && edit.preedit.is_empty()
                                    {
                                        edit.text.push_str(&printable);
                                    }
                                    self.sync_ime_cursor(window_id);
                                    self.request_redraw_all();
                                }
                            }
                            return;
                        }
                    }
                }

                match event.logical_key {
                    // 正在标注时先退回移动选区的状态，再按一次才取消截图
                    Key::Named(NamedKey::Escape)
                        if self.selected.is_some() || self.tool != ToolKind::Select =>
                    {
                        self.selected = None;
                        self.tool = ToolKind::Select;
                        self.drag = None;
                        self.request_redraw_all();
                    }
                    Key::Named(NamedKey::Delete | NamedKey::Backspace) => self.delete_selected(),
                    Key::Named(NamedKey::Escape) => {
                        self.outcome = Some(InteractiveOutcome::Cancelled);
                        event_loop.exit();
                    }
                    Key::Named(NamedKey::Tab) if self.owner.is_none() => {
                        self.control_snap_enabled = !self.control_snap_enabled;
                        self.refresh_hover_snap(active_cursor_wid, self.cursor_pos, true);
                        self.request_redraw_all();
                    }
                    Key::Named(NamedKey::Enter) => {
                        if self.selection.is_some() {
                            self.finish_capture(event_loop, false);
                        } else if let Some((wid, rect, _)) = self.hovered_control.clone() {
                            self.owner = Some(wid);
                            self.selection = Some(rect);
                            self.finish_capture(event_loop, false);
                        } else if let Some((wid, sw)) = self.hovered_window.clone() {
                            self.owner = Some(wid);
                            self.selection = Some(sw.rect);
                            self.finish_capture(event_loop, false);
                        }
                    }
                    Key::Character(ref ch) => {
                        let c = ch.to_ascii_lowercase();
                        match c.as_str() {
                            "c" if self.selection.is_none() => {
                                if let Some(pane) = self.panes.get(&active_cursor_wid) {
                                    let (r, g, b) =
                                        pane.pixel_rgb(self.cursor_pos.x, self.cursor_pos.y);
                                    let hex = format!("#{r:02X}{g:02X}{b:02X}");
                                    let copied = if self.options.copy_to_clipboard {
                                        match clipboard::copy_text(&hex) {
                                            Ok(()) => true,
                                            Err(err) => {
                                                self.error = Some(AppError::capture(err));
                                                event_loop.exit();
                                                return;
                                            }
                                        }
                                    } else {
                                        false
                                    };
                                    self.outcome = Some(InteractiveOutcome::ColorCopied {
                                        hex,
                                        copied_to_clipboard: copied,
                                    });
                                    event_loop.exit();
                                }
                            }
                            "v" => {
                                self.commit_text_edit();
                                self.tool = ToolKind::Select;
                                self.request_redraw_all();
                            }
                            "1" => self.toggle_tool(ToolKind::Rect),
                            "2" => self.toggle_tool(ToolKind::Ellipse),
                            "3" => self.toggle_tool(ToolKind::Arrow),
                            "4" => self.toggle_tool(ToolKind::Brush),
                            "5" => self.toggle_tool(ToolKind::Mosaic),
                            "6" => self.toggle_tool(ToolKind::StepBadge),
                            "7" | "t" if self.selection.is_some() => {
                                self.toggle_tool(ToolKind::Text)
                            }
                            "f" if self.selection.is_some() => {
                                self.finish_capture(event_loop, true);
                            }
                            "r" => self.set_color(self.color_idx + 1),
                            "p" => {
                                if self.modifiers.shift_key() {
                                    self.beautify_preset = self.beautify_preset.next();
                                    self.beautify_enabled = true;
                                } else {
                                    self.beautify_enabled = !self.beautify_enabled;
                                }
                                self.request_redraw_all();
                            }
                            "[" | "]" => {
                                let step = if c == "[" { -1.0 } else { 1.0 };
                                let level = self.size_for(self.active_kind()) + step;
                                self.set_size(level, true);
                                self.request_redraw_all();
                            }
                            "z" if cmd || self.selection.is_some() => self.undo(),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl OverlayApp {
    /// 绘制工具下单击（未拖动）：点中标注则选中，点空白则取消选中。
    fn click_select(&mut self, pt: Point) {
        let hit = self.selection.and_then(|frame| {
            EditContext {
                frame,
                scale: self.owner_scale(),
                tool: self.tool,
                annotations: &self.annotations.items,
                selected: None,
            }
            .annotation_at(pt)
        });
        self.selected = None;
        if let Some(idx) = hit {
            self.select_annotation(idx);
        }
    }

    /// 开始框选；尚无选区时，单击优先吸附控件，其次吸附整窗。
    fn start_new_selection(&mut self, window_id: WindowId, pt: Point) {
        let snap_fallback = if self.owner.is_none() {
            self.hovered_control
                .as_ref()
                .filter(|(wid, r, _)| *wid == window_id && r.contains(pt.x, pt.y))
                .map(|(_, r, _)| *r)
                .or_else(|| {
                    self.hovered_window
                        .as_ref()
                        .filter(|(wid, sw)| *wid == window_id && sw.rect.contains(pt.x, pt.y))
                        .map(|(_, sw)| sw.rect)
                })
        } else {
            None
        };
        self.drag = Some(DragMode::NewSelection {
            window_id,
            start: pt,
            moved: false,
            snap_fallback,
        });
    }

    /// 再次点击当前工具回到选择状态；换成别的绘制工具时，颜色和粗细改为作用于下一笔。
    fn toggle_tool(&mut self, next: ToolKind) {
        if self.options.instant {
            return;
        }
        self.commit_text_edit();
        self.tool = if self.tool == next {
            ToolKind::Select
        } else {
            next
        };
        if self.tool != ToolKind::Select {
            self.selected = None;
        }
        self.request_redraw_all();
    }

    fn handle_toolbar_action(&mut self, action: ToolbarAction, event_loop: &ActiveEventLoop) {
        match action {
            ToolbarAction::Tool(t) => self.toggle_tool(t),
            ToolbarAction::SetColor(idx) => self.set_color(idx),
            // 由鼠标按下分支直接进入拖动，不走单击动作
            ToolbarAction::DragStroke => {}
            ToolbarAction::ToggleBeautify => {
                if self.beautify_enabled {
                    self.beautify_preset = self.beautify_preset.next();
                    if self.beautify_preset == BeautifyPreset::Ocean {
                        self.beautify_enabled = false;
                    }
                } else {
                    self.beautify_enabled = true;
                }
                self.request_redraw_all();
            }
            ToolbarAction::Pin => {
                self.finish_capture(event_loop, true);
            }
            ToolbarAction::Undo => self.undo(),
            ToolbarAction::Cancel => {
                self.outcome = Some(InteractiveOutcome::Cancelled);
                event_loop.exit();
            }
            ToolbarAction::Confirm => {
                self.finish_capture(event_loop, false);
            }
        }
    }
}

/// 隔离标准流拉起独立钉图子进程（Stdio::null() + Windows 禁用句柄继承与隐藏控制台窗），
/// 防止继承父进程 stdout/stderr 管道挂住宿主/MCP；
/// 使用 `--x={x}` 形式确保副屏负坐标被 clap 正确解析，并在 spawn 失败时经 RAII 删除临时图。
fn spawn_detached_pin(png_bytes: &[u8], x: i32, y: i32) -> Result<(), AppError> {
    let exe =
        std::env::current_exe().map_err(|e| AppError::io(format!("无法定位可执行文件: {e}")))?;
    let tmp = create_private_temp_file("foldcap-pin", "png", Some(png_bytes))?;
    let guard = TempFileGuard::new(tmp);
    platform::disable_stdio_inheritance();

    let mut cmd = Command::new(exe);
    cmd.arg("pin")
        .arg("--file")
        .arg(guard.path())
        .arg(format!("--x={x}"))
        .arg(format!("--y={y}"))
        .arg("--delete-after-load")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| AppError::capture(format!("启动钉图子进程失败: {e}")))?;
    // spawn 成功后移交临时文件所有权给钉图子进程（--delete-after-load 负责清理）
    let _ = guard.disarm();
    Ok(())
}

/// 启动原生零 WebView 交互式截图遮罩（覆盖所有显示器）。
pub fn run_interactive_capture(
    options: InteractiveOptions,
) -> Result<InteractiveOutcome, AppError> {
    let started_at = Instant::now();
    let (frozen_monitors, grab_ms, windows_ms) = freeze_all_monitors()?;
    let event_loop = platform::event_loop()
        .map_err(|e| AppError::capture(format!("无法创建原生事件循环: {e}")))?;

    let mut app = OverlayApp {
        beautify_enabled: options.beautify,
        beautify_preset: options.beautify_preset,
        options,
        frozen_monitors,
        grab_ms,
        windows_ms,
        started_at,
        overlay_ready_ms: None,
        process_start_to_overlay_ms: None,
        panes: HashMap::new(),
        #[cfg(windows)]
        presented: std::collections::HashSet::new(),
        #[cfg(windows)]
        bench: std::env::var("FOLDCAP_BENCH").as_deref() == Ok("1"),
        #[cfg(windows)]
        app_names: HashMap::new(),
        owner: None,
        selection: None,
        hovered_window: None,
        hovered_control: None,
        control_snap_enabled: true,
        last_ax_probe: (Instant::now(), Point { x: -1, y: -1 }),
        cursor_window: None,
        cursor_pos: Point { x: 0, y: 0 },
        tool: ToolKind::Select,
        color_idx: 0,
        sizes: [SIZE_DEFAULT; 4],
        annotations: AnnotationStack::default(),
        selected: None,
        text_edit: None,
        drag: None,
        modifiers: ModifiersState::empty(),
        last_click: None,
        hovered_toolbar_btn: None,
        toolbar_cache: ToolbarCache::default(),
        outcome: None,
        error: None,
    };

    event_loop
        .run_app(&mut app)
        .map_err(|e| AppError::capture(format!("交互截图事件循环异常: {e}")))?;

    if let Some(err) = app.error {
        return Err(err);
    }
    Ok(app.outcome.unwrap_or(InteractiveOutcome::Cancelled))
}

/// 选中标注的外框与控制点。只画在遮罩上，不会进入导出图。
fn draw_annotation_outline(
    buf: &mut [u32],
    bw: usize,
    bh: usize,
    frame: Rect,
    a: &Annotation,
    scale: f32,
) {
    const ACCENT: u32 = 0x0025_63EB;
    let handles = a.handles();
    // 箭头和矩形只显示控制点：外框对箭头没有意义，对矩形会盖住它自己的线条
    if !matches!(a.tool(), ToolKind::Arrow | ToolKind::Rect) {
        let (l, t, r, b) = a.bounds();
        let grow = if handles.is_empty() { 5.0 * scale } else { 0.0 };
        let corner = |x: f32, y: f32| Point {
            x: frame.x + x.round() as i32,
            y: frame.y + y.round() as i32,
        };
        let rect = Rect::from_points(corner(l - grow, t - grow), corner(r + grow, b + grow));
        draw_rect_outline_xrgb(buf, bw, bh, rect, scale.round().max(1.0) as i32, ACCENT);
    }
    let r = 5.0 * scale;
    let side = (r * 2.0).ceil() as u32 + 4;
    let center = side as f32 * 0.5;
    let Some(mut dot) = Pixmap::new(side, side) else {
        return;
    };
    if let Some(path) = PathBuilder::from_circle(center, center, r) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(Color::WHITE);
        dot.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        paint.set_color(Color::from_rgba8(37, 99, 235, 255));
        let stroke = Stroke {
            width: 1.5 * scale,
            ..Stroke::default()
        };
        dot.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
    for (x, y) in handles {
        let (x, y) = (frame.x as f32 + x - center, frame.y as f32 + y - center);
        blit_pixmap(buf, bw, bh, &dot, x.round() as i32, y.round() as i32);
    }
}

fn draw_active_text_editor(pixmap: &mut Pixmap, edit: &TextEditState, color: Color, scale: f32) {
    let combined = format!("{}{}", edit.text, edit.preedit);
    let (tw, th) = measure_multiline_text(&combined, edit.font_size);
    let pad = 6.0 * scale;
    let bx = (edit.x - pad).max(1.0);
    let by = (edit.y - pad).max(1.0);
    let bw = (tw + pad * 2.0 + 8.0 * scale).max(48.0 * scale);
    let bh = (th + pad * 2.0).max(edit.font_size + pad * 2.0);

    if let Some(path) = rounded_rect_path(bx, by, bw, bh, 5.0 * scale) {
        let mut bg = Paint::default();
        bg.set_color(Color::from_rgba8(15, 23, 42, 130));
        bg.anti_alias = true;
        pixmap.fill_path(&path, &bg, FillRule::Winding, Transform::identity(), None);

        let mut border = Paint::default();
        border.set_color(Color::from_rgba8(56, 189, 248, 230));
        border.anti_alias = true;
        pixmap.stroke_path(
            &path,
            &border,
            &Stroke {
                width: 1.5 * scale,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }

    draw_multiline_text_annotation(pixmap, edit.x, edit.y, &combined, color, edit.font_size);

    let lines: Vec<&str> = combined.split('\n').collect();
    let last_line = lines.last().copied().unwrap_or("");
    let line_h = (edit.font_size * 1.32).ceil();
    let (lw, _) = measure_text(last_line, edit.font_size);
    let caret_x = edit.x + lw + 2.0;
    let caret_y = edit.y + (lines.len().saturating_sub(1)) as f32 * line_h;

    let mut caret_paint = Paint::default();
    caret_paint.set_color(Color::WHITE);
    if let Some(r) = SkRect::from_xywh(caret_x, caret_y, 2.0 * scale, edit.font_size * 1.05) {
        pixmap.fill_rect(r, &caret_paint, Transform::identity(), None);
    }

    if !edit.preedit.is_empty() {
        let (pw, _) = measure_text(&edit.preedit, edit.font_size);
        let ux = (caret_x - pw - 2.0).max(edit.x);
        let uy = caret_y + edit.font_size * 1.05;
        let mut u_paint = Paint::default();
        u_paint.set_color(Color::from_rgba8(56, 189, 248, 255));
        if let Some(r) = SkRect::from_xywh(ux, uy, pw.max(6.0), 2.0 * scale) {
            pixmap.fill_rect(r, &u_paint, Transform::identity(), None);
        }
    }
}

fn handle_cursor(h: ResizeHandle) -> CursorIcon {
    match h {
        ResizeHandle::NorthWest | ResizeHandle::SouthEast => CursorIcon::NwseResize,
        ResizeHandle::NorthEast | ResizeHandle::SouthWest => CursorIcon::NeswResize,
        ResizeHandle::North | ResizeHandle::South => CursorIcon::NsResize,
        ResizeHandle::East | ResizeHandle::West => CursorIcon::EwResize,
    }
}

fn sample_xrgb(bright: &[u32], sw: u32, sh: u32, x: i32, y: i32) -> (u8, u8, u8) {
    if sw == 0 || sh == 0 || bright.is_empty() {
        return (0, 0, 0);
    }
    let cx = x.clamp(0, sw as i32 - 1) as usize;
    let cy = y.clamp(0, sh as i32 - 1) as usize;
    let px = bright[cy * sw as usize + cx];
    (
        ((px >> 16) & 0xff) as u8,
        ((px >> 8) & 0xff) as u8,
        (px & 0xff) as u8,
    )
}

fn fill_rect_xrgb(buf: &mut [u32], bw: usize, bh: usize, rect: Rect, color: u32) {
    let clamped = rect.clamp_to(bw as u32, bh as u32);
    let x0 = clamped.x as usize;
    let y0 = clamped.y as usize;
    let rw = clamped.width as usize;
    let rh = clamped.height as usize;
    for y in y0..(y0 + rh) {
        let row = &mut buf[y * bw + x0..y * bw + x0 + rw];
        row.fill(color);
    }
}

fn draw_rect_outline_xrgb(buf: &mut [u32], bw: usize, bh: usize, rect: Rect, t: i32, color: u32) {
    fill_rect_xrgb(
        buf,
        bw,
        bh,
        Rect::new(rect.x, rect.y, rect.width, t as u32),
        color,
    );
    fill_rect_xrgb(
        buf,
        bw,
        bh,
        Rect::new(rect.x, rect.bottom() - t, rect.width, t as u32),
        color,
    );
    fill_rect_xrgb(
        buf,
        bw,
        bh,
        Rect::new(rect.x, rect.y, t as u32, rect.height),
        color,
    );
    fill_rect_xrgb(
        buf,
        bw,
        bh,
        Rect::new(rect.right() - t, rect.y, t as u32, rect.height),
        color,
    );
}

fn blit_pixmap(buf: &mut [u32], bw: usize, bh: usize, pm: &Pixmap, dst_x: i32, dst_y: i32) {
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let src = pm.data();
    for sy in 0..ph {
        let dy = dst_y + sy;
        if dy < 0 || dy >= bh as i32 {
            continue;
        }
        let dst_row = dy as usize * bw;
        let src_row = sy as usize * pw as usize;
        for sx in 0..pw {
            let dx = dst_x + sx;
            if dx < 0 || dx >= bw as i32 {
                continue;
            }
            let si = (src_row + sx as usize) * 4;
            let a = src[si + 3] as u32;
            if a == 0 {
                continue;
            }
            let r = src[si] as u32;
            let g = src[si + 1] as u32;
            let b = src[si + 2] as u32;
            let di = dst_row + dx as usize;
            if a == 255 {
                buf[di] = (r << 16) | (g << 8) | b;
            } else {
                let inv = 255 - a;
                let dst = buf[di];
                let dr = (dst >> 16) & 0xff;
                let dg = (dst >> 8) & 0xff;
                let db = dst & 0xff;
                let or = (r + ((dr * inv + 127) / 255)).min(255);
                let og = (g + ((dg * inv + 127) / 255)).min(255);
                let ob = (b + ((db * inv + 127) / 255)).min(255);
                buf[di] = (or << 16) | (og << 8) | ob;
            }
        }
    }
}

fn draw_pill_badge(buf: &mut [u32], bw: usize, bh: usize, text: &str, x: i32, y: i32, scale: f32) {
    let font_px = 13.0 * scale;
    let (tw, th) = measure_text(text, font_px);
    let pad_x = 10.0 * scale;
    let pad_y = 5.0 * scale;
    let pw = (tw + pad_x * 2.0).ceil().max(24.0) as u32;
    let ph = (th + pad_y * 2.0).ceil().max(20.0) as u32;
    let Some(mut pm) = Pixmap::new(pw, ph) else {
        return;
    };

    if let Some(path) = rounded_rect_path(0.0, 0.0, pw as f32, ph as f32, 6.0 * scale) {
        let mut bg = Paint::default();
        bg.set_color(Color::from_rgba8(15, 23, 42, 224));
        bg.anti_alias = true;
        pm.fill_path(&path, &bg, FillRule::Winding, Transform::identity(), None);
        let mut border = Paint::default();
        border.set_color(Color::from_rgba8(255, 255, 255, 40));
        border.anti_alias = true;
        pm.stroke_path(
            &path,
            &border,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    draw_text(&mut pm, text, pad_x, pad_y, font_px, Color::WHITE);

    let cx = x.clamp(8, (bw as i32 - pw as i32 - 8).max(8));
    let cy = y.clamp(8, (bh as i32 - ph as i32 - 8).max(8));
    blit_pixmap(buf, bw, bh, &pm, cx, cy);
}

#[allow(clippy::too_many_arguments)]
fn draw_magnifier(
    buf: &mut [u32],
    bw: usize,
    bh: usize,
    bright: &[u32],
    sw: u32,
    sh: u32,
    scale: f32,
    cursor: Point,
) {
    let s = scale.max(1.0);
    let cells = 13_i32;
    let half = cells / 2;
    let cell_px = (9.0 * s).round().max(8.0) as i32;
    let grid_side = cells * cell_px;
    let footer_h = (42.0 * s).round() as i32;
    let box_w = grid_side + 4;
    let box_h = grid_side + footer_h + 4;
    let offset = (20.0 * s).round() as i32;

    let mut bx = cursor.x + offset;
    let mut by = cursor.y + offset;
    if bx + box_w > bw as i32 - 8 {
        bx = cursor.x - offset - box_w;
    }
    if by + box_h > bh as i32 - 8 {
        by = cursor.y - offset - box_h;
    }
    bx = bx.clamp(8, (bw as i32 - box_w - 8).max(8));
    by = by.clamp(8, (bh as i32 - box_h - 8).max(8));

    fill_rect_xrgb(
        buf,
        bw,
        bh,
        Rect::new(bx, by, box_w as u32, box_h as u32),
        0x001E293B,
    );
    draw_rect_outline_xrgb(
        buf,
        bw,
        bh,
        Rect::new(bx, by, box_w as u32, box_h as u32),
        2,
        0x0064748B,
    );

    for dy in -half..=half {
        for dx in -half..=half {
            let (r, g, b) = sample_xrgb(bright, sw, sh, cursor.x + dx, cursor.y + dy);
            let col = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            let px = bx + 2 + (dx + half) * cell_px;
            let py = by + 2 + (dy + half) * cell_px;
            fill_rect_xrgb(
                buf,
                bw,
                bh,
                Rect::new(px, py, cell_px as u32, cell_px as u32),
                col,
            );
        }
    }

    let cx = bx + 2 + half * cell_px;
    let cy = by + 2 + half * cell_px;
    draw_rect_outline_xrgb(
        buf,
        bw,
        bh,
        Rect::new(cx, cy, cell_px as u32, cell_px as u32),
        2,
        0x0038BDF8,
    );

    let (r, g, b) = sample_xrgb(bright, sw, sh, cursor.x, cursor.y);
    let line1 = format!("({}, {})  #{r:02X}{g:02X}{b:02X}", cursor.x, cursor.y);
    let line2 = format!("RGB({r},{g},{b})  [C]复制");

    if let Some(mut footer) = Pixmap::new(grid_side as u32, footer_h as u32) {
        let mut bg = Paint::default();
        bg.set_color(Color::from_rgba8(15, 23, 42, 240));
        if let Some(rect) = SkRect::from_xywh(0.0, 0.0, grid_side as f32, footer_h as f32) {
            footer.fill_rect(rect, &bg, Transform::identity(), None);
        }
        let mut swatch = Paint::default();
        swatch.set_color(Color::from_rgba8(r, g, b, 255));
        if let Some(sr) = SkRect::from_xywh(6.0 * s, 6.0 * s, 10.0 * s, 10.0 * s) {
            footer.fill_rect(sr, &swatch, Transform::identity(), None);
        }
        draw_text(
            &mut footer,
            &line1,
            20.0 * s,
            4.0 * s,
            11.0 * s,
            Color::WHITE,
        );
        draw_text(
            &mut footer,
            &line2,
            6.0 * s,
            21.0 * s,
            10.5 * s,
            Color::from_rgba8(148, 163, 184, 255),
        );
        blit_pixmap(buf, bw, bh, &footer, bx + 2, by + 2 + grid_side);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redo_shortcuts_leave_undo_and_typing_alone() {
        let z = Key::Character("Z".into());
        let y = Key::Character("y".into());
        assert!(is_redo_shortcut(&z, true, true));
        assert!(is_redo_shortcut(&y, true, false));
        assert!(!is_redo_shortcut(&z, true, false));
        assert!(!is_redo_shortcut(&z, false, true));
        assert!(!is_redo_shortcut(&y, false, false));
    }

    #[test]
    fn instant_click_requires_a_snap_target() {
        assert!(!InteractiveOptions::default().instant);
        let window = Some(Rect::new(10, 20, 800, 600));
        assert_eq!(instant_selection(false, None, window), window);
        assert_eq!(instant_selection(false, window, None), None);
        assert_eq!(
            instant_selection(false, None, Some(Rect::new(0, 0, 1, 8))),
            None
        );
    }

    #[test]
    fn instant_drag_never_falls_back_to_a_window() {
        let window = Some(Rect::new(10, 20, 800, 600));
        let selection = Some(Rect::new(30, 40, 2, 2));
        assert_eq!(instant_selection(true, selection, window), selection);
        assert_eq!(instant_selection(true, selection, None), selection);
        for (w, h) in [(0, 30), (30, 0), (1, 20), (20, 1)] {
            assert_eq!(
                instant_selection(true, Some(Rect::new(0, 0, w, h)), window),
                None
            );
        }
    }
}
