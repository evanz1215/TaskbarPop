use std::sync::atomic::{AtomicI64, AtomicU32};
use std::time::Instant;

use taskbarpop_core::json;
use taskbarpop_core::testing::TempFolder;

use super::*;
use crate::testing::{FakeWeb, Key, installer, ok, redirect, slow, status};
use crate::web::Answer;

const SECOND: Time = 1000;
const MINUTE: Time = 60 * SECOND;
const HOUR: Time = 60 * MINUTE;

type Download = Arc<dyn Fn() -> Result<Answer, String> + Send + Sync>;
type Launch = Arc<dyn Fn(&Path) -> io::Result<Setup> + Send + Sync>;

/// 網路上的內容與電腦的情況，各個測試自己改。預設是有新版、可以下載，但是有人在用電腦。
struct Situation {
    now: AtomicI64,
    manifest: Mutex<String>,
    download: Mutex<Download>,
    launch: Mutex<Launch>,
    launches: AtomicU32,
    settings_shown: AtomicU32,
    errors: Mutex<Vec<String>>,
    automatic: AtomicBool,
    metered: AtomicBool,
    idle: AtomicI64,
    full_screen: AtomicBool,
    group_open: AtomicBool,
    settings_open: AtomicBool,
}

struct Test {
    temp: TempFolder,
    key: Key,
    web: Arc<FakeWeb>,
    files: UpdateFiles,
    situation: Arc<Situation>,
    service: Service,
}

fn on(flag: &AtomicBool) -> bool {
    flag.load(Ordering::SeqCst)
}

fn set(flag: &AtomicBool, value: bool) {
    flag.store(value, Ordering::SeqCst);
}

fn create(web: &Arc<FakeWeb>, files: &UpdateFiles, key: &Key, situation: &Arc<Situation>, version: &str) -> Service {
    let ask = |read: fn(&Situation) -> bool| {
        let situation = situation.clone();
        Box::new(move || read(&situation))
    };
    let s = || situation.clone();
    let (idle, launching, showing, logging, clock) = (s(), s(), s(), s(), s());
    Service::new(Parts {
        client: Client { addresses: Addresses::official(), key: key.public.clone(), web: web.clone() },
        files: files.clone(),
        current_version: version.into(),
        conditions: Conditions {
            is_automatic: ask(|s| on(&s.automatic)),
            is_metered: ask(|s| on(&s.metered)),
            idle_time: Box::new(move || Duration::from_millis(idle.idle.load(Ordering::SeqCst) as u64)),
            is_full_screen: ask(|s| on(&s.full_screen)),
            is_group_open: ask(|s| on(&s.group_open)),
            is_settings_open: ask(|s| on(&s.settings_open)),
        },
        launch: Box::new(move |path, _| {
            let launch = lock(&launching.launch).clone();
            let result = launch(path);
            launching.launches.fetch_add(1, Ordering::SeqCst);
            result
        }),
        open_settings: Box::new(move || {
            showing.settings_shown.fetch_add(1, Ordering::SeqCst);
        }),
        log: Box::new(move |problem| lock(&logging.errors).push(problem.to_string())),
        now: Box::new(move || clock.now.load(Ordering::SeqCst)),
        times: Times::default(),
    })
}

