//! Windows 遮罩只枚举吸边候选。CLI 和 MCP 仍由 xcap 提供完整窗口信息。

use std::collections::HashMap;

use crate::core::geometry::{Rect, SnapWindow, is_system_chrome_window};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::{app_name, list_snap_windows};

fn window_bounds(
    dwm: Option<[i32; 4]>,
    fallback: impl FnOnce() -> Option<[i32; 4]>,
) -> Option<Rect> {
    let rect = |[left, top, right, bottom]: [i32; 4]| {
        (right > left && bottom > top)
            .then(|| Rect::new(left, top, right.abs_diff(left), bottom.abs_diff(top)))
    };
    dwm.and_then(rect)
        .or_else(|| fallback().and_then(rect))
        .filter(|r| r.width >= 24 && r.height >= 24)
}

fn eligible_window(class: &str, tool: bool, own: bool, title: &str) -> bool {
    !matches!(class, "" | "Progman" | "Button")
        && (!tool || own || class == "Shell_TrayWnd" || !title.is_empty())
        && !is_system_chrome_window("", title)
}

pub(crate) fn hover_window(
    windows: &[SnapWindow],
    x: i32,
    y: i32,
    names: &mut HashMap<u32, String>,
    mut resolve: impl FnMut(u32) -> String,
) -> Option<SnapWindow> {
    // EnumWindows 的前后顺序在裁剪到各屏时保持不变。只查命中的进程，排除后继续向下找。
    windows
        .iter()
        .filter(|w| w.rect.contains(x, y))
        .find_map(|w| {
            let name = names.entry(w.pid).or_insert_with(|| resolve(w.pid));
            if is_system_chrome_window(name, "") {
                return None;
            }
            let mut hit = w.clone();
            hit.app_name.clone_from(name);
            Some(hit)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_fall_back_only_for_missing_or_empty_frames() {
        let fallback = || Some([-500, -40, 100, 300]);
        let expected = Some(Rect::new(-500, -40, 600, 340));
        for dwm in [None, Some([1, 2, 1, 5]), Some([1, 6, 5, 2])] {
            assert_eq!(window_bounds(dwm, fallback), expected);
        }
        assert_eq!(window_bounds(None, || None), None);
        assert_eq!(window_bounds(None, || Some([1, 1, 4, 1])), None);
        assert_eq!(
            window_bounds(Some([-20, 0, 4, 24]), || unreachable!()),
            Some(Rect::new(-20, 0, 24, 24))
        );
        for small in [[0, 0, 23, 50], [0, 0, 50, 23]] {
            assert_eq!(window_bounds(Some(small), || unreachable!()), None);
        }
    }

    #[test]
    fn desktop_and_tool_window_rules() {
        for class in ["", "Progman", "Button"] {
            assert!(!eligible_window(class, false, false, "App"));
        }
        for title in [" Desktop ", "PROGRAM MANAGER", "menubar", "item-0"] {
            assert!(!eligible_window("App", false, false, title));
        }
        assert!(!eligible_window("Tool", true, false, ""));
        assert!(eligible_window("Tool", true, false, "Inspector"));
        assert!(eligible_window("Tool", true, true, ""));
        assert!(eligible_window("Shell_TrayWnd", true, false, ""));
        assert!(eligible_window("App", false, false, ""));
    }

    #[test]
    fn hover_skips_excluded_apps_and_caches_by_pid() {
        let window = |id, pid, x| SnapWindow {
            id,
            pid,
            app_name: String::new(),
            title: String::new(),
            rect: Rect::new(x, 0, 100, 100),
            z_order: 10 - id as i32,
        };
        let windows = [
            window(1, 1, 0),
            window(2, 2, 0),
            window(3, 2, 100),
            window(4, 3, 0),
        ];
        let mut names = HashMap::new();
        let mut calls = Vec::new();
        for (x, id) in [(10, 2), (110, 3), (10, 2)] {
            let hit = hover_window(&windows, x, 50, &mut names, |pid| {
                calls.push(pid);
                if pid == 1 { "Dock" } else { "Chat" }.into()
            })
            .unwrap();
            assert_eq!(hit.id, id);
            assert_eq!(hit.app_name, "Chat");
        }
        assert_eq!(calls, [1, 2]);
    }
}
