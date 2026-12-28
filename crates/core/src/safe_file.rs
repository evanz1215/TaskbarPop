//! 讀寫使用者的設定檔。失敗時原本的檔案不變。

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::texts::Texts;
use crate::win;

const RETRY_LIMIT: Duration = Duration::from_secs(1);
const RETRY_INTERVAL: Duration = Duration::from_millis(25);

/// 給使用者看的失敗原因：常見的換成目前的語言，其他用 Windows 的訊息。
pub fn reason(error: &io::Error) -> String {
    if is_in_use(error) {
        Texts::current().file_in_use()
    } else if matches!(error.raw_os_error(), Some(39 | 112)) {
        Texts::current().disk_full()
    } else {
        system_reason(error)
    }
}

/// Windows 自己的說明，不含錯誤碼。
pub fn system_reason(error: &io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(end) => text[..end].trim_end().to_string(),
        None => text,
    }
}

// 拒絕存取、共用違規、鎖定違規、檔案被對應到記憶體。
// 別的程式開著檔案時，取代它得到的是拒絕存取，和沒有權限分不出來。
fn is_in_use(error: &io::Error) -> bool {
    error.kind() == ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(5 | 32 | 33 | 1224))
}

/// 檔案不存在時回 None。標準函式庫開檔時本來就允許別人同時寫入。
pub fn read_or_none(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

/// 做一次讀寫；檔案正被別的程式使用時稍後整個重做，超過約 1 秒才回最後一次的錯誤。其他錯誤立刻回傳。
/// attempt 每次都要重讀檔案再決定寫什麼，才不會蓋掉等待期間別人寫的內容。
pub fn retry_while_busy<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // 從第一次失敗開始算，電腦再忙也至少會再試一次。
    let mut since: Option<Instant> = None;
    loop {
        match attempt() {
            Err(error) if is_in_use(&error) && since.is_none_or(|at| at.elapsed() < RETRY_LIMIT) => {
                since.get_or_insert_with(Instant::now);
                std::thread::sleep(RETRY_INTERVAL);
            }
            result => return result,
        }
    }
}

// 同一個執行緒再試時用同一個檔名：上次的暫存檔刪不掉時，這次會蓋掉它，不會越留越多。
fn temp_for(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}-{}.tmp", std::process::id(), win::thread_id()));
    name.into()
}

/// 先寫同資料夾的暫存檔再取代，寫到一半失敗也不會留下半個檔案。只試一次。
pub fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    write_with(path, content, true)
}

/// 和 write 相同，但是檔案已經存在時算失敗。
pub fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    write_with(path, content, false)
}

fn write_with(path: &Path, content: &[u8], overwrite: bool) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temp = temp_for(path);
    let result = std::fs::write(&temp, content).and_then(|_| {
        if !overwrite && path.exists() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        std::fs::rename(&temp, path)
    });
    if result.is_err() {
        // 刪不掉也要讓呼叫端看到原本的錯誤。
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;
    use std::os::windows::fs::OpenOptionsExt;

    fn files(folder: &TempFolder) -> Vec<String> {
        std::fs::read_dir(folder.path()).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect()
    }

    #[test]
    fn missing_file_is_none_and_write_creates_folders() {
        let temp = TempFolder::new();
        let path = temp.file("a/b/c.json");
        assert_eq!(read_or_none(&path).unwrap(), None);
        write(&path, b"1").unwrap();
        write(&path, b"2").unwrap();
        assert_eq!(read_or_none(&path).unwrap().unwrap(), b"2");
        assert!(write_new(&path, b"3").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"2");
    }

    #[test]
    fn locked_file_stays_as_it_was_and_leaves_no_temp_file() {
        let temp = TempFolder::new();
        let path = temp.file("x.json");
        std::fs::write(&path, b"old").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let error = write(&path, b"new").unwrap_err();
        assert!(is_in_use(&error));
        drop(lock);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(files(&temp), ["x.json"]);
    }

    #[test]
    fn retries_only_while_the_file_is_busy() {
        let mut tries = 0;
        let result = retry_while_busy(|| {
            tries += 1;
            if tries < 3 { Err(io::Error::from_raw_os_error(32)) } else { Ok(tries) }
        });
        assert_eq!(result.unwrap(), 3);

        let mut tries = 0;
        let error = retry_while_busy(|| -> io::Result<()> {
            tries += 1;
            Err(io::Error::from_raw_os_error(112))
        });
        assert_eq!((tries, error.unwrap_err().raw_os_error()), (1, Some(112)));
    }

    #[test]
    fn common_windows_errors_are_explained() {
        let texts = Texts::current();
        for (code, expected) in [(5, texts.file_in_use()), (32, texts.file_in_use()), (33, texts.file_in_use()), (1224, texts.file_in_use())]
            .into_iter()
            .chain([(39, texts.disk_full()), (112, texts.disk_full())])
        {
            assert_eq!(reason(&io::Error::from_raw_os_error(code)), expected, "{code}");
        }
        let other = reason(&io::Error::from_raw_os_error(3));
        assert!(!other.is_empty() && !other.contains("os error") && other != texts.file_in_use());
    }

    #[test]
    fn read_only_file_is_not_replaced() {
        let temp = TempFolder::new();
        let path = temp.file("x.json");
        std::fs::write(&path, b"old").unwrap();
        let set = |on| {
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_readonly(on);
            std::fs::set_permissions(&path, permissions).unwrap();
        };
        set(true);
        let result = write(&path, b"new");
        set(false);
        assert_eq!(result.map_err(|error| is_in_use(&error)), Err(true));
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(files(&temp), ["x.json"]);
    }
}
