//! Windows 的已知資料夾。

use std::path::PathBuf;

use taskbarpop_core::paths;
use windows::Win32::UI::Shell::*;
use windows_core::GUID;

use crate::com::take_text;

pub fn known(folder: &GUID) -> Option<PathBuf> {
    // 不檢查資料夾存不存在，搬到網路上的才不會等很久。
    unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DONT_VERIFY, None) }.ok().and_then(take_text).map(PathBuf::from)
}

pub fn user_profile() -> PathBuf {
    known(&FOLDERID_Profile).unwrap_or_default()
}

/// 開始功能表裡放群組捷徑的資料夾。用別的資料夾執行時是 None，這時不能碰開始功能表。
pub fn start_menu() -> Option<PathBuf> {
    paths::is_default_home().then(|| known(&FOLDERID_Programs)).flatten().map(|folder| folder.join(paths::PROGRAM))
}

/// 放桌面捷徑的資料夾，位置向 Windows 查，因為桌面可能搬到 OneDrive。
/// 只要設了環境變數就用 home 裡的 desktop，就算它指向預設的位置：真的桌面一定不會被動到。
pub fn desktop() -> PathBuf {
    if paths::has_custom_home() {
        return paths::home().join("desktop");
    }
    known(&FOLDERID_Desktop).unwrap_or_else(|| user_profile().join("Desktop"))
}

/// Windows 放已釘選捷徑的資料夾。
pub fn pinned() -> PathBuf {
    known(&FOLDERID_RoamingAppData)
        .unwrap_or_default()
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::with_home;
    use std::path::Path;

    // 只比對路徑，不碰真的開始功能表與桌面。
    #[test]
    fn real_start_menu_is_used_only_with_the_default_home() {
        let profile = std::env::var("USERPROFILE").unwrap();
        let name = paths::HOME_NAME;
        let real = known(&FOLDERID_Programs).unwrap().join(paths::PROGRAM);
        for (home, expected) in [
            (None, true),
            (Some(format!(r"{profile}\{name}")), true),
            (Some(format!(r"{profile}\{}\", name.to_uppercase())), true),
            (Some(format!(r"{profile}\x\..\{name}")), true),
            (Some(format!(r"{profile}\{name}2")), false),
            (Some(format!(r"{profile}\{name}\test")), false),
            (Some(std::env::temp_dir().join("taskbarpop-test").display().to_string()), false),
        ] {
            with_home(home.as_deref(), || {
                assert_eq!(start_menu(), expected.then(|| real.clone()), "{home:?}");
                assert_eq!(paths::shows_tray_icon(), expected, "{home:?}");
            });
        }
    }

    #[test]
    fn real_desktop_is_used_only_without_the_environment_variable() {
        let real = known(&FOLDERID_Desktop).unwrap();
        for home in [None, Some(" ")] {
            assert_eq!(with_home(home, desktop), real);
        }
        let default = user_profile().join(paths::HOME_NAME);
        assert_eq!(with_home(default.to_str(), desktop), default.join("desktop"));
        assert_eq!(with_home(Some(r"C:\x"), desktop), Path::new(r"C:\x\desktop"));
    }

    #[test]
    fn everything_is_kept_in_the_home_folder() {
        for (home, expected) in
            [(None, user_profile().join(paths::HOME_NAME)), (Some("  "), user_profile().join(paths::HOME_NAME)), (Some("C:/x/../y"), r"C:\y".into())]
        {
            with_home(home, || {
                assert_eq!(paths::home(), expected);
                assert_eq!(paths::groups_file(), expected.join("groups.json"));
                assert_eq!(paths::app_folder(), expected.join("app"));
                assert_eq!(paths::updates_folder(), expected.join("updates"));
            });
        }
    }
}
