//! error.log，以及沒有視窗時的訊息。

use std::fmt::Display;
use std::io::Write;

use taskbarpop_core::paths;
use taskbarpop_core::texts::Texts;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::HSTRING;

/// 寫不進記錄檔時，沒有更好的地方可以說了，所以不回報。
pub fn write(error: impl Display) {
    let _ = std::fs::create_dir_all(paths::home());
    let file = std::fs::OpenOptions::new().create(true).append(true).open(paths::error_log_file());
    if let Ok(mut file) = file {
        let _ = file.write_all(format!("{} {error}\n\n", now()).as_bytes());
    }
}

fn now() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// 寫進記錄檔並告訴使用者，訊息關閉後才會回來。
pub fn write_and_show(error: impl Display) {
    write(&error);
    show(&Texts::reload().problem(&error.to_string(), &paths::error_log_file().to_string_lossy()));
}

/// 訊息關閉後才會回來。沒有主視窗，不設成最上層會被其他視窗蓋住。
pub fn show(text: &str) {
    let options = MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("TaskbarPop"), options) };
}
