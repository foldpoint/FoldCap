//! macOS 菜单栏应用。

mod settings_window;
mod status_icon;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSEvent, NSEventMask, NSEventModifierFlags, NSMenu, NSMenuItem,
    NSOpenPanel, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWindowDelegate,
    NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSNotification, NSObject, NSObjectProtocol, NSString, NSURL,
    ns_string,
};

use self::settings_window::{Permissions, SettingsWindow};
use super::hotkey::{self, Modifiers};
use super::settings::Settings;
use crate::platform;

const SCREEN_PANE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const ACCESSIBILITY_PANE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
/// 与 `foldcap gui` 的退出码约定一致
const EXIT_CANCELLED: i32 = 10;
const EXIT_PERMISSION_DENIED: i32 = 11;

thread_local! {
    /// 供快捷键与子进程回调在主线程取回应用对象
    static APP: OnceCell<Retained<AppDelegate>> = const { OnceCell::new() };
}

fn on_main(work: impl FnOnce(&AppDelegate) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        APP.with(|app| {
            if let Some(app) = app.get() {
                work(app);
            }
        });
    });
}

struct Ivars {
    settings: RefCell<Settings>,
    settings_path: PathBuf,
    first_launch: bool,
    hotkeys: Option<GlobalHotKeyManager>,
    registered: Cell<Option<HotKey>>,
    status_item: OnceCell<Retained<NSStatusItem>>,
    capture_item: OnceCell<Retained<NSMenuItem>>,
    window: OnceCell<SettingsWindow>,
    /// 正在录制快捷键时的按键监听
    recorder: RefCell<Option<Retained<AnyObject>>>,
    capturing: Cell<bool>,
    /// 系统授权弹窗每次运行只会出现一次，之后改为直接打开系统设置
    asked_screen_access: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject 没有子类化要求；AppDelegate 未实现 Drop。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FoldCapAppDelegate"]
    #[ivars = Ivars]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            self.install_status_item();
            self.register_hotkey();
            if self.ivars().first_launch {
                self.save_settings();
                self.show_settings_window();
            }
        }

        // 没有程序坞图标，再次双击应用时打开设置，避免看起来毫无反应
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _: &NSApplication, _: bool) -> bool {
            self.show_settings_window();
            false
        }
    }

    unsafe impl NSWindowDelegate for AppDelegate {
        // 从系统设置授权回来后刷新状态
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _: &NSNotification) {
            self.refresh_permissions();
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _: &NSNotification) {
            self.stop_recording();
        }
    }

    impl AppDelegate {
        #[unsafe(method(capture:))]
        fn action_capture(&self, _: Option<&AnyObject>) {
            self.start_capture();
        }

        #[unsafe(method(openFolder:))]
        fn action_open_folder(&self, _: Option<&AnyObject>) {
            let folder = self.ivars().settings.borrow().folder.clone();
            if std::fs::create_dir_all(&folder).is_ok() {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(showSettings:))]
        fn action_show_settings(&self, _: Option<&AnyObject>) {
            self.show_settings_window();
        }

        #[unsafe(method(showAbout:))]
        fn action_show_about(&self, _: Option<&AnyObject>) {
            let app = self.activate();
            app.orderFrontStandardAboutPanel(None);
        }

        #[unsafe(method(recordHotkey:))]
        fn action_record_hotkey(&self, _: Option<&AnyObject>) {
            if self.ivars().recorder.borrow().is_some() {
                self.stop_recording();
            } else {
                self.start_recording();
            }
        }

        #[unsafe(method(settingsChanged:))]
        fn action_settings_changed(&self, _: Option<&AnyObject>) {
            if let Some(window) = self.ivars().window.get() {
                window.read_into(&mut self.ivars().settings.borrow_mut());
            }
            self.save_settings();
            self.sync_window();
        }

        #[unsafe(method(chooseFolder:))]
        fn action_choose_folder(&self, _: Option<&AnyObject>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(false);
            panel.setCanChooseDirectories(true);
            panel.setCanCreateDirectories(true);
            panel.setPrompt(Some(ns_string!("选择")));
            // NSModalResponseOK
            if panel.runModal() != 1 {
                return;
            }
            if let Some(path) = panel.URLs().firstObject().and_then(|url| url.path()) {
                let mut settings = self.ivars().settings.borrow_mut();
                settings.folder = PathBuf::from(path.to_string());
                settings.save_to_folder = true;
            }
            self.save_settings();
            self.sync_window();
        }

        #[unsafe(method(toggleLogin:))]
        fn action_toggle_login(&self, _: Option<&AnyObject>) {
            let Some(window) = self.ivars().window.get() else {
                return;
            };
            if let Err(message) = login_item::set_enabled(window.login_checked()) {
                self.alert("无法更改登录时启动", &message, &["好"]);
            }
            self.sync_window();
        }

        #[unsafe(method(grantScreen:))]
        fn action_grant_screen(&self, _: Option<&AnyObject>) {
            self.request_screen_access();
        }

        #[unsafe(method(grantAccessibility:))]
        fn action_grant_accessibility(&self, _: Option<&AnyObject>) {
            // 让系统把 FoldCap 加进列表，否则用户在设置里找不到它
            platform::request_accessibility();
            open_url(ACCESSIBILITY_PANE);
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let settings_path = Settings::default_path();
        let loaded = Settings::load(&settings_path);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            first_launch: loaded.is_none(),
            settings: RefCell::new(loaded.unwrap_or_default()),
            settings_path,
            hotkeys: GlobalHotKeyManager::new().ok(),
            registered: Cell::new(None),
            status_item: OnceCell::new(),
            capture_item: OnceCell::new(),
            window: OnceCell::new(),
            recorder: RefCell::new(None),
            capturing: Cell::new(false),
            asked_screen_access: Cell::new(false),
        });
        // SAFETY: NSObject 的 init 签名如此。
        unsafe { msg_send![super(this), init] }
    }

    fn activate(&self) -> Retained<NSApplication> {
        let app = NSApplication::sharedApplication(self.mtm());
        // 菜单栏应用默认不在前台，新窗口会被其他应用挡住
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        app
    }

    // ---- 菜单栏 ----

    fn install_status_item(&self) {
        let mtm = self.mtm();
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = item.button(mtm) {
            match status_icon::template_image() {
                Some(image) => button.setImage(Some(&image)),
                None => button.setTitle(ns_string!("FoldCap")),
            }
            button.setToolTip(Some(ns_string!("FoldCap 截图")));
        }

        let menu = NSMenu::new(mtm);
        let add = |title: &str, action, key: &str| {
            // SAFETY: 目标对象实现了这些选择器，且与应用同寿命。
            let entry = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(title),
                    Some(action),
                    &NSString::from_str(key),
                )
            };
            // SAFETY: 同上。
            unsafe { entry.setTarget(Some(self)) };
            menu.addItem(&entry);
            entry
        };
        let capture = add("截图", sel!(capture:), "");
        add("打开保存文件夹", sel!(openFolder:), "");
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add("设置…", sel!(showSettings:), ",");
        add("关于 FoldCap", sel!(showAbout:), "");
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let quit = add("退出 FoldCap", sel!(terminate:), "q");
        // SAFETY: terminate: 由 NSApplication 实现。
        unsafe { quit.setTarget(Some(&NSApplication::sharedApplication(mtm))) };
        item.setMenu(Some(&menu));

        let _ = self.ivars().capture_item.set(capture);
        let _ = self.ivars().status_item.set(item);
    }

    // ---- 快捷键 ----

    fn register_hotkey(&self) {
        let ivars = self.ivars();
        self.unregister_hotkey();
        let wanted = hotkey::parse_or_default(&ivars.settings.borrow().hotkey);
        let gh_hotkey = wanted.to_global_hotkey();
        let ok = ivars
            .hotkeys
            .as_ref()
            .is_some_and(|m| m.register(gh_hotkey).is_ok());
        if ok {
            ivars.registered.set(Some(gh_hotkey));
        }
        if let Some(item) = ivars.capture_item.get() {
            let text = if ok {
                format!("截图　{}", hotkey::label(&wanted))
            } else {
                "截图（快捷键不可用）".into()
            };
            item.setTitle(&NSString::from_str(&text));
        }
    }

    fn unregister_hotkey(&self) {
        if let (Some(manager), Some(old)) = (
            self.ivars().hotkeys.as_ref(),
            self.ivars().registered.take(),
        ) {
            let _ = manager.unregister(old);
        }
    }

    fn start_recording(&self) {
        // 先停用旧快捷键，否则按下同一组合会直接触发截图
        self.unregister_hotkey();
        if let Some(window) = self.ivars().window.get() {
            window.show_recording();
        }
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: 事件在回调期间有效。
            let event = unsafe { event.as_ref() };
            let key_code = event.keyCode();
            let flags = event.modifierFlags();
            APP.with(|app| {
                if let Some(app) = app.get() {
                    app.recorded(key_code, flags);
                }
            });
            // 返回空表示事件已处理，不再传给窗口
            std::ptr::null_mut()
        });
        // SAFETY: 回调只在主线程执行，返回值符合约定。
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
        };
        *self.ivars().recorder.borrow_mut() = monitor;
    }

    fn recorded(&self, key_code: u16, flags: NSEventModifierFlags) {
        const ESCAPE: u16 = 0x35;
        if key_code == ESCAPE {
            self.stop_recording();
            return;
        }
        let mut mods = Modifiers::empty();
        for (flag, modifier) in [
            (NSEventModifierFlags::Command, Modifiers::META),
            (NSEventModifierFlags::Option, Modifiers::ALT),
            (NSEventModifierFlags::Control, Modifiers::CONTROL),
            (NSEventModifierFlags::Shift, Modifiers::SHIFT),
        ] {
            mods.set(modifier, flags.contains(flag));
        }
        // 组合无效时继续等待下一次按键
        if let Some(new) = hotkey::from_key_event(key_code, mods) {
            self.ivars().settings.borrow_mut().hotkey = new.into_string();
            self.save_settings();
            self.stop_recording();
        }
    }

    fn stop_recording(&self) {
        let Some(monitor) = self.ivars().recorder.borrow_mut().take() else {
            return;
        };
        // SAFETY: 该对象由 addLocalMonitor 返回，只移除一次。
        unsafe { NSEvent::removeMonitor(&monitor) };
        self.register_hotkey();
        self.sync_window();
    }

    // ---- 截图 ----

    fn start_capture(&self) {
        if self.ivars().capturing.replace(true) {
            return;
        }
        let settings = self.ivars().settings.borrow().clone();
        let result = (|| {
            if settings.save_to_folder {
                std::fs::create_dir_all(&settings.folder)?;
            }
            Command::new(std::env::current_exe()?)
                .args(settings.capture_args(&local_timestamp()))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        })();
        match result {
            Ok(child) => {
                std::thread::spawn(move || {
                    let output = child.wait_with_output();
                    on_main(move |app| app.capture_finished(output));
                });
            }
            Err(err) => self.capture_finished(Err(err)),
        }
    }

    fn capture_finished(&self, result: std::io::Result<Output>) {
        self.ivars().capturing.set(false);
        let message = match result {
            Ok(output) => match output.status.code() {
                Some(0 | EXIT_CANCELLED) => return,
                Some(EXIT_PERMISSION_DENIED) => {
                    self.explain_screen_access();
                    return;
                }
                _ => serde_json::from_slice::<serde_json::Value>(&output.stdout)
                    .ok()
                    .and_then(|v| v["error"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| "截图进程意外退出，请重试。".into()),
            },
            Err(err) => err.to_string(),
        };
        self.alert("截图失败", &message, &["好"]);
    }

    // ---- 权限 ----

    fn explain_screen_access(&self) {
        let go = self.alert(
            "需要「录屏与系统录音」权限",
            "FoldCap 需要这项权限才能截取屏幕内容。\n\n如果系统设置里已经打开仍然提示，请先关闭再重新打开；更新 FoldCap 后也需要这样操作一次。",
            &["去授权", "稍后"],
        );
        if go {
            self.request_screen_access();
        }
    }

    fn request_screen_access(&self) {
        // 首次请求由系统弹窗引导，并把 FoldCap 加入授权列表
        let first = !self.ivars().asked_screen_access.replace(true);
        if first && platform::request_screen_recording() {
            self.refresh_permissions();
            return;
        }
        open_url(SCREEN_PANE);
    }

    /// 本进程的录屏授权状态在启动后不再更新，因此由新进程查询。
    fn refresh_permissions(&self) {
        std::thread::spawn(|| {
            let info = std::env::current_exe()
                .and_then(|exe| Command::new(exe).arg("info").output())
                .ok()
                .and_then(|out| serde_json::from_slice::<serde_json::Value>(&out.stdout).ok());
            let Some(info) = info else { return };
            let granted = |key: &str| info["permissions"][key].as_bool().unwrap_or(false);
            let permissions = Permissions {
                screen: granted("screen_recording_granted"),
                accessibility: granted("accessibility_granted"),
            };
            on_main(move |app| {
                if let Some(window) = app.ivars().window.get() {
                    window.show_permissions(permissions);
                }
            });
        });
    }

    // ---- 设置窗口 ----

    fn show_settings_window(&self) {
        let window = self
            .ivars()
            .window
            .get_or_init(|| SettingsWindow::new(self.mtm(), self));
        self.sync_window();
        self.activate();
        window.show();
        self.refresh_permissions();
    }

    fn sync_window(&self) {
        if let Some(window) = self.ivars().window.get() {
            window.show_settings(&self.ivars().settings.borrow(), login_item::is_enabled());
        }
    }

    fn save_settings(&self) {
        let result = self
            .ivars()
            .settings
            .borrow()
            .save(&self.ivars().settings_path);
        if let Err(err) = result {
            self.alert("无法保存设置", &err.to_string(), &["好"]);
        }
    }

    /// 返回是否点击了第一个按钮。
    fn alert(&self, title: &str, message: &str, buttons: &[&str]) -> bool {
        self.activate();
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        for button in buttons {
            alert.addButtonWithTitle(&NSString::from_str(button));
        }
        alert.runModal() == NSAlertFirstButtonReturn
    }
}

