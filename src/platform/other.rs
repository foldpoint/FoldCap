use super::PermissionStatus;

pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        platform: std::env::consts::OS,
        screen_recording_granted: None,
        accessibility_granted: None,
        hint: Some("Wayland 环境下首次抓屏可能需要通过系统桌面门户授权。".to_string()),
    }
}
