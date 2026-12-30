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
/// UI Automation 偶爾會回 E_FAIL，兩個查詢同時進行時特別容易，再查一次就好。
const ATTEMPTS: usize = 5;
const RETRY_PAUSE: Duration = Duration::from_millis(20);
/// Windows 11 的按鈕識別碼是這個加上 AppUserModelID。
const WINDOWS_11_PREFIX: &str = "Appid: ";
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

/// 這些群組在工作列上看得到的按鈕，一次查完；沒有釘選、捲到看不見、逾時或出錯的都沒有。
pub fn locate_groups(groups: &[String]) -> Vec<(String, Rect)> {
    locate_groups_from(LOCATE_TIMEOUT, groups, find_all_buttons)
}

/// search 收到的與回傳的都是 AppUserModelID。
fn locate_groups_from(
    timeout: Duration, groups: &[String], search: impl FnOnce(&[String]) -> io::Result<Vec<(String, Rect)>> + Send + 'static,
) -> Vec<(String, Rect)> {
    if groups.is_empty() {
        return Vec::new();
    }
    let ids: Vec<String> = groups.iter().map(|group| shortcuts::app_id_for(group)).collect();
    let wanted = ids.clone();
    let found = within(timeout, move || search(&wanted)).and_then(Result::ok).unwrap_or_default();
    let visible = found.into_iter().filter(|(_, button)| button.right > button.left && button.bottom > button.top);
    visible.filter_map(|(id, button)| Some((groups[ids.iter().position(|own| *own == id)?].clone(), button))).collect()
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
    let (taskbars, buttons) = retrying(|buttons| {
        let automation = automation()?;
        visit_buttons(&automation, &is_button_of(&automation, app_id)?, |_, area| {
            buttons.push(area);
            Ok(())
        })
    })?;
    Ok(Search { taskbars, buttons })
}

/// 同 find_buttons，一次找很多個；每個按鈕連同它的 AppUserModelID。
fn find_all_buttons(app_ids: &[String]) -> io::Result<Vec<(String, Rect)>> {
    let Some((first, others)) = app_ids.split_first() else { return Ok(Vec::new()) };
    let (_, buttons) = retrying(|buttons| {
        let automation = automation()?;
        let mut condition = is_button_of(&automation, first)?;
        for app_id in others {
            condition = unsafe { automation.CreateOrCondition(&condition, &is_button_of(&automation, app_id)?) }?;
        }
        visit_buttons(&automation, &condition, |button, area| {
            let id = String::from_utf16_lossy(&unsafe { button.CurrentAutomationId() }?);
            buttons.push((id.strip_prefix(WINDOWS_11_PREFIX).unwrap_or(&id).to_string(), area));
            Ok(())
        })
    })?;
    Ok(buttons)
}

/// 出錯就停一下再查，最多 ATTEMPTS 次。search 把按鈕放進收到的清單，每次都是空的，不會混入上一次查到一半的。
fn retrying<B, T>(mut search: impl FnMut(&mut Vec<B>) -> windows_core::Result<T>) -> io::Result<(T, Vec<B>)> {
    let mut attempt = 1;
    loop {
        let mut buttons = Vec::new();
        match search(&mut buttons) {
            Ok(found) => return Ok((found, buttons)),
            Err(error) if attempt == ATTEMPTS => return Err(to_io(error)),
            Err(_) => std::thread::sleep(RETRY_PAUSE),
        }
        attempt += 1;
    }
}

fn automation() -> windows_core::Result<IUIAutomation> {
    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
}

fn is_button_of(automation: &IUIAutomation, app_id: &str) -> windows_core::Result<IUIAutomationCondition> {
    unsafe {
        let is = |property, value: &str| automation.CreatePropertyCondition(property, &VARIANT::from(BSTR::from(value)));
        let windows11 = automation.CreateAndCondition(
            &is(UIA_ClassNamePropertyId, "Taskbar.TaskListButtonAutomationPeer")?,
            &is(UIA_AutomationIdPropertyId, &format!("{WINDOWS_11_PREFIX}{app_id}"))?,
        )?;
        // Windows 10 的按鈕直接用 AppUserModelID 當識別碼。
        let button = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
        let windows10 = automation.CreateAndCondition(&button, &is(UIA_AutomationIdPropertyId, app_id)?)?;
        automation.CreateOrCondition(&windows11, &windows10)
    }
}

