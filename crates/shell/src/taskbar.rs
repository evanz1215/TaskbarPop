//! 群組在工作列上的按鈕。

use std::io;
use std::sync::mpsc::channel;
use std::time::Duration;

use taskbarpop_core::layout::Rect;
use taskbarpop_pop::frame::{Anchor, middle, nearest};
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
    let cursor = screens::cursor();
    let id = shortcuts::app_id_for(group);
    let found = within(LOCATE_TIMEOUT, move || find_buttons(&id)).and_then(Result::ok);
    match found.and_then(|search| nearest(&search.buttons, cursor)) {
        Some(button) => Anchor::from_button(button, screens::at(middle(button))),
        None => Anchor::from_cursor(cursor, screens::at(cursor)),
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
    fn group_that_was_never_pinned_is_not_pinned() {
        // 直接查真的工作列，但是不用正式的 2 秒上限：電腦忙的時候會逾時，那樣是「不知道」。
        assert_eq!(pin_state_from(LONG, || find_buttons("TaskbarPop.Tests.NeverPinned")), PinState::NotPinned);
    }
}
