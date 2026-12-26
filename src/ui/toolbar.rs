//! 选区功能条：主条（标注工具 | 撤销与输出）+ 副条（尺寸、颜色、美化胶囊）。
//! 只负责布局与绘制，不依赖窗口系统，便于单测。

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::core::annotate::{MosaicShape, MosaicStyle, RgbaColor, SIZE_MAX, SIZE_MIN, ToolKind};
use crate::core::beautify::{BeautifyPreset, rounded_rect_path};
use crate::core::geometry::Rect;
use crate::core::text::{draw_text, measure_text};
use crate::ui::icons::{IconKind, draw_icon};

const LABEL_PX: f32 = 13.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    Tool(ToolKind),
    SetColor(usize),
    SetMosaicShape(MosaicShape),
    SetMosaicStyle(MosaicStyle),
    /// 按下后进入拖动，数值由 [`ToolbarLayout::stroke_at`] 换算。
    DragStroke,
    ToggleBeautify,
    Pin,
    Undo,
    Cancel,
    Confirm,
}

#[derive(Debug, Clone, PartialEq)]
enum ItemContent {
    Icon(IconKind),
    SmallIcon(IconKind),
    Swatch(RgbaColor),
    StrokeSlider,
    IconLabel(IconKind, String),
}

#[derive(Debug, Clone)]
pub struct ToolbarItem {
    pub rect: Rect,
    pub action: ToolbarAction,
    pub tooltip: &'static str,
    content: ItemContent,
}

/// 绘制功能条所需的界面状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolbarState<'a> {
    pub scale: f32,
    pub surface: (u32, u32),
    pub selection: Rect,
    /// 导出图片的像素尺寸，用于尺寸胶囊。
    pub image_size: (u32, u32),
    pub tool: ToolKind,
    pub palette: &'a [RgbaColor],
    pub color_idx: usize,
    /// 正在使用马赛克或选中了马赛克时，副条以形状与样式代替颜色
    pub mosaic: Option<(MosaicShape, MosaicStyle)>,
    pub stroke_width: f32,
    pub beautify: Option<BeautifyPreset>,
    pub can_undo: bool,
}

#[derive(Debug, Clone)]
pub struct ToolbarLayout {
    pub items: Vec<ToolbarItem>,
    /// 主条与各胶囊的底板；底板空白处同样拦截点击，避免误触下方选区。
    panels: Vec<Rect>,
    separator: Rect,
    /// 粗细滑轨：左端为最细，右端为最粗。
    stroke_track: Rect,
    size_label: String,
    bounds: Rect,
}

const TOOLS: [(ToolKind, IconKind, &str); 8] = [
    (ToolKind::Select, IconKind::Select, "选择与移动 [V]"),
    (ToolKind::Rect, IconKind::Rect, "矩形 [1]"),
    (ToolKind::Ellipse, IconKind::Ellipse, "椭圆 [2]"),
    (ToolKind::Arrow, IconKind::Arrow, "箭头 [3]"),
    (ToolKind::Brush, IconKind::Brush, "画笔 [4]"),
    (ToolKind::Mosaic, IconKind::Mosaic, "马赛克 [5]"),
    (ToolKind::StepBadge, IconKind::StepBadge, "步骤序号 [6]"),
    (ToolKind::Text, IconKind::Text, "文字 [T/7]"),
];

const MOSAIC_SHAPES: [(ToolbarAction, IconKind, &str); 2] = [
    (
        ToolbarAction::SetMosaicShape(MosaicShape::Rect),
        IconKind::Rect,
        "矩形区域",
    ),
    (
        ToolbarAction::SetMosaicShape(MosaicShape::Ellipse),
        IconKind::Ellipse,
        "椭圆区域",
    ),
];

const MOSAIC_STYLES: [(ToolbarAction, IconKind, &str); 2] = [
    (
        ToolbarAction::SetMosaicStyle(MosaicStyle::Pixel),
        IconKind::Mosaic,
        "方格马赛克",
    ),
    (
        ToolbarAction::SetMosaicStyle(MosaicStyle::Stripe),
        IconKind::Stripe,
        "斜纹马赛克",
    ),
];

const ACTIONS: [(ToolbarAction, IconKind, &str); 4] = [
    (ToolbarAction::Undo, IconKind::Undo, "撤销 [Z]"),
    (ToolbarAction::Pin, IconKind::Pin, "悬浮钉图 [F]"),
    (ToolbarAction::Cancel, IconKind::Cancel, "取消 [Esc]"),
    (
        ToolbarAction::Confirm,
        IconKind::Confirm,
        "确认并复制 [Enter]",
    ),
];

