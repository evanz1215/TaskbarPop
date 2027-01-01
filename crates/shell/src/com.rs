//! 使用 Windows 元件（COM）的共同部分。

use std::io;
use std::marker::PhantomData;

use windows::Win32::Foundation::{STG_E_ACCESSDENIED, STG_E_LOCKVIOLATION, STG_E_MEDIUMFULL, STG_E_SHAREVIOLATION};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows_core::{HRESULT, PWSTR};

/// 這個執行緒可以使用 STA 元件，直到它被丟掉。
pub struct Sta(PhantomData<*const ()>);

impl Sta {
    pub fn enter() -> Self {
        // 已經初始化過也要成對地結束，所以不必看結果；失敗時後面的呼叫會回傳錯誤。
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(PhantomData)
    }
}

impl Drop for Sta {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// 和 Sta 相同，另外可以接收拖曳。只有主執行緒需要。
pub struct Ole(PhantomData<*const ()>);

impl Ole {
    pub fn enter() -> Self {
        // 同 Sta::enter。
        let _ = unsafe { OleInitialize(None) };
        Self(PhantomData)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

/// 在自己的 STA 執行緒上執行並等到結束。
pub fn in_sta<T: Send>(run: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = scope.spawn(|| {
            let _sta = Sta::enter();
            run()
        });
        thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// 包在 HRESULT 裡的 Win32 錯誤碼還原成原本的，才能和檔案的錯誤用同樣的方式判斷。
/// 存取檔案的元件也可能回 STG_E_ 開頭的，其中這幾個的後半和 Win32 的代碼相同。
pub fn to_io(error: windows_core::Error) -> io::Error {
    let code = error.code();
    let win32 = (code.0 as u32) >> 16 == 0x8007
        || matches!(code, STG_E_ACCESSDENIED | STG_E_SHAREVIOLATION | STG_E_LOCKVIOLATION | STG_E_MEDIUMFULL);
    io::Error::from_raw_os_error(if win32 { code.0 & 0xFFFF } else { code.0 })
}

pub fn check(code: HRESULT) -> io::Result<()> {
    code.ok().map_err(to_io)
}

/// 讀出 Windows 配置的字串並釋放它。
pub fn take_text(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Some(copy)
    }
}

/// 緩衝區裡到第一個 0 為止的文字。
pub fn text_in(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, ERROR_SHARING_VIOLATION, STG_E_INVALIDHEADER};

    #[test]
    fn file_errors_of_components_become_windows_codes() {
        for (code, expected) in [
            (ERROR_SHARING_VIOLATION.to_hresult(), 32),
            (STG_E_SHAREVIOLATION, 32),
            (STG_E_LOCKVIOLATION, 33),
            (STG_E_ACCESSDENIED, 5),
            (STG_E_MEDIUMFULL, 112),
            (E_FAIL, E_FAIL.0),
            (STG_E_INVALIDHEADER, STG_E_INVALIDHEADER.0),
        ] {
            assert_eq!(check(code).unwrap_err().raw_os_error(), Some(expected), "{code:?}");
        }
    }
}
