//! 螢幕與滑鼠，座標都是實體像素。

use taskbarpop_core::layout::{Point, Rect};
use taskbarpop_pop::frame::Screen;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_core::PCWSTR;

pub fn cursor() -> Point {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    Point::new(at.x as f64, at.y as f64)
}

pub fn rect(r: RECT) -> Rect {
    Rect { left: r.left as f64, top: r.top as f64, right: r.right as f64, bottom: r.bottom as f64 }
}

/// 離這一點最近的螢幕。
pub fn at(point: Point) -> Screen {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: point.x as i32, y: point.y as i32 }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let _ = GetMonitorInfoW(monitor, (&raw mut info).cast());
        let (mut dpi, mut other) = (96, 96);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other).is_ok() { dpi as f64 / 96.0 } else { 1.0 };
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let known = EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool();
        // 0 和 1 代表「硬體預設」，不是真的頻率。
        let hertz = if known && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 60 };
        Screen {
            bounds: rect(info.monitorInfo.rcMonitor),
            work: rect(info.monitorInfo.rcWork),
            scale,
            refresh_ms: 1000.0 / hertz as f64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_screen_starts_at_zero() {
        let screen = at(Point::new(0.0, 0.0));
        assert_eq!((screen.bounds.left, screen.bounds.top), (0.0, 0.0));
        assert!(screen.work.bottom <= screen.bounds.bottom && screen.work.right > 0.0);
        assert!(screen.scale >= 1.0 && (1.0..50.0).contains(&screen.refresh_ms));
    }
}
