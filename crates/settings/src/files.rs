//! 設定視窗會讀寫的位置；測試時換成暫存資料夾。

use std::io;
use std::path::PathBuf;

use taskbarpop_core::paths;
use taskbarpop_shell::update_files::UpdateFiles;
use taskbarpop_shell::shortcuts::{self, Places};
use taskbarpop_shell::folders;
use taskbarpop_update::service;

#[derive(Clone, Debug)]
pub struct Files {
    pub groups: PathBuf,
    pub settings: PathBuf,
    pub shortcuts: PathBuf,
    pub icons: PathBuf,
    /// 捷徑要指向的執行檔，不是設定視窗自己。
    pub exe: PathBuf,
    /// 開始功能表裡放群組捷徑的資料夾；None 時完全不碰開始功能表，也不能釘選。
    pub start_menu: Option<PathBuf>,
    /// 背景程式寫的更新狀態；None 時沒有更新功能，一般頁不顯示自動更新與版本。
    pub update_state: Option<PathBuf>,
    /// 常駐程式寫的狀態檔：註冊不成的快捷鍵。
    pub hotkeys: PathBuf,
}

impl Files {
    pub fn for_current_user() -> io::Result<Self> {
        Ok(Self {
            groups: paths::groups_file(),
            settings: paths::settings_file(),
            shortcuts: paths::shortcuts_folder(),
            icons: paths::icons_folder(),
            exe: std::env::current_exe()?.with_file_name(shortcuts::EXE_NAME),
            start_menu: folders::start_menu(),
            update_state: service::can_update().then(|| UpdateFiles::for_current_user().state()),
            hotkeys: paths::hotkeys_file(),
        })
    }

    /// 重建群組的捷徑時要用的位置。
    pub fn places(&self) -> Places {
        Places {
            exe: self.exe.clone(),
            shortcuts: self.shortcuts.clone(),
            icons: self.icons.clone(),
            start_menu: self.start_menu.clone(),
        }
    }
}
