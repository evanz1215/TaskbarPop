//! 重建群組捷徑時的互斥：常駐程式、設定視窗與安裝程式一次只有一個在做，而且都照檔案現在的內容做。
//! 用舊的群組清單重建會刪掉別人剛建好的捷徑。
//!
//! 存檔之後、重建之前先留下記號（shortcuts.pending），整批做好才刪掉。
//! 沒做完就結束或失敗時記號還在，下次打開設定視窗或啟動常駐程式時再做一次。

use std::io::{self, Read};
use std::marker::PhantomData;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use taskbarpop_core::config::{self, Config};
use taskbarpop_core::request::InstanceNames;
use taskbarpop_core::safe_file::{self, Patience};
use taskbarpop_core::paths;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows_core::HSTRING;

use crate::com::to_io;
use crate::handle::Handle;
use crate::instance;

const TIMEOUT: Duration = Duration::from_secs(10);
/// 做的時候檔案又變了就重做，最多做這麼多次。
const ATTEMPTS: usize = 3;
/// 檔案被別的程式占用時，整次 run 合計最多等這麼久。
const BUSY_LIMIT: Duration = Duration::from_secs(3);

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

/// 有沒有還沒做完的重建。
pub fn is_pending(groups: &Path) -> bool {
    paths::pending_file(groups).exists()
}

/// 留下記號：群組已經存好，捷徑還沒重建。存檔成功之後、排入重建之前呼叫。回傳記號的內容，每次都不同。
pub fn mark(groups: &Path) -> io::Result<String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let text = format!("{}-{}-{}", std::process::id(), instance::now(), NEXT.fetch_add(1, Ordering::Relaxed));
    let file = paths::pending_file(groups);
    safe_file::retry_while_busy(|| safe_file::write_replaceable(&file, text.as_bytes()))?;
    Ok(text)
}

/// 記號的內容還是 seen 才刪掉。看的時候別人不能換掉它，所以不會刪到剛寫的。
fn clear(pending: &Path, seen: &[u8]) -> io::Result<()> {
    let mut file = std::fs::OpenOptions::new().access_mode(GENERIC_READ.0 | DELETE.0).share_mode(0).open(pending)?;
    let mut now = Vec::new();
    file.read_to_end(&mut now)?;
    if now == seen {
        let delete = FILE_DISPOSITION_INFO { DeleteFile: 1 };
        let size = size_of_val(&delete) as u32;
        unsafe { SetFileInformationByHandle(HANDLE(file.as_raw_handle()), FileDispositionInfo, (&raw const delete).cast(), size) }
            .map_err(to_io)?;
    }
    Ok(())
}

/// 這一次重建要用的東西。
pub struct Turn<'a> {
    pub config: &'a Config,
    /// 整次 run 合用的等待時間。
    pub patience: &'a Patience,
    /// 開始時看到的記號；沒有或讀不到時是 None。
    pub mark: Option<&'a [u8]>,
}

/// 輪到自己之後才讀 groups.json 並交給 work；做完時檔案已經變了就重讀重做。回傳最後一次的結果。
/// 設定檔沒有錯、work 成功，而且記號還是開始時的那一個，才刪掉記號。
pub fn run<T>(groups: &Path, mut work: impl FnMut(&Turn) -> io::Result<T>) -> io::Result<T> {
    let _held = Held::wait(groups, TIMEOUT)?;
    let (patience, pending) = (Patience::new(BUSY_LIMIT), paths::pending_file(groups));
    let read = || patience.retry_while_busy(|| safe_file::read_or_none(groups)).ok();
    let mut attempt = 1;
    loop {
        // 先讀記號再讀群組：之後才存的檔會換掉記號，那一次就不會被當成做完了。
        let mark = safe_file::read_or_none(&pending).ok().flatten();
        let before = read();
        let config = config::load(groups);
        let result = work(&Turn { config: &config, patience: &patience, mark: mark.as_deref() });
        let is_latest = read() == before;
        if is_latest
            && result.is_ok()
            && config.errors.is_empty()
            && let Some(mark) = &mark
        {
            // 刪不掉時只是下次啟動會多做一次。
            let _ = patience.retry_while_busy(|| clear(&pending, mark));
        }
        if is_latest || attempt == ATTEMPTS {
            return result;
        }
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::shortcuts::{self, EXE_NAME, Places};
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
            let result = run(&file, |turn| {
                seen.extend(ids(turn.config));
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
        let waiting = std::thread::spawn({ let file = file.clone(); move || run(&file, |turn| Ok(ids(turn.config))).unwrap() });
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
            let places = Places { exe: exe.clone(), shortcuts: folder.clone(), icons: temp.file("icons"), start_menu: None };
            run(&file, |turn| {
                attempts += 1;
                if attempts == 1 {
                    std::fs::write(&file, groups(&["dev", "new"])).unwrap();
                    std::fs::create_dir_all(&folder).unwrap();
                    shortcuts::write(&folder.join("new.lnk"), "new", &exe, Path::new("")).unwrap();
                }
                shortcuts::rebuild_groups(turn.config, &places, turn.patience, |_, _| Vec::new())
            })
            .unwrap();
            assert_eq!(attempts, 2);
            assert_eq!(shortcuts::group_ids(&folder).unwrap(), ["dev".to_string(), "new".to_string()].into());
        });
    }

    #[test]
    fn mark_goes_away_only_when_everything_was_done_and_it_is_still_the_same() {
        let temp = TempFolder::new();
        let (file, pending) = (temp.file("groups.json"), temp.file("shortcuts.pending"));
        let left = || std::fs::read_to_string(&pending).ok();
        let good = groups(&["dev"]);
        let broken = good.replace("dev", "DEV");
        for (content, written_meanwhile, succeeds, expected) in [
            (&good, None, true, None),
            (&good, Some("新的"), true, Some("新的")),
            (&good, None, false, Some("舊的")),
            (&broken, None, true, Some("舊的")),
            (&"{".to_string(), None, true, Some("舊的")),
        ] {
            std::fs::write(&file, content).unwrap();
            std::fs::write(&pending, "舊的").unwrap();
            let result = run(&file, |_| {
                if let Some(text) = written_meanwhile {
                    std::fs::write(&pending, text).unwrap();
                }
                if succeeds { Ok(()) } else { Err(io::Error::other("沒做完")) }
            });
            assert_eq!((result.is_ok(), left().as_deref()), (succeeds, expected), "{content}");
        }

        // 沒有記號時不會多出來；做到一半才寫的留著。
        std::fs::write(&file, &good).unwrap();
        std::fs::remove_file(&pending).unwrap();
        run(&file, |_| Ok(())).unwrap();
        assert_eq!(left(), None);
        run(&file, |_| std::fs::write(&pending, "新的")).unwrap();
        assert_eq!(left().as_deref(), Some("新的"));
    }
}
