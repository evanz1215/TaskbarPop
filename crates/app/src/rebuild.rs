//! 拖曳存檔之後在背景重建群組的捷徑與圖示。只有一條執行緒，排隊中的只做最新一次。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use taskbarpop_core::paths;
use taskbarpop_shell::com::Sta;
use taskbarpop_shell::shortcuts::{self, EXE_NAME, Places, ShortcutContent};
use taskbarpop_shell::{app_catalog, error_log, folders, rebuild_lock};

type Log = Arc<dyn Fn(String) + Send + Sync>;

/// 重建時要用到的東西；測試換成假的。
struct Tools {
    groups: PathBuf,
    /// 開始做時才在背景執行緒查。
    places: Box<dyn Fn() -> Places + Send>,
    log: Log,
    /// 通知 Windows 圖示變了。
    notify: Box<dyn Fn() + Send>,
}

#[derive(Default)]
struct State {
    wanted: bool,
    working: bool,
    /// 上次成功重建的內容；失敗或別處可能重建過時是 None。
    last: Option<ShortcutContent>,
    /// 每次不能再相信 last 時加 1，正在做的那一次做完才不會又記起來。
    doubts: u32,
    /// 最後一次自己留下的記號。
    mark: Option<String>,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Rebuilder {
    groups: PathBuf,
    log: Log,
    shared: Arc<Shared>,
    /// 第一次要重建時才開始執行緒。
    tools: Option<Tools>,
}

impl Rebuilder {
    pub fn new() -> Self {
        let places = || Places {
            exe: std::env::current_exe().unwrap_or_else(|_| paths::app_folder().join(EXE_NAME)),
            shortcuts: paths::shortcuts_folder(),
            icons: paths::icons_folder(),
            start_menu: folders::start_menu(),
        };
        Self::with(Tools {
            groups: paths::groups_file(),
            places: Box::new(places),
            log: Arc::new(error_log::write),
            notify: Box::new(app_catalog::refresh_icons),
        })
    }

    fn with(tools: Tools) -> Self {
        Self { groups: tools.groups.clone(), log: tools.log.clone(), shared: Arc::default(), tools: Some(tools) }
    }

    /// 存好檔之後呼叫，馬上回來。before 是存檔之前的內容：和上次重建的不同，就代表別處改過，圖示也可能被別處重畫了。
    /// 已經有記號時，是別人沒做完或自己上次失敗，同樣不能相信上次的內容。
    pub fn request(&mut self, before: &ShortcutContent) {
        let was_pending = rebuild_lock::is_pending(&self.groups);
        // 沒有記號只是中途結束時不會補做，所以照常重建。
        let mark = rebuild_lock::mark(&self.groups).map_err(|error| (self.log)(error.to_string())).ok();
        let mut state = self.shared.lock();
        if was_pending || state.last.as_ref() != Some(before) {
            state.last = None;
            state.doubts += 1;
        }
        state.mark = mark;
        drop(state);
        self.start();
    }

    /// 啟動時呼叫：上次沒有做完的在背景再做一次，沒有就什麼都不做。
    pub fn resume(&mut self) {
        if rebuild_lock::is_pending(&self.groups) {
            self.start();
        }
    }

    fn start(&mut self) {
        self.shared.lock().wanted = true;
        self.shared.changed.notify_all();
        if let Some(tools) = self.tools.take() {
            let shared = self.shared.clone();
            std::thread::spawn(move || work(&shared, &tools));
        }
    }

    /// 等排隊的都做完；回傳有沒有在時限內做完。
    pub fn wait(&self, timeout: Duration) -> bool {
        let state = self.shared.lock();
        let unfinished = |state: &mut State| state.wanted || state.working;
        let (_state, result) = self.shared.changed.wait_timeout_while(state, timeout, unfinished).unwrap_or_else(PoisonError::into_inner);
        !result.timed_out()
    }
}

impl Drop for Rebuilder {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
    }
}

fn work(shared: &Shared, tools: &Tools) {
    let _sta = Sta::enter();
    loop {
        let state = shared.lock();
        let mut state = shared.changed.wait_while(state, |state| !state.wanted && !state.closed).unwrap_or_else(PoisonError::into_inner);
        if !state.wanted {
            return;
        }
        (state.wanted, state.working) = (false, true);
        let (mut last, doubts, mark) = (state.last.take(), state.doubts, state.mark.clone());
        drop(state);
        // 出錯時已經寫進記錄檔了；這條執行緒要留著，下一次才做得了。
        let done = catch_unwind(AssertUnwindSafe(|| rebuild(tools, &mut last, mark.as_deref())));
        if !matches!(done, Ok(true)) {
            last = None;
        }
        let mut state = shared.lock();
        state.last = last.filter(|_| state.doubts == doubts);
        state.working = false;
        drop(state);
        shared.changed.notify_all();
    }
}