fn open_url(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn local_timestamp() -> String {
    let formatter = NSDateFormatter::new();
    formatter.setDateFormat(Some(ns_string!("yyyy-MM-dd HH.mm.ss")));
    formatter.stringFromDate(&NSDate::now()).to_string()
}

mod login_item {
    use objc2::runtime::AnyClass;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    /// macOS 13 起才有 SMAppService，更早的系统返回 `None`，界面据此隐藏该选项。
    pub fn is_enabled() -> Option<bool> {
        AnyClass::get(c"SMAppService")?;
        // SAFETY: 已确认类存在。
        Some(unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled)
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        if is_enabled().is_none() {
            return Err("需要 macOS 13 或更高版本。".into());
        }
        // SAFETY: 已确认类存在。
        let result = unsafe {
            let service = SMAppService::mainAppService();
            if enabled {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        result.map_err(|e| e.localizedDescription().to_string())
    }
}

/// 启动菜单栏应用，直到用户退出。
pub fn run() -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("必须在主线程启动")?;
    let app = NSApplication::sharedApplication(mtm);

    // 重复启动时让已运行的实例出面，避免菜单栏出现两个图标
    if let Some(running) = other_instance() {
        #[allow(deprecated)]
        running.activateWithOptions(
            objc2_app_kit::NSApplicationActivationOptions::ActivateIgnoringOtherApps,
        );
        return Ok(());
    }

    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    APP.with(|slot| {
        let _ = slot.set(delegate);
    });
    GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            on_main(|app| app.start_capture());
        }
    }));
    app.run();
    Ok(())
}

fn other_instance() -> Option<Retained<objc2_app_kit::NSRunningApplication>> {
    let id = objc2_foundation::NSBundle::mainBundle().bundleIdentifier()?;
    let me = std::process::id() as i32;
    let same: Retained<NSArray<_>> =
        objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    same.iter().find(|a| a.processIdentifier() != me)
}
