//! 等到下一次畫面更新。

use std::sync::OnceLock;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::*;
use windows_core::{s, w};

/// 螢幕關掉時不會更新，不能一直等。
const TIMEOUT_MS: u32 = 100;

type WaitForClock = unsafe extern "system" fn(count: u32, handles: *const HANDLE, timeout: u32) -> u32;

/// Windows 11 才有，所以執行時才找；直接連結的話 Windows 10 會打不開程式。
fn compositor_clock() -> Option<WaitForClock> {
    static FOUND: OnceLock<Option<WaitForClock>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let library = LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let wait = GetProcAddress(library, s!("DCompositionWaitForCompositorClock"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, WaitForClock>(wait))
    })
}

/// 合成時脈的間隔比 DwmFlush 平均；沒有時用 DwmFlush，它也失敗就自己等。
pub fn wait() {
    // 沒有另外要等的東西，所以時脈到了是 0。
    if compositor_clock().is_some_and(|wait| unsafe { wait(0, std::ptr::null(), TIMEOUT_MS) } == WAIT_OBJECT_0.0) {
        return;
    }
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn waits_for_the_next_frame_and_no_longer() {
        wait();
        let started = Instant::now();
        for _ in 0..20 {
            wait();
        }
        // 更新率由 24 到 500 Hz 都符合；馬上回來會讓 CPU 空轉。
        let elapsed = started.elapsed();
        assert!((Duration::from_millis(38)..Duration::from_secs(1)).contains(&elapsed), "{elapsed:?}");
    }
}
