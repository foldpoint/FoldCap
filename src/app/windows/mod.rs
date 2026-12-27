//! Windows 常驻系统托盘应用：托盘图标、全局快捷键、设置窗口与截图子进程协调。

mod folder_picker;
mod icon;
mod login_item;
mod settings_window;

use core::ffi::c_void;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, SYSTEMTIME, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GWLP_USERDATA, GetCursorPos, GetMessageW, IsChild,
    IsDialogMessageW, IsWindowVisible, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MF_SEPARATOR,
    MF_STRING, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SM_CXSMICON, SW_SHOWNORMAL, SetForegroundWindow, SetMenuDefaultItem,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW,
};

use self::icon::OwnedIcon;
use self::settings_window::{SettingsAction, SettingsWindow};
use super::hotkey::{self, Modifiers};
use super::settings::Settings;

const MSG_CLASS_NAME: &str = "FoldCapTrayMessageWindow";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\FoldCap_SingleInstance_v1";

/// 与 `foldcap gui` 的退出码约定一致
const EXIT_CANCELLED: i32 = 10;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const HOTKEY_ID: i32 = 1;
const TRAY_UID: u32 = 1;

const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_CAPTURE_DONE: u32 = WM_APP + 2;
const WM_APP_SHOW_SETTINGS: u32 = WM_APP + 3;

const IDM_CAPTURE: usize = 1001;
const IDM_OPEN_FOLDER: usize = 1002;
const IDM_SETTINGS: usize = 1003;
const IDM_ABOUT: usize = 1004;
const IDM_QUIT: usize = 1005;

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct AppState {
    msg_hwnd: HWND,
    taskbar_created_msg: u32,
    settings: Settings,
    settings_path: PathBuf,
    hotkey_registered: bool,
    hotkey_label: String,
    tray_icon: Option<OwnedIcon>,
    tray_installed: bool,
    settings_window: Option<SettingsWindow>,
    recording: bool,
    capturing: bool,
}

