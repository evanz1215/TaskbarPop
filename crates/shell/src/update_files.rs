//! updates 資料夾裡的檔案，以及安裝檔留下的舊程式。

use std::io;
use std::path::{Path, PathBuf};

use taskbarpop_core::{paths, version};

use crate::instance;

pub const PART_EXTENSION: &str = ".part";
const INSTALLER_PREFIX: &str = "TaskbarPop-Setup-";
const INSTALLER_EXTENSION: &str = ".exe";
const STATE_NAME: &str = "state.json";
const INSTALL_LOG_NAME: &str = "install.log";

/// 安裝檔執行時才有的互斥鎖，和 setup.iss 的 SetupMutex 相同。
pub const SETUP_MUTEX: &str = if cfg!(feature = "update-test") {
    "TaskbarPop-Test-Setup"
} else if cfg!(feature = "official") {
    "TaskbarPop-Setup"
} else {
    "TaskbarPop-rs-Setup"
};

#[derive(Clone, Debug)]
pub struct UpdateFiles {
    pub folder: PathBuf,
    old_app: PathBuf,
}

impl UpdateFiles {
    pub fn new(folder: PathBuf, old_app: PathBuf) -> Self {
        Self { folder, old_app }
    }

    pub fn for_current_user() -> Self {
        Self::new(paths::updates_folder(), paths::old_app_folder())
    }

    pub fn state(&self) -> PathBuf {
        self.folder.join(STATE_NAME)
    }

    pub fn install_log(&self) -> PathBuf {
        self.folder.join(INSTALL_LOG_NAME)
    }

    pub fn installer(&self, version: &str) -> PathBuf {
        self.folder.join(installer_name(version))
    }

    /// 上一次安裝沒有完成，app 裡可能新舊混在一起。
    pub fn is_install_incomplete(&self) -> bool {
        self.old_app.is_dir()
    }

    /// 刪掉用不到的安裝檔與下載到一半的檔案。keep 是還要用的那一版；keep_log 是要不要留著安裝記錄，沒有裝好時才查得出原因。
    /// 正在下載或安裝時不能呼叫。剛裝好時安裝檔還開著它們，刪不掉的留到下一次，不算錯誤。
    pub fn tidy(&self, keep: Option<&str>, keep_log: bool) {
        let keep = keep.map(installer_name);
        let Ok(names) = self.names() else { return };
        for name in names.iter().filter(|name| is_installer(name) && Some(*name) != keep.as_ref()) {
            let _ = std::fs::remove_file(self.folder.join(name));
        }
        if !keep_log {
            let _ = std::fs::remove_file(self.install_log());
        }
    }

    /// 解除安裝時要刪的：所有自己產生的檔案，不含使用者放進來的。
    pub fn own(&self) -> io::Result<Vec<PathBuf>> {
        Ok(self.names()?.iter().filter(|name| is_own(name)).map(|name| self.folder.join(name)).collect())
    }

    /// 照名稱排序；資料夾不存在時是空的。
    fn names(&self) -> io::Result<Vec<String>> {
        let files = match std::fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            files => files?,
        };
        let mut names = Vec::new();
        for file in files {
            let file = file?;
            if file.file_type()?.is_file() {
                names.extend(file.file_name().into_string());
            }
        }
        names.sort();
        Ok(names)
    }
}

pub fn installer_name(version: &str) -> String {
    format!("{INSTALLER_PREFIX}{version}{INSTALLER_EXTENSION}")
}

// 寫到一半時程式被結束，會留下 safe_file 的暫存檔。
fn is_own(name: &str) -> bool {
    let temporary = name.strip_prefix(STATE_NAME).is_some_and(|rest| rest.starts_with('.') && rest.ends_with(".tmp"));
    name == STATE_NAME || name == INSTALL_LOG_NAME || temporary || is_installer(name)
}

fn is_installer(name: &str) -> bool {
    let name = name.strip_suffix(PART_EXTENSION).unwrap_or(name);
    name.strip_prefix(INSTALLER_PREFIX).and_then(|rest| rest.strip_suffix(INSTALLER_EXTENSION)).is_some_and(version::is_valid)
}

/// 安裝檔正在換檔案。這時要成為背景程式或設定視窗的那一份要直接結束，才不會占用正在換的檔案，也不會誤以為安裝失敗。
pub fn is_replacing_files() -> bool {
    replacing(SETUP_MUTEX, &paths::old_app_folder())
}

// 先看資料夾：平常沒有它，不用再查互斥鎖。
fn replacing(setup_mutex: &str, old_app: &Path) -> bool {
    old_app.is_dir() && instance::exists(setup_mutex)
}

/// 安裝檔正在執行，不管它換檔案了沒有。
pub fn is_setup_running() -> bool {
    instance::exists(SETUP_MUTEX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskbarpop_core::testing::TempFolder;

    #[test]
    fn only_unneeded_own_files_are_tidied() {
        let temp = TempFolder::new();
        let files = UpdateFiles::new(temp.file("updates"), temp.file("app-old"));
        files.tidy(None, false);
        assert!(files.own().unwrap().is_empty() && !files.folder.exists());
        std::fs::create_dir(&files.folder).unwrap();
        let mine = ["TaskbarPop-Setup-1.1.0 (1).exe", "TaskbarPop-Setup-mine.exe", "my-state.json", "note.txt"];
        let own = ["TaskbarPop-Setup-1.1.0.exe", "TaskbarPop-Setup-1.2.0.exe", "TaskbarPop-Setup-1.2.0.exe.part", "install.log", "state.json", "state.json.12-5.tmp"];
        for name in mine.iter().chain(&own) {
            std::fs::write(files.folder.join(name), name).unwrap();
        }
        assert_eq!(files.own().unwrap(), own.map(|name| files.folder.join(name)));
        files.tidy(Some("1.2.0"), true);
        assert_eq!(files.own().unwrap(), [own[1], own[3], own[4], own[5]].map(|name| files.folder.join(name)));
        files.tidy(None, false);
        assert_eq!(files.own().unwrap(), [own[4], own[5]].map(|name| files.folder.join(name)));
        assert!(mine.iter().all(|name| files.folder.join(name).exists()));
    }

    #[test]
    fn files_are_being_replaced_only_while_setup_runs() {
        let temp = TempFolder::new();
        let name = format!("TaskbarPop-test-{:032x}", windows_core::GUID::new().unwrap().to_u128());
        let old = temp.file("app-old");
        let mutex = instance::Mutex::open(&name).unwrap();
        assert!(!replacing(&name, &old));
        std::fs::create_dir(&old).unwrap();
        assert!(replacing(&name, &old));
        drop(mutex);
        assert!(!replacing(&name, &old));
    }
}
