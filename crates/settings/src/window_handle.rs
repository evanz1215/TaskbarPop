//! 視窗在 Windows 裡的代號，以及和它有關的操作。

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 測試的視窗沒有代號。
pub fn of(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as _)),
        _ => None,
    }
}

pub fn is_foreground(window: HWND) -> bool {
    unsafe { GetForegroundWindow() == window }
}

/// Windows 可能不讓視窗到前景，那就等使用者切換過來。
pub fn bring_to_front(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}
