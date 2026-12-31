//! 群組的全域快捷鍵：哪些組合可以用、文字的寫法，以及常駐程式註冊不成時寫的狀態檔。

use std::fmt;
use std::io;
use std::path::Path;

use crate::json::{self, Value};
use crate::safe_file;

/// 可以當快捷鍵的按鍵。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// 大寫英文字母或數字。
    Character(char),
    /// F1 到 F12。
    Function(u8),
}

impl Key {
    /// 所有可以選的按鍵：A 到 Z、0 到 9、F1 到 F12。
    pub fn all() -> Vec<Key> {
        ('A'..='Z').chain('0'..='9').map(Key::Character).chain((1..=12).map(Key::Function)).collect()
    }

    /// Windows 的虛擬鍵碼。
    pub fn virtual_key(self) -> u32 {
        match self {
            Key::Character(c) => c as u32,
            Key::Function(number) => 0x6F + number as u32,
        }
    }

    /// 從 Windows 的虛擬鍵碼讀回來；不能當快捷鍵的鍵（例如 Home、數字鍵盤的數字、F13）是 None。
    pub fn from_virtual_key(code: u32) -> Option<Self> {
        match code {
            0x30..=0x39 | 0x41..=0x5A => Some(Key::Character(char::from(code as u8))),
            0x70..=0x7B => Some(Key::Function((code - 0x6F) as u8)),
            _ => None,
        }
    }

    fn is_valid(self) -> bool {
        match self {
            Key::Character(c) => c.is_ascii_uppercase() || c.is_ascii_digit(),
            Key::Function(number) => (1..=12).contains(&number),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let mut characters = text.chars();
        let first = characters.next()?;
        let rest = characters.as_str();
        let key = if rest.is_empty() {
            Key::Character(first.to_ascii_uppercase())
        } else {
            let plain = first.eq_ignore_ascii_case(&'f') && !rest.starts_with('0') && rest.bytes().all(|b| b.is_ascii_digit());
            Key::Function(rest.parse().ok().filter(|_| plain)?)
        };
        key.is_valid().then_some(key)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Character(c) => write!(f, "{c}"),
            Key::Function(number) => write!(f, "F{number}"),
        }
    }
}

/// 一組可以用的快捷鍵；不能用的組合建立不出來。寫成文字是「Ctrl+Alt+1」。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: Key,
}

impl Hotkey {
    /// 字母與數字要兩個以上的輔助鍵；F1 到 F12 有 Ctrl 或 Alt 就可以，但是 Alt+F4 不行。不能用時回 None。
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: Key) -> Option<Self> {
        let allowed = match key {
            // 三個裡面有兩個，就一定有 Ctrl 或 Alt。
            Key::Character(_) => [ctrl, alt, shift].into_iter().filter(|&on| on).count() >= 2,
            Key::Function(number) => (ctrl || alt) && !(number == 4 && alt && !ctrl && !shift),
        };
        (key.is_valid() && allowed).then_some(Self { ctrl, alt, shift, key })
    }

    /// 輔助鍵的順序與大小寫不拘，加號兩邊可以有空白；其他寫法與不能用的組合都回 None。
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = Key::parse(parts.pop()?)?;
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        for part in parts {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" => &mut ctrl,
                "alt" => &mut alt,
                "shift" => &mut shift,
                _ => return None,
            };
            // 同一個輔助鍵寫兩次。
            if std::mem::replace(modifier, true) {
                return None;
            }
        }
        Self::new(ctrl, alt, shift, key)
    }

    pub fn ctrl(&self) -> bool {
        self.ctrl
    }

    pub fn alt(&self) -> bool {
        self.alt
    }

    pub fn shift(&self) -> bool {
        self.shift
    }

    pub fn key(&self) -> Key {
        self.key
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                f.write_str(name)?;
            }
        }
        write!(f, "{}", self.key)
    }
}

/// 常駐程式註冊不成的快捷鍵，例如別的程式先用了。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable {
    /// 群組的 id。
    pub group: String,
    pub hotkey: Hotkey,
}

