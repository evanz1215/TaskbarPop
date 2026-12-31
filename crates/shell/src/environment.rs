//! 使用者改了環境變數之後，讓已經在執行的這個程式跟著換，之後啟動的 App 才拿得到新的值。

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock, SetEnvironmentVariableW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_core::{HSTRING, PCWSTR};

use crate::com::to_io;
use crate::error_log;
use crate::handle::Handle;

/// 這個程式自己的設定，一律不碰。
const OWN_PREFIX: &str = "TASKBARPOP_";
/// 安裝程式常常連續通知好幾次，等這麼久再一起處理。
const SETTLE: Duration = Duration::from_millis(100);

/// 名稱不分大小寫的一組環境變數；索引是換成大寫的名稱，內容是原本的名稱與值。
#[derive(Clone, Debug, Default, PartialEq)]
struct Variables(BTreeMap<String, (OsString, OsString)>);

impl Variables {
    fn insert(&mut self, name: OsString, value: OsString) {
        self.0.insert(key(&name), (name, value));
    }
}

/// 和 Windows 一樣一個字對一個字地換，不會變長。
fn key(name: &OsStr) -> String {
    let upper = |c: char| {
        let mut upper = c.to_uppercase();
        if upper.len() == 1 { upper.next().unwrap_or(c) } else { c }
    };
    name.to_string_lossy().chars().map(upper).collect()
}

/// 從 base 變成 new 要做的事，None 是刪掉。兩邊都沒有的是程式自己的，不會出現在這裡。
fn changes(base: &Variables, new: &Variables) -> Vec<(OsString, Option<OsString>)> {
    let set = new.0.iter().filter(|(key, (_, value))| base.0.get(*key).is_none_or(|(_, old)| old != value));
    let set = set.map(|(key, (name, value))| (key, name.clone(), Some(value.clone())));
    let removed = base.0.iter().filter(|(key, _)| !new.0.contains_key(*key)).map(|(key, (name, _))| (key, name.clone(), None));
    let all = set.chain(removed).filter(|(key, ..)| !key.starts_with(OWN_PREFIX));
    all.map(|(_, name, value)| (name, value)).collect()
}

/// 現在登入的話會拿到的環境變數，和這個程式自己的無關。
fn read() -> io::Result<Variables> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token).map_err(to_io)?;
        let token = Handle(token);
        let mut block: *mut c_void = std::ptr::null_mut();
        CreateEnvironmentBlock(&mut block, Some(token.0), false).map_err(to_io)?;
        let variables = parse(block.cast());
        let _ = DestroyEnvironmentBlock(block);
        Ok(variables)
    }
}

/// 一個接一個的「名稱=值」，各以 0 結尾，最後是空的一個。
unsafe fn parse(mut next: *const u16) -> Variables {
    let mut variables = Variables::default();
    loop {
        let start = PCWSTR(next);
        let text = unsafe { start.as_wide() };
        if text.is_empty() {
            return variables;
        }
        // 名稱是空的是 Windows 自己記的各磁碟目前資料夾。
        if let Some(end) = text.iter().position(|&c| c == b'=' as u16).filter(|&end| end > 0) {
            variables.insert(OsString::from_wide(&text[..end]), OsString::from_wide(&text[end + 1..]));
        }
        next = unsafe { next.add(text.len() + 1) };
    }
}

/// 換掉這個程式的環境變數；有一個不成時繼續做其他的。
fn apply(changes: Vec<(OsString, Option<OsString>)>) {
    for (name, value) in changes {
        let value = value.map(HSTRING::from);
        let value = value.as_ref().map_or(PCWSTR::null(), |value| PCWSTR(value.as_ptr()));
        if let Err(error) = unsafe { SetEnvironmentVariableW(&HSTRING::from(name.as_os_str()), value) } {
            error_log::write(format!("Cannot update the environment variable {}: {error}", name.display()));
        }
    }
}

/// 重新取得並套用和 base 不同的，再把新的當成 base。取不到時都維持原狀。
fn refresh(base: &mut Option<Variables>) {
    match read() {
        Ok(new) => {
            // 啟動時沒取到就分不出哪些是程式自己的，只能從這次開始比。
            if let Some(base) = base {
                apply(changes(base, &new));
            }
            *base = Some(new);
        }
        Err(error) => error_log::write(format!("Cannot read the environment variables: {error}")),
    }
}

