//! Windows 原生设置窗口（Win32 标准控件 + Common Controls v6 视觉样式 + Per-Monitor DPI 适配）。
//! 改动即时生效，关闭窗口仅隐藏而不退出托盘应用。

use core::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, CreateFontIndirectW, DeleteObject, GetDC, GetDeviceCaps, GetSysColorBrush,
    HBRUSH, HDC, HFONT, LOGFONTW, LOGPIXELSX, ReleaseDC, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleA, GetModuleHandleW, GetProcAddress,
};
use windows_sys::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_PUSHBUTTON,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CreateWindowExW,
    DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, ICON_BIG, ICON_SMALL,
    IDC_ARROW, IsWindowVisible, LoadCursorW, NONCLIENTMETRICSW, RegisterClassExW,
    SPI_GETNONCLIENTMETRICS, SPI_GETWORKAREA, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_SETFONT, WM_SETICON, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use super::icon::{self, OwnedIcon};
use super::{get_window_user_data, set_window_user_data, to_wide};
use crate::app::hotkey;
use crate::app::settings::{FORMATS, Settings};

const CLASS_NAME: &str = "FoldCapSettingsWindow";

// 稳定的 Win32 Static 样式常量（无需额外引入 Win32_System_SystemServices feature）
const SS_RIGHT: u32 = 0x0000_0002;
const SS_CENTERIMAGE: u32 = 0x0000_0200;
const SS_PATHELLIPSIS: u32 = 0x0000_4000;

// 控件 ID
pub const IDC_HOTKEY_BTN: u16 = 101;
pub const IDC_SAVE_CHK: u16 = 102;
pub const IDC_CHOOSE_BTN: u16 = 103;
pub const IDC_FORMAT_COMBO: u16 = 104;
pub const IDC_BEAUTIFY_CHK: u16 = 105;
pub const IDC_LOGIN_CHK: u16 = 106;
const IDC_HINT_START: i32 = 200;
const IDC_HINT_HOTKEY: i32 = 200;
const IDC_HINT_CLIPBOARD: i32 = 201;
const IDC_FOLDER_PATH: i32 = 202;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    ToggleRecordHotkey,
    SettingsChanged,
    ChooseFolder,
    ToggleLogin,
    Deactivated,
    Closed,
}

type ActionCallback = fn(*mut c_void, SettingsAction);

struct WindowContext {
    owner: *mut c_void,
    callback: ActionCallback,
    font_normal: HFONT,
    font_small: HFONT,
    dpi: u32,
    controls: Controls,
}

struct Controls {
    lbl_hotkey: HWND,
    btn_hotkey: HWND,
    hint_hotkey: HWND,
    lbl_after: HWND,
    hint_clipboard: HWND,
    chk_save: HWND,
    lbl_folder: HWND,
    btn_choose: HWND,
    lbl_format: HWND,
    cmb_format: HWND,
    lbl_beautify: HWND,
    chk_beautify: HWND,
    lbl_startup: HWND,
    chk_login: HWND,
}

pub struct SettingsWindow {
    hwnd: HWND,
    ctx: Box<WindowContext>,
    _icon_small: Option<OwnedIcon>,
    _icon_big: Option<OwnedIcon>,
}

impl SettingsWindow {
    pub fn new(owner: *mut c_void, callback: ActionCallback) -> Result<Self, String> {
        let hinst = unsafe { GetModuleHandleW(null()) };
        register_class(hinst)?;

        let class = to_wide(CLASS_NAME);
        let title = to_wide("FoldCap 设置");
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                0,
                0,
                520,
                360,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err("无法创建 FoldCap 设置窗口".into());
        }

        let dpi = query_window_dpi(hwnd);
        let font_normal = create_ui_font(dpi, 9);
        let font_small = create_ui_font(dpi, 8);
        let controls = create_controls(hwnd, hinst);

