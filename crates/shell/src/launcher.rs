//! 啟動 App。

use std::path::{Path, PathBuf};

use taskbarpop_core::config::Item;
use taskbarpop_core::safe_file;
use taskbarpop_core::texts::Texts;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR};

use crate::com::to_io;
use crate::{folders, target};

// 使用者在系統管理員確認視窗按了「否」。
const CANCELLED: i32 = 1223;
const INVALID_NAME: i32 = 123;

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Started,
    CancelledByUser,
    /// 要顯示給使用者的訊息。
    Failed(String),
}

struct Start {
    file: String,
    folder: PathBuf,
    verb: &'static str,
}

fn start_info(item: &Item) -> Option<Start> {
    let file = target::shell_name(item)?;
    // 沒指定時會沿用常駐程式的工作資料夾，有些程式會因此找不到自己的檔案。
    let own = Path::new(&file).is_file().then(|| Path::new(&file).parent().map(Path::to_path_buf)).flatten();
    Some(Start { file, folder: own.unwrap_or_else(folders::user_profile), verb: if item.admin { "runas" } else { "" } })
}

/// 要在 STA 執行緒呼叫。describe 是失敗訊息的寫法，由目前的語言與原因產生。
pub fn launch_with(item: &Item, describe: impl FnOnce(Texts, &str) -> String) -> Outcome {
    let result = match start_info(item) {
        Some(start) => unsafe {
            let (file, folder) = (HSTRING::from(start.file), HSTRING::from(start.folder.as_os_str()));
            let verb = HSTRING::from(start.verb);
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
                // Windows 會依電腦的設定跳出確認。
                lpVerb: if verb.is_empty() { PCWSTR::null() } else { PCWSTR(verb.as_ptr()) },
                lpFile: PCWSTR(file.as_ptr()),
                lpDirectory: PCWSTR(folder.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            ShellExecuteExW(&mut info).map_err(to_io)
        },
        None => Err(std::io::Error::from_raw_os_error(INVALID_NAME)),
    };
    outcome(result, describe)
}

pub fn launch(item: &Item) -> Outcome {
    launch_with(item, |texts, reason| texts.cannot_open(&item.name, reason))
}

fn outcome(result: std::io::Result<()>, describe: impl FnOnce(Texts, &str) -> String) -> Outcome {
    match result {
        Ok(()) => Outcome::Started,
        Err(error) if error.raw_os_error() == Some(CANCELLED) => Outcome::CancelledByUser,
        Err(error) => Outcome::Failed(describe(Texts::reload(), &safe_file::system_reason(&error))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use taskbarpop_core::testing::TempFolder;

    #[test]
    fn failures_come_with_the_reason_of_windows() {
        in_sta(|| {
            let reason = safe_file::system_reason(&std::io::Error::from_raw_os_error(2));
            let missing = launch(&Item::path("不存在", r"C:\taskbarpop-no-such-file.exe"));
            assert_eq!(missing, Outcome::Failed(format!("打不開「不存在」：{reason}")));
            let Outcome::Failed(text) = launch(&Item::app("舊 App", "TaskbarPop.Tests.NoSuchApp")) else { panic!() };
            assert!(text.starts_with("打不開「舊 App」："));
            assert!(matches!(launch(&Item::path("a", "a\0b")), Outcome::Failed(_)));
        });
        assert_eq!(outcome(Err(std::io::Error::from_raw_os_error(1223)), |_, _| String::new()), Outcome::CancelledByUser);
    }

    // rundll32 不帶參數會立刻結束，也不會開視窗。
    #[test]
    fn successful_launch_has_no_message() {
        let path = format!(r"{}\System32\rundll32.exe", std::env::var("SystemRoot").unwrap());
        assert_eq!(in_sta(|| launch(&Item::path("rundll32", &path))), Outcome::Started);
    }

    #[test]
    fn start_info_follows_the_item() {
        let app = start_info(&Item::app("終端機", "T!App")).unwrap();
        assert_eq!((app.file.as_str(), app.verb, app.folder), (r"shell:AppsFolder\T!App", "", folders::user_profile()));
        assert_eq!(start_info(&Item { admin: true, ..Item::app("終端機", "T!App") }).unwrap().verb, "runas");
        let temp = TempFolder::new();
        std::fs::write(temp.file("a.txt"), "").unwrap();
        let file = start_info(&Item::path("a", &temp.file("a.txt").to_str().unwrap().replace('\\', "/"))).unwrap();
        assert_eq!((Path::new(&file.file), file.folder.as_path()), (temp.file("a.txt").as_path(), temp.path()));
        assert_eq!(start_info(&Item::path("網站", "https://example.com/a?b=c")).unwrap().file, "https://example.com/a?b=c");
    }
}
