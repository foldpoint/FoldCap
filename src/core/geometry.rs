use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        Self {
            x: min_x,
            y: min_y,
            width: max_x.abs_diff(min_x),
            height: max_y.abs_diff(min_y),
        }
    }

    pub fn right_i64(&self) -> i64 {
        self.x as i64 + self.width as i64
    }

    pub fn bottom_i64(&self) -> i64 {
        self.y as i64 + self.height as i64
    }

    pub fn right(&self) -> i32 {
        self.right_i64().clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }

    pub fn bottom(&self) -> i32 {
        self.bottom_i64().clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }

    pub fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        let px64 = px as i64;
        let py64 = py as i64;
        px64 >= self.x as i64
            && px64 < self.right_i64()
            && py64 >= self.y as i64
            && py64 < self.bottom_i64()
    }

    pub fn clamp_to(&self, max_w: u32, max_h: u32) -> Self {
        let mw = max_w as i64;
        let mh = max_h as i64;
        let x0 = (self.x as i64).clamp(0, mw);
        let y0 = (self.y as i64).clamp(0, mh);
        let x1 = self.right_i64().clamp(0, mw);
        let y1 = self.bottom_i64().clamp(0, mh);
        Self {
            x: x0 as i32,
            y: y0 as i32,
            width: (x1 - x0).max(0) as u32,
            height: (y1 - y0).max(0) as u32,
        }
    }

    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x0 = (self.x as i64).max(other.x as i64);
        let y0 = (self.y as i64).max(other.y as i64);
        let x1 = self.right_i64().min(other.right_i64());
        let y1 = self.bottom_i64().min(other.bottom_i64());
        if x1 > x0 && y1 > y0 {
            Some(Rect::new(
                x0 as i32,
                y0 as i32,
                (x1 - x0) as u32,
                (y1 - y0) as u32,
            ))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
}

impl ResizeHandle {
    pub const ALL: [ResizeHandle; 8] = [
        Self::NorthWest,
        Self::North,
        Self::NorthEast,
        Self::East,
        Self::SouthEast,
        Self::South,
        Self::SouthWest,
        Self::West,
    ];

    pub fn anchor_point(&self, rect: Rect) -> Point {
        let mid_x = rect.x + rect.width as i32 / 2;
        let mid_y = rect.y + rect.height as i32 / 2;
        match self {
            Self::NorthWest => Point {
                x: rect.x,
                y: rect.y,
            },
            Self::North => Point {
                x: mid_x,
                y: rect.y,
            },
            Self::NorthEast => Point {
                x: rect.right(),
                y: rect.y,
            },
            Self::East => Point {
                x: rect.right(),
                y: mid_y,
            },
            Self::SouthEast => Point {
                x: rect.right(),
                y: rect.bottom(),
            },
            Self::South => Point {
                x: mid_x,
                y: rect.bottom(),
            },
            Self::SouthWest => Point {
                x: rect.x,
                y: rect.bottom(),
            },
            Self::West => Point {
                x: rect.x,
                y: mid_y,
            },
        }
    }

    pub fn hit_test(rect: Rect, px: i32, py: i32, radius: i32) -> Option<Self> {
        for handle in Self::ALL {
            let p = handle.anchor_point(rect);
            if (px - p.x).abs() <= radius && (py - p.y).abs() <= radius {
                return Some(handle);
            }
        }
        None
    }

    pub fn apply_drag(&self, start: Rect, dx: i32, dy: i32, max_w: u32, max_h: u32) -> Rect {
        let mut left = start.x;
        let mut top = start.y;
        let mut right = start.right();
        let mut bottom = start.bottom();

        match self {
            Self::NorthWest => {
                left += dx;
                top += dy;
            }
            Self::North => {
                top += dy;
            }
            Self::NorthEast => {
                right += dx;
                top += dy;
            }
            Self::East => {
                right += dx;
            }
            Self::SouthEast => {
                right += dx;
                bottom += dy;
            }
            Self::South => {
                bottom += dy;
            }
            Self::SouthWest => {
                left += dx;
                bottom += dy;
            }
            Self::West => {
                left += dx;
            }
        }

        let min_x = left.min(right);
        let max_x = left.max(right);
        let min_y = top.min(bottom);
        let max_y = top.max(bottom);
        Rect::new(
            min_x,
            min_y,
            (max_x - min_x).max(4) as u32,
            (max_y - min_y).max(4) as u32,
        )
        .clamp_to(max_w, max_h)
    }
}

