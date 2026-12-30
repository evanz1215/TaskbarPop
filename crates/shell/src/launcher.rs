//! 啟動 App。

use std::path::{Path, PathBuf};

use taskbarpop_core::config::Item;
use taskbarpop_core::safe_file;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::window_match::Opener;
use windows::Win32::System::Com::{CLSCTX_ALL, CoAllowSetForegroundWindow, CoCreateInstance};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

use crate::com::to_io;
use crate::{folders, target};

// 使用者在系統管理員確認視窗按了「否」。
const CANCELLED: i32 = 1223;
const INVALID_NAME: i32 = 123;
/// 整個命令列最多幾個字；Windows 的上限是 32,767。
const LONGEST_COMMAND: usize = 32_000;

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
        Some(start) => execute(&start, ""),
        None => Err(std::io::Error::from_raw_os_error(INVALID_NAME)),
    };
    outcome(result, describe)
}

/// parameters 是空的時沒有參數。
fn execute(start: &Start, parameters: &str) -> std::io::Result<()> {
    let (file, folder) = (HSTRING::from(&start.file), HSTRING::from(start.folder.as_os_str()));
    let (verb, parameters) = (HSTRING::from(start.verb), HSTRING::from(parameters));
    let or_none = |text: &HSTRING| if text.is_empty() { PCWSTR::null() } else { PCWSTR(text.as_ptr()) };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        // Windows 會依電腦的設定跳出確認。
        lpVerb: or_none(&verb),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: or_none(&parameters),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(to_io)
}

/// 用這個 App 開啟檔案；name 是失敗訊息裡的名稱。要在 STA 執行緒呼叫。
pub fn open_with(name: &str, opener: &Opener, files: &[String]) -> Outcome {
    let result = match opener {
        Opener::Program(program) => {
            let parameters = parameters(files);
            if format!("\"{program}\" {parameters}").encode_utf16().count() > LONGEST_COMMAND {
                let texts = Texts::reload();
                return Outcome::Failed(texts.cannot_open(name, &texts.too_many_files()));
            }
            // 工作資料夾和點擊時相同。
            start_info(&Item::path(name, program))
                .ok_or_else(|| std::io::Error::from_raw_os_error(INVALID_NAME))
                .and_then(|start| execute(&start, &parameters))
        }
        Opener::Store(id) => open_with_store_app(id, files).map_err(to_io),
    };
    outcome(result, |texts, reason| texts.cannot_open(name, reason))
}

