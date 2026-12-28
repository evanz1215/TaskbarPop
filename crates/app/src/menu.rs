//! 展開的群組與右下角圖示的右鍵選單。用 Windows 自己的選單，輔助工具與鍵盤操作都由它處理。

use taskbarpop_pop::fan::{Command, Entry};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCSTR, PCWSTR, w};

/// 選單與訊息用深色或淺色。這是 uxtheme 沒有公開的函式，沒有它時選單是淺色的，其他都正常。
pub fn use_theme(light: bool) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let find = |number: usize| GetProcAddress(library, PCSTR(number as *const u8));
        if let (Some(set), Some(flush)) = (find(SET_PREFERRED_APP_MODE), find(FLUSH_MENU_THEMES)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(if light { FORCE_LIGHT } else { FORCE_DARK });
            flush();
        }
    }
}

/// 在這個位置打開選單，關閉後才回來；沒有選就是 None。owner 要在前景，點別處時選單才會收起。
pub fn show(owner: HWND, entries: &[Entry], x: i32, y: i32) -> Option<Command> {
    let labels: Vec<(MENU_ITEM_FLAGS, String)> = entries.iter().map(label).collect();
    let chosen = show_labels(owner, &labels, x, y)?;
    match &entries[chosen] {
        Entry::Item { command, .. } => Some(*command),
        Entry::Line => None,
    }
}

/// 傳回選了第幾項。
pub fn show_texts(owner: HWND, texts: &[String], x: i32, y: i32) -> Option<usize> {
    let labels: Vec<_> = texts.iter().map(|text| (MF_STRING, escape(text))).collect();
    show_labels(owner, &labels, x, y)
}

fn show_labels(owner: HWND, labels: &[(MENU_ITEM_FLAGS, String)], x: i32, y: i32) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // 沒有可以打勾的項目時，左邊不留打勾用的空位。
        if labels.iter().all(|(flags, _)| !flags.contains(MF_CHECKED)) {
            let info = MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_STYLE, dwStyle: MNS_NOCHECK, ..Default::default() };
            let _ = SetMenuInfo(menu, &info);
        }
        for (index, (flags, text)) in labels.iter().enumerate() {
            let text = HSTRING::from(text);
            let text = if flags.contains(MF_SEPARATOR) { PCWSTR::null() } else { PCWSTR(text.as_ptr()) };
            let _ = AppendMenuW(menu, *flags, index + 1, text);
        }
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN;
        let chosen = TrackPopupMenuEx(menu, flags.0, x, y, owner, None).0;
        let _ = DestroyMenu(menu);
        (chosen as usize).checked_sub(1)
    }
}

fn label(entry: &Entry) -> (MENU_ITEM_FLAGS, String) {
    match entry {
        Entry::Line => (MF_SEPARATOR, String::new()),
        Entry::Item { text, keys, checked, .. } => {
            let keys = keys.as_ref().map(|keys| format!("\t{}", escape(keys))).unwrap_or_default();
            let check = if *checked == Some(true) { MF_CHECKED } else { MF_UNCHECKED };
            (MF_STRING | check, escape(text) + &keys)
        }
    }
}

// 單獨的 & 會變成底線。
fn escape(text: &str) -> String {
    text.replace('&', "&&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_show_keys_and_checks() {
        let entry = |keys: Option<&str>, checked| Entry::Item {
            command: Command::Settings,
            text: "A & B".into(),
            keys: keys.map(str::to_string),
            checked,
        };
        assert_eq!(label(&entry(Some("Shift+左鍵"), None)), (MF_STRING, "A && B\tShift+左鍵".into()));
        assert_eq!(label(&entry(None, Some(true))), (MF_CHECKED, "A && B".into()));
        assert_eq!(label(&entry(None, Some(false))), (MF_UNCHECKED, "A && B".into()));
        assert!(label(&Entry::Line).0.contains(MF_SEPARATOR));
    }
}
