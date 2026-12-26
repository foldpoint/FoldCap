//! 快捷键的录制规则与显示文字。

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

pub const DEFAULT: &str = "alt+KeyA";

/// macOS 虚拟键码、键名与显示文字。只收录适合做截图快捷键的按键。
const KEYS: [(u16, Code, &str); 60] = [
    (0x00, Code::KeyA, "A"),
    (0x0B, Code::KeyB, "B"),
    (0x08, Code::KeyC, "C"),
    (0x02, Code::KeyD, "D"),
    (0x0E, Code::KeyE, "E"),
    (0x03, Code::KeyF, "F"),
    (0x05, Code::KeyG, "G"),
    (0x04, Code::KeyH, "H"),
    (0x22, Code::KeyI, "I"),
    (0x26, Code::KeyJ, "J"),
    (0x28, Code::KeyK, "K"),
    (0x25, Code::KeyL, "L"),
    (0x2E, Code::KeyM, "M"),
    (0x2D, Code::KeyN, "N"),
    (0x1F, Code::KeyO, "O"),
    (0x23, Code::KeyP, "P"),
    (0x0C, Code::KeyQ, "Q"),
    (0x0F, Code::KeyR, "R"),
    (0x01, Code::KeyS, "S"),
    (0x11, Code::KeyT, "T"),
    (0x20, Code::KeyU, "U"),
    (0x09, Code::KeyV, "V"),
    (0x0D, Code::KeyW, "W"),
    (0x07, Code::KeyX, "X"),
    (0x10, Code::KeyY, "Y"),
    (0x06, Code::KeyZ, "Z"),
    (0x1D, Code::Digit0, "0"),
    (0x12, Code::Digit1, "1"),
    (0x13, Code::Digit2, "2"),
    (0x14, Code::Digit3, "3"),
    (0x15, Code::Digit4, "4"),
    (0x17, Code::Digit5, "5"),
    (0x16, Code::Digit6, "6"),
    (0x1A, Code::Digit7, "7"),
    (0x1C, Code::Digit8, "8"),
    (0x19, Code::Digit9, "9"),
    (0x1B, Code::Minus, "-"),
    (0x18, Code::Equal, "="),
    (0x21, Code::BracketLeft, "["),
    (0x1E, Code::BracketRight, "]"),
    (0x29, Code::Semicolon, ";"),
    (0x27, Code::Quote, "'"),
    (0x2B, Code::Comma, ","),
    (0x2F, Code::Period, "."),
    (0x2C, Code::Slash, "/"),
    (0x2A, Code::Backslash, "\\"),
    (0x32, Code::Backquote, "`"),
    (0x31, Code::Space, "空格"),
    (0x7A, Code::F1, "F1"),
    (0x78, Code::F2, "F2"),
    (0x63, Code::F3, "F3"),
    (0x76, Code::F4, "F4"),
    (0x60, Code::F5, "F5"),
    (0x61, Code::F6, "F6"),
    (0x62, Code::F7, "F7"),
    (0x64, Code::F8, "F8"),
    (0x65, Code::F9, "F9"),
    (0x6D, Code::F10, "F10"),
    (0x67, Code::F11, "F11"),
    (0x6F, Code::F12, "F12"),
];

/// 由按键事件生成快捷键。普通按键必须带 ⌘、⌥ 或 ⌃，否则会妨碍正常打字；功能键可单独使用。
pub fn from_key_event(key_code: u16, mods: Modifiers) -> Option<HotKey> {
    let (_, code, label) = KEYS.iter().find(|(k, _, _)| *k == key_code)?;
    let is_function_key = label.len() > 1 && label.starts_with('F');
    let has_modifier = mods.intersects(Modifiers::META | Modifiers::ALT | Modifiers::CONTROL);
    (is_function_key || has_modifier).then(|| HotKey::new(Some(mods), *code))
}

/// 按系统习惯的顺序显示，例如 `⌥A`、`⌃⇧⌘4`。
pub fn label(hotkey: &HotKey) -> String {
    let mut out = String::new();
    for (flag, symbol) in [
        (Modifiers::CONTROL, '⌃'),
        (Modifiers::ALT, '⌥'),
        (Modifiers::SHIFT, '⇧'),
        (Modifiers::META, '⌘'),
    ] {
        if hotkey.mods.contains(flag) {
            out.push(symbol);
        }
    }
    match KEYS.iter().find(|(_, code, _)| *code == hotkey.key) {
        Some((_, _, name)) => out.push_str(name),
        None => out.push_str(&hotkey.key.to_string()),
    }
    out
}

/// 解析设置中的快捷键，内容无效时退回默认值。
pub fn parse_or_default(text: &str) -> HotKey {
    text.parse()
        .or_else(|_| DEFAULT.parse())
        .expect("默认快捷键有效")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recordable_key_survives_a_settings_round_trip() {
        for (key_code, _, name) in KEYS {
            let hotkey = from_key_event(key_code, Modifiers::ALT | Modifiers::SHIFT).unwrap();
            let restored = parse_or_default(&hotkey.into_string());
            assert_eq!(restored, hotkey, "{name}");
            assert_eq!(label(&restored), format!("⌥⇧{name}"));
        }
    }

    #[test]
    fn plain_typing_keys_need_a_modifier() {
        assert!(from_key_event(0x00, Modifiers::empty()).is_none());
        assert!(from_key_event(0x00, Modifiers::SHIFT).is_none());
        assert!(from_key_event(0x00, Modifiers::META).is_some());
        assert!(from_key_event(0x7A, Modifiers::empty()).is_some());
        assert!(from_key_event(0x35, Modifiers::META).is_none());
    }

    #[test]
    fn invalid_settings_fall_back_to_the_default() {
        assert_eq!(label(&parse_or_default("not a key")), "⌥A");
        assert_eq!(label(&parse_or_default(DEFAULT)), "⌥A");
    }
}