/// 每個路徑加引號；結尾的反斜線要加倍，才不會吃掉引號。路徑本身不會有引號。
fn parameters(files: &[String]) -> String {
    let quoted = |path: &String| {
        let ending = path.len() - path.trim_end_matches('\\').len();
        format!("\"{path}{}\"", "\\".repeat(ending))
    };
    files.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// App 不支援這種檔案時，Windows 會回傳錯誤。
fn open_with_store_app(id: &str, files: &[String]) -> windows_core::Result<()> {
    let files = item_array(files)?;
    unsafe {
        let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
        // 不允許時只是新的視窗不會到最前面。
        let _ = CoAllowSetForegroundWindow(&manager, None);
        manager.ActivateForFile(&HSTRING::from(id), &files, w!("open")).map(|_| ())
    }
}

fn item_array(files: &[String]) -> windows_core::Result<IShellItemArray> {
    struct Id(*mut ITEMIDLIST);
    impl Drop for Id {
        fn drop(&mut self) {
            unsafe { ILFree(Some(self.0)) };
        }
    }
    let parse = |file: &String| {
        let mut id = std::ptr::null_mut();
        unsafe { SHParseDisplayName(&HSTRING::from(file), None, &mut id, 0, None) }.map(|_| Id(id))
    };
    let ids = files.iter().map(parse).collect::<windows_core::Result<Vec<_>>>()?;
    let list: Vec<_> = ids.iter().map(|id| id.0.cast_const()).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&list) }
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
    use std::time::{Duration, Instant};
    use taskbarpop_core::testing::TempFolder;

    const RECEIVER: &str = "接收 參數";

    /// 測試程式改名成 RECEIVER 再啟動時，只把收到的參數寫成檔案就結束，不跑任何測試。
    #[used]
    #[unsafe(link_section = ".CRT$XCU")]
    static RECEIVE: extern "C" fn() = {
        extern "C" fn receive() {
            let Ok(program) = std::env::current_exe() else { return };
            if program.file_stem().is_none_or(|name| name != RECEIVER) {
                return;
            }
            let arguments: Vec<String> = std::env::args_os().skip(1).map(|text| text.to_string_lossy().into_owned()).collect();
            // 改名之後別人才看得到，不會讀到寫一半的。
            let (writing, done) = (program.with_extension("tmp"), program.with_extension("txt"));
            let written = std::fs::write(&writing, arguments.join("\n")).and_then(|_| std::fs::rename(&writing, &done));
            std::process::exit(written.is_err() as i32);
        }
        receive
    };

    /// 這個測試程式的複本，改成沒有主控台的程式，啟動時才不會顯示視窗。
    fn receiver(folder: &TempFolder) -> PathBuf {
        let mut bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let header = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
        assert_eq!((&bytes[header..header + 4], &bytes[header + 92..header + 94]), (&b"PE\0\0"[..], &[3, 0][..]));
        bytes[header + 92] = 2;
        let program = folder.file(&format!("{RECEIVER}.exe"));
        std::fs::write(&program, bytes).unwrap();
        program
    }

    /// 等它寫好並結束，回傳收到的參數。
    fn received(program: &Path) -> Vec<String> {
        let (result, waiting) = (program.with_extension("txt"), Instant::now());
        while !result.exists() {
            assert!(waiting.elapsed() < Duration::from_secs(60), "60 秒內要收到參數");
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&result).unwrap();
        std::fs::remove_file(&result).unwrap();
        // 結束之後執行檔才刪得掉。
        while std::fs::OpenOptions::new().write(true).open(program).is_err() {
            assert!(waiting.elapsed() < Duration::from_secs(60), "60 秒內要結束");
            std::thread::sleep(Duration::from_millis(20));
        }
        text.split('\n').map(Into::into).collect()
    }

    /// 含空白與中文的路徑，讓整個命令列剛好這麼長。
    fn files_for(program: &str, total: usize) -> Vec<String> {
        let length = |text: &str| text.encode_utf16().count();
        // 執行檔有引號；每個檔案有前面的空白與引號。
        let mut left = total - length(program) - 2;
        let mut files = Vec::new();
        while left > 0 {
            let start = format!(r"C:\測試 資料夾\第 {} 個 ", files.len());
            let size = if left < 300 { left } else { 120 };
            files.push(format!("{start}{}", "檔".repeat(size - 3 - length(&start))));
            left -= size;
        }
        files
    }

    #[test]
    fn paths_are_quoted_and_a_trailing_backslash_does_not_eat_the_quote() {
        let files = [r"C:\a b.png", r"D:\"].map(String::from);
        assert_eq!(parameters(&files), r#""C:\a b.png" "D:\\""#);
    }

    #[test]
    fn program_receives_every_file_unchanged_unless_there_are_too_many() {
        let folder = TempFolder::new();
        let program = receiver(&folder);
        let path = program.to_str().unwrap().to_string();
        let opener = Opener::Program(path.clone());
        let open = |files: &[String]| in_sta(|| open_with("接收", &opener, files));
        for files in [[r"C:\a b.png", r"D:\"].map(String::from).to_vec(), files_for(&path, 31_900), files_for(&path, 32_000)] {
            assert_eq!(open(&files), Outcome::Started);
            assert!(received(&program) == files, "{} 個檔案", files.len());
        }
        let too_many = files_for(&path, 32_001);
        assert_eq!(open(&too_many), Outcome::Failed("打不開「接收」：一次放的檔案太多，請分批開啟。".into()));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!program.with_extension("txt").exists(), "沒有啟動");
    }

    // 檔案不存在時還沒問 App 就失敗，不會開啟任何視窗。
    #[test]
    fn failures_to_open_files_come_with_the_reason() {
        let reason = safe_file::system_reason(&std::io::Error::from_raw_os_error(2));
        let failed = Outcome::Failed(format!("打不開「甲」：{reason}"));
        let missing = [r"C:\taskbarpop-no-such-file.txt".to_string()];
        for opener in [Opener::Store("TaskbarPop.Tests.NoSuchApp".into()), Opener::Program(r"C:\taskbarpop-no-such-file.exe".into())] {
            assert_eq!(in_sta(|| open_with("甲", &opener, &missing)), failed, "{opener:?}");
        }
    }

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
