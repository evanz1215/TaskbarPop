//! 這個 crate 只需要這幾個 Windows 函式，所以不另外加套件。

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const PROFILE: Guid = Guid(0x5E6C858F, 0x0E22, 0x4760, [0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73]);
const DONT_VERIFY: u32 = 0x4000;

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(folder: *const Guid, flags: u32, token: *const (), path: *mut *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *const u16);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
    fn GetCurrentThreadId() -> u32;
    fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32;
}

const MUI_LANGUAGE_NAME: u32 = 8;

/// 現在的當地時間，格式是 yyyyMMdd-HHmmss。
pub fn local_stamp() -> String {
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// 使用者的資料夾。向 Windows 查，不看 %USERPROFILE%：它可能被改過。
pub fn user_profile() -> Option<PathBuf> {
    let mut text = std::ptr::null_mut();
    unsafe {
        let found = SHGetKnownFolderPath(&PROFILE, DONT_VERIFY, std::ptr::null(), &mut text) >= 0 && !text.is_null();
        let path = found.then(|| {
            let length = (0..).take_while(|&i| *text.add(i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(text, length)).into()
        });
        CoTaskMemFree(text);
        path
    }
}

pub fn thread_id() -> u32 {
    unsafe { GetCurrentThreadId() }
}

/// Windows 的顯示語言，例如 zh-TW；查不到時是空的。
pub fn ui_language() -> String {
    let (mut count, mut size) = (0, 0);
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut size) == 0 {
            return String::new();
        }
        let mut buffer = vec![0u16; size as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut size) == 0 {
            return String::new();
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }
}