/// 狀態檔的內容：{"unavailable":[{"group":"chat","hotkey":"Ctrl+Alt+1"}]}。
pub fn status_text(unavailable: &[Unavailable]) -> String {
    let member = |name: &str, value| (Some(name.to_string()), value);
    let entry = |one: &Unavailable| {
        Value::Object(vec![member("group", Value::text(&one.group)), member("hotkey", Value::text(one.hotkey.to_string()))])
    };
    Value::Object(vec![member("unavailable", Value::Array(unavailable.iter().map(entry).collect()))]).to_compact()
}

/// 看不懂的內容當成沒有；看不懂的項目略過。
pub fn parse_status(text: &str) -> Vec<Unavailable> {
    let Ok(root) = json::parse(text.trim_start_matches('\u{FEFF}')) else { return Vec::new() };
    let entry = |entry: &Value| {
        let group = entry.get("group")?.as_str()?.to_string();
        let hotkey = Hotkey::parse(entry.get("hotkey")?.as_str()?)?;
        Some(Unavailable { group, hotkey })
    };
    root.get("unavailable").and_then(Value::as_array).map_or_else(Vec::new, |list| list.iter().filter_map(entry).collect())
}

/// 只有常駐程式會寫。檔案正被別的程式使用時會等一下再試。
pub fn write_status(path: &Path, unavailable: &[Unavailable]) -> io::Result<()> {
    let text = status_text(unavailable);
    safe_file::retry_while_busy(|| safe_file::write_replaceable(path, text.as_bytes()))
}