/// 供智能窗口吸边使用的候选窗口矩形（相对当前显示器像素坐标）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapWindow {
    pub id: u32,
    pub pid: u32,
    pub app_name: String,
    pub title: String,
    pub rect: Rect,
    /// 数值越大越靠前（由窗口枚举顺序归一化得到）。
    pub z_order: i32,
}

/// 判断是否为桌面壁纸、状态栏等不参与窗口吸边的系统外壳窗口。
pub fn is_system_chrome_window(app_name: &str, title: &str) -> bool {
    let app = app_name.trim();
    let title_l = title.trim().to_ascii_lowercase();
    matches!(
        app,
        "Window Server"
            | "Dock"
            | "Control Center"
            | "Notification Center"
            | "Spotlight"
            | "Wallpaper"
            | "WindowManager"
            | "SystemUIServer"
    ) || matches!(
        title_l.as_str(),
        "program manager" | "desktop" | "menubar" | "item-0"
    )
}

/// 按 Z 序优先命中鼠标下方最上层的有效窗口；若同层级存在嵌套子窗，优先较小矩形。
pub fn find_snap_window(windows: &[SnapWindow], px: i32, py: i32) -> Option<&SnapWindow> {
    windows
        .iter()
        .filter(|w| !w.rect.is_empty() && w.rect.contains(px, py))
        .max_by(|a, b| {
            a.z_order
                .cmp(&b.z_order)
                .then_with(|| b.rect.area().cmp(&a.rect.area()))
        })
}

/// 把逻辑选区映射到物理图像像素区域，确保不同缩放比下不越界且无 1px 偏移。
pub fn map_rect_to_image(
    rect: Rect,
    surface_w: u32,
    surface_h: u32,
    image_w: u32,
    image_h: u32,
) -> Rect {
    if surface_w == 0 || surface_h == 0 || image_w == 0 || image_h == 0 {
        return Rect::new(0, 0, 0, 0);
    }
    let sx = image_w as f64 / surface_w as f64;
    let sy = image_h as f64 / surface_h as f64;
    let x0 = ((rect.x as f64) * sx).round() as i32;
    let y0 = ((rect.y as f64) * sy).round() as i32;
    let x1 = ((rect.right() as f64) * sx).round() as i32;
    let y1 = ((rect.bottom() as f64) * sy).round() as i32;
    Rect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32).clamp_to(image_w, image_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_from_reverse_drag_normalizes() {
        let r = Rect::from_points(Point { x: 300, y: 200 }, Point { x: 100, y: 50 });
        assert_eq!(r, Rect::new(100, 50, 200, 150));
    }

    #[test]
    fn smart_window_snap_prefers_higher_z_then_smaller_area() {
        let windows = vec![
            SnapWindow {
                id: 1,
                pid: 100,
                app_name: "Browser".into(),
                title: "Main".into(),
                rect: Rect::new(0, 0, 1200, 800),
                z_order: 10,
            },
            SnapWindow {
                id: 2,
                pid: 200,
                app_name: "ChatApp".into(),
                title: "Chat".into(),
                rect: Rect::new(200, 100, 600, 500),
                z_order: 20,
            },
            SnapWindow {
                id: 3,
                pid: 200,
                app_name: "ChatApp".into(),
                title: "Dialog".into(),
                rect: Rect::new(300, 200, 300, 200),
                z_order: 20,
            },
        ];

        assert_eq!(find_snap_window(&windows, 350, 250).map(|w| w.id), Some(3));
        assert_eq!(find_snap_window(&windows, 220, 120).map(|w| w.id), Some(2));
        assert_eq!(find_snap_window(&windows, 50, 50).map(|w| w.id), Some(1));
    }

    #[test]
    fn map_rect_scales_retina_accurately() {
        let r = map_rect_to_image(Rect::new(100, 50, 400, 300), 1440, 900, 2880, 1800);
        assert_eq!(r, Rect::new(200, 100, 800, 600));
    }

    #[test]
    fn resize_handle_clamps_to_canvas() {
        let start = Rect::new(100, 100, 200, 150);
        let resized = ResizeHandle::NorthWest.apply_drag(start, -150, -120, 1000, 800);
        assert_eq!(resized, Rect::new(0, 0, 300, 250));
    }

    #[test]
    fn rect_extreme_coordinates_never_overflow() {
        let r = Rect::new(i32::MAX, i32::MAX, 100, 100);
        assert_eq!(r.clamp_to(1920, 1080), Rect::new(1920, 1080, 0, 0));
        assert!(r.intersect(&Rect::new(0, 0, 1920, 1080)).is_none());
    }
}
