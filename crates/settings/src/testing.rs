//! 測試共用：暫存的使用者資料夾、假的工作列與等待背景工作。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui_kit::{App, AppContext, Entity, Task, TestAppContext};
use taskbarpop_core::config::Target;
use taskbarpop_core::language::{Language, LanguageChoice};
use taskbarpop_core::texts::Texts;
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_shell::com::in_sta;
use taskbarpop_shell::presence::Presence;
use taskbarpop_shell::{image_file, shortcuts};
use taskbarpop_shell::taskbar::PinState;
use taskbarpop_shell::testing::TestHome;

use crate::files::Files;
use crate::session::{Event, Notice, Session};
use crate::taskbar::Taskbar;
use crate::watch;

/// 記下請求但不碰真的工作列；結果由測試決定什麼時候回來。
pub struct FakeTaskbar {
    pub supported: Cell<bool>,
    pub direct: Cell<bool>,
    pub allowed: Cell<bool>,
    /// 請求時直接失敗。
    pub fails: Cell<bool>,
    /// 程序依序換過的識別碼。
    pub app_ids: RefCell<Vec<String>>,
    /// 每個請求發出時程序的識別碼。
    pub requested: RefCell<Vec<String>>,
    pub answers: RefCell<Vec<Option<oneshot::Sender<io::Result<bool>>>>>,
    pub unpinned: RefCell<Vec<String>>,
    /// 取消釘選的結果；None 時一直沒有回應。
    pub unpin_answer: RefCell<VecDeque<Option<io::Result<bool>>>>,
    pub found: Cell<PinState>,
    pub found_for: RefCell<HashMap<String, PinState>>,
    /// 查詢要多久；結果是開始查的那一刻的。
    pub search_time: Cell<Duration>,
    pub searched: RefCell<Vec<(String, Instant)>>,
    waiting: RefCell<Vec<oneshot::Sender<io::Result<bool>>>>,
}

impl FakeTaskbar {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            supported: Cell::new(true),
            direct: Cell::new(false),
            allowed: Cell::new(true),
            fails: Cell::new(false),
            app_ids: Default::default(),
            requested: Default::default(),
            answers: Default::default(),
            unpinned: Default::default(),
            unpin_answer: Default::default(),
            found: Cell::new(PinState::NotPinned),
            found_for: Default::default(),
            search_time: Cell::new(Duration::ZERO),
            searched: Default::default(),
            waiting: Default::default(),
        })
    }

    pub fn answer(&self, request: usize, pinned: bool) {
        let sender = self.answers.borrow_mut()[request].take().expect("還沒回答過");
        let _ = sender.send(Ok(pinned));
    }
}

impl Taskbar for FakeTaskbar {
    fn is_supported(&self) -> bool {
        self.supported.get()
    }

    fn is_direct(&self) -> bool {
        self.direct.get()
    }

    fn is_allowed(&self) -> io::Result<bool> {
        Ok(self.allowed.get())
    }

    fn use_app_id(&self, id: &str) -> io::Result<()> {
        self.app_ids.borrow_mut().push(id.into());
        Ok(())
    }

    fn request(&self, _: &str, cx: &App) -> io::Result<Task<io::Result<bool>>> {
        self.requested.borrow_mut().push(self.app_ids.borrow().last().unwrap().clone());
        if self.fails.get() {
            return Err(io::Error::other("壞了"));
        }
        let (sender, receiver) = oneshot::channel();
        self.answers.borrow_mut().push(Some(sender));
        Ok(cx.background_spawn(async move { receiver.await.unwrap_or(Ok(false)) }))
    }

    fn unpin(&self, group: &str, cx: &App) -> Task<io::Result<bool>> {
        self.unpinned.borrow_mut().push(group.into());
        match self.unpin_answer.borrow_mut().pop_front().unwrap_or(Some(Ok(true))) {
            Some(result) => Task::ready(result),
            None => {
                let (sender, receiver) = oneshot::channel();
                self.waiting.borrow_mut().push(sender);
                cx.background_spawn(async move { receiver.await.unwrap_or(Ok(false)) })
            }
        }
    }

