//! updates\state.json 的內容，格式和 1.3.0 相同：更新到這一版時，要讀得懂舊版寫的「安裝中」。
//! 只有背景程式會寫，設定視窗只讀。

use std::io;
use std::path::Path;

use taskbarpop_core::json::{self, Value};
use taskbarpop_core::{safe_file, version};
use taskbarpop_shell::update_files::{self, UpdateFiles};
use taskbarpop_shell::instance;

use crate::manifest::Manifest;

/// 1970 年起的毫秒數。
pub type Time = i64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// 沒檢查過。
    #[default]
    None,
    UpToDate,
    Checking,
    /// 有新版，還沒下載。
    Available,
    Downloading,
    /// 已下載，還沒安裝。
    Ready,
    Installing,
    CheckFailed,
    DownloadFailed,
    InstallFailed,
}

const NAMES: [(Status, &str); 10] = [
    (Status::None, "none"),
    (Status::UpToDate, "upToDate"),
    (Status::Checking, "checking"),
    (Status::Available, "available"),
    (Status::Downloading, "downloading"),
    (Status::Ready, "ready"),
    (Status::Installing, "installing"),
    (Status::CheckFailed, "checkFailed"),
    (Status::DownloadFailed, "downloadFailed"),
    (Status::InstallFailed, "installFailed"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub status: Status,
    /// 有新版時整份留著，安裝前才能重新驗簽章。
    pub manifest: Option<Manifest>,
    /// 下載了百分之幾，下載中才有意義。
    pub percent: u32,
    /// 上次成功檢查的時間。
    pub last_checked: Option<Time>,
    /// 上次檢查失敗的時間；之後成功過就是 None。
    pub last_failed_check: Option<Time>,
    /// 這一版連續下載失敗幾次。
    pub download_failures: u32,
    pub last_failed_download: Option<Time>,
    /// 這一版啟動過幾次安裝檔。
    pub install_attempts: u32,
    /// 這一版要等下一次 24 小時的檢查，才會再自動下載或安裝。
    pub waits_for_next_check: bool,
    /// 裝完要不要打開設定視窗。
    pub open_settings: bool,
    /// 寫的程序。
    pub process_id: u32,
}

impl State {
    pub fn version(&self) -> Option<&str> {
        self.manifest.as_ref().map(|manifest| manifest.version.as_str())
    }

    pub fn up_to_date(last_checked: Option<Time>) -> Self {
        Self { status: Status::UpToDate, last_checked, ..Default::default() }
    }

    /// 檔案不存在或壞掉時當成沒有；檔案在而暫時讀不到時回 None。
    pub fn try_read(path: &Path) -> Option<Self> {
        let content = safe_file::read_or_none(path).ok()?;
        let text = content.and_then(|content| String::from_utf8(content).ok());
        Some(text.and_then(|text| Self::from_json(&json::parse(&text).ok()?)).unwrap_or_default())
    }

    fn from_json(value: &Value) -> Option<Self> {
        let Value::Object(_) = value else { return None };
        let number = |name: &str| match value.get(name) {
            None => Some(0),
            Some(Value::Number(raw)) => raw.parse().ok(),
            _ => None,
        };
        let flag = |name: &str| match value.get(name) {
            None => Some(false),
            Some(Value::Bool(on)) => Some(*on),
            _ => None,
        };
        let time = |name: &str| match value.get(name) {
            None | Some(Value::Null) => Some(None),
            Some(text) => parse_time(text.as_str()?).map(Some),
        };
        let status = match value.get("status") {
            None => Status::None,
            Some(text) => NAMES.iter().find(|(_, name)| text.as_str() == Some(name))?.0,
        };
        let manifest = match value.get("manifest") {
            None | Some(Value::Null) => None,
            Some(manifest) => Some(Manifest::from_json(manifest)?),
        };
        let state = Self {
            status,
            manifest,
            percent: number("percent")?,
            last_checked: time("lastChecked")?,
            last_failed_check: time("lastFailedCheck")?,
            download_failures: number("downloadFailures")?,
            last_failed_download: time("lastFailedDownload")?,
            install_attempts: number("installAttempts")?,
            waits_for_next_check: flag("waitsForNextCheck")?,
            open_settings: flag("openSettings")?,
            process_id: number("processId")?,
        };
        state.is_well_formed().then_some(state)
    }

    fn is_well_formed(&self) -> bool {
        use Status::*;
        self.percent <= 100
            // 只有成功檢查過，才會知道有沒有新版。
            && (self.last_checked.is_some() || matches!(self.status, None | Checking | CheckFailed))
            && (self.manifest.is_some() || matches!(self.status, None | UpToDate | Checking | CheckFailed))
    }

    fn to_json(&self) -> Value {
        let name = NAMES.iter().find(|(status, _)| *status == self.status).expect("每個狀態都有名稱").1;
        let number = |value: u32| Value::Number(value.to_string());
        let time = |value: Option<Time>| value.map_or(Value::Null, |value| Value::text(format_time(value)));
        let members = [
            ("status", Value::text(name)),
            ("manifest", self.manifest.as_ref().map_or(Value::Null, Manifest::to_json)),
            ("percent", number(self.percent)),
            ("lastChecked", time(self.last_checked)),
            ("lastFailedCheck", time(self.last_failed_check)),
            ("downloadFailures", number(self.download_failures)),
            ("lastFailedDownload", time(self.last_failed_download)),
            ("installAttempts", number(self.install_attempts)),
            ("waitsForNextCheck", Value::Bool(self.waits_for_next_check)),
            ("openSettings", Value::Bool(self.open_settings)),
            ("processId", number(std::process::id())),
        ];
        Value::Object(members.into_iter().map(|(name, value)| (Some(name.to_string()), value)).collect())
    }

    /// waits：檔案正被別的程式使用時要不要等一下再試。
    pub fn write(&self, path: &Path, waits: bool) -> io::Result<()> {
        let content = self.to_json().to_compact();
        let write = || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            safe_file::write_replaceable(path, content.as_bytes())
        };
        if waits { safe_file::retry_while_busy(write) } else { write() }
    }

    /// 給設定視窗用：寫的程序已經不在時，檢查中與下載中當成沒有在做；安裝中要等安裝檔也結束了，才看有沒有裝好。
    pub fn if_writer_is_gone(self) -> Self {
        let files = UpdateFiles::for_current_user();
        self.if_gone(
            |id| instance::is_program(id, "TaskbarPop"),
            update_files::is_setup_running,
            || files.is_install_incomplete(),
            version::CURRENT,
        )
    }

    fn if_gone(
        self, is_running: impl Fn(u32) -> bool, is_setup_running: impl Fn() -> bool, is_incomplete: impl Fn() -> bool, current: &str,
    ) -> Self {
        if !matches!(self.status, Status::Checking | Status::Downloading | Status::Installing) || is_running(self.process_id) {
            return self;
        }
        if self.status != Status::Installing {
            return self.without_work();
        }
        // 安裝檔結束前還會刪舊程式，所以要先確定它不在了，再看舊程式。
        if is_setup_running() { self } else { self.after_install(current, is_incomplete()) }
    }

    /// 照執行中的版本與有沒有留下舊程式，判斷上次的安裝有沒有裝好。
    pub fn after_install(self, current: &str, is_incomplete: bool) -> Self {
        let Some(version) = self.version() else { return self };
        let reached = !version::is_newer(version, current);
        // 不是由背景程式開始的安裝也可能已經換到這一版，例如使用者自己執行了安裝檔。
        if reached && !(is_incomplete && matches!(self.status, Status::Installing | Status::InstallFailed)) {
            return Self::up_to_date(self.last_checked);
        }
        if self.status == Status::Installing { self.with_failed_install() } else { self }
    }

    pub fn with_failed_install(self) -> Self {
        Self { status: Status::InstallFailed, waits_for_next_check: true, open_settings: false, ..self }
    }

    /// 檢查中與下載中換成還沒開始做的狀態。
    pub fn without_work(self) -> Self {
        if !matches!(self.status, Status::Checking | Status::Downloading) {
            return self;
        }
        let status = match (&self.manifest, self.last_checked) {
            (Some(_), _) => Status::Available,
            (None, None) => Status::None,
            (None, Some(_)) => Status::UpToDate,
        };
        Self { status, percent: 0, ..self }
    }
}