        let mut ctx = Box::new(WindowContext {
            owner,
            callback,
            font_normal,
            font_small,
            dpi,
            controls,
        });

        apply_fonts(&ctx);
        layout_controls(hwnd, &ctx, true);

        let icon_small = icon::load_icon(scale(16, dpi));
        let icon_big = icon::load_icon(scale(32, dpi));
        unsafe {
            set_window_user_data(hwnd, (&mut *ctx as *mut WindowContext) as isize);
            if let Some(ref ic) = icon_small {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, ic.raw() as LPARAM);
            }
            if let Some(ref ic) = icon_big {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, ic.raw() as LPARAM);
            }
        }

        Ok(Self {
            hwnd,
            ctx,
            _icon_small: icon_small,
            _icon_big: icon_big,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn show(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                ShowWindow(self.hwnd, SW_SHOW);
            } else {
                ShowWindow(self.hwnd, SW_RESTORE);
            }
            SetForegroundWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn show_settings(&self, settings: &Settings, login_enabled: bool) {
        let c = &self.ctx.controls;
        let label = hotkey::label(&hotkey::parse_or_default(&settings.hotkey));
        set_text(c.btn_hotkey, &label);
        set_checked(c.chk_save, settings.save_to_folder);
        set_checked(c.chk_beautify, settings.beautify);
        set_checked(c.chk_login, login_enabled);
        set_text(c.lbl_folder, &abbreviated(&settings.folder));

        let idx = FORMATS
            .iter()
            .position(|(id, _, _)| *id == settings.format)
            .unwrap_or(0);
        unsafe {
            SendMessageW(c.cmb_format, CB_SETCURSEL, idx as WPARAM, 0);
        }
    }

    pub fn show_recording(&self) {
        set_text(self.ctx.controls.btn_hotkey, "请按下组合键…");
    }

    pub fn read_into(&self, settings: &mut Settings) {
        let c = &self.ctx.controls;
        settings.save_to_folder = is_checked(c.chk_save);
        settings.beautify = is_checked(c.chk_beautify);
        let idx = unsafe { SendMessageW(c.cmb_format, CB_GETCURSEL, 0, 0) };
        if let Some((id, _, _)) = usize::try_from(idx).ok().and_then(|i| FORMATS.get(i)) {
            settings.format = (*id).into();
        }
    }

    pub fn login_checked(&self) -> bool {
        is_checked(self.ctx.controls.chk_login)
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                set_window_user_data(self.hwnd, 0);
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.ctx.font_normal.is_null() {
                let _ = DeleteObject(self.ctx.font_normal);
            }
            if !self.ctx.font_small.is_null() {
                let _ = DeleteObject(self.ctx.font_small);
            }
        }
    }
}

