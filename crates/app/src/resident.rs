//! 常駐在背景的那一份程式。畫面都在一個執行緒，會等的工作都在背景執行緒，做完再送回來。

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use taskbarpop_core::backups::DayBackup;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::gate::ToggleGate;
use taskbarpop_core::layout::{Point, Rect};
use taskbarpop_core::request::{InstanceNames, Request};
use taskbarpop_core::settings::Settings;
use taskbarpop_core::store::GroupStore;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{paths, settings};
use taskbarpop_pop::fan::{Action, Command, Entry, Fan};
use taskbarpop_pop::frame::{Anchor, Frame};
use taskbarpop_pop::view::Icon;
use taskbarpop_shell::com::{Sta, to_io};
use taskbarpop_shell::environment::Refresher;
use taskbarpop_shell::launcher::{self, Outcome as Launch};
use taskbarpop_shell::pipe::{self, Listener};
use taskbarpop_shell::{appearance, error_log, instance, screens, shell_icon, switcher, taskbar};
use taskbarpop_update::service::Service;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

use crate::drag_label::DragLabel;
use crate::events::{Event, Icons, Opening, Poster, Then, WAKE, now};
use crate::frame_clock;
use crate::hotkeys::{Asked, Groups, Hotkeys, OnWindow, Press};
use crate::fan_window::{self, FanWindow, Outcome};
use crate::lookup::Lookup;
use crate::rebuild::Rebuilder;
use crate::tray::{self, Notice, Tray};
use crate::{cli, drag, menu, save};

// 由點群組啟動時，先讓第一次展開跑完。
const START_DELAY: Duration = Duration::from_secs(3);
const CLOSE_SETTINGS_TIMEOUT: Duration = Duration::from_secs(3);
/// 結束時最多等捷徑重建這麼久；--exit 只等 5 秒。
const REBUILD_TIMEOUT: Duration = Duration::from_secs(3);
const POLL_INTERVAL: Duration = Duration::from_millis(30);
/// 選單開著時由 Windows 的迴圈收訊息，靠計時器才輪得到我們。
const MENU_TIMER: usize = 1;
const MENU_TIMER_MS: u32 = 10;

struct Message {
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
}