/// 檔案不存在或讀不到時當成沒有。
pub fn read_status(path: &Path) -> Vec<Unavailable> {
    std::fs::read_to_string(path).map_or_else(|_| Vec::new(), |text| parse_status(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    fn written(text: &str) -> Option<String> {
        Hotkey::parse(text).map(|hotkey| hotkey.to_string())
    }

    #[test]
    fn text_is_read_in_any_order_or_case_and_written_one_way() {
        for (text, expected) in [
            ("ctrl+alt+1", "Ctrl+Alt+1"),
            ("Ctrl+Alt+1", "Ctrl+Alt+1"),
            ("Alt+Ctrl+1", "Ctrl+Alt+1"),
            (" Ctrl + Alt + 1 ", "Ctrl+Alt+1"),
            ("Alt+Shift+F5", "Alt+Shift+F5"),
            ("Ctrl+Shift+K", "Ctrl+Shift+K"),
            ("Ctrl+F1", "Ctrl+F1"),
            ("Alt+F5", "Alt+F5"),
            ("Ctrl+Alt+Shift+Z", "Ctrl+Alt+Shift+Z"),
            ("shift+CTRL+k", "Ctrl+Shift+K"),
            ("alt+f12", "Alt+F12"),
            ("Ctrl+Alt+F4", "Ctrl+Alt+F4"),
            ("Alt+Shift+F4", "Alt+Shift+F4"),
        ] {
            assert_eq!(written(text).as_deref(), Some(expected), "{text:?}");
        }
    }

    #[test]
    fn combinations_that_are_not_allowed_are_refused() {
        for text in [
            "1", "Shift+A", "Ctrl+C", "Alt+A", "Shift+F1", "F1", "Ctrl+", "Ctrl+Alt+Home", "Win+1", "Alt+F4", "Ctrl+Alt+1+2", "",
            " ", "+", "Ctrl+Alt", "Ctrl+Ctrl+1", "Ctrl+Alt+F13", "Ctrl+Alt+F0", "Ctrl+Alt+F01", "Ctrl+Alt+é", "Ctrl+Alt+１",
            "Ctrl+Alt++", "Ctrl Alt 1", "Control+Alt+1", "Ctrl+F+1",
        ] {
            assert_eq!(written(text), None, "{text:?}");
        }
    }

    #[test]
    fn checked_boxes_follow_the_same_rules_as_text() {
        let made = |ctrl, alt, shift, key| Hotkey::new(ctrl, alt, shift, key).map(|hotkey| hotkey.to_string());
        assert_eq!(made(true, false, true, Key::Character('K')).as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(made(false, true, false, Key::Function(5)).as_deref(), Some("Alt+F5"));
        assert_eq!(made(false, true, false, Key::Function(4)), None);
        assert_eq!(made(true, false, false, Key::Character('C')), None);
        assert_eq!(made(false, false, true, Key::Function(1)), None);
        assert_eq!(made(true, true, false, Key::Character('k')), None);
        assert_eq!(made(true, true, false, Key::Function(13)), None);

        let hotkey = Hotkey::parse("alt+shift+f5").unwrap();
        assert_eq!((hotkey.ctrl(), hotkey.alt(), hotkey.shift(), hotkey.key()), (false, true, true, Key::Function(5)));
    }

    #[test]
    fn every_key_can_be_chosen_and_has_its_windows_code() {
        let keys = Key::all();
        assert_eq!(keys.len(), 48);
        assert_eq!(keys.iter().map(Key::to_string).collect::<Vec<_>>().join(" "), "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1 2 3 4 5 6 7 8 9 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12");
        for key in keys {
            let hotkey = Hotkey::new(true, true, false, key).unwrap();
            assert_eq!(Hotkey::parse(&hotkey.to_string()), Some(hotkey));
        }
        let code = |key: Key| key.virtual_key();
        assert_eq!((code(Key::Character('A')), code(Key::Character('0')), code(Key::Function(1)), code(Key::Function(12))), (0x41, 0x30, 0x70, 0x7B));
    }

    #[test]
    fn keys_are_read_back_from_their_windows_codes() {
        let read = Key::from_virtual_key;
        assert_eq!(
            (read(0x41), read(0x30), read(0x70), read(0x7B)),
            (Some(Key::Character('A')), Some(Key::Character('0')), Some(Key::Function(1)), Some(Key::Function(12)))
        );
        // Home、數字鍵盤的 1、F13，以及緊鄰在可以用的範圍外面的鍵碼。
        for code in [0x24, 0x61, 0x7C, 0x2F, 0x3A, 0x40, 0x5B, 0x6F, 0] {
            assert_eq!(read(code), None, "{code:#x}");
        }
        let keys = Key::all();
        assert_eq!(keys.len(), 48);
        for key in keys {
            assert_eq!(read(key.virtual_key()), Some(key), "{key}");
        }
        // 讀得回來的就只有這 48 個。
        assert_eq!((0..=0x1FF).filter(|code| read(*code).is_some()).count(), 48);
    }

    #[test]
    fn status_file_lists_what_could_not_be_registered() {
        let temp = TempFolder::new();
        let path = temp.file("hotkeys.json");
        assert!(read_status(&path).is_empty());

        let list = [
            Unavailable { group: "chat".into(), hotkey: Hotkey::parse("Ctrl+Alt+1").unwrap() },
            Unavailable { group: "dev".into(), hotkey: Hotkey::parse("Alt+F5").unwrap() },
        ];
        write_status(&path, &list[..1]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"unavailable":[{"group":"chat","hotkey":"Ctrl+Alt+1"}]}"#);
        write_status(&path, &list).unwrap();
        assert_eq!(read_status(&path), list);
        write_status(&path, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"unavailable":[]}"#);
        assert!(read_status(&path).is_empty());
    }

    #[test]
    fn status_that_cannot_be_understood_is_empty() {
        for text in ["", "{", "[]", "{}", r#"{"unavailable":5}"#, r#"{"unavailable":[5,{"group":"a"},{"group":1,"hotkey":"Alt+F5"},{"group":"a","hotkey":"Ctrl+C"}]}"#] {
            assert!(parse_status(text).is_empty(), "{text:?}");
        }
        let mixed = parse_status(r#"{"unavailable":[{"group":"a","hotkey":"Ctrl+C"},{"group":"b","hotkey":"alt+f5"}]}"#);
        assert_eq!(mixed, [Unavailable { group: "b".into(), hotkey: Hotkey::parse("Alt+F5").unwrap() }]);
    }
}