/// 對每條工作列上符合的按鈕呼叫 each，回傳有幾條工作列。
fn visit_buttons(
    automation: &IUIAutomation, condition: &IUIAutomationCondition,
    mut each: impl FnMut(&IUIAutomationElement, Rect) -> windows_core::Result<()>,
) -> windows_core::Result<usize> {
    let mut taskbars = 0;
    for class in TASKBARS {
        let class = HSTRING::from(class);
        let mut taskbar = None;
        while let Ok(found) = unsafe { FindWindowExW(None, taskbar, &class, PCWSTR::null()) } {
            taskbar = Some(found);
            taskbars += 1;
            unsafe {
                let buttons = automation.ElementFromHandle(found)?.FindAll(TreeScope_Descendants, condition)?;
                for i in 0..buttons.Length()? {
                    let button = buttons.GetElement(i)?;
                    each(&button, screens::rect(button.CurrentBoundingRectangle()?))?;
                }
            }
        }
    }
    Ok(taskbars)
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
    fn only_buttons_that_can_be_seen_are_places_to_drop() {
        let groups = ["dev", "chat", "gone"].map(String::from);
        let at = |left: f64| Rect { left, top: 1034.0, right: left + 44.0, bottom: 1078.0 };
        let hidden = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
        let found = [("chat", at(100.0)), ("dev", hidden), ("chat", at(2020.0)), ("dev", at(300.0)), ("別的", at(400.0))];
        let search = move |ids: &[String]| {
            assert_eq!(ids, ["dev", "chat", "gone"].map(shortcuts::app_id_for));
            Ok(found.map(|(group, area)| (shortcuts::app_id_for(group), area)).to_vec())
        };
        let expected = [("chat", at(100.0)), ("chat", at(2020.0)), ("dev", at(300.0))].map(|(group, area)| (group.to_string(), area));
        assert_eq!(locate_groups_from(LONG, &groups, search), expected);
        assert_eq!(locate_groups_from(LONG, &groups, |_| Err(io::Error::other("x"))), []);
        assert_eq!(locate_groups_from(LONG, &[], |_| panic!("沒有要查的")), []);
        let slow = move |_: &[String]| {
            std::thread::sleep(Duration::from_secs(1));
            Ok(vec![(shortcuts::app_id_for("dev"), at(0.0))])
        };
        assert_eq!(locate_groups_from(Duration::from_millis(50), &groups, slow), []);
    }

    /// 前 failures 次各放進一個按鈕之後才失敗，之後放進兩個並成功；回傳結果與查了幾次。
    fn search_failing(failures: usize) -> (io::Result<(usize, Vec<usize>)>, usize) {
        let mut calls = 0;
        let result = retrying(|buttons| {
            calls += 1;
            buttons.push(calls * 10);
            if calls <= failures {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            buttons.push(calls * 10 + 1);
            Ok(2)
        });
        (result, calls)
    }

    #[test]
    fn failed_search_is_tried_again_from_an_empty_list() {
        let (result, calls) = search_failing(0);
        assert_eq!((result.unwrap(), calls), ((2, vec![10, 11]), 1));
        let (result, calls) = search_failing(2);
        assert_eq!((result.unwrap(), calls), ((2, vec![30, 31]), 3));
        let (result, calls) = search_failing(4);
        assert_eq!((result.unwrap(), calls), ((2, vec![50, 51]), 5));
    }

    #[test]
    fn search_that_keeps_failing_reports_the_error_after_five_tries() {
        let start = std::time::Instant::now();
        let (result, calls) = search_failing(usize::MAX);
        assert_eq!(calls, 5);
        assert_eq!(result.unwrap_err().raw_os_error(), Some(-2147467259));
        // 中間停了四次。
        assert!(start.elapsed() >= Duration::from_millis(80));
    }

    #[test]
    fn several_groups_that_were_never_pinned_have_no_buttons() {
        let ids = ["A", "B", "C"].map(|name| format!("TaskbarPop.Tests.NeverPinned{name}"));
        assert_eq!(within(LONG, move || find_all_buttons(&ids)).unwrap().unwrap(), []);
    }

    #[test]
    fn group_that_was_never_pinned_is_not_pinned() {
        // 直接查真的工作列，但是不用正式的 2 秒上限：電腦忙的時候會逾時，那樣是「不知道」。
        assert_eq!(pin_state_from(LONG, || find_buttons("TaskbarPop.Tests.NeverPinned")), PinState::NotPinned);
    }
}