const DAY: i64 = 24 * 60 * 60 * 1000;

/// 例如 2026-12-28T09:00:00.123+00:00。
fn format_time(time: Time) -> String {
    let (days, rest) = (time.div_euclid(DAY), time.rem_euclid(DAY));
    // 以 3 月為一年的開始，閏日就在最後一天。
    let shifted = days + 719_468;
    let (era, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let year = year + era * 400 + i64::from(month <= 2);
    let (seconds, ms) = (rest / 1000, rest % 1000);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}+00:00", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

fn parse_time(text: &str) -> Option<Time> {
    let number = |from: usize, to: usize| -> Option<i64> {
        let digits = text.get(from..to)?;
        digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok())?
    };
    let marks = [(4, '-'), (7, '-'), (10, 'T'), (13, ':'), (16, ':')];
    if !marks.iter().all(|&(at, mark)| text.get(at..).is_some_and(|rest| rest.starts_with(mark))) {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let mut rest = &text[19..];
    let mut ms = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let length = fraction.bytes().take_while(u8::is_ascii_digit).count();
        ms = format!("{:0<3.3}", fraction.get(..length).filter(|f| !f.is_empty())?).parse().ok()?;
        rest = &fraction[length..];
    }
    let offset = match rest {
        "Z" => 0,
        _ => {
            let at = text.len() - rest.len();
            let sign = if rest.starts_with('+') { 1 } else if rest.starts_with('-') { -1 } else { return None };
            if rest.len() != 6 || rest.get(3..4) != Some(":") {
                return None;
            }
            sign * (number(at + 1, at + 3)? * 60 + number(at + 4, at + 6)?)
        }
    };
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let in_era = year.rem_euclid(400);
    let days = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + days - 719_468;
    Some(days * DAY + ((hour * 60 + minute - offset) * 60 + second) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Status::*;
    use std::os::windows::fs::OpenOptionsExt;
    use taskbarpop_core::testing::TempFolder;

    const NOON: Time = 1_798_372_800_000;

    // 格式正確就好，讀狀態檔時不看簽章。
    fn manifest() -> Option<Manifest> {
        Some(Manifest { version: "1.1.0".into(), size: 2_000_000, sha256: "a".repeat(64), signature: "AAAA".into() })
    }

    #[test]
    fn times_are_read_and_written() {
        assert_eq!(format_time(NOON), "2026-12-27T12:00:00.000+00:00");
        for time in [0, NOON + 1, 951_782_400_000, 951_868_799_999, 1_709_164_800_000, 4_102_444_800_000] {
            assert_eq!(parse_time(&format_time(time)), Some(time), "{}", format_time(time));
        }
        // .NET 寫的有 7 位小數，沒有小數時整個省略。
        assert_eq!(parse_time("2026-12-27T12:00:00.1234567+00:00"), Some(NOON + 123));
        assert_eq!(parse_time("2026-12-27T20:00:00+08:00"), Some(NOON));
        assert_eq!(parse_time("2026-12-27T12:00:00Z"), Some(NOON));
        for bad in ["昨天", "", "2026-12-27", "2026-13-27T12:00:00Z", "2026-12-27T12:00:00", "2026-12-27T12:00:00+0800"] {
            assert_eq!(parse_time(bad), Option::None, "{bad}");
        }
    }

    #[test]
    fn everything_that_is_written_is_read_back() {
        let temp = TempFolder::new();
        let path = temp.file(r"updates\state.json");
        let state = State {
            status: DownloadFailed,
            manifest: manifest(),
            percent: 12,
            last_checked: Some(NOON),
            last_failed_check: Some(NOON + 1),
            download_failures: 2,
            last_failed_download: Some(NOON + 2),
            install_attempts: 1,
            waits_for_next_check: true,
            open_settings: true,
            process_id: 0,
        };
        state.write(&path, true).unwrap();
        assert_eq!(State::try_read(&path), Some(State { process_id: std::process::id(), ..state }));
        assert_eq!(std::fs::read_dir(temp.file("updates")).unwrap().count(), 1);
    }

    /// 1.3.0 啟動安裝檔之前寫的格式。
    #[test]
    fn installing_written_by_the_old_program_is_understood() {
        let temp = TempFolder::new();
        let path = temp.file("state.json");
        let hash = "a".repeat(64);
        let text = format!(
            r#"{{"status":"installing","manifest":{{"version":"2.0.0","size":2000000,"sha256":"{hash}","signature":"AAAA"}},"percent":0,"lastChecked":"2026-12-27T12:00:00.1234567+00:00","lastFailedCheck":null,"downloadFailures":0,"lastFailedDownload":null,"installAttempts":1,"waitsForNextCheck":false,"openSettings":true,"processId":1234}}"#
        );
        std::fs::write(&path, text).unwrap();
        let state = State::try_read(&path).unwrap();
        assert_eq!((state.status, state.open_settings, state.version()), (Installing, true, Some("2.0.0")));
        assert_eq!(state.clone().after_install("2.0.0", false), State::up_to_date(Some(NOON + 123)));
        assert_eq!(state.after_install("1.3.0", false).status, InstallFailed);
    }

    #[test]
    fn missing_or_broken_file_counts_as_none() {
        let temp = TempFolder::new();
        let path = temp.file("state.json");
        assert_eq!(State::try_read(&path), Some(State::default()));
        for content in [
            "",
            "null",
            "[]",
            r#"{ "status": "#,
            r#"{ "status": "other" }"#,
            r#"{ "status": 3 }"#,
            r#"{ "status": "ready", "lastChecked": "2026-12-27T12:00:00+00:00" }"#,
            r#"{ "status": "upToDate" }"#,
            r#"{ "status": "none", "percent": 101 }"#,
            r#"{ "status": "none", "lastChecked": "昨天" }"#,
            r#"{ "status": "none", "manifest": { "version": "1.1.0" } }"#,
        ] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(State::try_read(&path), Some(State::default()), "{content}");
        }
    }

    #[test]
    fn unreadable_file_is_not_mistaken_for_none() {
        let temp = TempFolder::new();
        let path = temp.file("state.json");
        State { status: CheckFailed, ..Default::default() }.write(&path, true).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert_eq!(State::try_read(&path), Option::None);
        drop(held);
        assert_eq!(State::try_read(&path).unwrap().status, CheckFailed);
    }

    #[test]
    fn work_stops_when_the_program_that_wrote_it_is_gone() {
        for (status, has_manifest, checked, expected) in [
            (Checking, false, false, None),
            (Checking, false, true, UpToDate),
            (Downloading, true, true, Available),
            (Ready, true, true, Ready),
            (CheckFailed, false, true, CheckFailed),
        ] {
            let state = State {
                status,
                manifest: manifest().filter(|_| has_manifest),
                last_checked: checked.then_some(NOON),
                process_id: 1234,
                ..Default::default()
            };
            let gone = |running: bool| state.clone().if_gone(|id| running && id == 1234, || false, || false, "1.0.0");
            assert_eq!(gone(false).status, expected);
            assert_eq!(gone(true), state);
        }
    }

    #[test]
    fn install_has_a_result_only_when_the_writer_and_setup_are_gone() {
        for (writer, setup, current, old_app, expected) in [
            (true, false, "1.0.0", true, Installing),
            (true, false, "1.1.0", false, Installing),
            (false, true, "1.0.0", false, Installing),
            (false, true, "1.1.0", true, Installing),
            (false, false, "1.0.0", false, InstallFailed),
            (false, false, "1.0.0", true, InstallFailed),
            (false, false, "1.1.0", true, InstallFailed),
            (false, false, "1.1.0", false, UpToDate),
            (false, false, "1.2.0", false, UpToDate),
        ] {
            let state = State {
                status: Installing,
                manifest: manifest(),
                last_checked: Some(NOON),
                install_attempts: 1,
                open_settings: true,
                process_id: 1234,
                ..Default::default()
            };
            let shown = state.clone().if_gone(|_| writer, || setup, || old_app, current);
            let wanted = match expected {
                Installing => state,
                InstallFailed => State { status: InstallFailed, waits_for_next_check: true, open_settings: false, ..state },
                _ => State::up_to_date(Some(NOON)),
            };
            assert_eq!(shown, wanted);
        }
    }
}
