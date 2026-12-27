//! 快捷键的跨平台数据模型、录制规则、持久化序列化与显示文字。

use std::fmt;
use std::ops::{BitOr, BitOrAssign};

pub const DEFAULT: &str = "alt+KeyA";

/// 平台无关的修饰键位掩码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const EMPTY: Self = Self(0);
    pub const CONTROL: Self = Self(1 << 0);
    pub const ALT: Self = Self(1 << 1);
    pub const SHIFT: Self = Self(1 << 2);
    pub const META: Self = Self(1 << 3);

    pub const fn empty() -> Self {
        Self::EMPTY
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub fn set(&mut self, flag: Self, enabled: bool) {
        if enabled {
            self.0 |= flag.0;
        } else {
            self.0 &= !flag.0;
        }
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Backslash,
    Backquote,
    Space,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Modifiers,
    pub key: Key,
}

struct KeySpec {
    macos_code: u16,
    windows_vk: u32,
    key: Key,
    id: &'static str,
    display: &'static str,
}

/// 只收录适合做截图快捷键的按键；键名与 W3C KeyboardEvent.code / global-hotkey 保持一致。
const KEYS: [KeySpec; 60] = [
    KeySpec {
        macos_code: 0x00,
        windows_vk: 0x41,
        key: Key::KeyA,
        id: "KeyA",
        display: "A",
    },
    KeySpec {
        macos_code: 0x0B,
        windows_vk: 0x42,
        key: Key::KeyB,
        id: "KeyB",
        display: "B",
    },
    KeySpec {
        macos_code: 0x08,
        windows_vk: 0x43,
        key: Key::KeyC,
        id: "KeyC",
        display: "C",
    },
    KeySpec {
        macos_code: 0x02,
        windows_vk: 0x44,
        key: Key::KeyD,
        id: "KeyD",
        display: "D",
    },
    KeySpec {
        macos_code: 0x0E,
        windows_vk: 0x45,
        key: Key::KeyE,
        id: "KeyE",
        display: "E",
    },
    KeySpec {
        macos_code: 0x03,
        windows_vk: 0x46,
        key: Key::KeyF,
        id: "KeyF",
        display: "F",
    },
    KeySpec {
        macos_code: 0x05,
        windows_vk: 0x47,
        key: Key::KeyG,
        id: "KeyG",
        display: "G",
    },
    KeySpec {
        macos_code: 0x04,
        windows_vk: 0x48,
        key: Key::KeyH,
        id: "KeyH",
        display: "H",
    },
    KeySpec {
        macos_code: 0x22,
        windows_vk: 0x49,
        key: Key::KeyI,
        id: "KeyI",
        display: "I",
    },
    KeySpec {
        macos_code: 0x26,
        windows_vk: 0x4A,
        key: Key::KeyJ,
        id: "KeyJ",
        display: "J",
    },
    KeySpec {
        macos_code: 0x28,
        windows_vk: 0x4B,
        key: Key::KeyK,
        id: "KeyK",
        display: "K",
    },
    KeySpec {
        macos_code: 0x25,
        windows_vk: 0x4C,
        key: Key::KeyL,
        id: "KeyL",
        display: "L",
    },
    KeySpec {
        macos_code: 0x2E,
        windows_vk: 0x4D,
        key: Key::KeyM,
        id: "KeyM",
        display: "M",
    },
    KeySpec {
        macos_code: 0x2D,
        windows_vk: 0x4E,
        key: Key::KeyN,
        id: "KeyN",
        display: "N",
    },
    KeySpec {
        macos_code: 0x1F,
        windows_vk: 0x4F,
        key: Key::KeyO,
        id: "KeyO",
        display: "O",
    },
    KeySpec {
        macos_code: 0x23,
        windows_vk: 0x50,
        key: Key::KeyP,
        id: "KeyP",
        display: "P",
    },
    KeySpec {
        macos_code: 0x0C,
        windows_vk: 0x51,
        key: Key::KeyQ,
        id: "KeyQ",
        display: "Q",
    },
    KeySpec {
        macos_code: 0x0F,
        windows_vk: 0x52,
        key: Key::KeyR,
        id: "KeyR",
        display: "R",
    },
    KeySpec {
        macos_code: 0x01,
        windows_vk: 0x53,
        key: Key::KeyS,
        id: "KeyS",
        display: "S",
    },
    KeySpec {
        macos_code: 0x11,
        windows_vk: 0x54,
        key: Key::KeyT,
        id: "KeyT",
        display: "T",
    },
    KeySpec {
        macos_code: 0x20,
        windows_vk: 0x55,
        key: Key::KeyU,
        id: "KeyU",
        display: "U",
    },
    KeySpec {
        macos_code: 0x09,
        windows_vk: 0x56,
        key: Key::KeyV,
        id: "KeyV",
        display: "V",
    },
    KeySpec {
        macos_code: 0x0D,
        windows_vk: 0x57,
        key: Key::KeyW,
        id: "KeyW",
        display: "W",
    },
    KeySpec {
        macos_code: 0x07,
        windows_vk: 0x58,
        key: Key::KeyX,
        id: "KeyX",
        display: "X",
    },
    KeySpec {
        macos_code: 0x10,
        windows_vk: 0x59,
        key: Key::KeyY,
        id: "KeyY",
        display: "Y",
    },
    KeySpec {
        macos_code: 0x06,
        windows_vk: 0x5A,
        key: Key::KeyZ,
        id: "KeyZ",
        display: "Z",
    },
    KeySpec {
        macos_code: 0x1D,
        windows_vk: 0x30,
        key: Key::Digit0,
        id: "Digit0",
        display: "0",
    },
    KeySpec {
        macos_code: 0x12,
        windows_vk: 0x31,
        key: Key::Digit1,
        id: "Digit1",
        display: "1",
    },
    KeySpec {
        macos_code: 0x13,
        windows_vk: 0x32,
        key: Key::Digit2,
        id: "Digit2",
        display: "2",
    },
    KeySpec {
        macos_code: 0x14,
        windows_vk: 0x33,
        key: Key::Digit3,
        id: "Digit3",
        display: "3",
    },
    KeySpec {
        macos_code: 0x15,
        windows_vk: 0x34,
        key: Key::Digit4,
        id: "Digit4",
        display: "4",
    },
    KeySpec {
        macos_code: 0x17,
        windows_vk: 0x35,
        key: Key::Digit5,
        id: "Digit5",
        display: "5",
    },
    KeySpec {
        macos_code: 0x16,
        windows_vk: 0x36,
        key: Key::Digit6,
        id: "Digit6",
        display: "6",
    },
    KeySpec {
        macos_code: 0x1A,
        windows_vk: 0x37,
        key: Key::Digit7,
        id: "Digit7",
        display: "7",
    },
    KeySpec {
        macos_code: 0x1C,
        windows_vk: 0x38,
        key: Key::Digit8,
        id: "Digit8",
        display: "8",
    },
    KeySpec {
        macos_code: 0x19,
        windows_vk: 0x39,
        key: Key::Digit9,
        id: "Digit9",
        display: "9",
    },
    KeySpec {
        macos_code: 0x1B,
        windows_vk: 0xBD,
        key: Key::Minus,
        id: "Minus",
        display: "-",
    },
    KeySpec {
        macos_code: 0x18,
        windows_vk: 0xBB,
        key: Key::Equal,
        id: "Equal",
        display: "=",
    },
    KeySpec {
        macos_code: 0x21,
        windows_vk: 0xDB,
        key: Key::BracketLeft,
        id: "BracketLeft",
        display: "[",
    },
    KeySpec {
        macos_code: 0x1E,
        windows_vk: 0xDD,
        key: Key::BracketRight,
        id: "BracketRight",
        display: "]",
    },
    KeySpec {
        macos_code: 0x29,
        windows_vk: 0xBA,
        key: Key::Semicolon,
        id: "Semicolon",
        display: ";",
    },
    KeySpec {
        macos_code: 0x27,
        windows_vk: 0xDE,
        key: Key::Quote,
        id: "Quote",
        display: "'",
    },
    KeySpec {
        macos_code: 0x2B,
        windows_vk: 0xBC,
        key: Key::Comma,
        id: "Comma",
        display: ",",
    },
    KeySpec {
        macos_code: 0x2F,
        windows_vk: 0xBE,
        key: Key::Period,
        id: "Period",
        display: ".",
    },
    KeySpec {
        macos_code: 0x2C,
        windows_vk: 0xBF,
        key: Key::Slash,
        id: "Slash",
        display: "/",
    },
    KeySpec {
        macos_code: 0x2A,
        windows_vk: 0xDC,
        key: Key::Backslash,
        id: "Backslash",
        display: "\\",
    },
    KeySpec {
        macos_code: 0x32,
        windows_vk: 0xC0,
        key: Key::Backquote,
        id: "Backquote",
        display: "`",
    },
    KeySpec {
        macos_code: 0x31,
        windows_vk: 0x20,
        key: Key::Space,
        id: "Space",
        display: "空格",
    },
    KeySpec {
        macos_code: 0x7A,
        windows_vk: 0x70,
        key: Key::F1,
        id: "F1",
        display: "F1",
    },
    KeySpec {
        macos_code: 0x78,
        windows_vk: 0x71,
        key: Key::F2,
        id: "F2",
        display: "F2",
    },
    KeySpec {
        macos_code: 0x63,
        windows_vk: 0x72,
        key: Key::F3,
        id: "F3",
        display: "F3",
    },
    KeySpec {
        macos_code: 0x76,
        windows_vk: 0x73,
        key: Key::F4,
        id: "F4",
        display: "F4",
    },
    KeySpec {
        macos_code: 0x60,
        windows_vk: 0x74,
        key: Key::F5,
        id: "F5",
        display: "F5",
    },
    KeySpec {
        macos_code: 0x61,
        windows_vk: 0x75,
        key: Key::F6,
        id: "F6",
        display: "F6",
    },
    KeySpec {
        macos_code: 0x62,
        windows_vk: 0x76,
        key: Key::F7,
        id: "F7",
        display: "F7",
    },
    KeySpec {
        macos_code: 0x64,
        windows_vk: 0x77,
        key: Key::F8,
        id: "F8",
        display: "F8",
    },
    KeySpec {
        macos_code: 0x65,
        windows_vk: 0x78,
        key: Key::F9,
        id: "F9",
        display: "F9",
    },
    KeySpec {
        macos_code: 0x6D,
        windows_vk: 0x79,
        key: Key::F10,
        id: "F10",
        display: "F10",
    },
    KeySpec {
        macos_code: 0x67,
        windows_vk: 0x7A,
        key: Key::F11,
        id: "F11",
        display: "F11",
    },
    KeySpec {
        macos_code: 0x6F,
        windows_vk: 0x7B,
        key: Key::F12,
        id: "F12",
        display: "F12",
    },
];

fn spec_for_key(key: Key) -> &'static KeySpec {
    KEYS.iter()
        .find(|spec| spec.key == key)
        .expect("所有 Key 都在 KEYS 表中")
}

