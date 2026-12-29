//! 項目指到的檔案或 App 還在不在，設定視窗用它標出找不到的項目。

use std::path::Path;

use taskbarpop_core::config::Target;
use taskbarpop_core::paths;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
use windows_core::HSTRING;

use crate::com::to_io;
use crate::target::is_url;

/// GetDriveTypeW 的結果：抽取式、固定與記憶體磁碟。網路磁碟機與光碟機不算，不存在的磁碟機也不在裡面。
const LOCAL_DRIVES: [u32; 3] = [2, 3, 6];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Present,
    Missing,
    /// 沒有檢查，或檢查不出來；不標記。
    Unchecked,
}

/// 請在 STA 執行緒呼叫。
pub fn check(target: &Target) -> Presence {
    match target {
        Target::AppId(id) => check_app(id),
        Target::Path(path) => check_path(path),
    }
}

/// 照順序檢查每一個；請在 STA 執行緒呼叫。
pub fn check_all(targets: &[Target]) -> Vec<Presence> {
    targets.iter().map(check).collect()
}

// 和啟動時用同一個名稱去問 Shell。實際試過：沒有這個 App 時是「找不到檔案」（0x80070002），
// 不管 id 長得像套件、程式名稱還是路徑；其他錯誤不能確定，就不標記。
fn check_app(id: &str) -> Presence {
    let name = HSTRING::from(format!(r"shell:AppsFolder\{id}"));
    match unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&name, None) } {
        Ok(_) => Presence::Present,
        Err(error) => missing_or_unchecked(&to_io(error)),
    }
}

/// 只檢查本機磁碟上的完整路徑：網址、只有檔名、網路位置與不存在的磁碟機都可能只是現在連不到。
fn check_path(path: &str) -> Presence {
    if is_url(path) || !is_on_local_drive(path) {
        return Presence::Unchecked;
    }
    match std::fs::metadata(paths::absolute(Path::new(path))) {
        Ok(_) => Presence::Present,
        Err(error) => missing_or_unchecked(&error),
    }
}

// 沒有權限或裝置還沒準備好時，東西可能還在。
fn missing_or_unchecked(error: &std::io::Error) -> Presence {
    let not_found = [ERROR_FILE_NOT_FOUND.0 as i32, ERROR_PATH_NOT_FOUND.0 as i32];
    if error.raw_os_error().is_some_and(|code| not_found.contains(&code)) { Presence::Missing } else { Presence::Unchecked }
}

fn is_on_local_drive(path: &str) -> bool {
    let [drive, b':', b'\\' | b'/', ..] = path.as_bytes() else { return false };
    if !drive.is_ascii_alphabetic() {
        return false;
    }
    let root = HSTRING::from(format!(r"{}:\", *drive as char));
    LOCAL_DRIVES.contains(&unsafe { GetDriveTypeW(&root) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use taskbarpop_core::testing::TempFolder;

    fn path(path: &str) -> Presence {
        check(&Target::Path(path.into()))
    }

    /// 這台電腦上沒有的磁碟機。
    fn free_drive() -> char {
        ('D'..='Z').rev().find(|drive| unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{drive}:\"))) } == 1).expect("要有沒用到的磁碟機代號")
    }

    #[test]
    fn presence_of_files_follows_the_disk() {
        let temp = TempFolder::new();
        let file = temp.file("a.exe");
        let name = file.to_str().unwrap().to_string();
        assert_eq!(path(&name), Presence::Missing);
        std::fs::write(&file, "").unwrap();
        assert_eq!(path(&name), Presence::Present);
        // 設定檔裡常用 / 寫路徑；資料夾也算在。
        assert_eq!(path(&name.replace('\\', "/")), Presence::Present);
        assert_eq!(path(temp.path().to_str().unwrap()), Presence::Present);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(path(&name), Presence::Missing);
        // 連資料夾都不在也是找不到。
        assert_eq!(path(temp.file(r"no\b.exe").to_str().unwrap()), Presence::Missing);
    }

    #[test]
    fn presence_is_not_checked_where_it_cannot_be_known() {
        let gone = format!(r"{}:\a.exe", free_drive());
        for target in [gone.as_str(), r"\\server\a.exe", r"\\server\share\a.exe", "https://example.com/a", "steam://rungameid/1", "notepad.exe", r"x\a.exe", r"\a.exe", "C:a.exe", ""] {
            assert_eq!(path(target), Presence::Unchecked, "{target}");
        }
    }

    #[test]
    fn presence_of_apps_follows_the_installed_list() {
        let app = |id: &str| in_sta(|| check(&Target::AppId(id.into())));
        assert_eq!(app("Microsoft.Windows.Explorer"), Presence::Present);
        assert_eq!(app("TaskbarPopTests.NoSuchApp!App"), Presence::Missing);
        assert_eq!(app(r"C:\TaskbarPopTests\nosuch.exe"), Presence::Missing);
    }

    #[test]
    fn presence_keeps_the_order_of_the_targets() {
        let temp = TempFolder::new();
        let missing = Target::Path(temp.file("a.exe").to_str().unwrap().into());
        let targets = [Target::AppId("Microsoft.Windows.Explorer".into()), missing, Target::Path("https://example.com".into())];
        assert_eq!(in_sta(|| check_all(&targets)), [Presence::Present, Presence::Missing, Presence::Unchecked]);
    }
}
