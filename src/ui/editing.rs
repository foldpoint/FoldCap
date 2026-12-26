//! 选区内的编辑规则：同一位置按下鼠标会发生什么。光标样式与按下动作共用同一判定，保证所见即所得。

use crate::core::annotate::{Annotation, ToolKind};
use crate::core::geometry::{Point, Rect, ResizeHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressTarget {
    /// 选中标注的端点或角点（标注序号，控制点序号）
    AnnotationHandle(usize, usize),
    Annotation(usize),
    FrameHandle(ResizeHandle),
    MoveFrame,
    Draw,
    Outside,
}

pub struct EditContext<'a> {
    pub frame: Rect,
    pub scale: f32,
    pub tool: ToolKind,
    pub annotations: &'a [Annotation],
    pub selected: Option<usize>,
}

impl EditContext<'_> {
    pub fn target_at(&self, pt: Point) -> PressTarget {
        let handle_r = 8.0 * self.scale;
        let local = self.local(pt);
        let selected = self
            .selected
            .and_then(|i| self.annotations.get(i).map(|a| (i, a)));

        if let Some((idx, a)) = selected
            && let Some(handle) = a
                .handles()
                .iter()
                .position(|h| (h.0 - local.0).hypot(h.1 - local.1) <= handle_r)
        {
            return PressTarget::AnnotationHandle(idx, handle);
        }
        if let Some(handle) = ResizeHandle::hit_test(self.frame, pt.x, pt.y, handle_r as i32) {
            return PressTarget::FrameHandle(handle);
        }
        // 画笔常需要连笔书写，起笔压在上一笔上时应继续画，而不是把上一笔拖走
        if let Some((idx, a)) = selected
            && self.tool != ToolKind::Brush
            && self.frame.contains(pt.x, pt.y)
            && self.hits(a, local)
        {
            return PressTarget::Annotation(idx);
        }
        if self.on_frame_edge(pt) {
            return PressTarget::MoveFrame;
        }
        if !self.frame.contains(pt.x, pt.y) {
            return PressTarget::Outside;
        }
        let hit = self.annotation_at(pt);
        match self.tool {
            ToolKind::Select => hit.map_or(PressTarget::MoveFrame, PressTarget::Annotation),
            // 单击即落笔的工具，点到同类标注时改为选中，避免叠上一个新的
            ToolKind::Text | ToolKind::StepBadge => hit
                .filter(|&i| self.annotations[i].tool() == self.tool)
                .map_or(PressTarget::Draw, PressTarget::Annotation),
            _ => PressTarget::Draw,
        }
    }

    /// 最上层的命中标注。
    pub fn annotation_at(&self, pt: Point) -> Option<usize> {
        let local = self.local(pt);
        self.annotations.iter().rposition(|a| self.hits(a, local))
    }

    fn hits(&self, a: &Annotation, local: (f32, f32)) -> bool {
        a.hit_test(local.0, local.1, 6.0 * self.scale)
    }

    fn local(&self, pt: Point) -> (f32, f32) {
        ((pt.x - self.frame.x) as f32, (pt.y - self.frame.y) as f32)
    }

    fn on_frame_edge(&self, pt: Point) -> bool {
        let band = (5.0 * self.scale) as i32;
        let f = self.frame;
        let within = |r: Rect| r.contains(pt.x, pt.y);
        let outer = Rect::from_points(
            Point {
                x: f.x - band,
                y: f.y - band,
            },
            Point {
                x: f.right() + band,
                y: f.bottom() + band,
            },
        );
        let has_inner = f.width as i32 > band * 2 && f.height as i32 > band * 2;
        within(outer)
            && !(has_inner
                && within(Rect::new(
                    f.x + band,
                    f.y + band,
                    f.width - band as u32 * 2,
                    f.height - band as u32 * 2,
                )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::annotate::RgbaColor;

    fn arrow() -> Annotation {
        Annotation::Arrow {
            x0: 100.0,
            y0: 100.0,
            x1: 300.0,
            y1: 100.0,
            color: RgbaColor::RED,
            stroke_width: 3.0,
        }
    }

    fn at(
        tool: ToolKind,
        items: &[Annotation],
        selected: Option<usize>,
        x: i32,
        y: i32,
    ) -> PressTarget {
        EditContext {
            frame: Rect::new(50, 50, 600, 400),
            scale: 1.0,
            tool,
            annotations: items,
            selected,
        }
        .target_at(Point { x, y })
    }

    #[test]
    fn frame_stays_movable_and_resizable_after_drawing() {
        let items = [arrow()];
        for tool in [ToolKind::Select, ToolKind::Arrow, ToolKind::Text] {
            for selected in [None, Some(0)] {
                assert_eq!(
                    at(tool, &items, selected, 650, 450),
                    PressTarget::FrameHandle(ResizeHandle::SouthEast)
                );
                // 两个控制点之间的边框
                assert_eq!(at(tool, &items, selected, 200, 50), PressTarget::MoveFrame);
            }
        }
        assert_eq!(
            at(ToolKind::Select, &items, Some(0), 400, 300),
            PressTarget::MoveFrame
        );
        assert_eq!(
            at(ToolKind::Arrow, &items, Some(0), 400, 300),
            PressTarget::Draw
        );
        assert_eq!(
            at(ToolKind::Arrow, &items, None, 900, 300),
            PressTarget::Outside
        );
    }

    #[test]
    fn just_drawn_annotation_can_be_adjusted_without_switching_tools() {
        let items = [arrow()];
        assert_eq!(
            at(ToolKind::Arrow, &items, Some(0), 350, 150),
            PressTarget::AnnotationHandle(0, 1)
        );
        assert_eq!(
            at(ToolKind::Arrow, &items, Some(0), 250, 152),
            PressTarget::Annotation(0)
        );
        // 未选中的标注：选择工具可直接拖，绘制工具继续画
        assert_eq!(
            at(ToolKind::Select, &items, None, 250, 152),
            PressTarget::Annotation(0)
        );
        assert_eq!(
            at(ToolKind::Arrow, &items, None, 250, 152),
            PressTarget::Draw
        );
    }

    #[test]
    fn brush_can_start_a_stroke_on_top_of_the_previous_one() {
        let items = [Annotation::Brush {
            points: vec![(100.0, 100.0), (300.0, 100.0)],
            color: RgbaColor::RED,
            stroke_width: 3.0,
        }];
        assert_eq!(
            at(ToolKind::Brush, &items, Some(0), 250, 150),
            PressTarget::Draw
        );
        assert_eq!(
            at(ToolKind::Select, &items, Some(0), 250, 150),
            PressTarget::Annotation(0)
        );
    }
}
