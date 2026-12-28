//! 背景程式裡負責更新的部分：什麼時候檢查、下載與安裝，並把結果寫進狀態檔。
//! 一次只做一件事，都在背景執行緒；公開的方法可以在任何執行緒呼叫，不會等。

use std::fmt::Display;
use std::fs::File;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use taskbarpop_core::{paths, safe_file, version};
use taskbarpop_shell::error_log;
use taskbarpop_shell::update_files::UpdateFiles;

use crate::Problem;
use crate::addresses::Addresses;
use crate::client::{Cancel, Client};
use crate::conditions::Conditions;
use crate::crypto::Sha256;
use crate::manifest::{self, Manifest};
use crate::state::{State, Status, Time};
use crate::web::WinHttp;

const MAX_FAILURES: u32 = 3;

// 設定視窗要安靜 200 毫秒才會更新，寫得太密就一直不會更新。
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

/// 各種等待時間；測試版會縮短。
#[derive(Clone, Debug)]
pub struct Times {
    /// 背景程式啟動多久之後才開始。
    pub start_delay: Duration,
    /// 多久看一次有沒有事要做。
    pub interval: Duration,
    pub check_every: Duration,
    /// 檢查或下載失敗後多久再試。
    pub retry_after: Duration,
    /// 鍵盤滑鼠閒置多久才安裝。
    pub idle_for: Duration,
}

impl Default for Times {
    fn default() -> Self {
        let minutes = |count: u64| Duration::from_secs(60 * count);
        Self {
            start_delay: minutes(5),
            interval: minutes(1),
            check_every: minutes(24 * 60),
            retry_after: minutes(60),
            idle_for: minutes(5),
        }
    }
}

/// 啟動了的安裝檔，問它結束了沒有。
pub type Setup = Box<dyn FnMut() -> bool + Send>;

/// 和外面有關的部分，測試時換掉。
pub struct Parts {
    pub client: Client,
    pub files: UpdateFiles,
    /// 執行中的程式的版本。
    pub current_version: String,
    pub conditions: Conditions,
    pub launch: Box<dyn Fn(&Path, &UpdateFiles) -> io::Result<Setup> + Send + Sync>,
    /// 由「立即更新」開始的安裝有結果了，要打開設定視窗。在背景執行緒呼叫。
    pub open_settings: Box<dyn Fn() + Send + Sync>,
    /// 連不上網路以外的意外。
    pub log: Box<dyn Fn(&dyn Display) + Send + Sync>,
    /// 1970 年起的毫秒數。
    pub now: Box<dyn Fn() -> Time + Send + Sync>,
    pub times: Times,
}

#[derive(Default)]
struct Gate {
    busy: bool,
    wants_check: bool,
    wants_automatic: bool,
    download: Option<Cancel>,
    cancelled_by_user: bool,
}

struct Inner {
    parts: Parts,
    started: Time,
    gate: Mutex<Gate>,
    changed: Condvar,
    /// 使用者按了立即更新，還沒裝完。正在自動下載時按，那次下載就變成使用者的。
    wants_update: AtomicBool,
    /// 程式要結束了：停下來，不再寫狀態。
    stopped: AtomicBool,
    // 只有正在做事的那個執行緒會改。
    state: Mutex<State>,
    loaded: AtomicBool,
}

#[derive(Clone)]
pub struct Service(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// 有沒有更新功能。只有裝在預設位置的那一份才有，其他的完全不連網路。
pub fn can_update() -> bool {
    // 測試版只能裝到別的資料夾，所以不看 home 是不是預設的位置。
    let allowed = cfg!(feature = "update-test") || (cfg!(feature = "official") && paths::is_default_home());
    allowed && std::env::current_exe().is_ok_and(|exe| is_installed(&exe))
}

/// 設定視窗是同一個資料夾裡的另一個執行檔。
fn is_installed(exe: &Path) -> bool {
    paths::same_path(&exe.with_file_name("TaskbarPop.exe"), &paths::app_folder().join("TaskbarPop.exe"))
}

fn utc_now() -> Time {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as Time)
}

/// 啟動安裝檔；啟動不了時是錯誤。
fn launch(installer: &Path, files: &UpdateFiles) -> io::Result<Setup> {
    let mut setup = setup_command(installer, files).spawn()?;
    Ok(Box::new(move || !matches!(setup.try_wait(), Ok(None))))
}