thread_local! {
    static MESSAGES: RefCell<VecDeque<Message>> = const { RefCell::new(VecDeque::new()) };
    static RESIDENT: RefCell<Option<Resident>> = const { RefCell::new(None) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    /// 不放在 RESIDENT：正在處理別的事時也會收到通知。
    static ENVIRONMENT: RefCell<Option<Refresher>> = const { RefCell::new(None) };
}

enum Menu {
    Fan { number: u64, index: usize, x: i32, y: i32 },
    Tray { x: i32, y: i32 },
}

/// 展開的群組換成新內容的原因，決定焦點留在哪裡。
enum Changed {
    /// 從桌面拖入：不取得焦點。
    Added,
    Reordered { from: usize, to: usize },
    /// 第 index 個搬到別的群組了。
    MovedAway { index: usize },
}

struct Resident {
    window: HWND,
    poster: Poster,
    events: Receiver<Event>,
    taskbar_created: u32,
    /// 設定檔與照它註冊的快捷鍵。快捷鍵註冊在 window 上，WM_HOTKEY 和其他訊息一樣先排進 MESSAGES。
    groups: Groups<OnWindow>,
    lookup: Lookup,
    /// 比視窗早查到的結果，視窗建立後才用得到。
    found: Option<(u64, crate::lookup::Found)>,
    gate: ToggleGate,
    fans: Vec<FanWindow>,
    /// 拖曳時游標旁的說明。
    label: DragLabel,
    /// 拖曳存檔時同一天只備份一次。
    backup: DayBackup,
    rebuilder: Rebuilder,
    /// 最後一次開啟要求；等待期間又點了一次時以最後一次為準。
    number: u64,
    /// 還沒做完的展開與啟動。
    busy: usize,
    was_busy: bool,
    preparing: Option<Arc<AtomicBool>>,
    /// 已經先查過一次工作列。
    is_taskbar_ready: bool,
    showing: HashSet<String>,
    /// 啟動一個項目，以及顯示訊息直到使用者關閉；測試換成假的。都在背景執行緒呼叫。
    launch_item: fn(&Item) -> Launch,
    show_text: fn(&str),
    tray: Option<Tray>,
    tray_due: Option<Instant>,
    listener: Option<Listener>,
    /// 正在打開的設定視窗的程序，0 代表沒有。
    settings: Arc<AtomicU32>,
    /// 沒有更新功能時是 None。
    updates: Option<Service>,
    /// 給更新的執行緒看的：有群組展開時不安裝。
    group_open: Arc<AtomicBool>,
    menu: Option<Menu>,
    next_poll: Instant,
    started: Instant,
    exiting: bool,
    quit: bool,
}

/// 要在 STA 執行緒呼叫；收到結束的要求才會回來。
/// first 是啟動後先處理的要求；None 代表只在背景準備好，不顯示任何視窗。
pub fn run(names: &InstanceNames, first: Option<Request>) -> std::io::Result<()> {
    std::panic::set_hook(Box::new(|panic| error_log::write(panic)));
    // 在視窗收得到通知之前就開始記。
    ENVIRONMENT.set(Some(Refresher::for_current_user()));
    let window = create_windows()?;
    let (sender, events) = channel();
    let poster = Poster::new(sender, window);
    let requests = poster.clone();
    let listener = Listener::start(&names.pipe, move |request| requests.post(Event::Request(request)))?;
    let group_open = Arc::new(AtomicBool::new(false));
    let (opened, results) = (group_open.clone(), poster.clone());
    let updates = Service::for_current_user(
        move || opened.load(Ordering::Relaxed),
        || instance::settings().is_ok_and(|names| instance::exists(&names.mutex)),
        move || results.post(Event::OpenSettings),
    );
    if let Some(updates) = &updates {
        updates.run();
    }
    let now = Instant::now();
    let mut resident = Resident {
        window,
        poster,
        events,
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        groups: Groups::new(GroupStore::new(paths::groups_file()), Hotkeys::new(OnWindow(window), paths::hotkeys_file())),
        lookup: Lookup::default(),
        found: None,
        gate: ToggleGate::default(),
        fans: Vec::new(),
        label: DragLabel::default(),
        backup: DayBackup::default(),
        rebuilder: Rebuilder::new(),
        number: 0,
        busy: 0,
        was_busy: false,
        preparing: None,
        is_taskbar_ready: false,
        showing: HashSet::new(),
        launch_item: launcher::launch,
        show_text: error_log::show,
        tray: None,
        tray_due: paths::shows_tray_icon().then(|| now + if first.is_some() { START_DELAY } else { Duration::ZERO }),
        listener: Some(listener),
        settings: Arc::default(),
        updates,
        group_open,
        menu: None,
        next_poll: now,
        started: now,
        exiting: false,
        quit: false,
    };
    // 不管為什麼啟動都先讀設定檔：快捷鍵要註冊，狀態檔要重寫。設定有錯時先記著，等使用者點了群組才顯示。
    resident.refresh();
    resident.rebuilder.resume();
    match first {
        Some(request) => resident.request(request),
        None => resident.prepare(),
    }
    RESIDENT.set(Some(resident));
    main_loop();
    if with(|resident| resident.rebuilder.wait(REBUILD_TIMEOUT)) == Some(false) {
        error_log::write("Rebuilding the group shortcuts did not finish before exiting.");
    }
    RESIDENT.set(None);
    Ok(())
}

/// 收訊息與叫醒主迴圈用的視窗，不顯示。純訊息視窗收不到 TaskbarCreated，所以是一般視窗。
fn create_windows() -> std::io::Result<HWND> {
    unsafe {
        let cursor = LoadCursorW(None, IDC_ARROW).map_err(to_io)?;
        for name in [fan_window::CLASS, w!("TaskbarPop.Tray")] {
            let class = WNDCLASSW { lpfnWndProc: Some(window_procedure), lpszClassName: name, hCursor: cursor, ..Default::default() };
            if RegisterClassW(&class) == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("TaskbarPop.Tray"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).map_err(to_io)
    }
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_GETOBJECT => {
            // 正在處理別的事時問的，當成還沒準備好。
            let answer = RESIDENT.with(|resident| {
                let resident = resident.try_borrow().ok()?;
                let fan = resident.as_ref()?.fans.iter().find(|fan| fan.handle() == window)?;
                fan.answer(wparam, lparam)
            });
            if let Some(answer) = answer {
                return answer;
            }
        }
        WM_TIMER if wparam.0 == MENU_TIMER => {
            pump();
            return LRESULT(0);
        }
        // lparam 指向的文字只有現在讀得到，不能排進 MESSAGES。
        WM_SETTINGCHANGE => {
            if unsafe { is_text(lparam, "Environment") } {
                let _ = ENVIRONMENT.try_with(|environment| {
                    if let Ok(environment) = environment.try_borrow() {
                        environment.iter().for_each(Refresher::request);
                    }
                });
            }
        }
        WAKE | WM_TIMER | WM_NCHITTEST | WM_SETCURSOR | WM_CREATE | WM_NCCREATE | WM_NCDESTROY | WM_DESTROY => {}
        _ => {
            // 視窗正在結束時收到的訊息已經沒有地方處理。
            let _ = MESSAGES.try_with(|messages| {
                if let Ok(mut messages) = messages.try_borrow_mut() {
                    messages.push_back(Message { window, message, wparam, lparam });
                }
            });
            if message == WM_CLOSE {
                return LRESULT(0);
            }
        }
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// pointer 指向的文字是不是 expected；空指標不是。要是以 0 結尾的 UTF-16。
unsafe fn is_text(pointer: LPARAM, expected: &str) -> bool {
    let text = pointer.0 as *const u16;
    // 一不同就停，不會讀超過結尾。
    !text.is_null() && expected.encode_utf16().chain([0]).enumerate().all(|(i, c)| unsafe { *text.add(i) } == c)
}

fn main_loop() {
    // 電腦忙碌時也要趕上每一格畫面。平常都在等待，不會占用別的程式的時間。
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    loop {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let next = pump();
        if let Some((window, wanted, entries, scale)) = with(Resident::take_menu).flatten() {
            open_menu(window, wanted, entries, scale);
            continue;
        }
        match next {
            Next::Quit => return,
            Next::Frame { refresh_ms } => frame_clock::wait(refresh_ms),
            Next::Wait(due) => {
                let wait = due.map_or(u32::MAX, |due| due.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
                unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            }
        }
    }
}

enum Next {
    Quit,
    /// 還在動，要畫下一格。
    Frame { refresh_ms: f64 },
    Wait(Option<Instant>),
}

fn with<T>(run: impl FnOnce(&mut Resident) -> T) -> Option<T> {
    RESIDENT.with(|resident| resident.try_borrow_mut().ok()?.as_mut().map(run))
}

/// 處理排隊的事並畫一格。
fn pump() -> Next {
    let turn = || with(Resident::turn).unwrap_or(Next::Wait(None));
    catch_unwind(AssertUnwindSafe(turn)).unwrap_or_else(|_| {
        // 出錯的視窗若還留著，可能每一格畫面都再錯一次。
        with(|resident| resident.fans.clear());
        Next::Wait(None)
    })
}

/// 選單關閉後才回來；這段期間不能占用 RESIDENT，計時器才能繼續處理事情。
/// scale 是展開的視窗所在螢幕的縮放比例，選單上的圖示照它決定大小。
fn open_menu(window: HWND, wanted: Menu, entries: Vec<Entry>, scale: f64) {
    MENU_OPEN.set(true);
    let owner = with(|resident| resident.window).unwrap_or(window);
    unsafe {
        // 不是前景視窗就收不到 Esc，點別處時也不會收起。
        let _ = SetForegroundWindow(window);
        SetTimer(Some(owner), MENU_TIMER, MENU_TIMER_MS, None);
    }
    let (x, y) = match wanted {
        Menu::Fan { x, y, .. } | Menu::Tray { x, y } => (x, y),
    };
    let chosen = if let Menu::Tray { .. } = wanted {
        let texts = Texts::current();
        let chosen = menu::show_texts(window, &[texts.settings_command(), texts.exit_command()], x, y);
        let escaped = chosen.is_none() && unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } != 0;
        with(|resident| resident.tray_chosen(chosen, escaped));
        None
    } else {
        menu::show(window, &entries, scale, x, y)
    };
    let _ = unsafe { KillTimer(Some(owner), MENU_TIMER) };
    MENU_OPEN.set(false);
    if let Menu::Fan { number, index, .. } = wanted {
        with(|resident| resident.menu_chosen(number, index, chosen));
    }
}

impl Resident {
    fn turn(&mut self) -> Next {
        while let Some(message) = MESSAGES.with(|messages| messages.borrow_mut().pop_front()) {
            self.message(message);
        }
        while let Ok(event) = self.events.try_recv() {
            self.event(event);
        }
        let time = Instant::now();
        if self.tray_due.is_some_and(|due| due <= time) {
            self.tray_due = None;
            self.tray.insert(Tray::new(self.window, self.poster.clone())).place();
        }
        if let Some(tray) = &mut self.tray {
            tray.retry_if_due();
        }
        if !self.fans.is_empty() && self.next_poll <= time {
            self.next_poll = time + POLL_INTERVAL;
            for i in 0..self.fans.len() {
                let outcomes = self.fans[i].poll(MENU_OPEN.get());
                self.outcomes(i, outcomes);
            }
        }
        let at = now();
        let mut moving = None;
        for fan in &mut self.fans {
            if fan.frame(at) {
                moving = Some(fan.anchor.screen.refresh_ms);
            }
        }
        self.fans.retain(|fan| !fan.is_closed());
        self.label.show(self.fans.iter().find_map(FanWindow::said).as_ref());

        let busy = self.busy > 0 || !self.fans.is_empty();
        self.group_open.store(!self.fans.is_empty(), Ordering::Relaxed);
        if std::mem::replace(&mut self.was_busy, busy) && !busy && !self.exiting {
            self.when_idle();
        }
        if self.quit {
            return Next::Quit;
        }
        if let Some(refresh_ms) = moving {
            return Next::Frame { refresh_ms };
        }
        let poll = (!self.fans.is_empty()).then_some(self.next_poll);
        Next::Wait([poll, self.tray_due, self.tray.as_ref().and_then(Tray::due)].into_iter().flatten().min())
    }

    fn message(&mut self, m: Message) {
        if m.window == self.window {
            if m.message == self.taskbar_created {
                if let Some(tray) = &mut self.tray {
                    tray.place();
                }
            } else if m.message == tray::CALLBACK {
                match tray::notice(m.wparam, m.lparam) {
                    Some(Notice::OpenSettings) => self.open_settings(None),
                    Some(Notice::Menu(anchor)) => {
                        if let Some(tray) = &self.tray {
                            tray.ask_menu(anchor);
                        }
                    }
                    None => {}
                }
            } else if m.message == WM_HOTKEY && !self.exiting {
                close_menu();
                let fans = &self.fans;
                let press = self.groups.message(m.message, m.wparam.0, |id| fans.iter().any(|fan| is_showing(fan, id)));
                self.forget_if_reread();
                self.pressed(press);
            }
        } else if let Some(i) = self.fan_of(m.window) {
            let outcomes = self.fans[i].message(m.message, m.wparam, m.lparam, MENU_OPEN.get());
            if let Some(index) = self.fans[i].take_lifted() {
                self.find_targets(i, index);
            }
            self.outcomes(i, outcomes);
        }
    }

    fn fan_of(&self, window: HWND) -> Option<usize> {
        self.fans.iter().position(|fan| fan.handle() == window)
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Request(request) => {
                close_menu();
                self.request(request);
            }
            Event::Located { opening, anchor, icons } => {
                self.busy -= 1;
                self.lookup.remember(icons);
                if opening.number == self.number && !self.exiting {
                    self.open(opening, anchor);
                }
            }
            Event::Searched { number, plan, search } => {
                let found = self.lookup.finish(plan, search);
                if number == self.number {
                    self.found = Some((number, found));
                    self.use_found();
                }
            }
            Event::Prepared { icons, plan, search } => {
                self.lookup.remember(icons);
                if let Some(search) = search {
                    self.lookup.finish(plan, search);
                }
                let stopped = self.preparing.take().is_some_and(|stop| stop.load(Ordering::Relaxed));
                // 停下來的期間可能已經又閒置了，那次通知當時沒有作用。
                if stopped && self.busy == 0 && self.fans.is_empty() {
                    self.when_idle();
                }
            }
            Event::IconsLoaded(icons) => {
                show_icons(&mut self.fans, &icons.loaded);
                self.lookup.remember(icons);
            }
            Event::Launched(message) => {
                self.busy -= 1;
                if let Some(text) = message {
                    self.show(text, Then::Nothing);
                }
            }
            Event::MessageClosed { text, then } => {
                self.showing.remove(&text);
                if let Then::OpenSettings(group) = then {
                    self.open_settings(group);
                }
            }
            Event::OpenSettings => self.open_settings(None),
            Event::SettingsFailed(reason) => {
                self.show(Texts::reload().cannot_open_settings(&reason), Then::Nothing);
            }
            Event::TrayPlaced(done) => {
                if let Some(tray) = &mut self.tray {
                    tray.placed(done);
                }
            }
            Event::TrayMenu { x, y } => {
                close_menu();
                self.menu = Some(Menu::Tray { x, y });
            }
            Event::Invoke { window, index } => {
                if let Some(i) = self.fan_of(HWND(window as *mut _)) {
                    let outcomes = self.fans[i].choose(index);
                    self.outcomes(i, outcomes);
                }
            }
            Event::Focus { window, index } => {
                if let Some(i) = self.fan_of(HWND(window as *mut _)) {
                    self.fans[i].focus(index);
                }
            }
            Event::Dragged { window, drag } => {
                if let Some(i) = self.fan_of(HWND(window as *mut _)) {
                    let outcomes = self.fans[i].dragged(drag);
                    self.outcomes(i, outcomes);
                }
            }
            Event::Targets { number, index, targets } => {
                if let Some(fan) = self.fans.iter_mut().find(|fan| fan.number == number) {
                    fan.set_targets(index, targets);
                }
            }
            Event::Quit => self.quit = true,
        }
    }

    fn request(&mut self, request: Request) {
        if self.exiting {
            return;
        }
        let (id, started) = match request {
            Request::Exit => return self.exit(false),
            Request::Group { id, started } => (id, started),
            Request::Settings(group) => return self.open_settings(group),
            Request::CheckUpdate => return self.updates.iter().for_each(Service::check),
            Request::UpdateNow => return self.updates.iter().for_each(Service::update_now),
            Request::CancelUpdate => return self.updates.iter().for_each(Service::cancel),
            Request::Refresh => return self.refresh(),
        };
        let launched = now() - (instance::now() - started) as f64 / 1e7;
        let asked = self.groups.requested(&id);
        self.forget_if_reread();
        match asked {
            Asked::Empty => self.settings_for_empty(id),
            Asked::Open(group) => self.toggle(group, launched),
            Asked::Missing => {
                let text = self.groups.store.not_found(&id);
                self.show(text, Then::OpenSettings(None));
            }
        }
    }

    /// 還沒放 App 的群組：打開設定視窗並選到它；設定檔有錯就先顯示。
    fn settings_for_empty(&mut self, id: String) {
        let then = Then::OpenSettings(Some(id));
        match self.groups.store.take_errors() {
            Some(text) => self.show(text, then),
            None => self.after(then),
        }
    }

    /// 設定檔有變就重新讀取，快捷鍵也照新內容增減。圖示檔可能剛換過，所以設定檔沒變也重新載入圖示。
    fn refresh(&mut self) {
        self.groups.refresh();
        self.groups.take_reread();
        self.lookup.forget();
    }

    // 記住的圖示與身分是照舊的設定檔查的。
    fn forget_if_reread(&mut self) {
        if self.groups.take_reread() {
            self.lookup.forget();
        }
    }

    /// 按了群組的快捷鍵。
    fn pressed(&mut self, press: Press) {
        match press {
            Press::Expand(group) => {
                self.interrupt();
                self.expand(group, None, true);
            }
            Press::Collapse(id) => {
                self.interrupt();
                self.collapse_group(&id);
            }
            Press::OpenSettings(id) => self.settings_for_empty(id),
            Press::Nothing => {}
        }
    }

    /// 新的要求來了：閒置時的準備先停下，還在等位置的那一次展開也不算了。
    fn interrupt(&mut self) {
        if let Some(stop) = &self.preparing {
            stop.store(true, Ordering::Relaxed);
        }
        self.number += 1;
    }

    /// 回傳這個群組是不是正展開著；是的話開始收合。
    fn collapse_group(&mut self, id: &str) -> bool {
        let open = self.fans.iter_mut().find(|fan| is_showing(fan, id));
        open.map(FanWindow::collapse).is_some()
    }

    /// 點了工作列上的群組：展開它；已經展開時改成收合。
    fn toggle(&mut self, group: Group, launched: f64) {
        self.interrupt();
        if self.collapse_group(&group.id) {
            return;
        }
        if !self.gate.should_open(&group.id, self.started.elapsed()) {
            return;
        }
        self.expand(group, Some(launched), false);
    }

    /// by_hotkey：找不到工作列按鈕時從螢幕底部中央展開，展開後焦點在第一個項目。
    fn expand(&mut self, group: Group, launched: Option<f64>, by_hotkey: bool) {
        let requested = now();
        for fan in &mut self.fans {
            fan.collapse();
        }
        self.busy += 1;
        let number = self.number;
        let plan = self.lookup.plan(&group.items, false);
        self.search(plan, None, move |plan, search| Event::Searched { number, plan, search });
        let missing = self.lookup.missing_icons(group.items.iter());
        let poster = self.poster.clone();
        std::thread::spawn(move || {
            // 位置與圖示同時查。
            let id = group.id.clone();
            let locating = std::thread::spawn(move || if by_hotkey { taskbar::locate_for_hotkey(&id) } else { taskbar::locate(&id) });
            let icons = load_icons(&missing, None);
            let anchor = locating.join().unwrap_or_else(|_| {
                let cursor = screens::cursor();
                let screen = screens::at(cursor);
                if by_hotkey { Anchor::from_screen(screen) } else { Anchor::from_cursor(cursor, screen) }
            });
            poster.post(Event::Located { opening: Opening { number, group, requested, launched, by_hotkey }, anchor, icons });
        });
    }

    fn search(
        &self, plan: crate::lookup::Plan, stop: Option<Arc<AtomicBool>>,
        done: impl FnOnce(crate::lookup::Plan, switcher::Search) -> Event + Send + 'static,
    ) {
        let poster = self.poster.clone();
        std::thread::spawn(move || {
            let _sta = Sta::enter();
            let search = switcher::search(&plan.unknown, &stop.unwrap_or_default());
            poster.post(done(plan, search));
        });
    }

    fn open(&mut self, opening: Opening, anchor: Anchor) {
        let settings = load_settings(&paths::settings_file());
        let theme = appearance::theme(settings.theme);
        let group = opening.group;
        // 等待期間改過設定檔時，記住的圖示已經清掉了。
        self.lookup.remember(icons_of(&self.lookup.missing_icons(group.items.iter())));
        let icons = group.items.iter().map(|item| self.lookup.icons[item].clone()).collect();
        let items = group.items.clone();
        let frame = Frame::compute(settings.layout, group.items.len(), &anchor);
        let mut fan = Fan::new(group, icons, settings, theme, frame, appearance::animates());
        if opening.by_hotkey {
            fan.focus_first();
        }
        let created = FanWindow::new(opening.number, fan, anchor, self.poster.clone(), now(), opening.requested, opening.launched);
        match created {
            Ok(mut fan) => {
                fan.open(self.poster.clone());
                self.next_poll = Instant::now() + POLL_INTERVAL;
                self.fans.push(fan);
                self.use_found();
                self.retry_icons(&items);
            }
            Err(error) => error_log::write(error),
        }
    }

    /// 之前取不到圖示的在背景再取一次，成功的才換上；仍然不行的等下次展開。
    fn retry_icons(&mut self, items: &[Item]) {
        let Some((failed, running)) = self.lookup.retry_icons(items) else { return };
        let poster = self.poster.clone();
        std::thread::spawn(move || {
            let mut icons = load_icons(&failed, None);
            icons.loaded.retain(|(item, _)| !icons.failed.contains(item));
            icons.failed.clear();
            // 先丟掉，收到結果之後馬上展開也能再重試。
            drop(running);
            if !icons.loaded.is_empty() {
                poster.post(Event::IconsLoaded(icons));
            }
        });
    }

    /// 查詢視窗和建立視窗不一定哪個先完成，兩邊都好了才能標示開著的 App。
    fn use_found(&mut self) {
        let Some((number, _)) = &self.found else { return };
        let Some(i) = self.fans.iter().position(|fan| fan.number == *number) else { return };
        let (_, found) = self.found.take().expect("剛才還在");
        let fan = &mut self.fans[i];
        fan.fan.set_elevatable(found.elevatable);
        fan.fan.set_openers(found.openers);
        fan.fan.set_windows(found.windows);
        fan.fan.set_running(found.running, now());
        fan.redraw();
        // 查好之前按過 Ctrl+Enter 的，現在才知道要啟動哪些。
        let outcomes = fan.act(Fan::open_all_if_waiting);
        if !outcomes.is_empty() {
            close_menu();
        }
        self.outcomes(i, outcomes);
    }

    fn outcomes(&mut self, i: usize, outcomes: Vec<Outcome>) {
        for outcome in outcomes {
            match outcome {
                Outcome::Do(action @ (Action::Choose { .. } | Action::SwitchTo(_))) => {
                    if let Some(item) = switch_or_launch(action, switcher::switch_to) {
                        self.launch(vec![item]);
                    }
                }
                Outcome::Do(Action::LaunchAll(items)) => self.launch(items),
                Outcome::Do(Action::SaveStyle(style)) => {
                    if let Err(text) = save::style(style) {
                        self.show(text, Then::Nothing);
                    }
                }
                Outcome::Do(Action::SaveAdmin { item, admin }) => match save::admin(&self.fans[i].fan.group.id, &item, admin) {
                    Ok(()) => self.fans[i].fan.admin_saved(item, admin),
                    Err(text) => self.show(text, Then::Nothing),
                },
                Outcome::Do(Action::OpenSettings) => {
                    let id = self.fans[i].fan.group.id.clone();
                    self.open_settings(Some(id));
                }
                Outcome::Dismissed => {
                    let fan = &self.fans[i];
                    let over = contains(fan.anchor.button, screens::cursor());
                    self.gate.closed_by_deactivation(&fan.fan.group.id, over, self.started.elapsed());
                }
                Outcome::Add(paths) => self.add(i, &paths),
                Outcome::Reorder { from, to } => self.reorder(i, from, to),
                Outcome::MoveTo { index, group } => self.move_to(i, index, &group),
                Outcome::Open { name, opener, files } => {
                    self.start(std::iter::once_with(move || launcher::open_with(&name, &opener, &files)));
                }
                Outcome::Menu { index, x, y } => {
                    self.menu = Some(Menu::Fan { number: self.fans[i].number, index, x, y });
                }
            }
        }
    }

    /// 把檔案加到第 i 個視窗的群組，存成之後馬上換成新內容。
    fn add(&mut self, i: usize, paths: &[String]) {
        let shown = self.fans[i].fan.shown_group();
        match save::add(&paths::groups_file(), &shown, paths, &mut self.backup, |error| error_log::write(error)) {
            Ok(added) => {
                self.rebuilder.request(&added.before);
                self.refresh();
                self.replace(i, added.group, Changed::Added);
                if let Some(text) = added.message {
                    self.show(text, Then::Nothing);
                }
            }
            Err(text) => {
                self.refresh();
                self.show(text, Then::Nothing);
            }
        }
    }

    /// 把第 i 個視窗的第 from 個項目移到第 to 個，存成之後馬上換成新的順序；沒有存成就回到原位。
    fn reorder(&mut self, i: usize, from: usize, to: usize) {
        let shown = self.fans[i].fan.shown_group();
        let result = save::reorder(&paths::groups_file(), &shown, from, to, &mut self.backup, |error| error_log::write(error));
        self.dragged(i, result, Changed::Reordered { from, to });
    }

    /// 在背景查第 i 個視窗的第 index 個項目可以拖到哪些群組的按鈕上。
    fn find_targets(&self, i: usize, index: usize) {
        let (number, shown, poster) = (self.fans[i].number, self.fans[i].fan.shown_group(), self.poster.clone());
        std::thread::spawn(move || {
            let targets = drag::targets(&paths::groups_file(), &shown, index, taskbar::locate_groups);
            poster.post(Event::Targets { number, index, targets });
        });
    }

    /// 把第 i 個視窗的第 index 個項目搬到另一個群組，存成之後馬上換成剩下的內容；沒有存成就回到原位。
    fn move_to(&mut self, i: usize, index: usize, group: &str) {
        let shown = self.fans[i].fan.shown_group();
        let result = save::move_to(&paths::groups_file(), &shown, index, group, &mut self.backup, |error| error_log::write(error));
        self.dragged(i, result, Changed::MovedAway { index });
    }

    /// 拖圖示存檔之後：換成新內容，沒有剩下項目時收合。
    fn dragged(&mut self, i: usize, result: Result<save::Saved, String>, changed: Changed) {
        match result {
            Ok(saved) => {
                self.rebuilder.request(&saved.before);
                self.refresh();
                if saved.group.items.is_empty() {
                    self.fans[i].collapse();
                } else {
                    self.replace(i, saved.group, changed);
                }
            }
            Err(text) => {
                self.fans[i].put_back();
                self.refresh();
                self.show(text, Then::Nothing);
            }
        }
    }

    /// 第 i 個視窗換成顯示 group；新項目的圖示與執行中的小點在背景查，查好再換上去。
    /// 排序與搬走之後原本的焦點留著，從桌面拖入時不取得焦點。
    fn replace(&mut self, i: usize, group: Group, changed: Changed) {
        self.interrupt();
        let number = self.number;
        let (old, poster) = (&self.fans[i], self.poster.clone());
        let replaced = match changed {
            Changed::Added => old.replaced(number, group, poster),
            Changed::Reordered { from, to } => old.reordered(number, group, from, to, poster),
            Changed::MovedAway { index } => old.without(number, group, index, poster),
        };
        let mut fan = match replaced {
            Ok(fan) => fan,
            Err(error) => {
                self.fans[i].put_back();
                return error_log::write(error);
            }
        };
        // 重讀設定檔時清掉了，這一組的還能用。
        let old = &self.fans[i].fan;
        for (before, (item, icon)) in old.group.items.iter().zip(old.icons()) {
            self.lookup.keep(before, item, icon);
        }
        if !matches!(changed, Changed::Added) && self.fans[i].is_foreground() {
            fan.open(self.poster.clone());
        } else {
            fan.open_quietly(self.poster.clone());
        }
        let items = fan.fan.group.items.clone();
        // 新的先顯示，舊的才關掉，畫面不會閃一下。
        self.fans[i] = fan;
        let plan = self.lookup.plan(&items, false);
        self.search(plan, None, move |plan, search| Event::Searched { number, plan, search });
        let (missing, poster) = (self.lookup.missing_icons(items.iter()), self.poster.clone());
        if !missing.is_empty() {
            std::thread::spawn(move || poster.post(Event::IconsLoaded(load_icons(&missing, None))));
        }
    }

    /// 要打開的選單、它屬於哪個視窗，以及那個視窗所在螢幕的縮放比例。
    fn take_menu(&mut self) -> Option<(HWND, Menu, Vec<Entry>, f64)> {
        let wanted = self.menu.take()?;
        let choice = settings::load(&paths::settings_file()).theme;
        menu::use_theme(appearance::theme(choice).light);
        match wanted {
            Menu::Tray { .. } => {
                Texts::reload();
                Some((self.window, wanted, Vec::new(), 1.0))
            }
            Menu::Fan { number, index, .. } => {
                let fan = self.fans.iter().find(|fan| fan.number == number && !fan.fan.is_closing())?;
                Some((fan.handle(), wanted, fan.fan.menu(index), fan.fan.frame.scale))
            }
        }
    }

    fn menu_chosen(&mut self, number: u64, index: usize, chosen: Option<Command>) {
        let Some(i) = self.fans.iter().position(|fan| fan.number == number) else { return };
        self.fans[i].forget_presses();
        if let Some(command) = chosen {
            let outcomes = self.fans[i].act(|fan, at| fan.command(index, command, at));
            self.outcomes(i, outcomes);
        }
    }

    fn tray_chosen(&mut self, chosen: Option<usize>, escaped: bool) {
        match chosen {
            Some(0) => self.open_settings(None),
            Some(_) => self.exit(true),
            None if escaped => {
                if let Some(tray) = &self.tray {
                    tray.return_focus();
                }
            }
            None => {}
        }
    }

    /// 照順序啟動，前一個有結果才啟動下一個。
    fn launch(&mut self, items: Vec<Item>) {
        let launch = self.launch_item;
        self.start(items.into_iter().map(move |item| launch(&item)));
    }

    /// 在同一個背景執行緒一個一個取出結果，取的時候才真的啟動；每一個都各自回報。
    fn start(&mut self, results: impl ExactSizeIterator<Item = Launch> + Send + 'static) {
        self.busy += results.len();
        let poster = self.poster.clone();
        // 啟動時可能停在系統管理員的確認視窗，放在別的執行緒收合動畫才不會卡住。
        std::thread::spawn(move || {
            let _sta = Sta::enter();
            for result in results {
                let failed = match result {
                    Launch::Failed(message) => Some(message),
                    Launch::Started | Launch::CancelledByUser => None,
                };
                poster.post(Event::Launched(failed));
            }
        });
    }

    fn when_idle(&mut self) {
        // 等收合後才顯示：訊息視窗會搶走焦點，讓剛展開的群組立刻收起來。
        if let Some(text) = self.groups.store.take_errors() {
            self.show(text, Then::OpenSettings(None));
        }
        self.prepare();
    }

    /// 趁閒置先載入圖示、查好項目的身分（上次沒查到的再查一次），使用者點擊時才不會等。收到開啟要求就停下，等下次閒置再繼續。
    fn prepare(&mut self) {
        let items: Vec<Item> = self.groups.store.config.groups.iter().flat_map(|group| group.items.clone()).collect();
        if self.busy > 0 || !self.fans.is_empty() || self.preparing.is_some() || items.is_empty() {
            return;
        }
        let missing = self.lookup.missing_icons(items.iter());
        let plan = self.lookup.plan(&items, true);
        let first_group = (!self.is_taskbar_ready).then(|| self.groups.store.config.groups[0].id.clone());
        if missing.is_empty() && plan.unknown.is_empty() && first_group.is_none() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.preparing = Some(stop.clone());
        self.is_taskbar_ready = true;
        let poster = self.poster.clone();
        std::thread::spawn(move || {
            // 第一次查工作列比較慢，先查過一次，使用者第一次點的時候才不會逾時。
            if let Some(group) = first_group {
                taskbar::locate(&group);
            }
            let icons = load_icons(&missing, Some(&stop));
            let _sta = Sta::enter();
            let search = (!plan.unknown.is_empty() && !stop.load(Ordering::Relaxed)).then(|| switcher::search(&plan.unknown, &stop));
            poster.post(Event::Prepared { icons, plan, search });
        });
    }

    /// 訊息視窗開著時仍會收到要求，重複點擊不要疊出一堆相同的訊息。
    fn show(&mut self, text: String, then: Then) {
        if !self.showing.insert(text.clone()) {
            return;
        }
        let (poster, show) = (self.poster.clone(), self.show_text);
        std::thread::spawn(move || {
            show(&text);
            poster.post(Event::MessageClosed { text, then });
        });
    }

    fn after(&mut self, then: Then) {
        if let Then::OpenSettings(group) = then {
            self.open_settings(group);
        }
    }

    fn open_settings(&mut self, group: Option<String>) {
        if self.exiting {
            return;
        }
        let (poster, settings) = (self.poster.clone(), self.settings.clone());
        // 建立程序要花一點時間，放在背景才不會卡到正在收合的動畫。
        std::thread::spawn(move || match cli::start_settings(group.as_deref()) {
            Ok(process) => settings.store(process, Ordering::Relaxed),
            Err(error) => {
                error_log::write(&error);
                poster.post(Event::SettingsFailed(error.to_string()));
            }
        });
    }

    /// close_settings：設定視窗也一起關閉；--exit 會自己通知設定視窗，不用再做一次。
    fn exit(&mut self, close_settings: bool) {
        if std::mem::replace(&mut self.exiting, true) {
            return;
        }
        // 不再接收要求：這時點群組的人會等這裡結束，自己成為新的常駐程式。
        self.listener = None;
        // 快捷鍵全部取消，狀態檔寫成空的；接手的那一份會自己再註冊。
        self.groups.finish();
        if let Some(updates) = &self.updates {
            updates.stop();
        }
        self.tray_due = None;
        if let Some(tray) = self.tray.take() {
            tray.remove();
        }
        if !close_settings {
            self.quit = true;
            return;
        }
        let (poster, starting) = (self.poster.clone(), self.settings.load(Ordering::Relaxed));
        std::thread::spawn(move || {
            close_settings_window(starting);
            poster.post(Event::Quit);
        });
    }
}

/// 請設定視窗存好並關閉，和 --exit 送出的要求相同。沒有開著或沒有回應時也會回來。
fn close_settings_window(starting: u32) {
    let Ok(names) = instance::settings() else { return };
    let waiting = Instant::now();
    while waiting.elapsed() < CLOSE_SETTINGS_TIMEOUT {
        // 剛打開的那一份可能還沒開始接收；已經有一份開著時，它也可能在那一份關閉後接著打開。
        let is_starting = starting != 0 && !instance::wait_for_exit(starting, Duration::ZERO);
        if !is_starting && !instance::exists(&names.mutex) {
            return;
        }
        if pipe::send(&names.pipe, &Request::Exit).is_some_and(|closed| !is_starting || closed == starting) {
            return;
        }
    }
}

/// 切換到視窗，回傳接下來要啟動的項目；switch 回傳有沒有切過去。
/// 點項目時切不過去就啟動它；從清單選的是特定的視窗，切不過去時什麼都不做。其他的動作不歸這裡管。
fn switch_or_launch(action: Action, switch: impl FnOnce(isize) -> bool) -> Option<Item> {
    match action {
        Action::Choose { item, window } => (!window.is_some_and(switch)).then_some(item),
        Action::SwitchTo(window) => {
            switch(window);
            None
        }
        _ => None,
    }
}

/// 這個群組展開著，而且不是正在收合。
fn is_showing(fan: &FanWindow, group: &str) -> bool {
    !fan.fan.is_closing() && fan.fan.group.id == group
}

/// 換上載入好的圖示；載入途中可能又換過內容，所以看視窗裡有沒有這些項目，不看編號。
fn show_icons(fans: &mut [FanWindow], icons: &[(Item, Arc<Icon>)]) {
    let has_any = |fan: &&mut FanWindow| fan.fan.group.items.iter().any(|item| icons.iter().any(|(of, _)| of == item));
    for fan in fans.iter_mut().filter(has_any) {
        fan.fan.set_icons(icons);
        fan.redraw();
    }
}

fn close_menu() {
    if MENU_OPEN.get() {
        let _ = unsafe { EndMenu() };
    }
}

fn contains(area: Rect, point: Point) -> bool {
    point.x >= area.left && point.x <= area.right && point.y >= area.top && point.y <= area.bottom
}

fn load_icons(items: &[Item], stop: Option<&AtomicBool>) -> Icons {
    if items.is_empty() {
        return Icons::default();
    }
    let _sta = Sta::enter();
    icons_of(items.iter().take_while(|_| !stop.is_some_and(|stop| stop.load(Ordering::Relaxed))))
}

/// 要在 STA 執行緒呼叫。
fn icons_of<'a>(items: impl IntoIterator<Item = &'a Item>) -> Icons {
    let mut icons = Icons::default();
    for item in items {
        let found = shell_icon::for_fan(item);
        if found.failed {
            icons.failed.push(item.clone());
        }
        icons.loaded.push((item.clone(), Arc::new(found.icon)));
    }
    icons
}

/// 展開時用的設定；語言也一起套用，讀不到檔案時維持原本的語言。
pub(crate) fn load_settings(path: &Path) -> Settings {
    let Some(settings) = settings::try_load(path) else { return Settings::default() };
    Texts::use_language(settings.language);
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_pop::frame::Screen;
    use taskbarpop_pop::raster::Bitmap;
    use taskbarpop_pop::theme::Theme;
    use taskbarpop_shell::com::Ole;

    unsafe extern "system" fn plain_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    fn icon() -> Arc<Icon> {
        Arc::new(Icon { image: Bitmap::new(96, 96), pale: false })
    }

    fn group(names: &[&str]) -> Group {
        let items = names.iter().map(|name| Item::app(name, name)).collect();
        Group { id: "dev".into(), name: "開發".into(), items, icon: None }
    }

    /// 只建立、不顯示。
    fn window(number: u64, group: Group, icons: Vec<Arc<Icon>>) -> FanWindow {
        let class = WNDCLASSW { lpfnWndProc: Some(plain_procedure), lpszClassName: fan_window::CLASS, ..Default::default() };
        // 已經註冊過時會失敗，沿用就好。
        unsafe { RegisterClassW(&class) };
        let bounds = Rect { left: 0.0, top: 0.0, right: 2560.0, bottom: 1440.0 };
        let anchor = Anchor::from_screen(Screen { bounds, work: Rect { bottom: 1392.0, ..bounds }, scale: 1.0, refresh_ms: 8.33 });
        let settings = Settings::default();
        let frame = Frame::compute(settings.layout, group.items.len(), &anchor);
        let fan = Fan::new(group, icons, settings, Theme { light: false, accent: 0xFF0067C0 }, frame, false);
        FanWindow::new(number, fan, anchor, poster(), 0.0, 0.0, None).unwrap()
    }

    fn poster() -> Poster {
        Poster::new(channel().0, HWND::default())
    }

    #[test]
    fn icons_loaded_after_the_group_changed_again_are_still_shown() {
        let _ole = Ole::enter();
        let (first, other, loaded) = (icon(), icon(), icon());
        let old = window(1, group(&["甲"]), vec![first.clone()]);
        // 拖入乙之後開始載入它的圖示，載入完成前又排序了一次。
        let added = old.replaced(2, group(&["甲", "乙"]), poster()).unwrap();
        let sorted = added.reordered(3, group(&["乙", "甲"]), 1, 0, poster()).unwrap();
        assert!(!Arc::ptr_eq(sorted.fan.icon(0), &loaded));
        let mut fans = [window(4, group(&["丙"]), vec![other.clone()]), sorted];
        show_icons(&mut fans, &[(Item::app("乙", "乙"), loaded.clone())]);
        assert!(Arc::ptr_eq(fans[1].fan.icon(0), &loaded), "乙要換上載入好的圖示");
        assert!(Arc::ptr_eq(fans[1].fan.icon(1), &first));
        assert!(Arc::ptr_eq(fans[0].fan.icon(0), &other));
    }

    /// 啟動過的項目與是不是用系統管理員身分，照順序；只有一個測試用。
    static LAUNCHED: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
    static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// 沒有圖示、沒有接收要求，檔案都在 temp；不會真的啟動 App 或顯示訊息。乙與丁打不開，丙在確認視窗按了「否」。
    fn resident(temp: &TempFolder) -> Resident {
        let (sender, events) = channel();
        let hotkeys = Hotkeys::new(OnWindow(HWND::default()), temp.file("hotkeys.json"));
        Resident {
            window: HWND::default(),
            poster: Poster::new(sender, HWND::default()),
            events,
            taskbar_created: 0,
            groups: Groups::new(GroupStore::new(temp.file("groups.json")), hotkeys),
            lookup: Lookup::default(),
            found: None,
            gate: ToggleGate::default(),
            fans: Vec::new(),
            label: DragLabel::default(),
            backup: DayBackup::default(),
            rebuilder: Rebuilder::new(),
            number: 1,
            busy: 0,
            was_busy: false,
            preparing: None,
            is_taskbar_ready: true,
            showing: HashSet::new(),
            launch_item: |item| {
                LAUNCHED.lock().unwrap().push((item.name.clone(), item.admin));
                match item.name.as_str() {
                    "乙" | "丁" => Launch::Failed(format!("打不開{}", item.name)),
                    "丙" => Launch::CancelledByUser,
                    _ => Launch::Started,
                }
            },
            show_text: |text| SHOWN.lock().unwrap().push(text.into()),
            tray: None,
            tray_due: None,
            listener: None,
            settings: Arc::default(),
            updates: None,
            group_open: Arc::default(),
            menu: None,
            next_poll: Instant::now(),
            started: Instant::now(),
            exiting: false,
            quit: false,
        }
    }

    #[test]
    fn open_all_launches_in_order_reports_each_failure_and_ends_idle() {
        let _ole = Ole::enter();
        let temp = TempFolder::new();
        let mut names = group(&["甲", "乙", "丙", "丁", "戊", "己"]);
        names.items[4].admin = true;
        let running = |names: &Group| crate::lookup::Found { running: [(names.items[0].clone(), 11)].into(), ..Default::default() };
        // 查好之前或之後按 Ctrl+Enter。
        for known in [true, false] {
            let mut resident = resident(&temp);
            resident.fans.push(window(1, names.clone(), vec![icon(); 6]));
            if known {
                resident.found = Some((1, running(&names)));
                resident.use_found();
            }
            let outcomes = resident.fans[0].act(Fan::open_all);
            resident.outcomes(0, outcomes);
            if !known {
                assert_eq!((resident.busy, resident.fans[0].fan.is_closing()), (0, false), "still waiting");
                resident.found = Some((1, running(&names)));
                resident.use_found();
            }
            assert_eq!((resident.busy, resident.fans[0].fan.is_closing()), (5, true));
            while resident.busy > 0 || !resident.showing.is_empty() {
                let event = resident.events.recv_timeout(Duration::from_secs(10)).expect("10 秒內要做完");
                resident.event(event);
            }
            assert!(resident.events.try_recv().is_err(), "每個項目只回報一次");
            let launched = std::mem::take(&mut *LAUNCHED.lock().unwrap());
            let expected = [("乙", false), ("丙", false), ("丁", false), ("戊", true), ("己", false)];
            assert_eq!(launched, expected.map(|(name, admin)| (name.to_string(), admin)));
            // 訊息各在自己的執行緒，順序不一定。
            let mut shown = std::mem::take(&mut *SHOWN.lock().unwrap());
            shown.sort();
            assert_eq!(shown, ["打不開丁", "打不開乙"]);
        }

        // 查好之前就收合了：什麼都不啟動。
        let mut resident = resident(&temp);
        resident.fans.push(window(1, names.clone(), vec![icon(); 6]));
        let outcomes = resident.fans[0].act(Fan::open_all);
        resident.outcomes(0, outcomes);
        resident.fans[0].collapse();
        resident.found = Some((1, running(&names)));
        resident.use_found();
        assert_eq!((resident.busy, LAUNCHED.lock().unwrap().len()), (0, 0));
    }

    #[test]
    fn refresh_forgets_icons_and_identities_even_when_the_file_is_the_same() {
        let temp = TempFolder::new();
        std::fs::write(temp.file("groups.json"), r#"{"groups":[{"id":"dev","items":[{"appId":"甲"}]}]}"#).unwrap();
        let mut resident = resident(&temp);
        resident.request(Request::Refresh);
        let items = group(&["甲"]).items;
        resident.lookup.icons.insert(items[0].clone(), icon());
        let plan = resident.lookup.plan(&items, false);
        let identities = [(items[0].clone(), Default::default())].into();
        resident.lookup.finish(plan, switcher::Search { windows: Vec::new(), identities });

        // 其他時候檔案沒變就留著。
        resident.groups.refresh();
        resident.forget_if_reread();
        assert_eq!((resident.lookup.icons.len(), resident.lookup.plan(&items, false).unknown.len()), (1, 0));
        resident.request(Request::Refresh);
        assert_eq!((resident.lookup.icons.len(), resident.lookup.plan(&items, false).unknown), (0, items));
    }

    #[test]
    fn icon_that_failed_is_retried_after_expanding_and_then_stays() {
        let _ole = Ole::enter();
        let temp = TempFolder::new();
        let mut resident = resident(&temp);
        let file = temp.file("後來才有.exe");
        let missing = Item::path("一直沒有", temp.file("沒有.exe").to_str().unwrap());
        let items = vec![Item::path("甲", file.to_str().unwrap()), missing.clone(), Item::path("網址", "https://example.com/")];
        resident.lookup.remember(load_icons(&items, None));
        let icons: Vec<_> = items.iter().map(|item| resident.lookup.icons[item].clone()).collect();
        let generic = shell_icon::generic(shell_icon::SIZE_IN_FAN);
        assert!(icons.iter().all(|icon| icon.image == generic));
        let group = Group { id: "dev".into(), name: "開發".into(), items: items.clone(), icon: None };
        resident.fans.push(window(1, group, icons.clone()));

        std::fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        resident.retry_icons(&items);
        let event = resident.events.recv_timeout(Duration::from_secs(10)).expect("10 秒內要重試好");
        let Event::IconsLoaded(loaded) = &event else { panic!("只會換圖示") };
        assert_eq!(loaded.loaded.iter().map(|(item, _)| item).collect::<Vec<_>>(), [&items[0]], "只換成功的");
        resident.event(event);
        let fan = &resident.fans[0].fan;
        assert!(fan.icon(0).image != generic, "換成真的圖示");
        assert!(Arc::ptr_eq(fan.icon(0), &resident.lookup.icons[&items[0]]));
        assert!(Arc::ptr_eq(fan.icon(1), &icons[1]) && Arc::ptr_eq(fan.icon(2), &icons[2]));

        // 下次展開只剩一直沒有的那一個，網址不算。
        let (again, _) = resident.lookup.retry_icons(&items).expect("還有一個要重試");
        assert_eq!(again, [missing]);
    }

    /// 直接呼叫，不廣播；None 是空指標。
    fn setting_changed(name: Option<&str>) {
        let name = name.map(windows_core::HSTRING::from);
        let pointer = name.as_ref().map_or(std::ptr::null(), |name| name.as_ptr());
        unsafe { window_procedure(HWND::default(), WM_SETTINGCHANGE, WPARAM(0), LPARAM(pointer as isize)) };
    }

    #[test]
    fn environment_changes_are_read_again_and_merged() {
        let ((started, starts), (finish, finishes)) = (channel(), channel::<()>());
        // 每次重新取得都停在這裡，直到測試讓它做完。
        ENVIRONMENT.set(Some(Refresher::start(move || {
            move || {
                started.send(()).unwrap();
                let _ = finishes.recv();
            }
        })));
        let (limit, quiet) = (Duration::from_secs(10), Duration::from_millis(500));
        for other in [None, Some(""), Some("Environ"), Some("Environment2"), Some("ImmersiveColorSet")] {
            setting_changed(other);
        }
        assert!(starts.recv_timeout(quiet).is_err(), "其他的通知都不做");

        setting_changed(Some("Environment"));
        starts.recv_timeout(limit).expect("要重新取得一次");
        finish.send(()).unwrap();
        assert!(starts.recv_timeout(quiet).is_err(), "通知一次只做一次");

        // 第一次做到一半時又來了四次，合併成再做一次。
        setting_changed(Some("Environment"));
        starts.recv_timeout(limit).expect("第一次");
        for _ in 0..4 {
            setting_changed(Some("Environment"));
        }
        finish.send(()).unwrap();
        starts.recv_timeout(limit).expect("做到一半才來的要再做一次");
        finish.send(()).unwrap();
        assert!(starts.recv_timeout(quiet).is_err(), "五次最多做兩次");
        assert!(MESSAGES.with(|messages| messages.borrow().is_empty()), "指標之後就無效，不能排進佇列");
        ENVIRONMENT.set(None);
    }

    /// 回傳要啟動的項目，以及試著切換到哪些視窗。
    fn after(action: Action, switched: bool) -> (Option<Item>, Vec<isize>) {
        let asked = RefCell::new(Vec::new());
        let item = switch_or_launch(action, |window| {
            asked.borrow_mut().push(window);
            switched
        });
        (item, asked.into_inner())
    }

    #[test]
    fn only_a_click_on_the_item_launches_when_the_window_is_gone() {
        let item = Item::app("甲", "TaskbarPop.Tests.A");
        let clicked = || Action::Choose { item: item.clone(), window: Some(11) };
        assert_eq!(after(clicked(), true), (None, vec![11]));
        assert_eq!(after(clicked(), false), (Some(item.clone()), vec![11]));
        assert_eq!(after(Action::Choose { item: item.clone(), window: None }, true), (Some(item.clone()), vec![]));
        // 從清單選的視窗：切得過去或已經關掉，都不啟動。
        assert_eq!(after(Action::SwitchTo(12), true), (None, vec![12]));
        assert_eq!(after(Action::SwitchTo(12), false), (None, vec![12]));
        assert_eq!(after(Action::OpenSettings, false), (None, vec![]));
    }
}
