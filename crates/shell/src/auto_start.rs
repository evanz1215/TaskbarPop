//! 開機時自動啟動。機碼都在 HKEY_CURRENT_USER 底下，位置由參數傳入，測試才不會動到真的啟動項目。

use std::io;
use std::path::{Path, PathBuf};

use taskbarpop_core::json::same_text;
use taskbarpop_core::paths;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::registry;

pub const VALUE_NAME: &str = paths::PROGRAM;

#[derive(Clone, Debug)]
pub struct AutoStart {
    /// 決定狀態的兩個機碼，任何一個變動都要重讀 is_on。
    pub run_key: String,
    pub approved_key: String,
    exe: PathBuf,
}

/// 用別的資料夾執行時不能改，否則會蓋掉正式那一份的設定。
pub fn can_change() -> bool {
    !paths::has_custom_home()
}

impl AutoStart {
    pub fn new(run_key: &str, approved_key: &str, exe: &Path) -> Self {
        Self { run_key: run_key.into(), approved_key: approved_key.into(), exe: exe.into() }
    }

    pub fn for_current_user(exe: &Path) -> Self {
        Self::new(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            exe,
        )
    }

    pub fn is_on(&self) -> io::Result<bool> {
        if registry::read(HKEY_CURRENT_USER, &self.run_key, VALUE_NAME)?.is_none() {
            return Ok(false);
        }
        // 在 Windows 設定或工作管理員停用時，啟動項目還在，另外記一筆：第一個位元組是奇數代表停用。
        let mark = registry::read(HKEY_CURRENT_USER, &self.approved_key, VALUE_NAME)?;
        Ok(mark.is_none_or(|(_, data)| data.first().is_none_or(|first| first % 2 == 0)))
    }

    pub fn turn_on(&self) -> io::Result<()> {
        ensure_can_change()?;
        let command = format!("\"{}\" --background", self.exe.display());
        registry::write_text(HKEY_CURRENT_USER, &self.run_key, VALUE_NAME, &command)?;
        registry::delete(HKEY_CURRENT_USER, &self.approved_key, VALUE_NAME)
    }

    pub fn turn_off(&self) -> io::Result<()> {
        ensure_can_change()?;
        registry::delete(HKEY_CURRENT_USER, &self.run_key, VALUE_NAME)?;
        registry::delete(HKEY_CURRENT_USER, &self.approved_key, VALUE_NAME)
    }

    /// 解除安裝時用：啟動項目指向這個執行檔時才移除，別的位置的那一份不動。
    pub fn remove_own(&self) -> io::Result<()> {
        ensure_can_change()?;
        let command = registry::read_text(HKEY_CURRENT_USER, &self.run_key, VALUE_NAME)?;
        let own = format!("\"{}\"", self.exe.display());
        if command.is_some_and(|c| c.get(..own.len()).is_some_and(|start| same_text(start, &own))) {
            self.turn_off()?;
        }
        Ok(())
    }
}

fn ensure_can_change() -> io::Result<()> {
    if can_change() {
        return Ok(());
    }
    Err(io::Error::other(format!("設定了 {} 時不能改開機自動啟動。", paths::HOME_VARIABLE)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::TestKey;
    use crate::testing::{TestHome, without_home};
    use windows::Win32::System::Registry::REG_BINARY;

    const EXE: &str = r"C:\Program Files\TaskbarPop\TaskbarPop.exe";

    fn create(key: &TestKey) -> AutoStart {
        AutoStart::new(&format!(r"{}\Run", key.0), &format!(r"{}\Approved", key.0), Path::new(EXE))
    }

    fn command(auto: &AutoStart) -> Option<String> {
        registry::read_text(HKEY_CURRENT_USER, &auto.run_key, VALUE_NAME).unwrap()
    }

    fn mark(auto: &AutoStart) -> Option<Vec<u8>> {
        registry::read(HKEY_CURRENT_USER, &auto.approved_key, VALUE_NAME).unwrap().map(|(_, data)| data)
    }

    fn set_command(auto: &AutoStart, text: &str) {
        registry::write_text(HKEY_CURRENT_USER, &auto.run_key, VALUE_NAME, text).unwrap();
    }

    fn set_mark(auto: &AutoStart, first: u8) {
        registry::write(HKEY_CURRENT_USER, &auto.approved_key, VALUE_NAME, REG_BINARY, &[first, 0, 0, 0]).unwrap();
    }

    #[test]
    fn turning_on_and_off() {
        let _home = without_home();
        let key = TestKey::new();
        let auto = create(&key);
        assert!(!auto.is_on().unwrap());
        auto.turn_on().unwrap();
        assert!(auto.is_on().unwrap());
        assert_eq!(command(&auto).unwrap(), format!("\"{EXE}\" --background"));
        set_mark(&auto, 2);
        for _ in 0..2 {
            auto.turn_off().unwrap();
            assert_eq!((auto.is_on().unwrap(), command(&auto), mark(&auto)), (false, None, None));
        }
    }

    #[test]
    fn only_the_entry_of_this_program_is_removed() {
        let _home = without_home();
        let key = TestKey::new();
        let auto = create(&key);
        let other = "\"D:\\TaskbarPop.exe\" --background";
        set_command(&auto, other);
        set_mark(&auto, 3);
        auto.remove_own().unwrap();
        assert_eq!((command(&auto).as_deref(), mark(&auto)), (Some(other), Some(vec![3, 0, 0, 0])));
        set_command(&auto, "\"c:\\program files\\taskbarpop\\TaskbarPop.exe\" --background");
        auto.remove_own().unwrap();
        assert_eq!((command(&auto), mark(&auto)), (None, None));
    }

    #[test]
    fn windows_can_disable_the_entry() {
        let _home = without_home();
        let key = TestKey::new();
        let auto = create(&key);
        set_command(&auto, "x");
        for (first, on) in [(2, true), (6, true), (3, false), (7, false)] {
            set_mark(&auto, first);
            assert_eq!(auto.is_on().unwrap(), on);
        }
        registry::write(HKEY_CURRENT_USER, &auto.approved_key, "Other", REG_BINARY, &[3]).unwrap();
        auto.turn_on().unwrap();
        assert_eq!((auto.is_on().unwrap(), mark(&auto)), (true, None));
        assert!(registry::read(HKEY_CURRENT_USER, &auto.approved_key, "Other").unwrap().is_some());
    }

    #[test]
    fn a_custom_home_cannot_change_anything() {
        let _home = TestHome::new();
        let key = TestKey::new();
        let auto = create(&key);
        set_command(&auto, "x");
        assert!(!can_change() && auto.turn_on().is_err() && auto.turn_off().is_err() && auto.remove_own().is_err());
        assert_eq!(command(&auto).as_deref(), Some("x"));
    }
}
