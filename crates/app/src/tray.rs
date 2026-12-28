//! 右下角的圖示。檔案總管可能沒有回應，所以每個動作都在背景執行緒做。

use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use taskbarpop_core::layout::{Point, Rect};
use taskbarpop_shell::screens;
use windows::Win32::Foundation::*;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::HSTRING;

use crate::events::{Event, Poster};

/// 圖示送來的訊息。
pub const CALLBACK: u32 = WM_APP + 1;
const MAX_ATTEMPTS: u32 = 30;
const RETRY_DELAY: Duration = Duration::from_secs(2);
const REMOVE_TIMEOUT: Duration = Duration::from_secs(1);
const ID: u32 = 1;
/// 用鍵盤選了圖示；windows 套件沒有這個常數。
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

/// 檔案總管管理的圖示；測試時換成假的，才不會動到使用者的工作列。
trait Shell {
    /// 已經有圖示，或檔案總管還沒準備好時回 false。
    fn add(&mut self) -> bool;
    /// 改用版本 4 的訊息格式；每次重新放圖示之後都要再設定。
    fn use_version_4(&mut self) -> bool;
    fn delete(&mut self);
}

fn put(shell: &mut impl Shell) -> bool {
    // 檔案總管太慢時，回報失敗的圖示其實可能已經放上去了，所以每次都先移除。
    shell.delete();
    if !shell.add() {
        return false;
    }
    if shell.use_version_4() {
        return true;
    }
    shell.delete();
    false
}

/// 什麼時候再試。
#[derive(Default)]
struct Retries {
    attempts: u32,
    due: Option<Instant>,
}

impl Retries {
    fn start(&mut self) {
        *self = Self { attempts: 1, due: None };
    }

    fn placed(&mut self, done: bool, now: Instant) {
        self.due = (!done && self.attempts < MAX_ATTEMPTS).then_some(now + RETRY_DELAY);
    }

    /// 時間到了就算一次。
    fn take_due(&mut self, now: Instant) -> bool {
        let due = self.due.is_some_and(|due| due <= now);
        if due {
            self.attempts += 1;
            self.due = None;
        }
        due
    }
}

enum Job {
    Place,
    Menu { anchor: Point },
    ReturnFocus,
    Remove(Sender<()>),
}

pub struct Tray {
    jobs: Sender<Job>,
    retries: Retries,
}

impl Tray {
    pub fn new(window: HWND, poster: Poster) -> Self {
        let (jobs, received) = channel();
        let window = window.0 as isize;
        std::thread::spawn(move || {
            let mut shell = Explorer(HWND(window as *mut _));
            for job in received {
                match job {
                    Job::Place => poster.post(Event::TrayPlaced(put(&mut shell))),
                    Job::Menu { anchor } => {
                        let at = menu_position(screens::cursor(), anchor, shell.bounds());
                        poster.post(Event::TrayMenu { x: at.x as i32, y: at.y as i32 });
                    }
                    Job::ReturnFocus => shell.send(NIM_SETFOCUS, shell.data()),
                    Job::Remove(done) => {
                        shell.delete();
                        let _ = done.send(());
                        return;
                    }
                }
            }
        });
        Self { jobs, retries: Retries::default() }
    }

    /// 放上圖示，已經有的會先移除；失敗時自己再試。
    pub fn place(&mut self) {
        self.retries.start();
        let _ = self.jobs.send(Job::Place);
    }

    pub fn placed(&mut self, done: bool) {
        self.retries.placed(done, Instant::now());
    }

    pub fn due(&self) -> Option<Instant> {
        self.retries.due
    }

    pub fn retry_if_due(&mut self) {
        if self.retries.take_due(Instant::now()) {
            let _ = self.jobs.send(Job::Place);
        }
    }

    /// 要打開選單；位置查好之後會送來 TrayMenu。
    pub fn ask_menu(&self, anchor: Point) {
        let _ = self.jobs.send(Job::Menu { anchor });
    }

    /// 用 Esc 關掉選單後，把鍵盤焦點還給通知區。
    pub fn return_focus(&self) {
        let _ = self.jobs.send(Job::ReturnFocus);
    }

    /// 移除圖示。照順序執行，所以正在放的圖示也會被移除；檔案總管沒有回應時最多等 1 秒。
    pub fn remove(self) {
        let (done, finished) = channel();
        let _ = self.jobs.send(Job::Remove(done));
        let _ = finished.recv_timeout(REMOVE_TIMEOUT);
    }
}

#[derive(Debug, PartialEq)]
pub enum Notice {
    OpenSettings,
    Menu(Point),
}

/// 圖示送來的訊息代表什麼；版本 4 的格式。
pub fn notice(wparam: WPARAM, lparam: LPARAM) -> Option<Notice> {
    match lparam.0 as u32 & 0xFFFF {
        NIN_SELECT | NIN_KEYSELECT => Some(Notice::OpenSettings),
        // 座標可能是負的：螢幕在主螢幕的左邊或上面。
        WM_CONTEXTMENU => Some(Notice::Menu(Point::new(wparam.0 as i16 as f64, (wparam.0 >> 16) as i16 as f64))),
        _ => None,
    }
}

/// 用鍵盤打開時，圖示送來的是圖示的位置，滑鼠則在別的地方。
fn menu_position(cursor: Point, anchor: Point, icon: Option<Rect>) -> Point {
    let inside = |r: &Rect, p: Point| p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom;
    icon.filter(|icon| inside(icon, anchor) && !inside(icon, cursor)).map_or(cursor, |icon| Point::new(icon.left, icon.top))
}

