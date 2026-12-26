//! 设置窗口，改动即时生效，没有保存按钮。

use std::path::Path;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSGridCellPlacement, NSGridView, NSLineBreakMode, NSPopUpButton, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

use super::AppDelegate;
use crate::app::hotkey;
use crate::app::settings::{FORMATS, Settings};

#[derive(Clone, Copy)]
pub struct Permissions {
    pub screen: bool,
    pub accessibility: bool,
}

pub struct SettingsWindow {
    window: Retained<NSWindow>,
    hotkey: Retained<NSButton>,
    save: Retained<NSButton>,
    folder: Retained<NSTextField>,
    format: Retained<NSPopUpButton>,
    beautify: Retained<NSButton>,
    login: Retained<NSButton>,
    screen: PermissionRow,
    accessibility: PermissionRow,
}

struct PermissionRow {
    status: Retained<NSTextField>,
    button: Retained<NSButton>,
}

impl PermissionRow {
    fn show(&self, granted: bool, missing: &str) {
        let (text, color) = if granted {
            ("已授权", NSColor::systemGreenColor())
        } else {
            (missing, NSColor::systemOrangeColor())
        };
        self.status.setStringValue(&NSString::from_str(text));
        self.status.setTextColor(Some(&color));
        self.button.setHidden(granted);
    }
}

