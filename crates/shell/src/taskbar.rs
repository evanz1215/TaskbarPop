//! 群組在工作列上的按鈕。

use std::io;
use std::sync::mpsc::channel;
use std::time::Duration;

use taskbarpop_core::layout::{Point, Rect};
use taskbarpop_pop::frame::{Anchor, Screen, middle, nearest};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
use windows_core::{BSTR, HSTRING, PCWSTR};
use windows::Win32::System::Variant::VARIANT;

use crate::com::{Sta, to_io};
use crate::{screens, shortcuts};

const LOCATE_TIMEOUT: Duration = Duration::from_millis(400);
/// 沒有人在等畫面，可以比展開時多等一點，剛啟動時才不會常常查不到。
pub const PIN_TIMEOUT: Duration = Duration::from_secs(2);
const TASKBARS: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinState {
    Pinned,
    NotPinned,
    Unknown,
}

/// 工作列的查詢結果；taskbars 是找到幾條工作列。捲到看不見的按鈕範圍是空的。
#[derive(Clone, Debug, Default)]
pub struct Search {
    pub taskbars: usize,
    pub buttons: Vec<Rect>,
}

/// 找出群組在工作列上的按鈕；找不到或逾時就以現在的滑鼠位置為準。
pub fn locate(group: &str) -> Anchor {
    let id = shortcuts::app_id_for(group);
    locate_from(LOCATE_TIMEOUT, move || find_buttons(&id), screens::cursor(), screens::at, Anchor::from_cursor)
}

/// 用快捷鍵展開時的位置：有按鈕就和 locate 相同；找不到或逾時就從滑鼠所在螢幕的底部中央。
pub fn locate_for_hotkey(group: &str) -> Anchor {
    let id = shortcuts::app_id_for(group);
    locate_from(LOCATE_TIMEOUT, move || find_buttons(&id), screens::cursor(), screens::at, |_, screen| Anchor::from_screen(screen))
}

/// screen_at 回傳離某一點最近的螢幕；missing 是找不到按鈕時用滑鼠位置與它所在的螢幕決定起點。
fn locate_from(
    timeout: Duration, search: impl FnOnce() -> io::Result<Search> + Send + 'static, cursor: Point, screen_at: impl Fn(Point) -> Screen,
    missing: impl FnOnce(Point, Screen) -> Anchor,
) -> Anchor {
    let found = within(timeout, search).and_then(Result::ok);
    match found.and_then(|search| nearest(&search.buttons, cursor)) {
        Some(button) => Anchor::from_button(button, screen_at(middle(button))),
        None => missing(cursor, screen_at(cursor)),
    }
}

/// 群組有沒有釘選到工作列。沒有找到工作列、逾時或出錯都是不知道。
pub fn pin_state(group: &str) -> PinState {
    let id = shortcuts::app_id_for(group);
    pin_state_from(PIN_TIMEOUT, move || find_buttons(&id))
}

fn pin_state_from(timeout: Duration, search: impl FnOnce() -> io::Result<Search> + Send + 'static) -> PinState {
    match within(timeout, search) {
        Some(Ok(found)) if found.taskbars > 0 => {
            if found.buttons.is_empty() { PinState::NotPinned } else { PinState::Pinned }
        }
        _ => PinState::Unknown,
    }
}

/// 跨程序查詢可能一直沒有回應，所以在別的執行緒做，時間到了就不等它。
fn within<T: Send + 'static>(timeout: Duration, run: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _sta = Sta::enter();
        let _ = sender.send(run());
    });
    receiver.recv_timeout(timeout).ok()
}