fn setup_command(installer: &Path, files: &UpdateFiles) -> Command {
    let mut log = std::ffi::OsString::from("/LOG=");
    log.push(files.install_log());
    let mut command = Command::new(installer);
    command
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .arg(log)
        // 沒有指定時會繼承 app，安裝檔就換不掉那個資料夾。
        .current_dir(&files.folder);
    command
}

impl Service {
    /// 執行中的這一份用的；沒有更新功能時是 None，這時完全不連網路。
    pub fn for_current_user(
        is_group_open: impl Fn() -> bool + Send + Sync + 'static, is_settings_open: impl Fn() -> bool + Send + Sync + 'static,
        open_settings: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        if !can_update() {
            return None;
        }
        #[allow(unused_mut)]
        let mut parts = Parts {
            client: Client { addresses: Addresses::official(), key: manifest::public_key(), web: Arc::new(WinHttp) },
            files: UpdateFiles::for_current_user(),
            current_version: version::CURRENT.into(),
            conditions: Conditions::for_current_user(Box::new(is_group_open), Box::new(is_settings_open)),
            launch: Box::new(launch),
            open_settings: Box::new(open_settings),
            log: Box::new(|problem| error_log::write(problem)),
            now: Box::new(utc_now),
            times: Times::default(),
        };
        #[cfg(feature = "update-test")]
        test_build::apply(&mut parts)?;
        Some(Self::new(parts))
    }

    pub fn new(parts: Parts) -> Self {
        let started = (parts.now)();
        Self(Arc::new(Inner {
            parts,
            started,
            gate: Mutex::default(),
            changed: Condvar::new(),
            wants_update: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            state: Mutex::default(),
            loaded: AtomicBool::new(false),
        }))
    }

    /// 每隔一段時間看一次，直到停下來。
    pub fn run(&self) {
        let service = self.clone();
        std::thread::spawn(move || {
            while !service.0.is_stopped() {
                // 不等它做完：下載途中也要看開關有沒有關掉。
                service.tick();
                let gate = lock(&service.0.gate);
                let interval = service.0.parts.times.interval;
                let _ = service.0.changed.wait_timeout_while(gate, interval, |_| !service.0.is_stopped());
            }
        });
    }

    /// 看一次有沒有事要做。正在下載時只看要不要停止自動下載：網路可能在途中換成計量付費的。
    fn tick(&self) {
        {
            let mut gate = lock(&self.0.gate);
            if !gate.busy {
                gate.wants_automatic = true;
                return self.work(gate);
            }
            if gate.download.is_none() {
                return;
            }
        }
        let conditions = &self.0.parts.conditions;
        if !(conditions.is_automatic)() || (conditions.is_metered)() {
            self.0.stop_download(false);
        }
    }

    /// 使用者按了檢查更新。
    pub fn check(&self) {
        let mut gate = lock(&self.0.gate);
        gate.wants_check = true;
        self.work(gate);
    }

    /// 使用者按了立即更新：還沒下載就先下載，好了馬上安裝。
    pub fn update_now(&self) {
        let gate = lock(&self.0.gate);
        if lock(&self.0.state).status != Status::Installing {
            self.0.wants_update.store(true, Ordering::SeqCst);
            self.work(gate);
        }
    }

    /// 使用者按了取消。已經在安裝時沒有作用。
    pub fn cancel(&self) {
        self.0.wants_update.store(false, Ordering::SeqCst);
        self.0.stop_download(true);
    }

    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        let gate = lock(&self.0.gate);
        if let Some(download) = &gate.download {
            download.cancel();
        }
        self.0.changed.notify_all();
    }

    fn work(&self, mut gate: MutexGuard<Gate>) {
        if !std::mem::replace(&mut gate.busy, true) {
            let inner = self.0.clone();
            std::thread::spawn(move || inner.work());
        }
    }
}

enum Step {
    Update,
    Check,
    Automatic,
}

impl Inner {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn wants_update(&self) -> bool {
        self.wants_update.load(Ordering::SeqCst)
    }

    fn state(&self) -> State {
        lock(&self.state).clone()
    }

    fn stop_download(&self, by_user: bool) {
        let mut gate = lock(&self.gate);
        if gate.download.is_none() || (!by_user && self.wants_update()) {
            return;
        }
        gate.cancelled_by_user |= by_user;
        if let Some(download) = &gate.download {
            download.cancel();
        }
    }