impl SettingsWindow {
    pub fn new(mtm: MainThreadMarker, target: &AppDelegate) -> Self {
        let text = |s: &str| NSTextField::labelWithString(&NSString::from_str(s), mtm);
        let note = |s: &str| {
            let label = text(s);
            label.setFont(Some(&NSFont::systemFontOfSize(
                NSFont::smallSystemFontSize(),
            )));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            label
        };
        // SAFETY: 以下选择器都由 AppDelegate 实现，且它与应用同寿命。
        let button = |title: &str, action| unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(target),
                Some(action),
                mtm,
            )
        };
        // SAFETY: 同上。
        let checkbox = |title: &str, action| unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(title),
                Some(target),
                Some(action),
                mtm,
            )
        };
        let line = |views: &[&NSView]| {
            let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
            stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
            stack.setSpacing(8.0);
            stack
        };

        let hotkey = button("⌥A", sel!(recordHotkey:));
        hotkey
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(130.0)
            .setActive(true);

        let save = checkbox("同时保存到文件夹", sel!(settingsChanged:));
        let folder = note("");
        folder.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        folder
            .widthAnchor()
            .constraintLessThanOrEqualToConstant(250.0)
            .setActive(true);
        let choose = button("选择…", sel!(chooseFolder:));
        let folder_line = line(&[&folder, &choose]);

        let format =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        for (_, name, _) in FORMATS {
            format.addItemWithTitle(&NSString::from_str(name));
        }
        // SAFETY: 同上。
        unsafe {
            format.setTarget(Some(target));
            format.setAction(Some(sel!(settingsChanged:)));
        }

        let beautify = checkbox("默认添加圆角、阴影和渐变背景", sel!(settingsChanged:));
        let login = checkbox("登录时启动 FoldCap", sel!(toggleLogin:));

        let permission = |action| PermissionRow {
            status: text("检查中…"),
            button: button("去授权…", action),
        };
        let screen = permission(sel!(grantScreen:));
        let accessibility = permission(sel!(grantAccessibility:));
        let screen_line = line(&[&screen.status, &screen.button]);
        let accessibility_line = line(&[&accessibility.status, &accessibility.button]);

        let blank = || text("");
        let rows: [[Retained<NSView>; 2]; 11] = [
            [view(&text("截图快捷键：")), view(&hotkey)],
            [
                view(&blank()),
                view(&note("点击后按下新的组合键，按 Esc 取消")),
            ],
            [view(&text("截图后：")), view(&note("始终复制到剪贴板"))],
            [view(&blank()), view(&save)],
            [view(&blank()), view(&folder_line)],
            [view(&text("图片格式：")), view(&format)],
            [view(&text("美化：")), view(&beautify)],
            [view(&text("启动：")), view(&login)],
            [view(&text("录屏权限：")), view(&screen_line)],
            [view(&text("辅助功能权限：")), view(&accessibility_line)],
            [
                view(&blank()),
                view(&note("辅助功能为可选，用于自动识别按钮、图片等控件")),
            ],
        ];
        let rows: Vec<Retained<NSArray<NSView>>> = rows
            .iter()
            .map(|row| NSArray::from_retained_slice(row))
            .collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
        grid.setRowSpacing(8.0);
        grid.setColumnSpacing(10.0);
        grid.columnAtIndex(0)
            .setXPlacement(NSGridCellPlacement::Trailing);
        for i in 0..grid.numberOfRows() {
            grid.rowAtIndex(i)
                .setYPlacement(NSGridCellPlacement::Center);
        }
        // 各组之间留出间隔
        for i in [2, 5, 8] {
            grid.rowAtIndex(i).setTopPadding(10.0);
        }

        const MIN_WIDTH: f64 = 500.0;
        // SAFETY: 参数均为常规取值；下面关闭了 releasedWhenClosed，由 Retained 管理寿命。
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(MIN_WIDTH, 400.0)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: 同上。
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("FoldCap 设置"));
        window.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));

        if let Some(content) = window.contentView() {
            grid.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(&grid);
            let pad = 24.0;
            for constraint in [
                grid.topAnchor()
                    .constraintEqualToAnchor_constant(&content.topAnchor(), pad),
                content
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&grid.bottomAnchor(), pad),
                grid.leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), pad),
                content
                    .trailingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&grid.trailingAnchor(), pad),
                content
                    .widthAnchor()
                    .constraintGreaterThanOrEqualToConstant(MIN_WIDTH),
            ] {
                constraint.setActive(true);
            }
            // 高度由内容决定，避免多余高度被分到某一行
            window.setContentSize(content.fittingSize());
        }
        window.center();

        Self {
            window,
            hotkey,
            save,
            folder,
            format,
            beautify,
            login,
            screen,
            accessibility,
        }
    }

    pub fn show(&self) {
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn show_settings(&self, settings: &Settings, login: Option<bool>) {
        let label = hotkey::label(&hotkey::parse_or_default(&settings.hotkey));
        self.hotkey.setTitle(&NSString::from_str(&label));
        set_checked(&self.save, settings.save_to_folder);
        set_checked(&self.beautify, settings.beautify);
        self.folder.setStringValue(&abbreviated(&settings.folder));
        let index = FORMATS
            .iter()
            .position(|(id, _, _)| *id == settings.format)
            .unwrap_or(0);
        self.format.selectItemAtIndex(index as isize);
        self.login.setEnabled(login.is_some());
        set_checked(&self.login, login == Some(true));
    }

    pub fn show_recording(&self) {
        self.hotkey.setTitle(ns_string!("请按下组合键…"));
    }

    pub fn show_permissions(&self, permissions: Permissions) {
        self.screen.show(permissions.screen, "未授权，无法截图");
        self.accessibility.show(permissions.accessibility, "未授权");
    }

    pub fn read_into(&self, settings: &mut Settings) {
        settings.save_to_folder = checked(&self.save);
        settings.beautify = checked(&self.beautify);
        if let Some((id, _, _)) = usize::try_from(self.format.indexOfSelectedItem())
            .ok()
            .and_then(|i| FORMATS.get(i))
        {
            settings.format = (*id).into();
        }
    }

    pub fn login_checked(&self) -> bool {
        checked(&self.login)
    }
}

/// 用 `~` 代替个人目录，路径更短也不暴露用户名。
fn abbreviated(path: &Path) -> Retained<NSString> {
    NSString::from_str(&path.to_string_lossy()).stringByAbbreviatingWithTildeInPath()
}

fn view(v: &NSView) -> Retained<NSView> {
    v.retain()
}

fn checked(button: &NSButton) -> bool {
    button.state() == NSControlStateValueOn
}

fn set_checked(button: &NSButton, on: bool) {
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}
