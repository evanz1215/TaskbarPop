//! 等到下一次畫面更新。

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use taskbarpop_shell::handle::Handle;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows_core::{s, w};

/// 螢幕關掉時不會更新，不能一直等。
const TIMEOUT_MS: u32 = 100;
/// 時脈一到就送出，會剛好碰上 Windows 收集畫面的時候，有時趕上有時沒趕上，畫面反而一頓一頓的。
/// 120 Hz 的螢幕上錯開 2 到 6 毫秒都很平均。
const AFTER_CLOCK_MS: f64 = 3.0;
/// DwmFlush 比這個還快回來，就當成沒有真的等到畫面更新。
const TOO_SOON: Duration = Duration::from_millis(1);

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

/// 離時脈多久才送出；更新率很高的螢幕也要離下一次夠遠。
fn after_clock(refresh_ms: f64) -> f64 {
    AFTER_CLOCK_MS.min(refresh_ms / 2.0)
}

/// 一般的等待最短也要一毫秒以上，而且不準。
fn pause(ms: f64) {
    thread_local!(static TIMER: Option<Handle> = unsafe {
        CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).ok().map(Handle)
    });
    TIMER.with(|timer| {
        let Some(timer) = timer else { return };
        // 負的是從現在起算，單位是 100 奈秒。
        let due = -(ms * 10_000.0) as i64;
        if unsafe { SetWaitableTimer(timer.0, &due, 0, None, None, false) }.is_ok() {
            unsafe { WaitForSingleObject(timer.0, TIMEOUT_MS) };
        }
    });
}

/// 合成時脈的間隔比 DwmFlush 平均；沒有時用 DwmFlush，它也失敗或沒有真的等就自己等。
pub fn wait(refresh_ms: f64) {
    // 沒有另外要等的東西，所以時脈到了是 0。
    if compositor_clock().is_some_and(|wait| unsafe { wait(0, std::ptr::null(), TIMEOUT_MS) } == WAIT_OBJECT_0.0) {
        pause(after_clock(refresh_ms));
        return;
    }
    flush(refresh_ms, || unsafe { DwmFlush() }.is_ok());
}

fn flush(refresh_ms: f64, dwm_flush: impl FnOnce() -> bool) {
    let started = Instant::now();
    if !dwm_flush() {
        std::thread::sleep(Duration::from_millis(8));
    } else if started.elapsed() < TOO_SOON {
        // 螢幕關著時會馬上回報成功，不等的話 CPU 會空轉。
        pause(after_clock(refresh_ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_between_two_updates_at_any_refresh_rate() {
        for hz in [60.0, 120.0, 144.0, 240.0, 500.0] {
            let refresh = 1000.0 / hz;
            assert!(after_clock(refresh) >= 1.0 && after_clock(refresh) <= refresh / 2.0, "{hz}");
        }
    }

    #[test]
    fn waits_for_the_next_frame_and_no_longer() {
        wait(8.0);
        let started = Instant::now();
        for _ in 0..20 {
            wait(8.0);
        }
        // 更新率由 24 到 500 Hz 都符合；馬上回來會讓 CPU 空轉。
        let elapsed = started.elapsed();
        assert!((Duration::from_millis(38)..Duration::from_secs(1)).contains(&elapsed), "{elapsed:?}");
    }

    #[test]
    fn waits_by_itself_when_the_flush_returns_at_once() {
        let started = Instant::now();
        for _ in 0..20 {
            flush(8.0, || true);
        }
        let elapsed = started.elapsed();
        assert!((Duration::from_millis(38)..Duration::from_secs(1)).contains(&elapsed), "{elapsed:?}");
    }
}