    fn state(&self, group: &str, cx: &App) -> Task<PinState> {
        let executor = cx.background_executor().clone();
        self.searched.borrow_mut().push((group.into(), executor.now()));
        let found = self.found_for.borrow().get(group).copied().unwrap_or(self.found.get());
        let time = self.search_time.get();
        if time.is_zero() {
            return Task::ready(found);
        }
        cx.background_spawn(async move {
            executor.timer(time).await;
            found
        })
    }
}

/// 記下每次要檢查哪些目標，不碰磁碟；結果由測試決定什麼時候回來。
#[derive(Default)]
pub struct FakePresence {
    pub asked: RefCell<Vec<Vec<Target>>>,
    answers: RefCell<Vec<Option<oneshot::Sender<Vec<Presence>>>>>,
}

impl FakePresence {
    fn check(&self, targets: Vec<Target>, cx: &App) -> Task<Vec<Presence>> {
        let (sender, receiver) = oneshot::channel();
        self.asked.borrow_mut().push(targets);
        self.answers.borrow_mut().push(Some(sender));
        cx.background_spawn(async move { receiver.await.unwrap_or_default() })
    }

    /// 回答第幾次檢查：missing 裡的找不到，其他的都在。
    pub fn answer(&self, request: usize, missing: &[Target]) {
        let found = |target: &Target| if missing.contains(target) { Presence::Missing } else { Presence::Present };
        let result = self.asked.borrow()[request].iter().map(found).collect();
        let sender = self.answers.borrow_mut()[request].take().expect("還沒回答過");
        let _ = sender.send(result);
    }
}

pub struct Bench {
    pub cx: TestAppContext,
    pub files: Files,
    pub taskbar: Rc<FakeTaskbar>,
    pub presence: Rc<FakePresence>,
    pub foreground: Rc<Cell<bool>>,
    pub notices: Rc<RefCell<Vec<Notice>>>,
    pub events: Rc<RefCell<Vec<Event>>>,
    /// 丟掉時要先停下來的東西。
    closers: Vec<Box<dyn FnOnce(&mut App)>>,
    // 最後才丟掉：關閉前可能還會寫檔。
    pub home: TestHome,
}

impl Drop for Bench {
    /// 暫存資料夾刪掉之前，看著它的都要先停：還在看的資料夾被刪掉時，那條執行緒會把「存取被拒」寫進當時的 error.log，
    /// 那時已經輪到下一個測試，或是使用者真正的資料夾。
    fn drop(&mut self) {
        let closers = std::mem::take(&mut self.closers);
        let cx = &mut self.cx;
        let close = std::panic::AssertUnwindSafe(move || {
            cx.update(|cx| closers.into_iter().for_each(|close| close(cx)));
            // 測試已經放手的東西，要到下一次更新結束才真的丟掉。
            cx.update(|_| {});
        });
        if std::thread::panicking() {
            // 測試已經失敗了，這裡再出錯整個程序會直接中止。
            let _ = std::panic::catch_unwind(close);
            return;
        }
        close();
        assert_eq!(watch::running(), 0, "暫存資料夾要刪掉了，還有東西在看檔案或登錄");
    }
}

impl Bench {
    pub fn new(cx: &mut TestAppContext, groups: Option<&str>) -> Self {
        // 捷徑由真的背景執行緒做，做完時會從那裡叫醒畫面。
        cx.executor().allow_parking();
        let home = TestHome::new();
        Texts::use_language(LanguageChoice::Set(Language::ZhHant));
        let file = |name: &str| home.0.file(name);
        let files = Files {
            groups: file("groups.json"),
            settings: file("settings.json"),
            shortcuts: file("shortcuts"),
            icons: file("icons"),
            exe: file(shortcuts::EXE_NAME),
            start_menu: Some(file("start")),
            update_state: None,
            hotkeys: file("hotkeys.json"),
        };
        std::fs::write(&files.exe, "").unwrap();
        if let Some(groups) = groups {
            std::fs::write(&files.groups, groups).unwrap();
        }
        Self {
            cx: cx.clone(),
            files,
            taskbar: FakeTaskbar::new(),
            presence: Rc::default(),
            foreground: Rc::new(Cell::new(true)),
            notices: Default::default(),
            events: Default::default(),
            closers: Vec::new(),
            home,
        }
    }