fn beautify_label(preset: Option<BeautifyPreset>) -> &'static str {
    match preset {
        None => "无美化",
        Some(BeautifyPreset::Ocean) => "海洋",
        Some(BeautifyPreset::Sunset) => "日落",
        Some(BeautifyPreset::Aurora) => "极光",
        Some(BeautifyPreset::Slate) => "岩灰",
    }
}

fn shadow_bleed(scale: f32) -> i32 {
    (12.0 * scale.max(1.0)).ceil() as i32
}

impl ToolbarLayout {
    pub fn new(state: &ToolbarState) -> Self {
        let s = state.scale.max(1.0);
        let px = |v: f32| (v * s).round() as i32;
        let (btn, gap, pad) = (px(34.0), px(4.0), px(6.0));
        let (main_h, sub_h, row_gap) = (px(44.0), px(30.0), px(6.0));
        let sep_w = px(13.0);
        let margin = px(10.0);

        // 主条宽度：工具组 + 分隔 + 操作组
        let group_w = |n: usize| n as i32 * btn + (n as i32 - 1) * gap;
        let main_w = pad * 2 + group_w(TOOLS.len()) + sep_w + group_w(ACTIONS.len());
        let block_h = main_h + row_gap + sub_h;

        // 副条宽度：尺寸 | 颜色（马赛克为形状与样式）| 粗细 | 美化
        let label_pad = px(11.0);
        let text_w = |t: &str| measure_text(t, LABEL_PX * s).0.ceil() as i32;
        let size_label = format!("{} × {}", state.image_size.0, state.image_size.1);
        let size_w = text_w(&size_label) + label_pad * 2;
        let (swatch, color_pad) = (px(24.0), px(5.0));
        let colors_w = color_pad * 2 + swatch * state.palette.len() as i32;
        let (option, option_pad) = (px(32.0), px(3.0));
        let options_w = option_pad * 2 + option * 2;
        let middle_w = if state.mosaic.is_some() {
            options_w * 2 + row_gap
        } else {
            colors_w
        };
        let track_w = px(52.0);
        // 数字区按最宽的两位数预留，拖动时胶囊宽度不变
        let stroke_w = label_pad + track_w + px(13.0) + text_w("12") + label_pad;
        let beautify_text = beautify_label(state.beautify).to_string();
        let beautify_w = px(30.0) + text_w(&beautify_text) + label_pad;
        let sub_w = size_w + middle_w + stroke_w + beautify_w + row_gap * 3;

        let (sw, sh) = (state.surface.0 as i32, state.surface.1 as i32);
        let sel = state.selection;
        let block_w = main_w.max(sub_w);
        let x = (sel.right() - block_w).clamp(margin, (sw - block_w - margin).max(margin));
        // 主条始终贴近选区：放下方时副条在下，放上方时副条在上。
        let (main_y, sub_y) = if sel.bottom() + margin + block_h <= sh {
            let y = sel.bottom() + margin;
            (y, y + main_h + row_gap)
        } else if sel.y - margin - block_h >= 0 {
            let y = sel.y - margin - main_h;
            (y, y - row_gap - sub_h)
        } else {
            let y = (sel.bottom() - margin - block_h)
                .min(sh - margin - block_h)
                .max(margin);
            (y, y + main_h + row_gap)
        };

        let mut items = Vec::with_capacity(TOOLS.len() + ACTIONS.len() + state.palette.len() + 1);
        let mut panels = vec![Rect::new(x, main_y, main_w as u32, main_h as u32)];

        let btn_y = main_y + (main_h - btn) / 2;
        let mut cx = x + pad;
        for (tool, icon, tooltip) in TOOLS {
            items.push(ToolbarItem {
                rect: Rect::new(cx, btn_y, btn as u32, btn as u32),
                action: ToolbarAction::Tool(tool),
                tooltip,
                content: ItemContent::Icon(icon),
            });
            cx += btn + gap;
        }
        cx -= gap;
        let sep_h = px(20.0);
        let separator = Rect::new(
            cx + sep_w / 2,
            main_y + (main_h - sep_h) / 2,
            px(1.0).max(1) as u32,
            sep_h as u32,
        );
        cx += sep_w;
        for (action, icon, tooltip) in ACTIONS {
            items.push(ToolbarItem {
                rect: Rect::new(cx, btn_y, btn as u32, btn as u32),
                action,
                tooltip,
                content: ItemContent::Icon(icon),
            });
            cx += btn + gap;
        }

        let mut sx = x;
        panels.push(Rect::new(sx, sub_y, size_w as u32, sub_h as u32));
        sx += size_w + row_gap;

        if state.mosaic.is_some() {
            for group in [MOSAIC_SHAPES, MOSAIC_STYLES] {
                panels.push(Rect::new(sx, sub_y, options_w as u32, sub_h as u32));
                for (idx, (action, icon, tooltip)) in group.into_iter().enumerate() {
                    items.push(ToolbarItem {
                        rect: Rect::new(
                            sx + option_pad + option * idx as i32,
                            sub_y + option_pad,
                            option as u32,
                            (sub_h - option_pad * 2) as u32,
                        ),
                        action,
                        tooltip,
                        content: ItemContent::SmallIcon(icon),
                    });
                }
                sx += options_w + row_gap;
            }
        } else {
            panels.push(Rect::new(sx, sub_y, colors_w as u32, sub_h as u32));
            for (idx, color) in state.palette.iter().enumerate() {
                items.push(ToolbarItem {
                    rect: Rect::new(
                        sx + color_pad + swatch * idx as i32,
                        sub_y,
                        swatch as u32,
                        sub_h as u32,
                    ),
                    action: ToolbarAction::SetColor(idx),
                    tooltip: "颜色 [R]",
                    content: ItemContent::Swatch(*color),
                });
            }
            sx += colors_w + row_gap;
        }

        let stroke_rect = Rect::new(sx, sub_y, stroke_w as u32, sub_h as u32);
        let stroke_track = Rect::new(sx + label_pad, sub_y, track_w as u32, sub_h as u32);
        panels.push(stroke_rect);
        items.push(ToolbarItem {
            rect: stroke_rect,
            action: ToolbarAction::DragStroke,
            tooltip: "粗细与大小，左右拖动或按 [ 和 ]",
            content: ItemContent::StrokeSlider,
        });
        sx += stroke_w + row_gap;

        let beautify_rect = Rect::new(sx, sub_y, beautify_w as u32, sub_h as u32);
        panels.push(beautify_rect);
        items.push(ToolbarItem {
            rect: beautify_rect,
            action: ToolbarAction::ToggleBeautify,
            tooltip: "圆角阴影美化 [P]，点击切换主题",
            content: ItemContent::IconLabel(IconKind::Beautify, beautify_text),
        });

        let bounds = Rect::new(x, main_y.min(sub_y), block_w as u32, block_h as u32);
        Self {
            items,
            panels,
            separator,
            stroke_track,
            size_label,
            bounds,
        }
    }

    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().position(|i| i.rect.contains(x, y))
    }

    pub fn covers(&self, x: i32, y: i32) -> bool {
        self.panels.iter().any(|p| p.contains(x, y))
    }

    /// 滑轨横坐标对应的线条粗细，取整并限制在可调范围内。
    pub fn stroke_at(&self, x: i32) -> f32 {
        let t = (x - self.stroke_track.x) as f32 / self.stroke_track.width.max(1) as f32;
        (SIZE_MIN + t * (SIZE_MAX - SIZE_MIN))
            .round()
            .clamp(SIZE_MIN, SIZE_MAX)
    }

    /// 提示气泡的左上角：优先放整块功能条下方，放不下则放上方，不遮挡副条。
    pub fn tooltip_origin(&self, idx: usize, state: &ToolbarState) -> Option<(i32, i32)> {
        let item = self.items.get(idx)?;
        let s = state.scale.max(1.0);
        let (tw, th) = measure_text(item.tooltip, LABEL_PX * s);
        let tip_w = tw + 20.0 * s;
        let tip_h = (th + 10.0 * s).ceil() as i32;
        let gap = (6.0 * s).round() as i32;
        let x = item.rect.x as f32 + item.rect.width as f32 * 0.5 - tip_w * 0.5;
        let below = self.bounds.bottom() + gap;
        let y = if below + tip_h + gap <= state.surface.1 as i32 {
            below
        } else {
            self.bounds.y - gap - tip_h
        };
        Some((x.round() as i32, y))
    }

    /// 位图左上角在画面中的位置，四周留出投影的范围。
    fn origin(&self, scale: f32) -> (i32, i32) {
        let bleed = shadow_bleed(scale);
        (self.bounds.x - bleed, self.bounds.y - bleed)
    }

    fn render(&self, state: &ToolbarState, hovered: Option<usize>) -> Option<Pixmap> {
        let s = state.scale.max(1.0);
        let bleed = shadow_bleed(s);
        let (ox, oy) = self.origin(s);
        let mut pm = Pixmap::new(
            self.bounds.width + bleed as u32 * 2,
            self.bounds.height + bleed as u32 * 2,
        )?;
        let local = |r: Rect| {
            (
                (r.x - ox) as f32,
                (r.y - oy) as f32,
                r.width as f32,
                r.height as f32,
            )
        };

        let radius = |idx: usize| if idx == 0 { 12.0 * s } else { 9.0 * s };
        // 先画完所有投影再画底板，避免胶囊的投影压到相邻底板上
        for (idx, panel) in self.panels.iter().enumerate() {
            draw_shadow(&mut pm, local(*panel), radius(idx), s);
        }
        for (idx, panel) in self.panels.iter().enumerate() {
            draw_panel(&mut pm, local(*panel), radius(idx), s);
        }

        let ink = Color::from_rgba8(38, 42, 51, 255);
        let accent = Color::from_rgba8(37, 99, 235, 255);

        fill_round(
            &mut pm,
            local(self.separator),
            0.0,
            Color::from_rgba8(0, 0, 0, 36),
        );
        let (lx, ly, lw, lh) = local(self.panels[1]);
        draw_label(
            &mut pm,
            &self.size_label,
            lx + 11.0 * s,
            ly,
            (lw, lh),
            s,
            ink,
        );

        for (idx, item) in self.items.iter().enumerate() {
            let (x, y, w, h) = local(item.rect);
            let is_hovered = hovered == Some(idx);
            let selected = match item.action {
                ToolbarAction::Tool(t) => t == state.tool,
                ToolbarAction::ToggleBeautify => state.beautify.is_some(),
                ToolbarAction::SetMosaicShape(v) => state.mosaic.is_some_and(|m| m.0 == v),
                ToolbarAction::SetMosaicStyle(v) => state.mosaic.is_some_and(|m| m.1 == v),
                _ => false,
            };
            let disabled = item.action == ToolbarAction::Undo && !state.can_undo;
            let color = match item.action {
                _ if disabled => Color::from_rgba8(38, 42, 51, 84),
                _ if selected => accent,
                ToolbarAction::Cancel => Color::from_rgba8(229, 62, 62, 255),
                ToolbarAction::Confirm => Color::from_rgba8(22, 150, 72, 255),
                _ => ink,
            };
            let back = if selected {
                Some(Color::from_rgba8(37, 99, 235, 34))
            } else if is_hovered && !disabled {
                Some(Color::from_rgba8(0, 0, 0, 20))
            } else {
                None
            };

            match &item.content {
                ItemContent::Icon(icon) => {
                    if let Some(c) = back {
                        fill_round(&mut pm, (x, y, w, h), 8.0 * s, c);
                    }
                    draw_icon(&mut pm, *icon, x + w * 0.5, y + h * 0.5, 26.0 * s, color);
                }
                ItemContent::SmallIcon(icon) => {
                    if let Some(c) = back {
                        fill_round(&mut pm, (x, y, w, h), 6.5 * s, c);
                    }
                    draw_icon(&mut pm, *icon, x + w * 0.5, y + h * 0.5, 21.0 * s, color);
                }
                ItemContent::Swatch(swatch) => {
                    let ToolbarAction::SetColor(color_idx) = item.action else {
                        continue;
                    };
                    let active = color_idx == state.color_idx % state.palette.len().max(1);
                    draw_swatch(
                        &mut pm,
                        (x + w * 0.5, y + h * 0.5),
                        swatch.to_skia(),
                        active.then_some(accent),
                        is_hovered,
                        s,
                    );
                }
                ItemContent::StrokeSlider => {
                    let track = local(self.stroke_track);
                    draw_stroke_slider(&mut pm, track, state.stroke_width, is_hovered, s, accent);
                    let label = format!("{}", state.stroke_width.round() as i32);
                    let lx = track.0 + track.2 + 13.0 * s;
                    draw_label(&mut pm, &label, lx, y, (w, h), s, ink);
                }
                ItemContent::IconLabel(icon, label) => {
                    if let Some(c) = back {
                        fill_round(&mut pm, (x, y, w, h), 9.0 * s, c);
                    }
                    draw_icon(&mut pm, *icon, x + 17.0 * s, y + h * 0.5, 20.0 * s, color);
                    draw_label(&mut pm, label, x + 30.0 * s, y, (w, h), s, color);
                }
            }
        }
        Some(pm)
    }
}