pub fn find_buttons(app_id: &str) -> io::Result<Search> {
    let find = || unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let is = |property, value: &str| automation.CreatePropertyCondition(property, &VARIANT::from(BSTR::from(value)));
        let windows11 = automation.CreateAndCondition(
            &is(UIA_ClassNamePropertyId, "Taskbar.TaskListButtonAutomationPeer")?,
            &is(UIA_AutomationIdPropertyId, &format!("Appid: {app_id}"))?,
        )?;
        // Windows 10 的按鈕直接用 AppUserModelID 當識別碼。
        let button = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
        let windows10 = automation.CreateAndCondition(&button, &is(UIA_AutomationIdPropertyId, app_id)?)?;
        let condition = automation.CreateOrCondition(&windows11, &windows10)?;
        let mut search = Search::default();
        for class in TASKBARS {
            let class = HSTRING::from(class);
            let mut taskbar = None;
            while let Ok(found) = FindWindowExW(None, taskbar, &class, PCWSTR::null()) {
                taskbar = Some(found);
                search.taskbars += 1;
                let buttons = automation.ElementFromHandle(found)?.FindAll(TreeScope_Descendants, &condition)?;
                for i in 0..buttons.Length()? {
                    search.buttons.push(screens::rect(buttons.GetElement(i)?.CurrentBoundingRectangle()?));
                }
            }
        }
        Ok(search)
    };
    find().map_err(to_io)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn button_on_the_taskbar_means_pinned() {
        let button = Rect { left: 0.0, top: 0.0, right: 40.0, bottom: 40.0 };
        let hidden = Rect { right: 0.0, bottom: 0.0, ..button };
        let state = |taskbars, buttons: &[Rect]| {
            let search = Search { taskbars, buttons: buttons.to_vec() };
            pin_state_from(LONG, move || Ok(search))
        };
        assert_eq!(state(2, &[button]), PinState::Pinned);
        assert_eq!(state(1, &[hidden]), PinState::Pinned);
        assert_eq!(state(1, &[]), PinState::NotPinned);
        assert_eq!(state(0, &[]), PinState::Unknown);
        assert_eq!(pin_state_from(LONG, || Err(io::Error::other("x"))), PinState::Unknown);
        let slow = move || {
            std::thread::sleep(Duration::from_secs(1));
            Ok(Search { taskbars: 1, buttons: vec![button] })
        };
        assert_eq!(pin_state_from(Duration::from_millis(50), slow), PinState::Unknown);
    }

    #[test]
    fn hotkey_uses_the_button_when_there_is_one_and_the_screen_centre_when_not() {
        let screen = |_| Screen {
            bounds: Rect { left: 0.0, top: 0.0, right: 1920.0, bottom: 1080.0 },
            work: Rect { left: 0.0, top: 0.0, right: 1920.0, bottom: 1032.0 },
            scale: 1.0,
            refresh_ms: 16.67,
        };
        let cursor = Point::new(400.0, 300.0);
        let button = Rect { left: 300.0, top: 1034.0, right: 344.0, bottom: 1078.0 };
        let by_hotkey = |search: io::Result<Search>| locate_from(LONG, move || search, cursor, screen, |_, screen| Anchor::from_screen(screen));
        let by_click = |search: io::Result<Search>| locate_from(LONG, move || search, cursor, screen, Anchor::from_cursor);
        let pinned = || Ok(Search { taskbars: 1, buttons: vec![button] });
        let unpinned = || Ok(Search { taskbars: 1, buttons: Vec::new() });

        // 找得到按鈕：兩種都用按鈕的位置。
        assert_eq!(by_hotkey(pinned()).icon, Point::new(322.0, 1056.0));
        assert_eq!(by_hotkey(pinned()), by_click(pinned()));
        // 找不到：快捷鍵從螢幕底部中央，點工作列的照滑鼠的位置。
        let centre = by_hotkey(unpinned());
        assert_eq!((centre.icon, centre.taskbar_top), (Point::new(960.0, 1056.0), 1032.0));
        assert_eq!(by_click(unpinned()).icon, Point::new(400.0, 1056.0));
        // 查詢出錯或逾時也當成找不到。
        assert_eq!(by_hotkey(Err(io::Error::other("x"))), centre);
        let slow = move || {
            std::thread::sleep(Duration::from_secs(1));
            Ok(Search { taskbars: 1, buttons: vec![button] })
        };
        let late = locate_from(Duration::from_millis(50), slow, cursor, screen, |_, screen| Anchor::from_screen(screen));
        assert_eq!(late, centre);
    }

    #[test]
    fn group_that_was_never_pinned_is_not_pinned() {
        // 直接查真的工作列，但是不用正式的 2 秒上限：電腦忙的時候會逾時，那樣是「不知道」。
        assert_eq!(pin_state_from(LONG, || find_buttons("TaskbarPop.Tests.NeverPinned")), PinState::NotPinned);
    }
}