    fn work(&self) {
        loop {
            let step = {
                let mut gate = lock(&self.gate);
                if self.is_stopped() || !(self.wants_update() || gate.wants_check || gate.wants_automatic) {
                    gate.busy = false;
                    self.changed.notify_all();
                    return;
                }
                if self.wants_update() {
                    Step::Update
                } else if std::mem::take(&mut gate.wants_check) {
                    Step::Check
                } else {
                    gate.wants_automatic = false;
                    Step::Automatic
                }
            };
            self.load();
            match step {
                Step::Update => self.update(),
                Step::Check => self.check(false),
                Step::Automatic => self.automatic(),
            }
        }
    }

    /// 第一次做事時讀上次的狀態，並確認上次的安裝有沒有成功。
    fn load(&self) {
        if self.loaded.swap(true, Ordering::SeqCst) {
            return;
        }
        let saved = self.read_state();
        let open_settings = saved.open_settings && saved.status == Status::Installing;
        // 檔案可能被改過，簽章不對就整份不相信。
        let state = match &saved.manifest {
            Some(manifest) if !manifest.is_signed(&self.parts.client.key) => State::default(),
            _ => saved.clone().without_work().after_install(&self.parts.current_version, self.parts.files.is_install_incomplete()),
        };
        if state == saved {
            *lock(&self.state) = state;
        } else {
            self.save(state);
        }
        self.tidy();
        if open_settings {
            (self.parts.open_settings)();
        }
    }