/// 在自己的執行緒重新取得環境變數；丟掉之後執行緒就結束。
pub struct Refresher(Sender<()>);

impl Refresher {
    /// 馬上在背景記下現在的環境變數，之後的變動都和它比。
    pub fn for_current_user() -> Self {
        Self::start(|| {
            let mut base = None;
            refresh(&mut base);
            move || refresh(&mut base)
        })
    }

    /// prepare 在背景執行緒先做一次，它回傳的動作每次要求時做；測試換成假的。
    pub fn start<F: FnMut()>(prepare: impl FnOnce() -> F + Send + 'static) -> Self {
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            let mut refresh = prepare();
            while requests.recv().is_ok() {
                std::thread::sleep(SETTLE);
                // 先清掉再做：做到一半才來的要再做一次。
                while requests.try_recv().is_ok() {}
                refresh();
            }
        });
        Self(sender)
    }

    /// 不會等待。
    pub fn request(&self) {
        let _ = self.0.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(all: &[(&str, &str)]) -> Variables {
        let mut variables = Variables::default();
        for (name, value) in all {
            variables.insert(name.into(), value.into());
        }
        variables
    }

    /// 程式現有的 current 套用之後剩下的名稱與值。
    fn updated(current: &[(&str, &str)], base: &[(&str, &str)], new: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut current = variables(current);
        for (name, value) in changes(&variables(base), &variables(new)) {
            match value {
                Some(value) => current.insert(name, value),
                None => drop(current.0.remove(&key(&name))),
            }
        }
        current.0.into_iter().map(|(key, (_, value))| (key, value.into_string().unwrap())).collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    #[test]
    fn only_variables_that_changed_since_the_base_are_updated() {
        let result = updated(
            &[("A", "1"), ("B", "2"), ("C", "3"), ("X", "5"), ("Y", "6"), ("TASKBARPOP_HOME", "t")],
            &[("A", "1"), ("B", "2"), ("C", "3")],
            &[("A", "1"), ("B", "9"), ("D", "4"), ("X", "7")],
        );
        assert_eq!(result, pairs(&[("A", "1"), ("B", "9"), ("D", "4"), ("TASKBARPOP_HOME", "t"), ("X", "7"), ("Y", "6")]));
        // 沒有變的即使程式自己換過也留著。
        assert_eq!(updated(&[("A", "own")], &[("A", "1")], &[("A", "1")]), pairs(&[("A", "own")]));
    }

    #[test]
    fn names_ignore_case() {
        assert_eq!(changes(&variables(&[("PATH", "a")]), &variables(&[("Path", "a")])), []);
        assert_eq!(updated(&[("PATH", "a")], &[("PATH", "a")], &[("Path", "b")]), pairs(&[("PATH", "b")]));
        assert_eq!(updated(&[("Path", "a")], &[("PATH", "a")], &[]), []);
    }

    #[test]
    fn own_variables_are_never_touched() {
        let own = [("TASKBARPOP_HOME", "t")];
        assert_eq!(updated(&own, &[], &[("TASKBARPOP_HOME", "other")]), pairs(&own));
        assert_eq!(updated(&own, &[], &[("TaskbarPop_Home", "other")]), pairs(&own));
        assert_eq!(updated(&own, &own, &[]), pairs(&own));
    }

    #[test]
    fn a_block_is_split_into_names_and_values() {
        let block: Vec<u16> = "=C:=C:\\x\0A=1\0Empty=\0B=x=y\0\0".encode_utf16().collect();
        assert_eq!(unsafe { parse(block.as_ptr()) }, variables(&[("A", "1"), ("Empty", ""), ("B", "x=y")]));
    }

    #[test]
    fn the_current_user_has_the_system_folder() {
        let all = read().unwrap();
        assert_eq!(all.0["SYSTEMROOT"].1, std::env::var_os("SystemRoot").unwrap());
    }

    /// 只改這個測試程序的，不碰登錄。
    #[test]
    fn changes_reach_this_process() {
        const NAME: &str = "TaskbarPopTestVariable";
        let set = |value: Option<&str>| {
            apply(vec![(NAME.into(), value.map(Into::into))]);
            std::env::var(NAME).ok()
        };
        assert_eq!(set(Some("1")), Some("1".into()));
        assert_eq!(set(Some("2")), Some("2".into()));
        assert_eq!(set(None), None);
    }
}