fn register_class(hinst: HINSTANCE) -> Result<(), String> {
    let class = to_wide(CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(settings_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: unsafe { GetSysColorBrush(COLOR_WINDOW) },
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
        hIconSm: null_mut(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    // 允许同一进程重复注册（ERROR_CLASS_ALREADY_EXISTS = 1410）
    if atom == 0 {
        let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        if err != 1410 {
            return Err(format!("注册设置窗口类失败（错误码 {err}）"));
        }
    }
    Ok(())
}

fn create_controls(parent: HWND, hinst: HINSTANCE) -> Controls {
    let static_cls = to_wide("STATIC");
    let button_cls = to_wide("BUTTON");
    let combo_cls = to_wide("COMBOBOX");

    let make = |cls: &[u16], text: &str, style: u32, id: usize| -> HWND {
        let wide = to_wide(text);
        unsafe {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                wide.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                10,
                10,
                parent,
                id as *mut c_void,
                hinst,
                null(),
            )
        }
    };

    let lbl_style = SS_RIGHT | SS_CENTERIMAGE;
    let lbl_hotkey = make(&static_cls, "截图快捷键：", lbl_style, 0);
    let btn_hotkey = make(
        &button_cls,
        "Alt+A",
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        IDC_HOTKEY_BTN as usize,
    );
    let hint_hotkey = make(
        &static_cls,
        "点击后按下新的组合键，按 Esc 取消",
        SS_CENTERIMAGE,
        IDC_HINT_HOTKEY as usize,
    );

    let lbl_after = make(&static_cls, "截图后：", lbl_style, 0);
    let hint_clipboard = make(
        &static_cls,
        "始终复制到剪贴板",
        SS_CENTERIMAGE,
        IDC_HINT_CLIPBOARD as usize,
    );
    let chk_save = make(
        &button_cls,
        "同时保存到文件夹",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        IDC_SAVE_CHK as usize,
    );
    let lbl_folder = make(
        &static_cls,
        "",
        SS_CENTERIMAGE | SS_PATHELLIPSIS,
        IDC_FOLDER_PATH as usize,
    );
    let btn_choose = make(
        &button_cls,
        "选择…",
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        IDC_CHOOSE_BTN as usize,
    );

    let lbl_format = make(&static_cls, "图片格式：", lbl_style, 0);
    let cmb_format = make(
        &combo_cls,
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        IDC_FORMAT_COMBO as usize,
    );
    for (_, name, _) in FORMATS {
        let wide = to_wide(name);
        unsafe {
            SendMessageW(cmb_format, CB_ADDSTRING, 0, wide.as_ptr() as LPARAM);
        }
    }

    let lbl_beautify = make(&static_cls, "美化：", lbl_style, 0);
    let chk_beautify = make(
        &button_cls,
        "默认添加圆角、阴影和渐变背景",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        IDC_BEAUTIFY_CHK as usize,
    );

    let lbl_startup = make(&static_cls, "启动：", lbl_style, 0);
    let chk_login = make(
        &button_cls,
        "登录时启动 FoldCap",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        IDC_LOGIN_CHK as usize,
    );

    Controls {
        lbl_hotkey,
        btn_hotkey,
        hint_hotkey,
        lbl_after,
        hint_clipboard,
        chk_save,
        lbl_folder,
        btn_choose,
        lbl_format,
        cmb_format,
        lbl_beautify,
        chk_beautify,
        lbl_startup,
        chk_login,
    }
}

fn apply_fonts(ctx: &WindowContext) {
    let c = &ctx.controls;
    for hwnd in [
        c.lbl_hotkey,
        c.btn_hotkey,
        c.lbl_after,
        c.chk_save,
        c.btn_choose,
        c.lbl_format,
        c.cmb_format,
        c.lbl_beautify,
        c.chk_beautify,
        c.lbl_startup,
        c.chk_login,
    ] {
        set_font(hwnd, ctx.font_normal);
    }
    for hwnd in [c.hint_hotkey, c.hint_clipboard, c.lbl_folder] {
        set_font(hwnd, ctx.font_small);
    }
}

fn layout_controls(hwnd: HWND, ctx: &WindowContext, center_on_screen: bool) {
    let dpi = ctx.dpi;
    let s = |v: i32| scale(v, dpi);
    let c = &ctx.controls;

    let pad_x = 24;
    let label_w = 104;
    let col_gap = 12;
    let ctrl_x = pad_x + label_w + col_gap;
    let ctrl_w = 340;
    let client_w = ctrl_x + ctrl_w + pad_x;

    let mut y = 22;
    place(c.lbl_hotkey, s(pad_x), s(y), s(label_w), s(28));
    place(c.btn_hotkey, s(ctrl_x), s(y), s(160), s(28));
    y += 32;
    place(c.hint_hotkey, s(ctrl_x), s(y), s(ctrl_w), s(20));
    y += 32;

    place(c.lbl_after, s(pad_x), s(y), s(label_w), s(22));
    place(c.hint_clipboard, s(ctrl_x), s(y), s(ctrl_w), s(22));
    y += 28;
    place(c.chk_save, s(ctrl_x), s(y), s(ctrl_w), s(24));
    y += 30;
    let choose_w = 76;
    place(
        c.lbl_folder,
        s(ctrl_x),
        s(y),
        s(ctrl_w - choose_w - 8),
        s(26),
    );
    place(
        c.btn_choose,
        s(ctrl_x + ctrl_w - choose_w),
        s(y),
        s(choose_w),
        s(26),
    );
    y += 40;

    place(c.lbl_format, s(pad_x), s(y), s(label_w), s(24));
    // ComboBox 高度需要包含下拉列表展开空间，否则 Win7 下拉列表可能无法展开
    place(c.cmb_format, s(ctrl_x), s(y), s(130), s(160));
    y += 36;

    place(c.lbl_beautify, s(pad_x), s(y), s(label_w), s(24));
    place(c.chk_beautify, s(ctrl_x), s(y), s(ctrl_w), s(24));
    y += 36;

    place(c.lbl_startup, s(pad_x), s(y), s(label_w), s(24));
    place(c.chk_login, s(ctrl_x), s(y), s(ctrl_w), s(24));
    y += 46;

    let client_h = y;

    unsafe {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: s(client_w),
            bottom: s(client_h),
        };
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        AdjustWindowRectEx(&mut rect, style, 0, ex_style);
        let win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;

        if center_on_screen {
            let mut work: RECT = std::mem::zeroed();
            let (wx, wy) =
                if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0)
                    != 0
                {
                    let x = work.left + ((work.right - work.left) - win_w) / 2;
                    let y = work.top + ((work.bottom - work.top) - win_h) / 2;
                    (x.max(work.left), y.max(work.top))
                } else {
                    (160, 120)
                };
            SetWindowPos(
                hwnd,
                null_mut(),
                wx,
                wy,
                win_w,
                win_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        } else {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                win_w,
                win_h,
                SWP_NOZORDER | SWP_NOACTIVATE | 0x0002, // SWP_NOMOVE
            );
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ctx_ptr = unsafe { get_window_user_data(hwnd) as *mut WindowContext };
    match msg {
        WM_COMMAND => {
            if !ctx_ptr.is_null() {
                let ctx = unsafe { &*ctx_ptr };
                let id = (wparam & 0xFFFF) as u16;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                let action = match (id, code) {
                    (IDC_HOTKEY_BTN, BN_CLICKED) => Some(SettingsAction::ToggleRecordHotkey),
                    (IDC_SAVE_CHK | IDC_BEAUTIFY_CHK, BN_CLICKED) => {
                        Some(SettingsAction::SettingsChanged)
                    }
                    (IDC_FORMAT_COMBO, CBN_SELCHANGE) => Some(SettingsAction::SettingsChanged),
                    (IDC_CHOOSE_BTN, BN_CLICKED) => Some(SettingsAction::ChooseFolder),
                    (IDC_LOGIN_CHK, BN_CLICKED) => Some(SettingsAction::ToggleLogin),
                    _ => None,
                };
                if let Some(action) = action {
                    (ctx.callback)(ctx.owner, action);
                    return 0;
                }
            }
        }
        WM_ACTIVATE => {
            if !ctx_ptr.is_null() && (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                let ctx = unsafe { &*ctx_ptr };
                (ctx.callback)(ctx.owner, SettingsAction::Deactivated);
            }
        }
        WM_CLOSE => {
            if !ctx_ptr.is_null() {
                let ctx = unsafe { &*ctx_ptr };
                (ctx.callback)(ctx.owner, SettingsAction::Closed);
            } else {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            return 0;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            unsafe {
                SetBkMode(hdc, TRANSPARENT as i32);
                let ctrl_id = GetWindowLongW(ctrl, -12); // GWL_ID
                if ctrl_id >= IDC_HINT_START {
                    // 次要说明文字使用深灰 (#666666)
                    let gray: COLORREF = 0x0066_6666;
                    SetTextColor(hdc, gray);
                }
                return GetSysColorBrush(COLOR_WINDOW) as HBRUSH as LRESULT;
            }
        }
        WM_DPICHANGED => {
            if !ctx_ptr.is_null() {
                let ctx = unsafe { &mut *ctx_ptr };
                let new_dpi = (wparam & 0xFFFF) as u32;
                if new_dpi >= 72 {
                    ctx.dpi = new_dpi;
                    unsafe {
                        if !ctx.font_normal.is_null() {
                            let _ = DeleteObject(ctx.font_normal);
                        }
                        if !ctx.font_small.is_null() {
                            let _ = DeleteObject(ctx.font_small);
                        }
                    }
                    ctx.font_normal = create_ui_font(new_dpi, 9);
                    ctx.font_small = create_ui_font(new_dpi, 8);
                    apply_fonts(ctx);
                    layout_controls(hwnd, ctx, false);
                    if lparam != 0 {
                        let suggested = unsafe { &*(lparam as *const RECT) };
                        unsafe {
                            SetWindowPos(
                                hwnd,
                                null_mut(),
                                suggested.left,
                                suggested.top,
                                0,
                                0,
                                SWP_NOZORDER | SWP_NOACTIVATE | 0x0001, // SWP_NOSIZE
                            );
                        }
                    }
                }
            }
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// 动态探测 Win10 1607+ 的 `GetDpiForWindow`，避免静态导入破坏 Win7 兼容性。
fn query_window_dpi(hwnd: HWND) -> u32 {
    type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
    unsafe {
        let user32 = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        if !user32.is_null()
            && let Some(proc_ptr) = GetProcAddress(user32, c"GetDpiForWindow".as_ptr().cast())
        {
            let func: GetDpiForWindowFn = core::mem::transmute(proc_ptr);
            let dpi = func(hwnd);
            if dpi >= 72 {
                return dpi;
            }
        }
        let hdc = GetDC(hwnd);
        if !hdc.is_null() {
            let dpi = GetDeviceCaps(hdc, LOGPIXELSX as i32);
            ReleaseDC(hwnd, hdc);
            if dpi >= 72 {
                return dpi as u32;
            }
        }
    }
    96
}

fn create_ui_font(dpi: u32, pt: i32) -> HFONT {
    unsafe {
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        let mut lf: LOGFONTW = if SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            (&mut ncm as *mut NONCLIENTMETRICSW).cast(),
            0,
        ) != 0
        {
            ncm.lfMessageFont
        } else {
            let mut fallback: LOGFONTW = std::mem::zeroed();
            let name = to_wide("Segoe UI");
            let count = name.len().min(fallback.lfFaceName.len());
            fallback.lfFaceName[..count].copy_from_slice(&name[..count]);
            fallback
        };
        lf.lfHeight = -((pt * dpi as i32 + 36) / 72);
        CreateFontIndirectW(&lf)
    }
}

fn scale(logical_px: i32, dpi: u32) -> i32 {
    (logical_px * dpi as i32 + 48) / 96
}

fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn set_font(hwnd: HWND, font: HFONT) {
    if !font.is_null() {
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
        }
    }
}

fn set_text(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    unsafe {
        SetWindowTextW(hwnd, wide.as_ptr());
    }
}

fn is_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) as u32 == BST_CHECKED }
}

fn set_checked(hwnd: HWND, checked: bool) {
    let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
    unsafe {
        SendMessageW(hwnd, BM_SETCHECK, state as WPARAM, 0);
    }
}

/// 隐藏用户目录前缀，避免在界面或截图里暴露用户名。
fn abbreviated(path: &Path) -> String {
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        let base = Path::new(&profile);
        if let Ok(rel) = path.strip_prefix(base) {
            if rel.as_os_str().is_empty() {
                return "%USERPROFILE%".into();
            }
            return format!("~\\{}", rel.display());
        }
    }
    path.display().to_string()
}
