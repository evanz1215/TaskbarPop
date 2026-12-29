//! 錄製快捷鍵時收按鍵的地方：一條專用的執行緒裝上系統層級的鍵盤攔截，把每個按鍵交給 hotkey_recorder 的規則，
//! 照它的回答決定攔不攔，並把結果送給畫面。什麼時候結束都由這條執行緒自己決定，畫面卡住也不會一直攔著鍵盤。

use std::cell::RefCell;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use taskbarpop_core::hotkey::Hotkey;
use taskbarpop_shell::com::to_io;
use taskbarpop_shell::error_log;
use taskbarpop_shell::handle::Handle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::hotkey_recorder::{Input, Limits, Recorder, Report};

/// 攔截到的按鍵交給它，它回答要不要攔下。只在裝攔截的那條執行緒上用。
pub type Sink = Box<dyn FnMut(Input) -> bool>;

/// 停止錄製用的把手：丟掉它，攔截就馬上拆掉，不等按鍵放開。已經結束的再丟也沒關係。
pub struct Stop(Option<Box<dyn FnOnce()>>);

impl Stop {
    pub fn new(stop: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(stop)))
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take() {
            stop();
        }
    }
}

/// 還沒結束、或剛結束的那一次錄製。
struct Running {
    stop: Arc<Handle>,
    thread: JoinHandle<()>,
}

/// 真的錄製。同一時間只有一個攔截：開始新的一次之前，上一次的一定先拆掉。
#[derive(Default)]
pub struct KeyHook {
    last: RefCell<Option<Running>>,
}

impl KeyHook {
    /// 開始錄製。taken 是別的群組已經有效使用的快捷鍵與群組的名稱。結果一個個從通道送來；把手丟掉就停止。
    pub fn record(&self, taken: Vec<(Hotkey, String)>) -> (UnboundedReceiver<Report>, Stop) {
        self.start(taken, Limits::USUAL, install, uninstall)
    }

    /// install 與 uninstall 都在新的執行緒上呼叫，說明見 run。
    fn start<H>(
        &self, taken: Vec<(Hotkey, String)>, limits: Limits, install: impl FnOnce(Sink) -> io::Result<(H, Vec<u32>)> + Send + 'static,
        uninstall: impl FnOnce(H) + Send + 'static,
    ) -> (UnboundedReceiver<Report>, Stop) {
        let (reports, received) = unbounded();
        let failed = reports.clone();
        let previous = self.last.take();
        // 上一次的可能還在等按鍵放開。
        if let Some(previous) = &previous {
            let _ = unsafe { SetEvent(previous.stop.0) };
        }
        let work = move |stop: &Handle| {
            // 等它拆掉了才裝新的。
            if let Some(previous) = previous {
                let _ = previous.thread.join();
            }
            if let Err(error) = run(taken, limits, install, uninstall, stop, reports) {
                error_log::write(error);
            }
        };
        match spawn(work) {
            Ok(running) => {
                let stop = running.stop.clone();
                self.last.replace(Some(running));
                let stop = Stop::new(move || {
                    let _ = unsafe { SetEvent(stop.0) };
                });
                (received, stop)
            }
            Err(error) => {
                error_log::write(error);
                let _ = failed.unbounded_send(Report::Failed);
                (received, Stop::new(|| {}))
            }
        }
    }
}

fn spawn(work: impl FnOnce(&Handle) + Send + 'static) -> io::Result<Running> {
    let stop = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(to_io)?));
    let for_thread = stop.clone();
    let thread = std::thread::Builder::new().name("TaskbarPop 錄製快捷鍵".into()).spawn(move || work(&for_thread))?;
    Ok(Running { stop, thread })
}

/// 規則與送結果的那一頭；攔截的函式和迴圈輪流用。
struct Shared {
    recorder: Recorder,
    started: Instant,
    reports: UnboundedSender<Report>,
}

impl Shared {
    fn key(&mut self, input: Input) -> bool {
        let swallow = self.recorder.key(input, self.started.elapsed());
        self.send();
        swallow
    }

    /// 離下一個期限還有多久；期限到了或已經結束時是 None。
    fn remaining(&mut self) -> Option<Duration> {
        let at = self.started.elapsed();
        self.recorder.tick(at);
        self.send();
        self.recorder.remaining(at)
    }

    fn stop(&mut self) {
        self.recorder.stop();
        self.send();
    }

    /// 畫面已經不在時送不出去，沒有關係。
    fn send(&mut self) {
        for report in self.recorder.take_reports() {
            let _ = self.reports.unbounded_send(report);
        }
    }
}