/// last 進來時是上次的內容，出去時是這次的。mark 是自己最後留下的記號。回傳有沒有成功；失敗只寫記錄檔，已經存好的內容不受影響。
fn rebuild(tools: &Tools, last: &mut Option<ShortcutContent>, mark: Option<&str>) -> bool {
    let places = (tools.places)();
    let mut drawn = false;
    let result = rebuild_lock::run(&tools.groups, |turn| {
        let content = ShortcutContent::of_config(turn.config);
        // 排隊時別人也可能留下記號，那時圖示可能已經被重畫過。
        let is_own = turn.mark.is_none_or(|found| Some(found) == mark.map(str::as_bytes));
        if is_own && last.as_ref() == Some(&content) {
            return Ok(());
        }
        // 做到一半失敗或又要重做時，畫好的已經不是上次的內容了。
        *last = None;
        drawn = true;
        shortcuts::rebuild_groups(turn.config, &places, turn.patience, |_, _| Vec::new())?;
        // 設定檔有錯時舊捷徑還留著，不能當成做完了。
        *last = turn.config.errors.is_empty().then_some(content);
        Ok(())
    });
    if drawn {
        (tools.notify)();
    }
    if let Err(error) = &result {
        (tools.log)(error.to_string());
    }
    result.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use taskbarpop_core::config::{self, Group, Item};
    use taskbarpop_core::suggestions;
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_shell::com::in_sta;
    use taskbarpop_shell::{group_icon, shell_icon};

    const LIMIT: Duration = Duration::from_secs(30);

    struct Bench {
        temp: TempFolder,
        places: Places,
        rebuilder: Rebuilder,
        log: Arc<Mutex<Vec<String>>>,
        /// 通知過 Windows 幾次。
        notified: Arc<AtomicUsize>,
    }

    /// 前四個的圖示各不相同。
    fn item(name: &str) -> Item {
        let file = match name {
            "甲" => "explorer.exe",
            "乙" => "regedit.exe",
            "丙" => r"System32\notepad.exe",
            "丁" => r"System32\cmd.exe",
            other => other,
        };
        Item::path(name, &format!(r"{}\{file}", std::env::var("SystemRoot").unwrap()))
    }

    fn content(names: &str) -> String {
        let items = names.chars().map(|name| item(&name.to_string())).collect();
        suggestions::file_content(&[Group { id: "dev".into(), name: "開發".into(), items, icon: None }])
    }

    impl Bench {
        fn new(names: &str) -> Self {
            let temp = TempFolder::new();
            std::fs::write(temp.file("groups.json"), content(names)).unwrap();
            let places = Places {
                exe: temp.file("app").join(EXE_NAME),
                shortcuts: temp.file("shortcuts"),
                icons: temp.file("icons"),
                start_menu: Some(temp.file("start")),
            };
            let (log, notified) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(0)));
            let (lines, count, used) = (log.clone(), notified.clone(), places.clone());
            let rebuilder = Rebuilder::with(Tools {
                groups: temp.file("groups.json"),
                places: Box::new(move || used.clone()),
                log: Arc::new(move |line| lines.lock().unwrap().push(line)),
                notify: Box::new(move || {
                    count.fetch_add(1, Ordering::Relaxed);
                }),
            });
            Self { temp, places, rebuilder, log, notified }
        }

        /// 拖曳改成 names 並存檔。
        fn drag(&mut self, names: &str) {
            let file = self.temp.file("groups.json");
            let before = ShortcutContent::of_config(&config::load(&file));
            std::fs::write(&file, content(names)).unwrap();
            self.rebuilder.request(&before);
        }

        fn finish(&self) {
            assert!(self.rebuilder.wait(LIMIT));
        }

        fn drawn(&self) -> PathBuf {
            self.places.icons.join("dev.ico")
        }

        /// 群組的圖示是不是照這個順序畫的。
        fn shows(&self, names: &str) -> bool {
            let expected = self.temp.file("expected.ico");
            in_sta(|| {
                let images: Vec<_> =
                    names.chars().map(|name| shell_icon::load(&item(&name.to_string()), group_icon::SOURCE_SIZE)).collect();
                group_icon::write(&expected, &images).unwrap();
            });
            std::fs::read(self.drawn()).unwrap() == std::fs::read(expected).unwrap()
        }

        fn notified(&self) -> usize {
            self.notified.load(Ordering::Relaxed)
        }

        fn shortcuts(&self) -> Vec<String> {
            let files = std::fs::read_dir(&self.places.shortcuts).unwrap();
            files.map(|file| file.unwrap().file_name().into_string().unwrap()).collect()
        }
    }

    #[test]
    fn icon_follows_the_new_order_and_only_group_shortcuts_are_written() {
        let mut bench = Bench::new("甲乙丙丁");
        bench.drag("乙甲丙丁");
        bench.finish();
        assert!(bench.shows("乙甲丙丁") && !bench.shows("甲乙丙丁"));
        // 使用者刪掉的設定捷徑不會被做回來，也不會多出開始功能表的捷徑。
        assert_eq!(bench.shortcuts(), ["開發.lnk"]);
        assert!(!bench.temp.file("start").exists());
        bench.drag("甲乙丙丁");
        bench.finish();
        assert!(bench.shows("甲乙丙丁"));
        assert_eq!((bench.shortcuts().len(), bench.notified(), bench.log.lock().unwrap().len()), (1, 2, 0));
    }

    #[test]
    fn dragging_twice_in_a_row_ends_with_the_second_order() {
        let mut bench = Bench::new("甲乙丙丁");
        let held = rebuild_lock::Held::wait(&bench.temp.file("groups.json"), Duration::ZERO).unwrap();
        bench.drag("乙甲丙丁");
        bench.drag("丙乙甲丁");
        assert!(!bench.rebuilder.wait(Duration::from_millis(50)));
        assert!(!bench.drawn().exists());
        drop(held);
        bench.finish();
        assert!(bench.shows("丙乙甲丁"));
    }

    /// 之後有沒有重畫：畫過的話就不是這個內容了。
    fn mark(path: &Path) {
        std::fs::write(path, "沒有重畫").unwrap();
    }

    fn is_marked(path: &Path) -> bool {
        std::fs::read(path).unwrap() == "沒有重畫".as_bytes()
    }

    #[test]
    fn items_after_the_fourth_do_not_matter_unless_the_last_time_failed() {
        let mut bench = Bench::new("甲乙丙丁");
        bench.drag("乙甲丙丁");
        bench.finish();
        mark(&bench.drawn());
        bench.drag("乙甲丙丁戊");
        bench.finish();
        assert!(is_marked(&bench.drawn()));
        assert_eq!(bench.notified(), 1);

        // 資料夾的名稱被占用，重建失敗。
        std::fs::remove_dir_all(&bench.places.shortcuts).unwrap();
        std::fs::write(&bench.places.shortcuts, "占用名稱").unwrap();
        bench.drag("丙乙甲丁戊");
        bench.finish();
        assert_eq!(bench.log.lock().unwrap().len(), 1);
        assert_eq!(std::fs::read_to_string(bench.temp.file("groups.json")).unwrap(), content("丙乙甲丁戊"));
        // 上次沒有做成，只動第 5 項以後也要做。
        std::fs::remove_file(&bench.places.shortcuts).unwrap();
        bench.drag("丙乙甲丁己戊");
        bench.finish();
        assert!(bench.shows("丙乙甲丁"));
        assert_eq!((bench.shortcuts(), bench.log.lock().unwrap().len()), (vec!["開發.lnk".to_string()], 1));
    }

    #[test]
    fn change_after_the_fourth_item_does_not_cancel_a_waiting_rebuild() {
        let mut bench = Bench::new("甲乙丙丁");
        bench.drag("乙甲丙丁");
        bench.finish();
        let held = rebuild_lock::Held::wait(&bench.temp.file("groups.json"), Duration::ZERO).unwrap();
        bench.drag("丁甲丙乙");
        bench.drag("丁甲丙乙戊");
        drop(held);
        bench.finish();
        assert!(bench.shows("丁甲丙乙"));
    }

    #[test]
    fn icon_drawn_by_someone_else_in_between_is_drawn_again() {
        let mut bench = Bench::new("乙甲丙丁");
        bench.drag("甲乙丙丁");
        bench.finish();
        // 設定視窗改了順序並重畫。
        std::fs::write(bench.temp.file("groups.json"), content("乙甲丙丁")).unwrap();
        mark(&bench.drawn());
        bench.drag("甲乙丙丁");
        bench.finish();
        assert!(bench.shows("甲乙丙丁"));
    }

    fn pending(bench: &Bench) -> PathBuf {
        bench.temp.file("shortcuts.pending")
    }

    #[test]
    fn mark_stays_until_the_rebuild_is_done() {
        let mut bench = Bench::new("甲乙丙丁");
        let held = rebuild_lock::Held::wait(&bench.temp.file("groups.json"), Duration::ZERO).unwrap();
        bench.drag("乙甲丙丁");
        let first = std::fs::read(pending(&bench)).unwrap();
        bench.drag("丙乙甲丁");
        assert!(!first.is_empty() && std::fs::read(pending(&bench)).unwrap() != first, "每次都不同");
        drop(held);
        bench.finish();
        assert!(!pending(&bench).exists() && bench.shows("丙乙甲丁"));

        // 沒有做成時留著，下一次做成才不見。
        std::fs::remove_dir_all(&bench.places.shortcuts).unwrap();
        std::fs::write(&bench.places.shortcuts, "占用名稱").unwrap();
        bench.drag("甲乙丙丁");
        bench.finish();
        assert!(pending(&bench).exists());
        std::fs::remove_file(&bench.places.shortcuts).unwrap();
        bench.drag("甲乙丙丁戊");
        bench.finish();
        assert!(!pending(&bench).exists() && bench.shows("甲乙丙丁"));
    }

    #[test]
    fn mark_left_by_someone_else_means_the_last_content_is_not_trusted() {
        let mut bench = Bench::new("甲乙丙丁");
        bench.drag("乙甲丙丁");
        bench.finish();
        // 別人改過又改回來，但是沒有做完。
        mark(&bench.drawn());
        std::fs::write(pending(&bench), "別人的").unwrap();
        bench.drag("乙甲丙丁戊");
        bench.finish();
        assert!(bench.shows("乙甲丙丁") && !pending(&bench).exists());
        // 沒有別人的記號時照舊跳過。
        mark(&bench.drawn());
        bench.drag("乙甲丙丁己");
        bench.finish();
        assert!(is_marked(&bench.drawn()));
    }

    #[test]
    fn mark_left_while_waiting_in_line_means_the_last_content_is_not_trusted() {
        let mut bench = Bench::new("甲乙丙丁");
        bench.drag("乙甲丙丁");
        bench.finish();
        let held = rebuild_lock::Held::wait(&bench.temp.file("groups.json"), Duration::ZERO).unwrap();
        bench.drag("乙甲丙丁戊");
        mark(&bench.drawn());
        std::fs::write(pending(&bench), "別人的").unwrap();
        drop(held);
        bench.finish();
        assert!(bench.shows("乙甲丙丁") && !pending(&bench).exists());
    }

    #[test]
    fn unfinished_rebuild_is_done_once_at_start() {
        // 沒有記號時不重建。
        let mut bench = Bench::new("甲乙丙丁");
        bench.rebuilder.resume();
        bench.finish();
        assert!(!bench.places.shortcuts.exists());

        // 又失敗時只寫記錄檔，記號留著。
        std::fs::write(pending(&bench), "上次的").unwrap();
        std::fs::write(&bench.places.shortcuts, "占用名稱").unwrap();
        bench.rebuilder.resume();
        bench.finish();
        assert_eq!((bench.log.lock().unwrap().len(), std::fs::read_to_string(pending(&bench)).unwrap()), (1, "上次的".to_string()));

        std::fs::remove_file(&bench.places.shortcuts).unwrap();
        bench.rebuilder.resume();
        bench.finish();
        assert!(bench.shows("甲乙丙丁") && !pending(&bench).exists());
        assert_eq!((bench.shortcuts(), bench.log.lock().unwrap().len()), (vec!["開發.lnk".to_string()], 1));
    }

    #[test]
    fn mark_that_cannot_be_written_is_only_logged() {
        let mut bench = Bench::new("甲乙丙丁");
        std::fs::create_dir(pending(&bench)).unwrap();
        bench.drag("乙甲丙丁");
        bench.finish();
        assert!(bench.shows("乙甲丙丁"));
        assert_eq!(bench.log.lock().unwrap().len(), 1);
    }
}