fn is_function_key(spec: &KeySpec) -> bool {
    spec.display.len() > 1 && spec.display.starts_with('F')
}

fn validate_combo(spec: &KeySpec, mods: Modifiers) -> Option<Shortcut> {
    let has_modifier = mods.intersects(Modifiers::META | Modifiers::ALT | Modifiers::CONTROL);
    (is_function_key(spec) || has_modifier).then_some(Shortcut {
        mods,
        key: spec.key,
    })
}

/// 由 macOS 虚拟键码生成快捷键。普通按键必须带 ⌘、⌥ 或 ⌃，功能键可单独使用。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn from_key_event(key_code: u16, mods: Modifiers) -> Option<Shortcut> {
    let spec = KEYS.iter().find(|spec| spec.macos_code == key_code)?;
    validate_combo(spec, mods)
}

/// 由 Windows 虚拟键码（`VK_*`）生成快捷键。普通按键必须带 Ctrl、Alt 或 Win，功能键可单独使用。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn from_windows_vk(vk: u32, mods: Modifiers) -> Option<Shortcut> {
    let spec = KEYS.iter().find(|spec| spec.windows_vk == vk)?;
    validate_combo(spec, mods)
}

impl Shortcut {
    /// 序列化为与配置文件兼容的规范字符串，例如 `"alt+KeyA"`、`"control+shift+KeyX"`。
    pub fn into_string(self) -> String {
        self.to_string()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut mods = Modifiers::empty();
        let mut key_spec: Option<&KeySpec> = None;

        for raw in text.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            match raw.to_ascii_lowercase().as_str() {
                "control" | "ctrl" => mods |= Modifiers::CONTROL,
                "alt" | "option" | "opt" => mods |= Modifiers::ALT,
                "shift" => mods |= Modifiers::SHIFT,
                "meta" | "super" | "command" | "cmd" | "win" => mods |= Modifiers::META,
                _ => {
                    if key_spec.is_some() {
                        return None;
                    }
                    key_spec = KEYS.iter().find(|spec| spec.id.eq_ignore_ascii_case(raw));
                    key_spec?;
                }
            }
        }