/// 一次錄製從頭到尾，要在專用的執行緒上呼叫。install 裝上攔截，回傳之後要交給 uninstall 的東西，以及那一刻已經按著的鍵；
/// 裝上之後這條執行緒處理訊息時，每個按鍵都會交給 install 拿到的函式。裝不起來時回報失敗、不拆，錯誤交給呼叫的人記下來。
/// 結束的條件都看規則：Esc、錄到之後按鍵放開了、兩個期限，再加上 stop 這個事件被設定（畫面要求停止）。
fn run<H>(
    taken: Vec<(Hotkey, String)>, limits: Limits, install: impl FnOnce(Sink) -> io::Result<(H, Vec<u32>)>, uninstall: impl FnOnce(H),
    stop: &Handle, reports: UnboundedSender<Report>,
) -> io::Result<()> {
    let failed = reports.clone();
    let shared = Rc::new(RefCell::new(Shared { recorder: Recorder::new(taken, limits), started: Instant::now(), reports }));
    let for_keys = shared.clone();
    // 借不到就是規則正在忙，不該發生；真的發生時放行，不要卡住鍵盤。
    let sink: Sink = Box::new(move |input| for_keys.try_borrow_mut().is_ok_and(|mut shared| shared.key(input)));
    let (hook, already_down) = install(sink).inspect_err(|_| {
        let _ = failed.unbounded_send(Report::Failed);
    })?;
    {
        let mut shared = shared.borrow_mut();
        shared.recorder.already_down(&already_down);
        shared.send();
    }
    loop {
        // 等的時候不能借著，攔截的函式要用。
        let remaining = shared.borrow_mut().remaining();
        let Some(remaining) = remaining else { break };
        if !wait_for_keys(stop, remaining) {
            shared.borrow_mut().stop();
            break;
        }
    }
    uninstall(hook);
    Ok(())
}