/// 缓存画好的功能条。移动选区时外观不变，只需换个位置贴图。
#[derive(Default)]
pub struct ToolbarCache {
    key: Option<(ToolbarState<'static>, bool, Option<usize>)>,
    pixmap: Option<Pixmap>,
}

impl ToolbarCache {
    pub fn render(
        &mut self,
        layout: &ToolbarLayout,
        state: &ToolbarState<'static>,
        hovered: Option<usize>,
    ) -> Option<(&Pixmap, i32, i32)> {
        // 位置不影响外观，只有副条在上还是在下会改变
        let look = ToolbarState {
            surface: (0, 0),
            selection: Rect::new(0, 0, 0, 0),
            ..*state
        };
        let sub_above = layout.panels[1].y < layout.panels[0].y;
        let key = Some((look, sub_above, hovered));
        if self.key != key || self.pixmap.is_none() {
            self.pixmap = layout.render(state, hovered);
            self.key = key;
        }
        let (x, y) = layout.origin(state.scale);
        self.pixmap.as_ref().map(|pm| (pm, x, y))
    }
}

fn fill_round(pm: &mut Pixmap, (x, y, w, h): (f32, f32, f32, f32), radius: f32, color: Color) {
    if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// 按到圆角矩形边缘的距离直接写入投影透明度，越远越淡。
/// 须在画任何底板之前调用：投影是纯黑，此时位图只有 alpha 通道有值。
fn draw_shadow(pm: &mut Pixmap, (x, y, w, h): (f32, f32, f32, f32), radius: f32, s: f32) {
    const PEAK: f32 = 0.14;
    let reach = 9.0 * s;
    let y = y + 2.0 * s;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let (inner_w, inner_h) = (w * 0.5 - radius, h * 0.5 - radius);
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let (x0, x1) = (clamp(x - reach, pw), clamp((x + w + reach).ceil(), pw));
    let (y0, y1) = (clamp(y - reach, ph), clamp((y + h + reach).ceil(), ph));
    let data = pm.data_mut();
    for py in y0..y1 {
        let dy = (py as f32 + 0.5 - cy).abs() - inner_h;
        for px in x0..x1 {
            let dx = (px as f32 + 0.5 - cx).abs() - inner_w;
            let distance = if dx > 0.0 && dy > 0.0 {
                (dx * dx + dy * dy).sqrt()
            } else {
                dx.max(dy)
            } - radius;
            if distance >= reach {
                continue;
            }
            let fade = 1.0 - distance.max(0.0) / reach;
            let alpha = PEAK * fade * fade;
            let a = &mut data[(py * pw + px) * 4 + 3];
            *a = (*a as f32 + (255.0 - *a as f32) * alpha).round() as u8;
        }
    }
}

fn draw_panel(pm: &mut Pixmap, (x, y, w, h): (f32, f32, f32, f32), radius: f32, s: f32) {
    fill_round(
        pm,
        (x, y, w, h),
        radius,
        Color::from_rgba8(248, 248, 250, 250),
    );
    let half = 0.5 * s;
    if let Some(path) = rounded_rect_path(x + half, y + half, w - s, h - s, radius - half) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(0, 0, 0, 26));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: s,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_label(
    pm: &mut Pixmap,
    text: &str,
    x: f32,
    y: f32,
    (_, h): (f32, f32),
    s: f32,
    color: Color,
) {
    // draw_text 的基线在 0.85em 处，按字面中心对齐到胶囊中线
    let px = LABEL_PX * s;
    draw_text(pm, text, x, y + h * 0.5 - px * 0.49, px, color);
}

/// 由细到粗的楔形滑轨，已选部分用强调色填充。
fn draw_stroke_slider(
    pm: &mut Pixmap,
    (x, y, w, h): (f32, f32, f32, f32),
    value: f32,
    hovered: bool,
    s: f32,
    accent: Color,
) {
    let cy = y + h * 0.5;
    let (thin, thick) = (1.0 * s, 4.5 * s);
    let t = ((value - SIZE_MIN) / (SIZE_MAX - SIZE_MIN)).clamp(0.0, 1.0);
    let wedge = |t: f32| {
        let half = thin + (thick - thin) * t;
        let mut pb = PathBuilder::new();
        pb.move_to(x, cy - thin);
        pb.line_to(x + w * t, cy - half);
        pb.line_to(x + w * t, cy + half);
        pb.line_to(x, cy + thin);
        pb.close();
        pb.finish()
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    for (end, color) in [(1.0, Color::from_rgba8(0, 0, 0, 40)), (t, accent)] {
        if let Some(path) = wedge(end) {
            paint.set_color(color);
            pm.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    let r = if hovered { 7.5 * s } else { 6.5 * s };
    if let Some(knob) = PathBuilder::from_circle(x + w * t, cy, r) {
        paint.set_color(Color::WHITE);
        pm.fill_path(
            &knob,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        paint.set_color(Color::from_rgba8(0, 0, 0, 90));
        let hairline = Stroke {
            width: s,
            ..Stroke::default()
        };
        pm.stroke_path(&knob, &paint, &hairline, Transform::identity(), None);
    }
}

fn draw_swatch(
    pm: &mut Pixmap,
    (cx, cy): (f32, f32),
    color: Color,
    ring: Option<Color>,
    hovered: bool,
    s: f32,
) {
    let r = if hovered { 7.5 * s } else { 6.5 * s };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    if let Some(dot) = PathBuilder::from_circle(cx, cy, r) {
        paint.set_color(color);
        pm.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
        // 细描边保证白色在浅色底板上可见
        paint.set_color(Color::from_rgba8(0, 0, 0, 56));
        let hairline = Stroke {
            width: s,
            ..Stroke::default()
        };
        pm.stroke_path(&dot, &paint, &hairline, Transform::identity(), None);
    }
    if let Some(ring) = ring
        && let Some(outer) = PathBuilder::from_circle(cx, cy, 9.75 * s)
    {
        paint.set_color(ring);
        let stroke = Stroke {
            width: 1.6 * s,
            ..Stroke::default()
        };
        pm.stroke_path(&outer, &paint, &stroke, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [RgbaColor; 5] = [
        RgbaColor::RED,
        RgbaColor::ORANGE,
        RgbaColor::GREEN,
        RgbaColor::BLUE,
        RgbaColor::WHITE,
    ];

    fn state(selection: Rect, scale: f32) -> ToolbarState<'static> {
        ToolbarState {
            scale,
            surface: ((1440.0 * scale) as u32, (900.0 * scale) as u32),
            selection,
            image_size: (selection.width, selection.height),
            tool: ToolKind::Select,
            palette: &PALETTE,
            color_idx: 0,
            mosaic: None,
            stroke_width: 3.0,
            beautify: None,
            can_undo: false,
        }
    }

    fn assert_on_screen(layout: &ToolbarLayout, st: &ToolbarState) {
        for p in &layout.panels {
            assert!(p.x >= 0 && p.y >= 0, "{p:?}");
            assert!(p.right() <= st.surface.0 as i32, "{p:?}");
            assert!(p.bottom() <= st.surface.1 as i32, "{p:?}");
        }
    }

    #[test]
    fn stays_on_screen_and_main_bar_hugs_selection() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let k = |v: i32| (v as f32 * scale) as i32;
            let rect = |x, y, w, h| Rect::new(k(x), k(y), k(w) as u32, k(h) as u32);

            // 下方有空间
            let st = state(rect(500, 100, 600, 300), scale);
            let l = ToolbarLayout::new(&st);
            assert_on_screen(&l, &st);
            assert!(l.panels[0].y >= st.selection.bottom());
            assert!(l.panels[1].y > l.panels[0].y);

            // 贴底：整块移到上方，主条仍紧邻选区
            let st = state(rect(500, 500, 600, 400), scale);
            let l = ToolbarLayout::new(&st);
            assert_on_screen(&l, &st);
            assert!(l.panels[0].bottom() <= st.selection.y);
            assert!(l.panels[1].bottom() <= l.panels[0].y);

            // 全屏选区与左上角小选区；五位数尺寸让副条宽于主条
            for sel in [rect(0, 0, 1440, 900), rect(0, 0, 20, 20)] {
                let mut st = state(sel, scale);
                st.image_size = (15360, 10240);
                assert_on_screen(&ToolbarLayout::new(&st), &st);
            }
        }
    }

    #[test]
    fn every_action_is_reachable_once_and_gaps_swallow_clicks() {
        let st = state(Rect::new(500, 100, 600, 300), 1.0);
        let l = ToolbarLayout::new(&st);
        assert_eq!(l.items.len(), TOOLS.len() + ACTIONS.len() + 5 + 2);
        for (idx, item) in l.items.iter().enumerate() {
            let (cx, cy) = (
                item.rect.x + item.rect.width as i32 / 2,
                item.rect.y + item.rect.height as i32 / 2,
            );
            assert_eq!(l.item_at(cx, cy), Some(idx));
            assert!(l.covers(cx, cy));
        }
        let sep = l.separator;
        assert_eq!(l.item_at(sep.x, sep.y), None);
        assert!(l.covers(sep.x, sep.y));
        assert!(!l.covers(st.selection.x, st.selection.y));
    }

    #[test]
    fn mosaic_options_replace_colors_only_for_mosaics() {
        let mut st = state(Rect::new(500, 100, 600, 300), 1.0);
        let has = |l: &ToolbarLayout, f: fn(&ToolbarAction) -> bool| {
            l.items.iter().filter(|i| f(&i.action)).count()
        };
        let is_color = |a: &ToolbarAction| matches!(a, ToolbarAction::SetColor(_));
        let is_mosaic = |a: &ToolbarAction| {
            matches!(
                a,
                ToolbarAction::SetMosaicShape(_) | ToolbarAction::SetMosaicStyle(_)
            )
        };
        let l = ToolbarLayout::new(&st);
        assert_eq!((has(&l, is_color), has(&l, is_mosaic)), (5, 0));

        st.mosaic = Some((MosaicShape::Ellipse, MosaicStyle::Stripe));
        let l = ToolbarLayout::new(&st);
        assert_eq!((has(&l, is_color), has(&l, is_mosaic)), (0, 4));
        assert_on_screen(&l, &st);
        for pair in l.panels[1..].windows(2) {
            assert!(pair[0].right() < pair[1].x, "胶囊不应重叠");
        }
    }

    #[test]
    fn stroke_slider_maps_position_to_clamped_steps() {
        for scale in [1.0, 1.25, 2.0] {
            let l = ToolbarLayout::new(&state(Rect::new(500, 100, 600, 300), scale));
            let track = l.stroke_track;
            assert_eq!(l.stroke_at(track.x), SIZE_MIN);
            assert_eq!(l.stroke_at(track.right()), SIZE_MAX);
            assert_eq!(l.stroke_at(track.x + track.width as i32 / 2), 7.0);
            // 拖出滑轨两端时停在端点
            assert_eq!(l.stroke_at(-500), SIZE_MIN);
            assert_eq!(l.stroke_at(99_999), SIZE_MAX);
        }
    }

    #[test]
    fn cached_bar_matches_a_fresh_render_after_moving_and_state_changes() {
        let mut cache = ToolbarCache::default();
        let mut st = state(Rect::new(500, 100, 600, 300), 1.0);
        let mut check = |st: &ToolbarState<'static>, hovered| {
            let layout = ToolbarLayout::new(st);
            let fresh = layout.render(st, hovered).unwrap();
            let (cached, x, y) = cache.render(&layout, st, hovered).unwrap();
            assert!(cached.data() == fresh.data());
            assert_eq!((x, y), layout.origin(st.scale));
        };
        check(&st, None);
        st.selection.x += 37;
        check(&st, None);
        // 选区移到底部，副条翻到上方
        st.selection.y = 560;
        check(&st, None);
        check(&st, Some(3));
        st.stroke_width = 9.0;
        check(&st, Some(3));
        st.can_undo = true;
        check(&st, None);
    }

    #[test]
    fn tooltip_never_overlaps_the_bars() {
        for sel in [
            Rect::new(500, 100, 600, 300),
            Rect::new(500, 500, 600, 400),
            Rect::new(0, 0, 1440, 900),
        ] {
            let st = state(sel, 1.0);
            let l = ToolbarLayout::new(&st);
            let (_, y) = l.tooltip_origin(0, &st).unwrap();
            assert!(y >= l.bounds.bottom() || y < l.bounds.y);
        }
    }
}
