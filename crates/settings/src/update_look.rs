//! 一種更新狀態在畫面上的樣子，以及怎麼把要求交給背景程式。

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use taskbarpop_core::language::Language;
use taskbarpop_core::request::Request;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::{error_log, instance, pipe};
use taskbarpop_update::addresses::Addresses;
use taskbarpop_update::state::{State, Status, Time};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::*;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_core::{PCWSTR, w};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateLook {
    pub status: String,
    pub button: String,
    /// 按下按鈕要送的要求；None 時按鈕停用。
    pub request: Option<Request>,
    /// 狀態後面的連結：文字與網址。
    pub link: Option<(String, String)>,
}

impl UpdateLook {
    /// installs_itself 是下載好的新版會不會自動安裝。
    pub fn of(state: &State, installs_itself: bool, texts: Texts) -> Self {
        let version = state.version().unwrap_or_default();
        let look = |status, button, request, link| Self { status, button, request, link };
        let notes = || state.version().map(|version| (texts.whats_new(), Addresses::official().notes_page(version)));
        let manual = || Some((texts.download_manually(), Addresses::official().latest_page()));
        let (check, now) = (Some(Request::CheckUpdate), Some(Request::UpdateNow));
        match state.status {
            Status::UpToDate => {
                let time = time_in(texts.0, state.last_checked.unwrap_or_default());
                look(texts.up_to_date(&time), texts.check_for_updates(), check, None)
            }
            Status::Checking => look(texts.checking_for_updates(), texts.check_for_updates(), None, None),
            Status::Downloading => {
                look(texts.downloading_update(version, state.percent as i32), texts.cancel(), Some(Request::CancelUpdate), notes())
            }
            Status::Ready if installs_itself => look(texts.update_ready(version), texts.update_now(), now, notes()),
            Status::Available | Status::Ready => look(texts.update_available(version), texts.update_now(), now, notes()),
            Status::Installing => look(texts.installing_update(version), texts.update_now(), None, None),
            Status::CheckFailed => look(texts.update_check_failed(), texts.try_again(), check, None),
            Status::DownloadFailed => look(texts.update_download_failed(), texts.try_again(), now, manual()),
            Status::InstallFailed => look(texts.update_install_failed(version), texts.try_again(), now, manual()),
            Status::None => look(texts.never_checked(), texts.check_for_updates(), check, None),
        }
    }
}

/// 介面語言的短日期與短時間，不照 Windows 的地區設定。
fn time_in(language: Language, time: Time) -> String {
    const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
    let ticks = (time * 10_000 + UNIX_EPOCH) as u64;
    let utc_file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&utc_file, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
    }
    format_time(language, &local)
}

fn format_time(language: Language, time: &SYSTEMTIME) -> String {
    // 只寫語言時，Windows 不一定知道要用哪一種格式。
    // 格式直接寫明，和 1.3.0 相同；Windows 自己的和它有幾種語言不一樣。
    let (locale, date_format, time_format) = match language {
        Language::ZhHant => (w!("zh-TW"), w!("yyyy/M/d"), w!("tth:mm")),
        Language::En => (w!("en-US"), w!("M/d/yyyy"), w!("h:mm tt")),
        Language::ZhHans => (w!("zh-CN"), w!("yyyy/M/d"), w!("HH:mm")),
        Language::Ja => (w!("ja-JP"), w!("yyyy/MM/dd"), w!("H:mm")),
        Language::Ko => (w!("ko-KR"), w!("yyyy. M. d."), w!("tt h:mm")),
        Language::Es => (w!("es-ES"), w!("d/M/yyyy"), w!("H:mm")),
        Language::PtBr => (w!("pt-BR"), w!("dd/MM/yyyy"), w!("HH:mm")),
        Language::Fr => (w!("fr-FR"), w!("dd/MM/yyyy"), w!("HH:mm")),
        Language::De => (w!("de-DE"), w!("dd.MM.yyyy"), w!("HH:mm")),
    };
    let (mut date, mut clock) = ([0u16; 80], [0u16; 80]);
    let text = |buffer: &[u16], length: i32| String::from_utf16_lossy(&buffer[..(length - 1).max(0) as usize]);
    unsafe {
        let d = GetDateFormatEx(locale, ENUM_DATE_FORMATS_FLAGS(0), Some(time), date_format, Some(&mut date), PCWSTR::null());
        let t = GetTimeFormatEx(locale, TIME_FORMAT_FLAGS(0), Some(time), time_format, Some(&mut clock));
        format!("{} {}", text(&date, d), text(&clock, t))
    }
}