        validate_combo(key_spec?, mods)
    }

    /// 转为 Win32 `RegisterHotKey` 所需的 `(fs_modifiers, vk)`（自动带 `MOD_NOREPEAT`）。
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn to_win32_register(self) -> (u32, u32) {
        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0004;
        const MOD_WIN: u32 = 0x0008;
        const MOD_NOREPEAT: u32 = 0x4000;

        let mut fs = MOD_NOREPEAT;
        if self.mods.contains(Modifiers::ALT) {
            fs |= MOD_ALT;
        }
        if self.mods.contains(Modifiers::CONTROL) {
            fs |= MOD_CONTROL;
        }
        if self.mods.contains(Modifiers::SHIFT) {
            fs |= MOD_SHIFT;
        }
        if self.mods.contains(Modifiers::META) {
            fs |= MOD_WIN;
        }
        (fs, spec_for_key(self.key).windows_vk)
    }

    #[cfg(target_os = "macos")]
    pub fn to_global_hotkey(self) -> global_hotkey::hotkey::HotKey {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers as GhModifiers};

        let mut mods = GhModifiers::empty();
        if self.mods.contains(Modifiers::CONTROL) {
            mods |= GhModifiers::CONTROL;
        }
        if self.mods.contains(Modifiers::ALT) {
            mods |= GhModifiers::ALT;
        }
        if self.mods.contains(Modifiers::SHIFT) {
            mods |= GhModifiers::SHIFT;
        }
        if self.mods.contains(Modifiers::META) {
            mods |= GhModifiers::META;
        }

        let code = match self.key {
            Key::KeyA => Code::KeyA,
            Key::KeyB => Code::KeyB,
            Key::KeyC => Code::KeyC,
            Key::KeyD => Code::KeyD,
            Key::KeyE => Code::KeyE,
            Key::KeyF => Code::KeyF,
            Key::KeyG => Code::KeyG,
            Key::KeyH => Code::KeyH,
            Key::KeyI => Code::KeyI,
            Key::KeyJ => Code::KeyJ,
            Key::KeyK => Code::KeyK,
            Key::KeyL => Code::KeyL,
            Key::KeyM => Code::KeyM,
            Key::KeyN => Code::KeyN,
            Key::KeyO => Code::KeyO,
            Key::KeyP => Code::KeyP,
            Key::KeyQ => Code::KeyQ,
            Key::KeyR => Code::KeyR,
            Key::KeyS => Code::KeyS,
            Key::KeyT => Code::KeyT,
            Key::KeyU => Code::KeyU,
            Key::KeyV => Code::KeyV,
            Key::KeyW => Code::KeyW,
            Key::KeyX => Code::KeyX,
            Key::KeyY => Code::KeyY,
            Key::KeyZ => Code::KeyZ,
            Key::Digit0 => Code::Digit0,
            Key::Digit1 => Code::Digit1,
            Key::Digit2 => Code::Digit2,
            Key::Digit3 => Code::Digit3,
            Key::Digit4 => Code::Digit4,
            Key::Digit5 => Code::Digit5,
            Key::Digit6 => Code::Digit6,
            Key::Digit7 => Code::Digit7,
            Key::Digit8 => Code::Digit8,
            Key::Digit9 => Code::Digit9,
            Key::Minus => Code::Minus,
            Key::Equal => Code::Equal,
            Key::BracketLeft => Code::BracketLeft,
            Key::BracketRight => Code::BracketRight,
            Key::Semicolon => Code::Semicolon,
            Key::Quote => Code::Quote,
            Key::Comma => Code::Comma,
            Key::Period => Code::Period,
            Key::Slash => Code::Slash,
            Key::Backslash => Code::Backslash,
            Key::Backquote => Code::Backquote,
            Key::Space => Code::Space,
            Key::F1 => Code::F1,
            Key::F2 => Code::F2,
            Key::F3 => Code::F3,
            Key::F4 => Code::F4,
            Key::F5 => Code::F5,
            Key::F6 => Code::F6,
            Key::F7 => Code::F7,
            Key::F8 => Code::F8,
            Key::F9 => Code::F9,
            Key::F10 => Code::F10,
            Key::F11 => Code::F11,
            Key::F12 => Code::F12,
        };
        HotKey::new(Some(mods), code)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (flag, name) in [
            (Modifiers::CONTROL, "control"),
            (Modifiers::ALT, "alt"),
            (Modifiers::SHIFT, "shift"),
            (Modifiers::META, "meta"),
        ] {
            if self.mods.contains(flag) {
                f.write_str(name)?;
                f.write_str("+")?;
            }
        }
        f.write_str(spec_for_key(self.key).id)
    }
}

