//! Windows 目前的深淺色、強調色與動畫開關。

use taskbarpop_core::settings::Theme as Choice;
use taskbarpop_pop::theme::Theme;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::BOOL;

use crate::registry;

/// Windows 記錄深淺色的機碼，在 HKEY_CURRENT_USER 底下。
pub const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM_KEY: &str = r"Software\Microsoft\Windows\DWM";
/// 讀不到時用 Windows 預設的藍色。
const DEFAULT_ACCENT: u32 = 0xFF0078D4;

fn number(root: HKEY, path: &str, name: &str) -> Option<u32> {
    registry::read_number(root, path, name).ok().flatten()
}

/// 弧形與選單的主題；強調色不管選哪個主題都跟系統。
pub fn theme(choice: Choice) -> Theme {
    let accent = number(HKEY_CURRENT_USER, DWM_KEY, "AccentColor").map_or(DEFAULT_ACCENT, from_abgr);
    Theme::new(choice, accent, || number(HKEY_CURRENT_USER, PERSONALIZE_KEY, "SystemUsesLightTheme") == Some(1))
}

/// 設定視窗這種一般視窗是不是深色。跟隨系統時看的是 App 的深淺色，和工作列的分開；沒有設定過時是淺色。
pub fn is_dark_window(choice: Choice) -> bool {
    is_dark(choice, PERSONALIZE_KEY)
}

fn is_dark(choice: Choice, key: &str) -> bool {
    match choice {
        Choice::Light => false,
        Choice::Dark => true,
        Choice::System => number(HKEY_CURRENT_USER, key, "AppsUseLightTheme") == Some(0),
    }
}

// 登錄檔裡的紅與藍和我們的順序相反。
fn from_abgr(color: u32) -> u32 {
    0xFF000000 | (color & 0xFF) << 16 | color & 0xFF00 | color >> 16 & 0xFF
}

/// 使用者在 Windows 關掉動畫時是 false。
pub fn animates() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()) };
    on.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::TestKey;
    use windows::Win32::System::Registry::REG_DWORD;

    #[test]
    fn windows_follow_the_app_theme_unless_chosen() {
        let key = TestKey::new();
        assert!(!is_dark(Choice::System, &key.0));
        for (value, dark) in [(0u32, true), (1, false)] {
            registry::write(HKEY_CURRENT_USER, &key.0, "AppsUseLightTheme", REG_DWORD, &value.to_le_bytes()).unwrap();
            assert_eq!(is_dark(Choice::System, &key.0), dark);
            assert!(is_dark(Choice::Dark, &key.0) && !is_dark(Choice::Light, &key.0));
        }
    }

    #[test]
    fn accent_color_is_turned_around() {
        assert_eq!(from_abgr(0xFFD47800), 0xFF0078D4);
        assert!(theme(Choice::Light).light && !theme(Choice::Dark).light);
    }
}