    fn read_state(&self) -> State {
        for _ in 0..20 {
            if let Some(state) = State::try_read(&self.parts.files.state()) {
                return state;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        State::default()
    }

    fn tidy(&self) {
        let state = self.state();
        let keeps = matches!(state.status, Status::Ready | Status::Installing | Status::InstallFailed);
        let keeps_log = matches!(state.status, Status::Installing | Status::InstallFailed);
        self.parts.files.tidy(state.version().filter(|_| keeps), keeps_log);
    }

    fn automatic(&self) {
        // 剛裝好時安裝檔還開著，每次都再試著刪一次。
        self.tidy();
        let conditions = &self.parts.conditions;
        let running = (self.parts.now)() - self.started;
        if running < self.parts.times.start_delay.as_millis() as Time || !(conditions.is_automatic)() {
            return;
        }
        if self.is_check_due() && !(conditions.is_metered)() {
            self.check(true);
        }
        // 途中按了立即更新，就改由 update 接著做。
        if !self.wants_update() && self.is_download_due() && (conditions.is_automatic)() && !(conditions.is_metered)() {
            self.download();
        }
        if !self.wants_update() && self.can_install_quietly() {
            self.install(false);
        }
    }

    fn update(&self) {
        let state = self.state();
        if let Some(version) = state.version() {
            let downloaded = state.status == Status::Ready
                || state.status == Status::InstallFailed && self.parts.files.installer(version).exists();
            if (downloaded || self.download()) && self.wants_update() {
                self.install(true);
            }
        }
        self.wants_update.store(false, Ordering::SeqCst);
    }

    fn is_check_due(&self) -> bool {
        let state = self.state();
        self.has_passed(state.last_checked, self.parts.times.check_every)
            && self.has_passed(state.last_failed_check, self.parts.times.retry_after)
    }

    fn is_download_due(&self) -> bool {
        let state = self.state();
        !state.waits_for_next_check
            && (state.status == Status::Available
                || state.status == Status::DownloadFailed
                    && self.has_passed(state.last_failed_download, self.parts.times.retry_after))
    }

    fn can_install_quietly(&self) -> bool {
        let (state, conditions) = (self.state(), &self.parts.conditions);
        matches!(state.status, Status::Ready | Status::InstallFailed)
            && !state.waits_for_next_check
            && state.install_attempts < MAX_FAILURES
            && (conditions.is_automatic)()
            && (conditions.idle_time)() >= self.parts.times.idle_for
            && !(conditions.is_full_screen)()
            && !(conditions.is_group_open)()
            && !(conditions.is_settings_open)()
    }

    /// 沒有這個時間，或它在未來（電腦的時間改過），都算過了。
    fn has_passed(&self, since: Option<Time>, time: Duration) -> bool {
        since.is_none_or(|since| {
            let elapsed = (self.parts.now)() - since;
            elapsed < 0 || elapsed >= time.as_millis() as Time
        })
    }

    fn check(&self, automatic: bool) {
        let before = self.state();
        // 已經有新版時畫面維持原樣：那一版還是可以下載或安裝。
        if before.manifest.is_none() {
            self.save(State { status: Status::Checking, ..before.clone() });
        }
        let stop = Cancel::default();
        match self.parts.client.manifest(&stop) {
            Ok(found) => {
                let next = self.after_check(before, found, automatic);
                self.save(State { last_checked: Some((self.parts.now)()), last_failed_check: None, ..next });
                self.tidy();
            }
            Err(problem) => {
                self.log_unless_network(&problem);
                let status = if before.manifest.is_none() { Status::CheckFailed } else { before.status };
                self.save(State { status, last_failed_check: Some((self.parts.now)()), ..before });
            }
        }
    }

    fn after_check(&self, before: State, found: Manifest, automatic: bool) -> State {
        let same_version = before.version() == Some(&found.version);
        // 已經是這一版，但是上次沒有裝完，要再裝一次才會好。
        let unfinished = same_version && before.status == Status::InstallFailed && self.parts.files.is_install_incomplete();
        if !version::is_newer(&found.version, &self.parts.current_version) && !unfinished {
            return State::up_to_date(None);
        }
        let next = if Some(&found) == before.manifest.as_ref() {
            before
        } else {
            let base = if same_version { before } else { State::default() };
            State { status: Status::Available, manifest: Some(found), ..base }
        };
        if automatic && next.waits_for_next_check {
            State { waits_for_next_check: false, download_failures: 0, last_failed_download: None, ..next }
        } else {
            next
        }
    }

    /// 下載目前這一版，回傳有沒有成功。
    fn download(&self) -> bool {
        let before = self.state();
        let Some(manifest) = before.manifest.clone() else { return false };
        let path = self.parts.files.installer(&manifest.version);
        let cancel = Cancel::default();
        {
            let mut gate = lock(&self.gate);
            (gate.download, gate.cancelled_by_user) = (Some(cancel.clone()), false);
            if self.is_stopped() {
                cancel.cancel();
            }
        }
        self.save(State { status: Status::Downloading, percent: 0, ..before.clone() });
        let mut reported = (self.parts.now)();
        let result = self.parts.client.download(&manifest, &path, &cancel, |total| {
            let now = (self.parts.now)();
            if now - reported < PROGRESS_INTERVAL.as_millis() as Time {
                return;
            }
            reported = now;
            if !self.wants_update() && !(self.parts.conditions.is_automatic)() {
                self.stop_download(false);
            }
            let percent = (total * 100 / manifest.size) as u32;
            let state = self.state();
            if percent > state.percent {
                self.save_progress(State { percent, ..state });
            }
        });
        let by_user = {
            let mut gate = lock(&self.gate);
            gate.download = None;
            gate.cancelled_by_user
        };
        if self.is_stopped() {
            return false;
        }
        if cancel.is_cancelled() {
            // 可能剛好下載完才按取消。
            let _ = std::fs::remove_file(&path);
            let waits_for_next_check = before.waits_for_next_check || by_user;
            self.save(State { status: Status::Available, waits_for_next_check, ..before });
            return false;
        }
        if let Err(problem) = result {
            self.log_unless_network(&problem);
            // 自動下載途中才按立即更新的，也不要立刻再下載一次。
            self.wants_update.store(false, Ordering::SeqCst);
            self.save(self.download_failed(before));
            return false;
        }
        self.save(State {
            status: Status::Ready,
            percent: 0,
            download_failures: 0,
            last_failed_download: None,
            waits_for_next_check: false,
            ..before
        });
        true
    }

    /// 再核對一次安裝檔並啟動它。成功的話這個程式會被安裝檔結束，所以等到它結束就是失敗。
    fn install(&self, by_user: bool) {
        let state = self.state();
        let Some(manifest) = state.manifest.clone() else { return };
        let path = self.parts.files.installer(&manifest.version);
        let mut setup = match self.start_setup(&manifest, &path, by_user) {
            Ok(Some(setup)) => setup,
            Ok(None) => return,
            Err(problem) => {
                (self.parts.log)(&problem);
                let missing = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
                if matches!(problem, Problem::Invalid(_)) || matches!(&problem, Problem::Local(error) if missing(error)) {
                    // 檔案不見或被改過，要重新下載。
                    let _ = std::fs::remove_file(&path);
                    self.save(self.download_failed(self.state()));
                } else {
                    self.finish_failed_install(by_user);
                }
                return;
            }
        };
        while !setup() {
            if self.is_stopped() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !self.is_stopped() {
            self.finish_failed_install(by_user);
        }
    }

    /// None 代表現在不該安裝了。
    fn start_setup(&self, manifest: &Manifest, path: &Path, by_user: bool) -> Result<Option<Setup>, Problem> {
        const SHARE_READ: u32 = 1;
        // 啟動之前一直開著，核對過的檔案才不會被換掉。
        let file: File = safe_file::retry_while_busy(|| File::options().read(true).share_mode(SHARE_READ).open(path))?;
        let (size, hash) = Sha256::of(&file)?;
        if !manifest.is_signed(&self.parts.client.key) || !manifest.matches(size, &hash) {
            return Err(Problem::Invalid("The downloaded installer does not match the manifest.".into()));
        }
        // 核對要花一點時間，這段時間使用者可能回來了，或按了取消。
        if self.is_stopped() || if by_user { !self.wants_update() } else { !self.can_install_quietly() } {
            return Ok(None);
        }
        let state = self.state();
        let attempts = state.install_attempts + 1;
        let installing = State { status: Status::Installing, install_attempts: attempts, open_settings: by_user, ..state };
        // 沒有寫進去就不能安裝：新版啟動時會不知道要確認。
        installing.write(&self.parts.files.state(), true)?;
        *lock(&self.state) = installing;
        Ok(Some((self.parts.launch)(path, &self.parts.files)?))
    }

    fn finish_failed_install(&self, by_user: bool) {
        self.save(self.state().with_failed_install());
        if by_user {
            (self.parts.open_settings)();
        }
    }

    fn download_failed(&self, state: State) -> State {
        let failures = state.download_failures + 1;
        State {
            status: Status::DownloadFailed,
            percent: 0,
            download_failures: failures,
            last_failed_download: Some((self.parts.now)()),
            waits_for_next_check: state.waits_for_next_check || failures >= MAX_FAILURES,
            ..state
        }
    }

    fn save(&self, state: State) {
        if self.is_stopped() {
            return;
        }
        *lock(&self.state) = state.clone();
        if let Err(error) = state.write(&self.parts.files.state(), true) {
            (self.parts.log)(&error);
        }
    }

    // 只是下載進度：寫不進去就等下一次，不能為了它停下來等。
    fn save_progress(&self, state: State) {
        *lock(&self.state) = state.clone();
        let _ = state.write(&self.parts.files.state(), false);
    }

    fn log_unless_network(&self, problem: &Problem) {
        if !matches!(problem, Problem::Network(_) | Problem::Cancelled) {
            (self.parts.log)(problem);
        }
    }
}

/// 只有測試版才有。由環境變數決定網址、等待時間，以及閒置與全螢幕的判斷結果，
/// 因為在看不見的桌面執行時，問到的仍然是使用者的情況。時間的單位是秒；沒有設定的和正式版相同。
#[cfg(feature = "update-test")]
mod test_build {
    use super::*;

    fn read(variable: &str) -> Option<String> {
        std::env::var(variable).ok().filter(|value| !value.is_empty())
    }

    fn seconds(variable: &str) -> Option<Duration> {
        read(variable)?.parse().ok().map(Duration::from_secs_f64)
    }

    /// 沒有設定網址時不更新，測試版才不會連到真的發布頁。
    pub fn apply(parts: &mut Parts) -> Option<()> {
        parts.client.addresses = Addresses { releases: read("TASKBARPOP_UPDATE_URL")?, allow_http: true };
        if let Some(wait) = seconds("TASKBARPOP_UPDATE_WAIT") {
            (parts.times.start_delay, parts.times.interval) = (wait, wait);
        }
        if let Some(idle) = seconds("TASKBARPOP_UPDATE_IDLE") {
            parts.conditions.idle_time = Box::new(move || idle);
        }
        if let Some(full_screen) = read("TASKBARPOP_UPDATE_FULLSCREEN") {
            parts.conditions.is_full_screen = Box::new(move || full_screen == "1");
        }
        Some(())
    }
}

#[cfg(test)]
mod tests;