    pub fn session(&mut self) -> Entity<Session> {
        let foreground = self.foreground.clone();
        let (files, taskbar) = (self.files.clone(), self.taskbar.clone());
        let session = self.cx.new(|_| Session::new(files, taskbar, Rc::new(move |_| foreground.get())));
        let (notices, events, presence) = (self.notices.clone(), self.events.clone(), self.presence.clone());
        self.cx.update(|cx| {
            session.update(cx, |session, cx| session.use_presence_check(Rc::new(move |targets, cx| presence.check(targets, cx)), cx));
            cx.subscribe(&session, move |_, event: &Event, _| {
                if let Event::Noticed(notice) = event {
                    notices.borrow_mut().push(notice.clone());
                }
                events.borrow_mut().push(event.clone());
            })
            .detach();
        });
        let opened = session.downgrade();
        self.close_at_end(move |cx| {
            let _ = opened.update(cx, |session, _| session.close());
        });
        session
    }

    /// 這個測試丟掉、暫存資料夾刪掉之前要做的事：把還在看檔案或登錄的東西關掉。
    pub fn close_at_end(&mut self, close: impl FnOnce(&mut App) + 'static) {
        self.closers.push(Box::new(close));
    }

    pub fn open(&mut self) -> Entity<Session> {
        let session = self.session();
        self.cx.update(|cx| session.update(cx, |session, cx| session.open(cx)));
        self.built(&session);
        session
    }

    /// 已經排好的捷徑都做完，結果也傳回來了；時鐘不動。
    pub fn built(&mut self, session: &Entity<Session>) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            let done = self.cx.read(|cx| session.read(cx).wait_for_all(Duration::from_secs(30)));
            assert!(done, "捷徑沒有做完");
        }
        self.cx.run_until_parked();
    }

    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut App) -> bool) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.cx.update(&mut done) {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "等不到：{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 和 until 相同，但時鐘也跟著走；等檔案或登錄的通知時用。
    pub fn until_in_time(&mut self, what: &str, mut done: impl FnMut(&mut App) -> bool) {
        let started = Instant::now();
        while !self.cx.update(&mut done) {
            assert!(started.elapsed() < Duration::from_secs(20), "等不到：{what}");
            std::thread::sleep(Duration::from_millis(5));
            self.advance(5);
        }
    }

    pub fn advance(&mut self, milliseconds: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }

    pub fn texts(&self) -> Vec<String> {
        self.notices.borrow().iter().map(|notice| notice.text.clone()).collect()
    }

    pub fn error_log(&self) -> String {
        std::fs::read_to_string(self.home.0.file("error.log")).unwrap_or_default()
    }
}

/// 資料夾裡的檔名，照字元排序；資料夾不存在時是空的。
pub fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .map(|entries| entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

pub fn write_shortcut(folder: &Path, id: &str, name: &str, exe: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    in_sta(|| shortcuts::write(&folder.join(format!("{name}.lnk")), id, exe, Path::new("")).unwrap());
}

/// 64×64、整張紅色的 PNG。
pub fn red_png() -> Vec<u8> {
    let mut picture = Bitmap::new(64, 64);
    picture.pixels.fill(0xFFFF0000);
    in_sta(|| image_file::encode_png(&picture)).unwrap()
}

/// 匯入檔的文字；rest 是 groups 之後的其他欄位，前面要有逗號。
pub fn backup_text(groups: &str, rest: &str) -> String {
    format!(r#"{{"format":"taskbarpop-backup","version":1,"groups":{groups}{rest}}}"#)
}

/// 照檔名排序的備份內容，stem 是 groups 或 settings。
pub fn backups_of(home: &TestHome, stem: &str) -> Vec<String> {
    let folder = home.0.file("backups");
    let names = names_in(&folder).into_iter().filter(|name| name.starts_with(stem));
    names.map(|name| std::fs::read_to_string(folder.join(name)).unwrap()).collect()
}

/// 丟掉之前，別人都不能讀寫。
pub fn hold(path: &Path) -> std::fs::File {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(path).unwrap()
}
