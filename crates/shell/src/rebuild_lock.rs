//! 重建群組捷徑時的互斥：常駐程式、設定視窗與安裝程式一次只有一個在做，而且都照檔案現在的內容做。
//! 用舊的群組清單重建會刪掉別人剛建好的捷徑。

use std::io;
use std::marker::PhantomData;
use std::path::Path;
use std::time::Duration;

use taskbarpop_core::config::{self, Config};
use taskbarpop_core::request::InstanceNames;
use taskbarpop_core::safe_file;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows_core::HSTRING;

use crate::com::to_io;
use crate::handle::Handle;
use crate::instance;

const TIMEOUT: Duration = Duration::from_secs(10);
/// 做的時候檔案又變了就重做，最多做這麼多次。
const ATTEMPTS: usize = 3;

/// 輪到自己了，丟掉時讓給別人。擁有權屬於拿到的執行緒，所以不能交給別的執行緒。
pub struct Held(Handle, PhantomData<*const ()>);

impl Held {
    /// groups 是 groups.json 的位置，資料夾不同就互不相干。時間到了還輪不到時是逾時的錯誤。
    pub fn wait(groups: &Path, timeout: Duration) -> io::Result<Self> {
        let folder = groups.parent().unwrap_or(Path::new(""));
        let name = InstanceNames::new(&instance::user_id()?, folder, "TaskbarPop.Rebuild").mutex;
        let mutex = Handle(unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.map_err(to_io)?);
        match unsafe { WaitForSingleObject(mutex.0, timeout.as_millis() as u32) } {
            // 上一個做到一半就結束了；接著會整個重做，所以沒有關係。
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(mutex, PhantomData)),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            other => Err(io::Error::from_raw_os_error(other.0 as i32)),
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(self.0.0) };
    }
}

/// 輪到自己之後才讀 groups.json 並交給 work；做完時檔案已經變了就重讀重做。回傳最後一次的結果。
pub fn run<T>(groups: &Path, mut work: impl FnMut(&Config) -> io::Result<T>) -> io::Result<T> {
    let _held = Held::wait(groups, TIMEOUT)?;
    let read = || safe_file::retry_while_busy(|| safe_file::read_or_none(groups)).ok();
    let mut attempt = 1;
    loop {
        let before = read();
        let result = work(&config::load(groups));
        if attempt == ATTEMPTS || read() == before {
            return result;
        }
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::shortcuts::{self, EXE_NAME, Keep};
    use taskbarpop_core::testing::TempFolder;

    fn groups(ids: &[&str]) -> String {
        let group = |id: &&str| format!(r#"{{"id":"{id}","name":"{id}","items":[{{"path":"D:\\x\\{id}.exe"}}]}}"#);
        format!(r#"{{"groups":[{}]}}"#, ids.iter().map(group).collect::<Vec<_>>().join(","))
    }

    fn ids(config: &Config) -> Vec<String> {
        config.groups.iter().map(|group| group.id.clone()).collect()
    }

    #[test]
    fn only_one_at_a_time_for_each_folder() {
        let (temp, other) = (TempFolder::new(), TempFolder::new());
        let held = Held::wait(&temp.file("groups.json"), Duration::ZERO).unwrap();
        let wait = |folder: &TempFolder| {
            let file = folder.file("groups.json");
            std::thread::spawn(move || Held::wait(&file, Duration::from_millis(50)).map(drop).map_err(|e| e.raw_os_error())).join().unwrap()
        };
        assert_eq!(wait(&temp), Err(Some(WAIT_TIMEOUT.0 as i32)));
        assert_eq!(wait(&other), Ok(()));
        drop(held);
        assert_eq!(wait(&temp), Ok(()));
    }

    #[test]
    fn work_is_done_again_while_the_file_keeps_changing_but_only_three_times() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        for (changes, expected) in [(0, vec!["a0"]), (1, vec!["a0", "a1"]), (2, vec!["a0", "a1", "a2"]), (9, vec!["a0", "a1", "a2"])] {
            std::fs::write(&file, groups(&["a0"])).unwrap();
            let mut seen = Vec::new();
            let result = run(&file, |config| {
                seen.extend(ids(config));
                if seen.len() <= changes {
                    std::fs::write(&file, groups(&[&format!("a{}", seen.len())])).unwrap();
                }
                Ok(seen.len())
            });
            assert_eq!((result.unwrap(), seen), (expected.len(), expected.iter().map(|id| id.to_string()).collect()), "{changes}");
        }
    }

    #[test]
    fn file_is_read_only_after_the_wait() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        std::fs::write(&file, groups(&["old"])).unwrap();
        let held = Held::wait(&file, Duration::ZERO).unwrap();
        let waiting = std::thread::spawn({ let file = file.clone(); move || run(&file, |config| Ok(ids(config))).unwrap() });
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&file, groups(&["new"])).unwrap();
        drop(held);
        assert_eq!(waiting.join().unwrap(), ["new"]);
    }

    #[test]
    fn group_added_elsewhere_while_rebuilding_keeps_its_shortcut() {
        in_sta(|| {
            let temp = TempFolder::new();
            let (file, folder, exe) = (temp.file("groups.json"), temp.file("shortcuts"), temp.file("app").join(EXE_NAME));
            std::fs::write(&file, groups(&["dev"])).unwrap();
            let mut attempts = 0;
            run(&file, |config| {
                attempts += 1;
                if attempts == 1 {
                    std::fs::write(&file, groups(&["dev", "new"])).unwrap();
                    std::fs::create_dir_all(&folder).unwrap();
                    shortcuts::write(&folder.join("new.lnk"), "new", &exe, Path::new("")).unwrap();
                }
                let keep = Keep { empty: &config.empty_groups, remove_old: config.errors.is_empty() };
                shortcuts::rebuild(&config.groups, keep, &exe, &folder, &temp.file("icons"))
            })
            .unwrap();
            assert_eq!(attempts, 2);
            assert_eq!(shortcuts::group_ids(&folder).unwrap(), ["dev".to_string(), "new".to_string()].into());
        });
    }
}