/// 真的檔案總管。圖示用視窗加編號辨識，不用 GUID：GUID 會綁定執行檔的路徑。
struct Explorer(HWND);

impl Explorer {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.0, uID: ID, ..Default::default() }
    }

    fn send(&self, message: NOTIFY_ICON_MESSAGE, data: NOTIFYICONDATAW) {
        let _ = unsafe { Shell_NotifyIconW(message, &data) };
    }

    fn bounds(&self) -> Option<Rect> {
        let icon = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.0, uID: ID, ..Default::default() };
        unsafe { Shell_NotifyIconGetRect(&icon) }.ok().map(screens::rect)
    }
}

impl Shell for Explorer {
    fn add(&mut self) -> bool {
        let Some(icon) = small_icon() else { return false };
        let mut data = self.data();
        // 版本 4 沒有 NIF_SHOWTIP 就不顯示提示文字。
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = icon;
        for (to, from) in data.szTip.iter_mut().zip("TaskbarPop".encode_utf16()) {
            *to = from;
        }
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
        // 檔案總管留的是自己的一份。
        let _ = unsafe { DestroyIcon(icon) };
        added
    }

    fn use_version_4(&mut self) -> bool {
        let mut data = self.data();
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) }.as_bool()
    }

    fn delete(&mut self) {
        self.send(NIM_DELETE, self.data());
    }
}

/// 從執行檔取出主螢幕縮放下的小圖示。
fn small_icon() -> Option<HICON> {
    // 主螢幕的左上角一定是 (0,0)。GetSystemMetrics 只知道程式啟動時的縮放，所以自己查。
    let dpi = (screens::at(Point::new(0.0, 0.0)).scale * 96.0).round() as u32;
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    let exe = HSTRING::from(std::env::current_exe().ok()?.as_os_str());
    let mut name = [0u16; 260];
    let length = exe.len().min(name.len() - 1);
    name[..length].copy_from_slice(&exe[..length]);
    let mut icons = [HICON::default()];
    let count = unsafe { PrivateExtractIconsW(&name, 0, size, size, Some(&mut icons), None, 0) };
    (count == 1 && !icons[0].is_invalid()).then_some(icons[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 和檔案總管一樣，同一個圖示不能放兩次。
    #[derive(Default)]
    struct Fake {
        failures: u32,
        version_failures: u32,
        attempts: u32,
        icons: u32,
    }

    impl Shell for Fake {
        fn add(&mut self) -> bool {
            self.attempts += 1;
            if self.attempts <= self.failures || self.icons > 0 {
                return false;
            }
            self.icons += 1;
            true
        }
        fn use_version_4(&mut self) -> bool {
            self.version_failures = self.version_failures.saturating_sub(1);
            self.version_failures == 0
        }
        fn delete(&mut self) {
            self.icons = 0;
        }
    }

    #[test]
    fn there_is_one_icon_and_only_with_the_new_message_format() {
        let mut shell = Fake { version_failures: 2, ..Default::default() };
        assert!(!put(&mut shell));
        assert_eq!(shell.icons, 0);
        for _ in 0..2 {
            assert!(put(&mut shell));
            assert_eq!(shell.icons, 1);
        }
    }

    #[test]
    fn placing_is_tried_thirty_times_two_seconds_apart() {
        let mut shell = Fake { failures: u32::MAX, ..Default::default() };
        let mut retries = Retries::default();
        let mut now = Instant::now();
        for total in [30, 60] {
            retries.start();
            put(&mut shell);
            retries.placed(false, now);
            assert!(!retries.take_due(now + RETRY_DELAY - Duration::from_millis(1)));
            for _ in 0..50 {
                now += RETRY_DELAY;
                if retries.take_due(now) {
                    let done = put(&mut shell);
                    retries.placed(done, now);
                }
            }
            assert_eq!(shell.attempts, total);
        }
        retries.start();
        retries.placed(true, now);
        assert!(!retries.take_due(now + RETRY_DELAY * 5));
    }

    #[test]
    fn only_selecting_and_the_context_menu_do_something() {
        let at = WPARAM(1070 << 16 | 0xFFFB);
        let notice = |code: u32| notice(at, LPARAM((1 << 16 | code) as isize));
        assert_eq!(notice(NIN_SELECT), Some(Notice::OpenSettings));
        assert_eq!(notice(NIN_KEYSELECT), Some(Notice::OpenSettings));
        assert_eq!(notice(WM_CONTEXTMENU), Some(Notice::Menu(Point::new(-5.0, 1070.0))));
        assert_eq!((notice(WM_LBUTTONUP), notice(WM_MOUSEMOVE)), (None, None));
    }

    #[test]
    fn menu_opens_at_the_mouse_or_at_the_icon_for_the_keyboard() {
        let icon = Rect { left: 100.0, top: 1040.0, right: 124.0, bottom: 1080.0 };
        for (cursor, anchor, expected) in [
            ((110.0, 1050.0), (110.0, 1050.0), (110.0, 1050.0)),
            ((500.0, 300.0), (100.0, 1040.0), (100.0, 1040.0)),
            ((500.0, 300.0), (0.0, 0.0), (500.0, 300.0)),
        ] {
            let point = |(x, y)| Point::new(x, y);
            assert_eq!(menu_position(point(cursor), point(anchor), Some(icon)), point(expected));
            assert_eq!(menu_position(point(cursor), point(anchor), None), point(cursor));
        }
    }

    #[test]
    fn own_icon_can_be_loaded() {
        let icon = small_icon().expect("圖示放在執行檔裡");
        let _ = unsafe { DestroyIcon(icon) };
    }
}
