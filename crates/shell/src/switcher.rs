//! 查詢開著的視窗，以及把其中一個叫到最前面。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use taskbarpop_core::config::Item;
use taskbarpop_core::window_match::{AppIdentity, OpenWindow};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::open_windows::{OpenWindows, can_run_as_admin};

// 在 UI 執行緒等，不能太久；沒有回應的 App 也不會讓畫面卡住。
const RESTORE_TIMEOUT: Duration = Duration::from_millis(500);
const RESTORE_POLL: Duration = Duration::from_millis(5);

#[derive(Debug)]
pub struct Search {
    /// 所有 App 的視窗，由前到後。
    pub windows: Vec<OpenWindow>,
    /// 這次查到的項目身分；中途停止時只有已經查到的。
    pub identities: HashMap<Item, AppIdentity>,
}

/// 要在背景的 STA 執行緒呼叫。items 是還不知道身分的項目。
pub fn search(items: &[Item], stop: &AtomicBool) -> Search {
    let open = OpenWindows::new(true);
    let windows = open.list();
    let mut identities = HashMap::new();
    for item in items {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        identities.insert(item.clone(), AppIdentity { can_run_as_admin: can_run_as_admin(item), ..open.identity(item) });
    }
    Search { windows, identities }
}

/// 叫到最前面，最小化的先還原。視窗已經關掉、還原不了或 Windows 不允許時是 false。
/// 自己的視窗還在前景時 Windows 才允許，所以要在使用者點選的當下呼叫。
pub fn switch_to(window: isize) -> bool {
    let window = HWND(window as *mut _);
    unsafe {
        if !IsWindow(Some(window)).as_bool() || !restore_if_minimized(window) {
            return false;
        }
        // 被自己的對話框擋住的視窗不能操作，要叫出來的是對話框。
        SetForegroundWindow(if IsWindowEnabled(window).as_bool() { window } else { GetLastActivePopup(window) }).as_bool()
    }
}

fn restore_if_minimized(window: HWND) -> bool {
    unsafe {
        if !IsIconic(window).as_bool() {
            return true;
        }
        // ShowWindow 會等對方處理完，對方沒有回應時就一直等下去。
        // 系統管理員身分的視窗不接受 ShowWindowAsync，但接受和標題列選單相同的「還原」命令。
        if !ShowWindowAsync(window, SW_RESTORE).as_bool()
            && PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0)).is_err()
        {
            return false;
        }
        let waiting = Instant::now();
        while IsIconic(window).as_bool() {
            if waiting.elapsed() > RESTORE_TIMEOUT {
                return false;
            }
            std::thread::sleep(RESTORE_POLL);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_core::w;

    #[test]
    fn closed_window_cannot_be_switched_to() {
        let window = unsafe {
            let module = GetModuleHandleW(None).unwrap();
            // 只收訊息的視窗，不會出現在畫面上。
            CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, Some(HWND_MESSAGE), None, Some(module.into()), None)
        }
        .unwrap();
        unsafe { DestroyWindow(window) }.unwrap();
        assert!(!switch_to(window.0 as isize) && !switch_to(0));
    }
}