/// 按当前平台习惯显示快捷键（macOS 如 `⌥A`、`⌃⇧⌘4`；Windows 如 `Alt+A`、`Ctrl+Shift+4`）。
pub fn label(hotkey: &Shortcut) -> String {
    #[cfg(target_os = "macos")]
    {
        label_macos(hotkey)
    }
    #[cfg(not(target_os = "macos"))]
    {
        label_windows(hotkey)
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn label_macos(hotkey: &Shortcut) -> String {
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
    out.push_str(spec_for_key(hotkey.key).display);
    out
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn label_windows(hotkey: &Shortcut) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(5);
    for (flag, name) in [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::META, "Win"),
    ] {
        if hotkey.mods.contains(flag) {
            parts.push(name);
        }
    }
    parts.push(spec_for_key(hotkey.key).display);
    parts.join("+")
}

/// 解析设置中的快捷键，内容无效时退回默认值。
pub fn parse_or_default(text: &str) -> Shortcut {
    Shortcut::parse(text)
        .or_else(|| Shortcut::parse(DEFAULT))
        .expect("默认快捷键有效")
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_recordable_key_survives_a_settings_round_trip() {
        let mut seen_mac = HashSet::new();
        let mut seen_win = HashSet::new();
        for spec in &KEYS {
            assert!(
                seen_mac.insert(spec.macos_code),
                "duplicate macos code {}",
                spec.id
            );
            assert!(
                seen_win.insert(spec.windows_vk),
                "duplicate win vk {}",
                spec.id
            );

            let mac = from_key_event(spec.macos_code, Modifiers::ALT | Modifiers::SHIFT).unwrap();
            let win = from_windows_vk(spec.windows_vk, Modifiers::ALT | Modifiers::SHIFT).unwrap();
            assert_eq!(mac, win, "{}", spec.id);

            let restored = parse_or_default(&mac.into_string());
            assert_eq!(restored, mac, "{}", spec.id);
            assert_eq!(label_macos(&restored), format!("⌥⇧{}", spec.display));
            assert_eq!(
                label_windows(&restored),
                format!("Alt+Shift+{}", spec.display)
            );

            let (fs, vk) = restored.to_win32_register();
            assert_eq!(vk, spec.windows_vk);
            assert_eq!(fs, 0x4000 | 0x0001 | 0x0004);
        }
    }

    #[test]
    fn plain_typing_keys_need_a_modifier() {
        assert!(from_key_event(0x00, Modifiers::empty()).is_none());
        assert!(from_key_event(0x00, Modifiers::SHIFT).is_none());
        assert!(from_key_event(0x00, Modifiers::META).is_some());
        assert!(from_key_event(0x7A, Modifiers::empty()).is_some());
        assert!(from_key_event(0x35, Modifiers::META).is_none());

        assert!(from_windows_vk(0x41, Modifiers::empty()).is_none());
        assert!(from_windows_vk(0x41, Modifiers::SHIFT).is_none());
        assert!(from_windows_vk(0x41, Modifiers::CONTROL).is_some());
        assert!(from_windows_vk(0x70, Modifiers::empty()).is_some());
        assert!(from_windows_vk(0x1B, Modifiers::ALT).is_none());
    }

    #[test]
    fn invalid_settings_fall_back_to_the_default() {
        assert_eq!(label_macos(&parse_or_default("not a key")), "⌥A");
        assert_eq!(label_windows(&parse_or_default("not a key")), "Alt+A");
        assert_eq!(parse_or_default(DEFAULT).into_string(), "alt+KeyA");
        assert_eq!(
            parse_or_default("ctrl+shift+KeyX").into_string(),
            "control+shift+KeyX"
        );
    }
}
