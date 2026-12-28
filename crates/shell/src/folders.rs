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
