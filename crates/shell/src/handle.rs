//! 用完會自己關閉的 Windows 物件。

use windows::Win32::Foundation::{CloseHandle, HANDLE};

pub struct Handle(pub HANDLE);

// 核心物件可以在任何執行緒使用。
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