/// 把要求交給背景程式，回傳有沒有送到。會等，要在背景執行緒呼叫。
pub fn send_to_resident(request: &Request, exe: &Path) -> bool {
    let names = match instance::resident() {
        Ok(names) => names,
        Err(error) => {
            error_log::write(error);
            return false;
        }
    };
    send_or_start(|| pipe::send(&names.pipe, request).is_some(), || start_background(exe), ANSWER_TIMEOUT)
}

/// 背景程式沒有在執行就先啟動它，再等到它收下要求為止；太久沒有回應時回 false。
fn send_or_start(mut send: impl FnMut() -> bool, start: impl FnOnce() -> io::Result<()>, timeout: Duration) -> bool {
    if send() {
        return true;
    }
    if let Err(error) = start() {
        error_log::write(error);
        return false;
    }
    let waiting = Instant::now();
    while waiting.elapsed() < timeout {
        if send() {
            return true;
        }
        // 管道還沒出現時 send 會馬上回來。
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

pub fn start_background(exe: &Path) -> io::Result<()> {
    std::process::Command::new(exe).arg("--background").spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn times_follow_the_language_not_the_region() {
        let time = SYSTEMTIME { wYear: 2026, wMonth: 3, wDay: 5, wHour: 14, wMinute: 7, ..Default::default() };
        for (language, text) in [
            (Language::En, "3/5/2026 2:07 PM"),
            (Language::De, "05.03.2026 14:07"),
            (Language::Fr, "05/03/2026 14:07"),
            (Language::Ja, "2026/03/05 14:07"),
            (Language::ZhHant, "2026/3/5 下午2:07"),
            (Language::ZhHans, "2026/3/5 14:07"),
            (Language::Ko, "2026. 3. 5. 오후 2:07"),
            (Language::Es, "5/3/2026 14:07"),
            (Language::PtBr, "05/03/2026 14:07"),
        ] {
            assert_eq!(format_time(language, &time), text, "{language:?}");
        }
    }

    #[test]
    fn starts_the_resident_only_when_nobody_answers() {
        let started = Cell::new(0);
        let start = || {
            started.set(started.get() + 1);
            Ok(())
        };
        assert!(send_or_start(|| true, start, Duration::ZERO));
        assert_eq!(started.get(), 0);
        assert!(send_or_start(|| started.get() == 1, start, Duration::from_secs(5)));
        assert!(!send_or_start(|| false, start, Duration::from_millis(50)));
        assert!(!send_or_start(|| false, || Err(io::Error::other("壞了")), Duration::from_secs(60)));
    }

    #[test]
    fn every_update_status_has_its_text_button_and_link() {
        use taskbarpop_update::manifest::Manifest;
        let texts = Texts(Language::ZhHant);
        let manifest = Manifest { version: "1.1.0".into(), size: 1, sha256: "a".repeat(64), signature: "AAAA".into() };
        let notes = Some(("更新內容", "https://github.com/evanz1215/TaskbarPop/releases/tag/v1.1.0"));
        let latest = Some(("手動下載", "https://github.com/evanz1215/TaskbarPop/releases/latest"));
        let up_to_date = texts.up_to_date(&time_in(Language::ZhHant, 0));
        let (check, now) = (Some(Request::CheckUpdate), Some(Request::UpdateNow));
        for (status, automatic, text, button, request, link) in [
            (Status::None, true, "還沒檢查過更新。", "檢查更新", check.clone(), None),
            (Status::UpToDate, true, up_to_date.as_str(), "檢查更新", check.clone(), None),
            (Status::Checking, true, "正在檢查更新…", "檢查更新", None, None),
            (Status::Available, true, "有新版 1.1.0。", "立即更新", now.clone(), notes),
            (Status::Downloading, true, "正在下載 1.1.0（42%）", "取消", Some(Request::CancelUpdate), notes),
            (Status::Ready, true, "1.1.0 已下載，會在你沒用電腦時安裝。", "立即更新", now.clone(), notes),
            (Status::Ready, false, "有新版 1.1.0。", "立即更新", now.clone(), notes),
            (Status::Installing, true, "正在安裝 1.1.0…", "立即更新", None, None),
            (Status::CheckFailed, true, "無法檢查更新，請確認網路連線。", "再試一次", check, None),
            (Status::DownloadFailed, true, "沒有下載成功。", "再試一次", now.clone(), latest),
            (Status::InstallFailed, true, "1.1.0 沒有裝好。", "再試一次", now, latest),
        ] {
            let state = State { status, percent: 42, last_checked: Some(0), manifest: Some(manifest.clone()), ..Default::default() };
            let expected = UpdateLook {
                status: text.into(),
                button: button.into(),
                request,
                link: link.map(|(text, address)| (text.into(), address.into())),
            };
            assert_eq!(UpdateLook::of(&state, automatic, texts), expected, "{status:?}");
        }
    }
}