impl AppState {
    fn install_tray_icon(&mut self) {
        let icon_size = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(SM_CXSMICON).max(16)
        };
        if self.tray_icon.is_none() {
            self.tray_icon = icon::load_icon(icon_size);
        }
        let nid = self.build_notify_data();
        if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } != 0 {
            self.tray_installed = true;
        }
    }

    fn update_tray_tooltip(&self) {
        if !self.tray_installed {
            return;
        }
        let nid = self.build_notify_data();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn remove_tray_icon(&mut self) {
        if !self.tray_installed {
            return;
        }
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.msg_hwnd;
        nid.uID = TRAY_UID;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.tray_installed = false;
    }

    fn build_notify_data(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.msg_hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        if let Some(ref ic) = self.tray_icon {
            nid.uFlags |= NIF_ICON;
            nid.hIcon = ic.raw();
        }
        let tip = if self.hotkey_registered {
            format!("FoldCap 截图 ({})", self.hotkey_label)
        } else {
            "FoldCap 截图（快捷键不可用）".into()
        };
        let mut tip_buf = [0u16; 128];
        write_wide_fixed(&tip, &mut tip_buf);
        nid.szTip = tip_buf;
        nid
    }

    fn register_hotkey(&mut self) {
        self.unregister_hotkey();
        let wanted = hotkey::parse_or_default(&self.settings.hotkey);
        let (fs, vk) = wanted.to_win32_register();
        self.hotkey_label = hotkey::label(&wanted);
        let ok = unsafe { RegisterHotKey(self.msg_hwnd, HOTKEY_ID, fs, vk) } != 0;
        self.hotkey_registered = ok;
        self.update_tray_tooltip();
    }

    fn unregister_hotkey(&mut self) {
        if self.hotkey_registered {
            unsafe {
                let _ = UnregisterHotKey(self.msg_hwnd, HOTKEY_ID);
            }
            self.hotkey_registered = false;
        }
    }

    fn show_tray_menu(&mut self) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }

        let capture_text = if self.hotkey_registered {
            format!("截图\t{}", self.hotkey_label)
        } else {
            "截图（快捷键不可用）".into()
        };

        let add = |id: usize, text: &str| {
            let wide = to_wide(text);
            unsafe {
                let _ = AppendMenuW(menu, MF_STRING, id, wide.as_ptr());
            }
        };
        let sep = || unsafe {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());
        };

        add(IDM_CAPTURE, &capture_text);
        add(IDM_OPEN_FOLDER, "打开保存文件夹");
        sep();
        add(IDM_SETTINGS, "设置…");
        add(IDM_ABOUT, "关于 FoldCap");
        sep();
        add(IDM_QUIT, "退出 FoldCap");

        unsafe {
            let _ = SetMenuDefaultItem(menu, IDM_CAPTURE as u32, 0);
            let mut pt = POINT { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            SetForegroundWindow(self.msg_hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_NONOTIFY | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.msg_hwnd,
                null(),
            ) as usize;
            let _ = PostMessageW(self.msg_hwnd, WM_NULL, 0, 0);
            let _ = DestroyMenu(menu);

            match cmd {
                IDM_CAPTURE => self.start_capture(),
                IDM_OPEN_FOLDER => self.open_folder(),
                IDM_SETTINGS => self.show_settings_window(),
                IDM_ABOUT => self.show_about(),
                IDM_QUIT => self.quit(),
                _ => {}
            }
        }
    }

    fn start_capture(&mut self) {
        if self.capturing {
            return;
        }
        self.capturing = true;

        let settings = self.settings.clone();
        let result = (|| {
            if settings.save_to_folder {
                std::fs::create_dir_all(&settings.folder)?;
            }
            let mut cmd = Command::new(std::env::current_exe()?);
            cmd.args(settings.capture_args(&local_timestamp()))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            cmd.spawn()
        })();

        match result {
            Ok(child) => {
                let target_hwnd = self.msg_hwnd as usize;
                std::thread::spawn(move || {
                    let output = child.wait_with_output();
                    let boxed = Box::into_raw(Box::new(output));
                    let posted = unsafe {
                        PostMessageW(target_hwnd as HWND, WM_APP_CAPTURE_DONE, 0, boxed as LPARAM)
                    };
                    if posted == 0 {
                        // 窗口已销毁，立即回收避免泄漏
                        unsafe {
                            drop(Box::from_raw(boxed));
                        }
                    }
                });
            }
            Err(err) => self.capture_finished(Err(err)),
        }
    }

    fn capture_finished(&mut self, result: std::io::Result<Output>) {
        self.capturing = false;
        let message = match result {
            Ok(output) => match output.status.code() {
                Some(0 | EXIT_CANCELLED) => return,
                _ => serde_json::from_slice::<serde_json::Value>(&output.stdout)
                    .ok()
                    .and_then(|v| v["error"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| "截图进程意外退出，请重试。".into()),
            },
            Err(err) => err.to_string(),
        };
        self.alert_error("截图失败", &message);
    }

    fn open_folder(&mut self) {
        let folder = self.settings.folder.clone();
        if let Err(err) = std::fs::create_dir_all(&folder) {
            self.alert_error("无法打开文件夹", &err.to_string());
            return;
        }
        let verb = to_wide("open");
        let path = os_to_wide(folder.as_os_str());
        unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }
    }

    fn show_settings_window(&mut self) {
        if self.settings_window.is_none() {
            let owner_ptr = (self as *mut Self).cast::<c_void>();
            match SettingsWindow::new(owner_ptr, handle_settings_action) {
                Ok(window) => self.settings_window = Some(window),
                Err(err) => {
                    self.alert_error("无法打开设置窗口", &err);
                    return;
                }
            }
        }
        self.sync_settings_window();
        if let Some(ref window) = self.settings_window {
            window.show();
        }
    }

    fn sync_settings_window(&self) {
        if let Some(ref window) = self.settings_window {
            window.show_settings(&self.settings, login_item::is_enabled());
        }
    }

    fn save_settings(&mut self) {
        if let Err(err) = self.settings.save(&self.settings_path) {
            self.alert_error("无法保存设置", &err.to_string());
        }
    }

    fn start_recording(&mut self) {
        self.unregister_hotkey();
        self.recording = true;
        if let Some(ref window) = self.settings_window {
            window.show_recording();
        }
    }

    fn stop_recording(&mut self) {
        if !self.recording {
            return;
        }
        self.recording = false;
        self.register_hotkey();
        self.sync_settings_window();
    }

    fn handle_recorded_vk(&mut self, vk: u32) {
        if vk == VK_ESCAPE as u32 {
            self.stop_recording();
            return;
        }
        // 忽略单独按下的修饰键，等待主键
        if matches!(
            vk as u16,
            VK_CONTROL
                | VK_LCONTROL
                | VK_RCONTROL
                | VK_MENU
                | VK_LMENU
                | VK_RMENU
                | VK_SHIFT
                | VK_LSHIFT
                | VK_RSHIFT
                | VK_LWIN
                | VK_RWIN
        ) {
            return;
        }
        let mods = current_modifiers();
        if let Some(shortcut) = hotkey::from_windows_vk(vk, mods) {
            self.settings.hotkey = shortcut.into_string();
            self.save_settings();
            self.stop_recording();
        }
    }

    fn on_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::ToggleRecordHotkey => {
                if self.recording {
                    self.stop_recording();
                } else {
                    self.start_recording();
                }
            }
            SettingsAction::SettingsChanged => {
                if let Some(ref window) = self.settings_window {
                    window.read_into(&mut self.settings);
                }
                self.save_settings();
                self.sync_settings_window();
            }
            SettingsAction::ChooseFolder => {
                let owner = self
                    .settings_window
                    .as_ref()
                    .map_or(null_mut(), SettingsWindow::hwnd);
                if let Some(path) = folder_picker::pick_folder(owner, "选择截图保存文件夹")
                {
                    self.settings.folder = path;
                    self.settings.save_to_folder = true;
                    self.save_settings();
                    self.sync_settings_window();
                }
            }
            SettingsAction::ToggleLogin => {
                let Some(wanted) = self
                    .settings_window
                    .as_ref()
                    .map(SettingsWindow::login_checked)
                else {
                    return;
                };
                if let Err(err) = login_item::set_enabled(wanted) {
                    self.alert_error("无法更改登录时启动", &err);
                }
                self.sync_settings_window();
            }
            SettingsAction::Deactivated => {
                self.stop_recording();
            }
            SettingsAction::Closed => {
                self.stop_recording();
                if let Some(ref window) = self.settings_window {
                    window.hide();
                }
            }
        }
    }

    fn show_about(&self) {
        let owner = self
            .settings_window
            .as_ref()
            .filter(|w| unsafe { IsWindowVisible(w.hwnd()) != 0 })
            .map_or(null_mut(), SettingsWindow::hwnd);
        let title = to_wide("关于 FoldCap");
        let body = to_wide(&format!(
            "FoldCap {}\n\
            Foldpoint 跨平台原生轻量截图引擎\n\n\
            单机托盘常驻 · 零 WebView · CLI / MCP 一体化\n\
            当前截图快捷键：{}\n\n\
            开源协议：Apache-2.0\n\
            https://github.com/foldpoint/FoldCap",
            env!("CARGO_PKG_VERSION"),
            self.hotkey_label
        ));
        unsafe {
            MessageBoxW(
                owner,
                body.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn alert_error(&self, title: &str, message: &str) {
        let owner = self
            .settings_window
            .as_ref()
            .filter(|w| unsafe { IsWindowVisible(w.hwnd()) != 0 })
            .map_or(null_mut(), SettingsWindow::hwnd);
        let wide_title = to_wide(title);
        let wide_msg = to_wide(message);
        unsafe {
            MessageBoxW(
                owner,
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    fn quit(&mut self) {
        self.stop_recording();
        self.unregister_hotkey();
        self.remove_tray_icon();
        self.settings_window.take();
        unsafe {
            PostQuitMessage(0);
        }
    }
}

fn handle_settings_action(owner: *mut c_void, action: SettingsAction) {
    if owner.is_null() {
        return;
    }
    let app = unsafe { &mut *(owner as *mut AppState) };
    app.on_settings_action(action);
}

/// 启动 Windows 常驻系统托盘应用，直到用户退出。
pub fn run() -> Result<(), String> {
    let _instance_guard = match acquire_single_instance() {
        InstanceStatus::Primary(guard) => guard,
        InstanceStatus::AlreadyRunning => {
            notify_existing_instance();
            return Ok(());
        }
    };

    init_common_controls();

    let hinst = unsafe { GetModuleHandleW(null()) };
    register_message_class(hinst)?;

    let class = to_wide(MSG_CLASS_NAME);
    let msg_hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    };
    if msg_hwnd.is_null() {
        return Err("无法创建 FoldCap 托盘消息窗口".into());
    }

    let settings_path = Settings::default_path();
    let loaded = Settings::load(&settings_path);
    let first_launch = loaded.is_none();
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()) };

    let mut state = Box::new(AppState {
        msg_hwnd,
        taskbar_created_msg,
        settings: loaded.unwrap_or_default(),
        settings_path,
        hotkey_registered: false,
        hotkey_label: String::new(),
        tray_icon: None,
        tray_installed: false,
        settings_window: None,
        recording: false,
        capturing: false,
    });

    unsafe {
        set_window_user_data(msg_hwnd, (&mut *state as *mut AppState) as isize);
    }

    state.register_hotkey();
    state.install_tray_icon();
    if first_launch {
        state.save_settings();
        state.show_settings_window();
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        if intercept_settings_keys(&mut state, &msg) {
            continue;
        }
        if let Some(ref win) = state.settings_window
            && unsafe { IsWindowVisible(win.hwnd()) != 0 }
            && unsafe { IsDialogMessageW(win.hwnd(), &msg) != 0 }
        {
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // 清理资源，确保退出前卸载托盘图标与全局快捷键
    state.unregister_hotkey();
    state.remove_tray_icon();
    state.settings_window.take();
    unsafe {
        set_window_user_data(msg_hwnd, 0);
        let _ = DestroyWindow(msg_hwnd);
    }

    Ok(())
}

/// 在主消息循环中拦截设置窗口的按键：
/// - 录制态：屏蔽 Alt 系统菜单、Space 点击等默认行为，直接交由快捷键录制器处理。
/// - 非录制态：按 Esc 隐藏设置窗口。
fn intercept_settings_keys(state: &mut AppState, msg: &MSG) -> bool {
    let is_key_down = msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN;
    let is_sys_key_up = msg.message == WM_SYSKEYUP;
    if !(is_key_down || (state.recording && is_sys_key_up)) {
        return false;
    }
    let Some(ref win) = state.settings_window else {
        return false;
    };
    let settings_hwnd = win.hwnd();
    if unsafe { IsWindowVisible(settings_hwnd) == 0 } {
        return false;
    }
    let is_target = msg.hwnd == settings_hwnd || unsafe { IsChild(settings_hwnd, msg.hwnd) != 0 };
    if !is_target {
        return false;
    }
    if state.recording {
        if is_key_down {
            state.handle_recorded_vk(msg.wParam as u32);
        }
        return true;
    }
    if msg.wParam as u32 == VK_ESCAPE as u32 {
        win.hide();
        return true;
    }
    false
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { get_window_user_data(hwnd) as *mut AppState };
    if !ptr.is_null() {
        let state = unsafe { &mut *ptr };
        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            state.tray_installed = false;
            state.install_tray_icon();
            return 0;
        }
        match msg {
            WM_HOTKEY if wparam as i32 == HOTKEY_ID => {
                state.start_capture();
                return 0;
            }
            WM_APP_TRAY => {
                let event = (lparam & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONUP => state.start_capture(),
                    WM_RBUTTONUP => state.show_tray_menu(),
                    _ => {}
                }
                return 0;
            }
            WM_APP_CAPTURE_DONE => {
                if lparam != 0 {
                    let result = unsafe { *Box::from_raw(lparam as *mut std::io::Result<Output>) };
                    state.capture_finished(result);
                }
                return 0;
            }
            WM_APP_SHOW_SETTINGS => {
                state.show_settings_window();
                return 0;
            }
            WM_DESTROY => {
                state.unregister_hotkey();
                state.remove_tray_icon();
                return 0;
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn register_message_class(hinst: HINSTANCE) -> Result<(), String> {
    let class = to_wide(MSG_CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(tray_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
        hIconSm: null_mut(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = unsafe { GetLastError() };
        if err != 1410 {
            return Err(format!("注册托盘消息窗口类失败（错误码 {err}）"));
        }
    }
    Ok(())
}

enum InstanceStatus {
    Primary(SingleInstanceGuard),
    AlreadyRunning,
}

fn acquire_single_instance() -> InstanceStatus {
    let name = to_wide(SINGLE_INSTANCE_MUTEX);
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        if handle.is_null() {
            // 极端情况下创建互斥体失败不阻止应用启动
            return InstanceStatus::Primary(SingleInstanceGuard(null_mut()));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return InstanceStatus::AlreadyRunning;
        }
        InstanceStatus::Primary(SingleInstanceGuard(handle))
    }
}

fn notify_existing_instance() {
    let class = to_wide(MSG_CLASS_NAME);
    unsafe {
        let existing = FindWindowW(class.as_ptr(), null());
        if !existing.is_null() {
            let _ = PostMessageW(existing, WM_APP_SHOW_SETTINGS, 0, 0);
        }
    }
}

fn init_common_controls() {
    let icc = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES,
    };
    unsafe {
        let _ = InitCommonControlsEx(&icc);
    }
}

fn current_modifiers() -> Modifiers {
    let down = |vk: u16| unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 };
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, down(VK_CONTROL));
    mods.set(Modifiers::ALT, down(VK_MENU));
    mods.set(Modifiers::SHIFT, down(VK_SHIFT));
    mods.set(Modifiers::META, down(VK_LWIN) || down(VK_RWIN));
    mods
}

fn local_timestamp() -> String {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

pub(crate) fn to_wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn os_to_wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn write_wide_fixed(text: &str, dst: &mut [u16]) {
    dst.fill(0);
    if dst.is_empty() {
        return;
    }
    let max_units = dst.len() - 1;
    for (slot, unit) in dst[..max_units]
        .iter_mut()
        .zip(OsStr::new(text).encode_wide())
    {
        *slot = unit;
    }
}

#[cfg(target_pointer_width = "64")]
pub(crate) unsafe fn get_window_user_data(hwnd: HWND) -> isize {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
}

#[cfg(target_pointer_width = "32")]
pub(crate) unsafe fn get_window_user_data(hwnd: HWND) -> isize {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW(hwnd, GWLP_USERDATA) as isize
    }
}

#[cfg(target_pointer_width = "64")]
pub(crate) unsafe fn set_window_user_data(hwnd: HWND, value: isize) -> isize {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(hwnd, GWLP_USERDATA, value)
    }
}

#[cfg(target_pointer_width = "32")]
pub(crate) unsafe fn set_window_user_data(hwnd: HWND, value: isize) -> isize {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongW(
            hwnd,
            GWLP_USERDATA,
            value as i32,
        ) as isize
    }
}