fn until(what: &str, check: impl Fn() -> bool) {
    let waiting = Instant::now();
    while !check() {
        assert!(waiting.elapsed() < Duration::from_secs(10), "等不到：{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 下載到一半就停在那裡；測試取消之後它自己會結束。
fn stuck() -> Result<Answer, String> {
    slow(installer(), 100_000, |sent| {
        if sent >= 500_000 {
            std::thread::sleep(Duration::from_secs(2));
            return Err("gone".into());
        }
        Ok(())
    })
}

/// 安裝檔一直沒有結束。
fn never_ends(_: &Path) -> io::Result<Setup> {
    Ok(Box::new(|| false))
}

impl Test {
    fn new() -> Self {
        let (temp, key) = (TempFolder::new(), Key::new());
        let files = UpdateFiles::new(temp.file("updates"), temp.file("app-old"));
        let situation = Arc::new(Situation {
            now: AtomicI64::new(1_798_358_400_000),
            manifest: Mutex::new(key.sign_installer("1.1.0", &installer()).to_json().to_compact()),
            download: Mutex::new(Arc::new(|| ok(&installer()))),
            launch: Mutex::new(Arc::new(|_| Ok(Box::new(|| true)))),
            launches: AtomicU32::new(0),
            settings_shown: AtomicU32::new(0),
            errors: Mutex::default(),
            automatic: AtomicBool::new(true),
            metered: AtomicBool::new(false),
            idle: AtomicI64::new(0),
            full_screen: AtomicBool::new(false),
            group_open: AtomicBool::new(false),
            settings_open: AtomicBool::new(false),
        });
        let site = situation.clone();
        let web = FakeWeb::new(move |address| {
            if address.ends_with(".json") {
                let manifest = lock(&site.manifest).clone();
                return if manifest.is_empty() { status(404) } else { ok(manifest.as_bytes()) };
            }
            let download = lock(&site.download).clone();
            download()
        });
        let service = create(&web, &files, &key, &situation, "1.0.0");
        Self { temp, key, web, files, situation, service }
    }

    fn count(&self, extension: &str) -> usize {
        self.web.requests().iter().filter(|address| address.ends_with(extension)).count()
    }

    /// 檢查與下載的次數。
    fn requests(&self) -> (usize, usize) {
        (self.count(".json"), self.count(".exe"))
    }

    fn launches(&self) -> u32 {
        self.situation.launches.load(Ordering::SeqCst)
    }

    fn settings_shown(&self) -> u32 {
        self.situation.settings_shown.load(Ordering::SeqCst)
    }

    fn errors(&self) -> Vec<String> {
        lock(&self.situation.errors).clone()
    }

    fn saved(&self) -> State {
        State::try_read(&self.files.state()).unwrap()
    }

    fn status(&self) -> Status {
        self.saved().status
    }

    fn installer(&self) -> std::path::PathBuf {
        self.files.installer("1.1.0")
    }

    fn part_exists(&self) -> bool {
        self.installer().with_extension("exe.part").exists()
    }

    fn only_state_file(&self) -> bool {
        let names: Vec<_> = std::fs::read_dir(&self.files.folder).unwrap().map(|f| f.unwrap().file_name()).collect();
        names == ["state.json"]
    }

    fn now(&self) -> Time {
        self.situation.now.load(Ordering::SeqCst)
    }

    fn advance(&self, time: Time) {
        self.situation.now.fetch_add(time, Ordering::SeqCst);
    }

    fn wait(&self) {
        until("事情做完", || !lock(&self.service.0.gate).busy);
    }

    fn start_tick(&self, time: Time) {
        self.advance(time);
        self.service.tick();
    }

    fn tick(&self, time: Time) {
        self.start_tick(time);
        self.wait();
    }

    /// 時間到了的第一次，之後每次前進的時間就是距離第一次檢查多久。
    fn first(&self) {
        self.tick(5 * MINUTE);
    }

    fn check(&self) {
        self.service.check();
        self.wait();
    }

    fn update_now(&self) {
        self.service.update_now();
        self.wait();
    }

    fn set_idle(&self, time: Time) {
        self.situation.idle.store(time, Ordering::SeqCst);
    }

    fn set_download(&self, download: impl Fn() -> Result<Answer, String> + Send + Sync + 'static) {
        *lock(&self.situation.download) = Arc::new(download);
    }

    fn set_launch(&self, launch: impl Fn(&Path) -> io::Result<Setup> + Send + Sync + 'static) {
        *lock(&self.situation.launch) = Arc::new(launch);
    }

    fn set_manifest(&self, text: &str) {
        *lock(&self.situation.manifest) = text.into();
    }

    /// 背景程式結束，再啟動一次。
    fn restart(&mut self, version: &str) {
        self.service.stop();
        self.wait();
        self.service = create(&self.web, &self.files, &self.key, &self.situation, version);
    }

    /// 安裝檔啟動後，背景程式被它結束。
    fn install_and_exit(&self, by_user: bool) {
        self.set_launch(never_ends);
        self.set_idle(5 * MINUTE);
        if by_user {
            self.service.update_now();
        } else {
            self.start_tick(5 * MINUTE);
        }
        until("啟動安裝檔", || self.launches() > 0);
        self.service.stop();
        self.wait();
        assert_eq!((self.status(), self.saved().install_attempts), (Status::Installing, 1));
        self.set_idle(0);
    }
}

#[test]
fn nothing_is_online_in_the_first_five_minutes() {
    let t = Test::new();
    t.tick(0);
    t.tick(299 * SECOND);
    assert_eq!(t.requests(), (0, 0));
    t.tick(SECOND);
    assert_eq!(t.requests(), (1, 1));
    let saved = t.saved();
    assert_eq!((saved.status, saved.version(), saved.last_checked), (Status::Ready, Some("1.1.0"), Some(t.now())));
    assert_eq!(std::fs::read(t.installer()).unwrap(), installer());
    assert!(t.errors().is_empty());
}

#[test]
fn next_check_is_24_hours_after_the_last_success_even_after_a_restart() {
    let mut t = Test::new();
    t.set_manifest(&t.key.sign_installer("1.0.0", &installer()).to_json().to_compact());
    t.first();
    assert_eq!(t.status(), Status::UpToDate);
    t.tick(23 * HOUR);
    t.restart("1.0.0");
    t.tick(59 * MINUTE);
    assert_eq!(t.requests(), (1, 0));
    t.tick(MINUTE);
    assert_eq!(t.requests(), (2, 0));
}

#[test]
fn last_check_in_the_future_does_not_stop_checking() {
    let t = Test::new();
    State::up_to_date(Some(t.now() + 365 * 24 * HOUR)).write(&t.files.state(), true).unwrap();
    t.first();
    assert_eq!((t.requests().0, t.saved().last_checked), (1, Some(t.now())));
}

#[test]
fn failed_check_is_tried_again_after_an_hour() {
    let t = Test::new();
    t.set_manifest("");
    t.first();
    assert_eq!(t.status(), Status::CheckFailed);
    t.tick(59 * MINUTE);
    assert_eq!(t.requests().0, 1);
    t.tick(MINUTE);
    assert_eq!(t.requests().0, 2);
    // 連不上網路不是意外。
    assert!(t.errors().is_empty());
}

#[test]
fn failed_check_does_not_hide_the_downloaded_version() {
    let t = Test::new();
    t.first();
    t.set_manifest("");
    t.tick(24 * HOUR);
    assert_eq!((t.requests().0, t.status()), (2, Status::Ready));
    assert!(t.installer().exists());
}

#[test]
fn off_or_metered_goes_online_only_when_asked() {
    for (automatic, metered) in [(true, true), (false, false), (false, true)] {
        let t = Test::new();
        set(&t.situation.automatic, automatic);
        set(&t.situation.metered, metered);
        t.first();
        for _ in 0..50 {
            t.tick(HOUR);
        }
        assert_eq!(t.requests(), (0, 0));
        t.check();
        assert_eq!((t.requests(), t.status()), ((1, 0), Status::Available));
        t.tick(MINUTE);
        assert_eq!(t.requests(), (1, 0));
        t.update_now();
        assert_eq!((t.requests(), t.launches()), ((1, 1), 1));
    }
}

#[test]
fn changed_manifest_downloads_nothing() {
    for (old, new) in [("1.1.0", "1.1.1"), ("1048576", "1048577"), ("signature", "other")] {
        let t = Test::new();
        let manifest = lock(&t.situation.manifest).clone();
        assert!(manifest.contains(old));
        t.set_manifest(&manifest.replace(old, new));
        t.first();
        t.update_now();
        assert_eq!((t.requests(), t.status(), t.saved().manifest), ((1, 0), Status::CheckFailed, None));
        assert_eq!(t.errors().len(), 1);
    }
}

#[test]
fn failed_download_leaves_no_file() {
    for what in ["short", "long", "other", "interrupted", "http"] {
        let t = Test::new();
        t.set_download(move || {
            let mut content = installer();
            match what {
                "short" => content.truncate(1000),
                "long" => content.push(0),
                "other" => content[0] ^= 1,
                "http" => return redirect("http://example.test/a.exe"),
                _ => return slow(content, 100_000, |sent| if sent < 500_000 { Ok(()) } else { Err("connection lost".into()) }),
            }
            ok(&content)
        });
        t.first();
        assert_eq!((t.status(), t.saved().download_failures), (Status::DownloadFailed, 1), "{what}");
        assert!(t.only_state_file());
        assert_eq!(t.errors().len(), if what == "interrupted" { 0 } else { 1 });
    }
}

#[test]
fn three_failed_downloads_wait_for_the_next_check() {
    let t = Test::new();
    t.set_download(|| Err("no network".into()));
    t.first();
    t.tick(59 * MINUTE);
    assert_eq!(t.requests().1, 1);
    t.tick(MINUTE);
    t.tick(HOUR);
    assert_eq!(t.requests().1, 3);
    for _ in 3..=23 {
        t.tick(HOUR);
    }
    t.tick(59 * MINUTE);
    assert_eq!(t.requests(), (1, 3));
    t.set_download(|| ok(&installer()));
    t.tick(MINUTE);
    assert_eq!(t.requests(), (2, 4));
    assert_eq!((t.status(), t.saved().download_failures), (Status::Ready, 0));
    assert!(t.errors().is_empty());
}

#[test]
fn newer_version_does_not_wait_because_of_the_old_one() {
    let t = Test::new();
    t.set_download(|| Err("no network".into()));
    t.first();
    t.tick(HOUR);
    t.tick(HOUR);
    assert!(t.saved().waits_for_next_check);
    t.set_manifest(&t.key.sign_installer("1.2.0", &installer()).to_json().to_compact());
    t.check();
    let saved = t.saved();
    assert_eq!((saved.version(), saved.download_failures, saved.waits_for_next_check), (Some("1.2.0"), 0, false));
}

#[test]
fn cancelled_download_waits_for_the_next_check() {
    for by_user in [false, true] {
        let mut t = Test::new();
        t.set_download(stuck);
        set(&t.situation.automatic, !by_user);
        t.check();
        if by_user {
            t.service.update_now();
        } else {
            t.start_tick(5 * MINUTE);
        }
        until("開始下載", || t.part_exists());
        assert_eq!(t.status(), Status::Downloading);
        t.service.cancel();
        t.wait();
        assert_eq!(t.status(), Status::Available);
        assert!(t.only_state_file());

        set(&t.situation.automatic, true);
        t.set_download(|| ok(&installer()));
        t.tick(5 * MINUTE);
        t.restart("1.0.0");
        for _ in 0..23 {
            t.tick(HOUR);
        }
        assert_eq!(t.requests(), (1, 1));
        t.tick(HOUR);
        assert_eq!((t.requests(), t.launches()), ((2, 2), 0));
        assert!(t.errors().is_empty());
    }
}

#[test]
fn automatic_download_stops_when_it_is_switched_off_or_metered() {
    for switched_off in [true, false] {
        let t = Test::new();
        t.set_download(stuck);
        t.start_tick(5 * MINUTE);
        until("開始下載", || t.part_exists());
        t.start_tick(MINUTE);
        assert!(lock(&t.service.0.gate).busy);
        set(if switched_off { &t.situation.automatic } else { &t.situation.metered }, !switched_off);
        t.tick(MINUTE);
        let saved = t.saved();
        assert_eq!((saved.status, saved.download_failures, saved.waits_for_next_check), (Status::Available, 0, false));
        assert!(t.only_state_file());
        // 再打開就繼續，不用等到隔天。
        set(&t.situation.automatic, true);
        set(&t.situation.metered, false);
        t.set_download(|| ok(&installer()));
        t.tick(MINUTE);
        assert_eq!(t.status(), Status::Ready);
    }
}

#[test]
fn switching_off_is_noticed_while_data_is_still_coming() {
    let t = Test::new();
    let situation = t.situation.clone();
    t.set_download(move || {
        let situation = situation.clone();
        slow(installer(), 10_000, move |sent| {
            situation.now.fetch_add(SECOND, Ordering::SeqCst);
            if sent >= 100_000 {
                set(&situation.automatic, false);
            }
            std::thread::sleep(Duration::from_millis(1));
            Ok(())
        })
    });
    t.first();
    assert_eq!(t.status(), Status::Available);
    assert!(!t.installer().exists());
}

#[test]
fn pressing_update_during_an_automatic_download_makes_it_the_users() {
    let t = Test::new();
    let more = Arc::new(AtomicBool::new(false));
    let waiting = more.clone();
    t.set_download(move || {
        let more = waiting.clone();
        slow(installer(), 100_000, move |sent| {
            while sent >= 500_000 && !on(&more) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        })
    });
    t.start_tick(5 * MINUTE);
    until("開始下載", || t.part_exists());
    t.service.update_now();
    set(&t.situation.automatic, false);
    t.start_tick(MINUTE);
    set(&more, true);
    t.wait();
    // 有人在用電腦也照樣安裝，而且沒有再下載一次。
    assert_eq!((t.requests().1, t.launches()), (1, 1));
}

#[test]
fn progress_is_written_at_most_every_half_second() {
    let t = Test::new();
    let written = Arc::new(Mutex::new(Vec::new()));
    let (situation, list, state) = (t.situation.clone(), written.clone(), t.files.state());
    t.set_download(move || {
        let (situation, list, state) = (situation.clone(), list.clone(), state.clone());
        slow(installer(), 1024 * 1024 / 100 + 1, move |_| {
            // 等前一段收完，時間才對得上。
            std::thread::sleep(Duration::from_millis(3));
            let percent = State::try_read(&state).map_or(0, |state| state.percent);
            let mut list = lock(&list);
            if list.last() != Some(&percent) {
                list.push(percent);
            }
            situation.now.fetch_add(200, Ordering::SeqCst);
            Ok(())
        })
    });
    t.first();
    let written = lock(&written).clone();
    assert!(written[0] == 0 && *written.last().unwrap() >= 90, "{written:?}");
    assert!(written.windows(2).all(|pair| pair[1] > pair[0]) && written.len() <= 36, "{written:?}");
    assert_eq!(t.status(), Status::Ready);
}

#[test]
fn nothing_is_installed_while_the_computer_is_in_use() {
    for reason in ["idle", "full screen", "group", "settings", "off"] {
        let t = Test::new();
        let (exited, denied) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let on_disk = Arc::new(Mutex::new(State::default()));
        let (exits, denies, seen, state) = (exited.clone(), denied.clone(), on_disk.clone(), t.files.state());
        t.set_launch(move |path| {
            // 從核對完到啟動，別人都不能改這個檔案。
            set(&denies, std::fs::write(path, "x").is_err());
            *lock(&seen) = State::try_read(&state).unwrap();
            let exits = exits.clone();
            Ok(Box::new(move || on(&exits)))
        });
        t.first();
        t.set_idle(if reason == "idle" { 299 * SECOND } else { 5 * MINUTE });
        set(&t.situation.full_screen, reason == "full screen");
        set(&t.situation.group_open, reason == "group");
        set(&t.situation.settings_open, reason == "settings");
        set(&t.situation.automatic, reason != "off");
        t.tick(MINUTE);
        t.tick(MINUTE);
        assert_eq!((t.launches(), t.status()), (0, Status::Ready), "{reason}");

        t.set_idle(5 * MINUTE);
        for flag in [&t.situation.full_screen, &t.situation.group_open, &t.situation.settings_open] {
            set(flag, false);
        }
        set(&t.situation.automatic, true);
        t.start_tick(MINUTE);
        until("啟動安裝檔", || t.launches() == 1);
        t.start_tick(MINUTE);
        assert!(on(&denied));
        let seen = lock(&on_disk).clone();
        assert_eq!((seen.status, seen.install_attempts, seen.open_settings), (Status::Installing, 1, false));

        // 安裝檔結束了，但是這個程式還在。
        set(&exited, true);
        t.wait();
        assert_eq!((t.status(), t.settings_shown(), t.launches()), (Status::InstallFailed, 0, 1));
        assert!(t.errors().is_empty());
    }
}

#[test]
fn new_version_confirms_the_install_and_cleans_up() {
    for by_user in [false, true] {
        let mut t = Test::new();
        if by_user {
            t.check();
        }
        t.install_and_exit(by_user);
        std::fs::write(t.files.install_log(), "").unwrap();
        let last_checked = t.saved().last_checked;
        t.restart("1.1.0");
        t.tick(0);
        assert_eq!(t.saved(), State { process_id: std::process::id(), ..State::up_to_date(last_checked) });
        assert!(t.only_state_file());
        t.tick(MINUTE);
        assert_eq!(t.settings_shown(), u32::from(by_user));
        assert!(t.errors().is_empty());
    }
}

#[test]
fn old_version_or_leftover_old_app_means_it_failed() {
    for (running, old_app) in [("1.1.0", true), ("1.0.0", false), ("1.0.0", true)] {
        let mut t = Test::new();
        t.check();
        t.install_and_exit(true);
        if old_app {
            std::fs::create_dir(t.temp.file("app-old")).unwrap();
        }
        t.restart(running);
        t.tick(0);
        let saved = t.saved();
        assert_eq!((saved.status, saved.version(), saved.install_attempts), (Status::InstallFailed, Some("1.1.0"), 1));
        assert!(t.settings_shown() == 1 && t.installer().exists());

        // 重新啟動、隔天再檢查，都還是同樣的結果；再裝一次才會好。
        t.restart(running);
        set(&t.situation.automatic, false);
        t.check();
        assert_eq!((t.status(), t.settings_shown()), (Status::InstallFailed, 1));
        t.service.update_now();
        until("再啟動一次安裝檔", || t.launches() == 2);
        t.service.stop();
        t.wait();
    }
}

#[test]
fn setup_that_does_not_start_is_a_failure() {
    for by_user in [false, true] {
        let t = Test::new();
        t.first();
        t.set_launch(|_| Err(io::Error::from_raw_os_error(5)));
        t.set_idle(5 * MINUTE);
        if by_user { t.update_now() } else { t.tick(MINUTE) }
        let saved = t.saved();
        assert_eq!((saved.status, saved.install_attempts, saved.open_settings), (Status::InstallFailed, 1, false));
        assert_eq!((t.settings_shown(), t.errors().len()), (u32::from(by_user), 1));
    }
}

#[test]
fn files_still_open_are_deleted_a_minute_later_without_an_error() {
    let mut t = Test::new();
    t.install_and_exit(false);
    std::fs::write(t.files.install_log(), "").unwrap();
    t.restart("1.1.0");
    let held = [t.installer(), t.files.install_log()].map(|path| File::options().read(true).share_mode(1).open(path).unwrap());
    t.tick(0);
    assert_eq!(t.status(), Status::UpToDate);
    assert!(t.installer().exists() && t.files.install_log().exists());
    drop(held);
    t.tick(MINUTE);
    assert!(t.only_state_file() && t.errors().is_empty());
}

#[test]
fn failed_install_waits_for_the_next_check_and_stops_after_three() {
    let t = Test::new();
    t.set_idle(5 * MINUTE);
    t.first();
    assert_eq!((t.status(), t.launches()), (Status::InstallFailed, 1));
    for _ in 1..=23 {
        t.tick(HOUR);
    }
    assert_eq!((t.requests().0, t.launches()), (1, 1));
    t.tick(HOUR);
    assert_eq!((t.requests().0, t.launches()), (2, 2));
    for expected in [(3, 3), (4, 3), (5, 3)] {
        t.tick(24 * HOUR);
        assert_eq!((t.requests().0, t.launches()), expected);
    }
    assert_eq!((t.status(), t.saved().install_attempts), (Status::InstallFailed, 3));
    t.update_now();
    assert_eq!((t.launches(), t.requests().1), (4, 1));
}

#[test]
fn downloaded_installer_is_checked_again_after_a_restart() {
    for changed in [false, true] {
        let mut t = Test::new();
        t.first();
        if changed {
            let mut content = installer();
            content[1000] ^= 1;
            std::fs::write(t.installer(), content).unwrap();
        }
        t.restart("1.0.0");
        t.set_idle(5 * MINUTE);
        t.tick(5 * MINUTE);
        assert_eq!((t.requests().1, t.launches()), (1, u32::from(!changed)));
        assert_eq!((t.installer().exists(), t.errors().len()), (!changed, usize::from(changed)));
        assert_eq!(t.status(), if changed { Status::DownloadFailed } else { Status::InstallFailed });
    }
}

#[test]
fn changed_manifest_in_the_state_file_is_rejected_after_a_restart() {
    for field in ["version", "size", "sha256", "signature"] {
        let mut t = Test::new();
        t.first();
        // 連安裝檔一起換掉，只有簽章看得出來。
        let mut other = installer();
        other.push(1);
        let good = t.saved().manifest.unwrap();
        let signed = Key::new().sign_installer("1.1.0", &other);
        let bad = match field {
            "version" => Manifest { version: "1.2.0".into(), ..good },
            "size" => Manifest { size: other.len() as u64, ..good },
            "sha256" => Manifest { sha256: signed.sha256, ..good },
            _ => signed,
        };
        std::fs::write(t.files.installer(&bad.version), &other).unwrap();
        State { manifest: Some(bad), ..t.saved() }.write(&t.files.state(), true).unwrap();
        t.restart("1.0.0");
        t.set_idle(5 * MINUTE);
        t.update_now();
        assert_eq!((t.launches(), t.status(), t.saved().manifest), (0, Status::None, None), "{field}");
        assert!(t.only_state_file());
    }
}

#[test]
fn broken_state_file_is_replaced() {
    for content in ["", "null", r#"{ "status": "installing" }"#, r#"{ "status": "ready", "manifest": 5 }"#] {
        assert!(json::parse(content).is_ok() || content.is_empty());
        let t = Test::new();
        std::fs::create_dir_all(&t.files.folder).unwrap();
        std::fs::write(t.files.state(), content).unwrap();
        t.first();
        assert_eq!((t.status(), t.requests().1), (Status::Ready, 1));
        assert!(t.errors().is_empty());
    }
}

#[test]
fn download_interrupted_by_a_shutdown_starts_over() {
    let mut t = Test::new();
    t.set_download(stuck);
    t.start_tick(5 * MINUTE);
    until("開始下載", || t.part_exists());
    t.service.stop();
    t.wait();
    assert_eq!(t.status(), Status::Downloading);
    // 程式被結束時可能來不及刪。
    std::fs::write(t.installer().with_extension("exe.part"), "").unwrap();
    t.restart("1.0.0");
    t.tick(0);
    assert_eq!(t.status(), Status::Available);
    assert!(t.only_state_file() && t.errors().is_empty());
}

#[test]
fn version_installed_by_hand_is_not_installed_again() {
    let mut t = Test::new();
    t.first();
    t.restart("1.1.0");
    t.tick(0);
    assert_eq!((t.status(), t.saved().manifest), (Status::UpToDate, None));
    assert!(t.only_state_file());
}

#[test]
fn it_looks_by_itself_until_it_is_stopped() {
    let mut t = Test::new();
    // 時間照樣是假的，只有間隔是真的。
    let mut parts = Arc::try_unwrap(std::mem::replace(&mut t.service, create(&t.web, &t.files, &t.key, &t.situation, "1.0.0")).0)
        .unwrap_or_else(|_| panic!("還沒有人用"))
        .parts;
    parts.times.interval = Duration::from_millis(10);
    t.service = Service::new(parts);
    t.service.run();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(t.requests(), (0, 0));
    t.advance(5 * MINUTE);
    until("下載好", || t.files.state().exists() && t.status() == Status::Ready);
    t.service.stop();
    t.wait();
    assert_eq!(t.requests(), (1, 1));
}

#[test]
fn only_the_installed_app_counts() {
    let app = taskbarpop_core::paths::app_folder();
    for name in ["TaskbarPop.exe", "TaskbarPopSettings.exe", "TASKBARPOP.EXE"] {
        assert!(is_installed(&app.join(name)));
    }
    for folder in ["app-old", r"app\x", "bin", "."] {
        assert!(!is_installed(&app.with_file_name(folder).join("TaskbarPop.exe")), "{folder}");
    }
}

#[test]
fn installer_runs_silently_in_the_updates_folder() {
    let files = UpdateFiles::new(r"C:\使用者 a\updates".into(), r"C:\使用者 a\app-old".into());
    let command = setup_command(Path::new(r"C:\使用者 a\updates\s.exe"), &files);
    assert_eq!(command.get_program(), r"C:\使用者 a\updates\s.exe");
    assert_eq!(command.get_current_dir(), Some(files.folder.as_path()));
    let arguments: Vec<_> = command.get_args().collect();
    assert_eq!(arguments, ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", r"/LOG=C:\使用者 a\updates\install.log"]);
}