/// 等到有按鍵、時間到了或畫面要求停止，並處理排隊的訊息：攔截的函式就是在處理訊息時被呼叫的。要求停止了就回 false。
fn wait_for_keys(stop: &Handle, at_most: Duration) -> bool {
    // 多等一毫秒：差一點點才到期限就醒來的話會空轉。u32::MAX 是永遠等下去，不能用。
    let milliseconds = (at_most.as_millis() + 1).min(u32::MAX as u128 - 1) as u32;
    let woke = unsafe { MsgWaitForMultipleObjectsEx(Some(&[stop.0]), milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    // 等不了的時候也當成要停止，才不會一直空轉。
    if woke == WAIT_OBJECT_0 || woke == WAIT_FAILED {
        return false;
    }
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {}
    true
}

/// 鍵盤攔截收到的訊息是按下還是放開；按著 Alt 時 Windows 給的是 SYS 開頭的那兩個。
fn input(message: u32, key: u32) -> Option<Input> {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => Some(Input::Down(key)),
        WM_KEYUP | WM_SYSKEYUP => Some(Input::Up(key)),
        _ => None,
    }
}

thread_local! {
    /// Windows 呼叫攔截的函式時不能帶別的資料，只能從這裡找到按鍵要交給誰。一條執行緒只裝一個攔截。
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

/// 裝上系統層級的鍵盤攔截。它比已經註冊的全域快捷鍵早看到按鍵，所以別的程式用掉的組合也錄得到，而且不會觸發。
fn install(sink: Sink) -> io::Result<(HHOOK, Vec<u32>)> {
    let hook = unsafe {
        let module = GetModuleHandleW(None).map_err(to_io)?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0).map_err(to_io)?
    };
    SINK.set(Some(sink));
    // 裝好了才看：之後才按下的鍵會先經過攔截，這條執行緒還沒處理訊息，所以這裡看不到它們。
    Ok((hook, pressed_keys()))
}

/// 程式沒有拆就結束時，Windows 會自己移除。
fn uninstall(hook: HHOOK) {
    let _ = unsafe { UnhookWindowsHookEx(hook) };
    SINK.set(None);
}

/// 現在按著的鍵，用攔截會給的鍵碼：不含滑鼠的按鍵，Ctrl、Alt、Shift 只有分左右的那幾個。
fn pressed_keys() -> Vec<u32> {
    let keys = (0x08..=0xFE_u32).filter(|key| !(0x10..=0x12).contains(key));
    keys.filter(|key| unsafe { GetAsyncKeyState(*key as i32) } < 0).collect()
}

/// 每個按鍵 Windows 都呼叫一次，在裝攔截的那條執行緒處理訊息的時候。回傳不是零就是攔下，別的程式都收不到。
unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // 這個代碼的 lparam 一定指向按鍵的資料。
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let swallow = input(wparam.0 as u32, key.vkCode).is_some_and(|input| {
            let ask = |sink: &RefCell<Option<Sink>>| sink.try_borrow_mut().is_ok_and(|mut sink| sink.as_mut().is_some_and(|sink| sink(input)));
            SINK.try_with(ask).unwrap_or(false)
        });
        if swallow {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use futures::channel::mpsc::TryRecvError;

    use crate::hotkey_recorder::Modifiers;

    const CTRL: u32 = 0xA2;
    const ALT: u32 = 0xA4;
    const D: u32 = 'D' as u32;
    /// 測試裡不該等到的期限。
    const LONG: Duration = Duration::from_secs(30);
    const SHORT: Duration = Duration::from_millis(40);
    /// 自己結束的最多等這麼久；正常是幾十毫秒。
    const PATIENCE: Duration = Duration::from_secs(5);

    /// 假的裝與拆：不碰 Windows，只記下做了什麼。裝上時把準備好的按鍵一個個交出去，像是使用者馬上按了它們。
    #[derive(Clone, Default)]
    struct Fake {
        log: Arc<Mutex<Vec<String>>>,
        /// 交出去的按鍵各自有沒有被攔下。
        swallowed: Arc<Mutex<Vec<bool>>>,
    }

    impl Fake {
        fn install(&self, name: &'static str, keys: Vec<Input>) -> impl FnOnce(Sink) -> io::Result<(&'static str, Vec<u32>)> + Send + 'static {
            let fake = self.clone();
            move |mut sink| {
                fake.log.lock().unwrap().push(format!("install {name}"));
                let swallowed: Vec<bool> = keys.into_iter().map(&mut sink).collect();
                fake.swallowed.lock().unwrap().extend(swallowed);
                Ok((name, Vec::new()))
            }
        }

        fn uninstall(&self) -> impl FnOnce(&'static str) + Send + 'static {
            let fake = self.clone();
            move |name| fake.log.lock().unwrap().push(format!("uninstall {name}"))
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    fn held(ctrl: bool, alt: bool) -> Report {
        Report::Held(Modifiers { ctrl, alt, shift: false })
    }

    fn ctrl_alt_d() -> Vec<Input> {
        vec![Input::Down(CTRL), Input::Down(ALT), Input::Down(D)]
    }

    /// 等到送結果的那一頭關了，回傳送過的結果；等太久就算失敗。
    fn all_reports(mut received: UnboundedReceiver<Report>, within: Duration) -> Vec<Report> {
        let (started, mut reports) = (Instant::now(), Vec::new());
        loop {
            match received.try_recv() {
                Ok(report) => reports.push(report),
                Err(TryRecvError::Closed) => return reports,
                Err(TryRecvError::Empty) => {
                    assert!(started.elapsed() < within, "{within:?} 過了還沒結束，已經收到 {reports:?}");
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    fn is_running(hook: &KeyHook) -> bool {
        !hook.last.borrow().as_ref().unwrap().thread.is_finished()
    }

    /// 等到最近一次錄製的執行緒結束；等太久就算失敗。
    fn thread_ended(hook: &KeyHook, within: Duration) {
        let started = Instant::now();
        while is_running(hook) {
            assert!(started.elapsed() < within, "{within:?} 過了執行緒還沒結束");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// 等到裝與拆做到這裡，再多等一下確定沒有多做；等太久就算失敗。
    fn log_stays(fake: &Fake, expected: &[&str]) {
        let started = Instant::now();
        while fake.log().len() < expected.len() {
            assert!(started.elapsed() < PATIENCE, "{PATIENCE:?} 過了只做到 {:?}", fake.log());
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(fake.log(), expected);
    }

    #[test]
    fn messages_become_presses_and_releases() {
        assert_eq!(input(WM_KEYDOWN, D), Some(Input::Down(D)));
        assert_eq!(input(WM_SYSKEYDOWN, D), Some(Input::Down(D)));
        assert_eq!(input(WM_KEYUP, ALT), Some(Input::Up(ALT)));
        assert_eq!(input(WM_SYSKEYUP, ALT), Some(Input::Up(ALT)));
        for other in [0, WM_CHAR, WM_HOTKEY, WM_KEYDOWN - 1, WM_SYSKEYUP + 1] {
            assert_eq!(input(other, D), None, "{other:#x}");
        }
    }

    #[test]
    fn recording_cancels_itself_when_no_key_comes_before_the_limit() {
        let (hook, fake) = (KeyHook::default(), Fake::default());
        let limits = Limits { record: SHORT, release: LONG };
        let started = Instant::now();
        let (received, _stop) = hook.start(Vec::new(), limits, fake.install("a", Vec::new()), fake.uninstall());
        assert_eq!(all_reports(received, PATIENCE), [Report::Cancelled]);
        assert!(started.elapsed() >= SHORT, "{:?}", started.elapsed());
        thread_ended(&hook, PATIENCE);
        assert_eq!(fake.log(), ["install a", "uninstall a"]);
    }

    #[test]
    fn recording_stops_itself_when_the_keys_are_never_released() {
        let (hook, fake) = (KeyHook::default(), Fake::default());
        let limits = Limits { record: LONG, release: SHORT };
        let started = Instant::now();
        let (received, _stop) = hook.start(Vec::new(), limits, fake.install("a", ctrl_alt_d()), fake.uninstall());
        let recorded = Report::Recorded(Hotkey::parse("Ctrl+Alt+D").unwrap());
        assert_eq!(all_reports(received, PATIENCE), [held(true, false), held(true, true), recorded, Report::Stopped]);
        assert!(started.elapsed() >= SHORT, "{:?}", started.elapsed());
        thread_ended(&hook, PATIENCE);
        assert_eq!(*fake.swallowed.lock().unwrap(), [true, true, true]);
        assert_eq!(fake.log(), ["install a", "uninstall a"]);
    }

    #[test]
    fn stop_handle_ends_the_thread_within_a_second() {
        // 還在錄製，以及錄到之後還在等放開。
        for keys in [Vec::new(), ctrl_alt_d()] {
            let (hook, fake) = (KeyHook::default(), Fake::default());
            let limits = Limits { record: LONG, release: LONG };
            let (received, stop) = hook.start(Vec::new(), limits, fake.install("a", keys.clone()), fake.uninstall());
            // 沒有要求停止就不會自己結束。
            log_stays(&fake, &["install a"]);
            assert!(is_running(&hook));

            drop(stop);
            thread_ended(&hook, Duration::from_secs(1));
            assert_eq!(all_reports(received, Duration::ZERO).last(), Some(&Report::Stopped), "{keys:?}");
            assert_eq!(fake.log(), ["install a", "uninstall a"]);
        }
    }

    #[test]
    fn starting_again_takes_the_old_hook_down_before_putting_up_the_new_one() {
        let (hook, fake) = (KeyHook::default(), Fake::default());
        let limits = Limits { record: LONG, release: LONG };
        // 第一次錄到了，按鍵一直沒放開。
        let (first, _first_stop) = hook.start(Vec::new(), limits, fake.install("a", ctrl_alt_d()), fake.uninstall());
        let (second, second_stop) = hook.start(Vec::new(), limits, fake.install("b", Vec::new()), fake.uninstall());
        let recorded = Report::Recorded(Hotkey::parse("Ctrl+Alt+D").unwrap());
        assert_eq!(all_reports(first, PATIENCE), [held(true, false), held(true, true), recorded, Report::Stopped]);
        // 舊的拆掉了才裝新的，新的還裝著。
        log_stays(&fake, &["install a", "uninstall a", "install b"]);
        assert!(is_running(&hook));

        drop(second_stop);
        thread_ended(&hook, Duration::from_secs(1));
        assert_eq!(all_reports(second, Duration::ZERO), [Report::Stopped]);
        assert_eq!(fake.log(), ["install a", "uninstall a", "install b", "uninstall b"]);
    }

    #[test]
    fn failing_to_install_is_reported_and_nothing_is_uninstalled() {
        let fake = Fake::default();
        let (reports, received) = unbounded();
        let stop = Handle(unsafe { CreateEventW(None, true, false, None) }.unwrap());
        let install = |_: Sink| Err::<(&'static str, Vec<u32>), _>(io::Error::other("裝不起來"));
        let limits = Limits { record: LONG, release: LONG };
        // 馬上就回來，不用另外開執行緒。
        let result = run(Vec::new(), limits, install, fake.uninstall(), &stop, reports);
        assert_eq!(result.map_err(|error| error.to_string()), Err("裝不起來".to_string()));
        assert_eq!(all_reports(received, Duration::ZERO), [Report::Failed]);
        assert_eq!(fake.log(), [""; 0]);
    }
}
