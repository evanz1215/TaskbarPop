use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// 測試用的暫存資料夾，離開時刪掉。
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // TEMP 可能是 8.3 短路徑（例如 RUNNER~1），Windows 的拖曳資料回傳的是長路徑，先換成長路徑才比得起來。
        let parent = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let parent = parent.to_str().unwrap().replacen(r"\\?\UNC\", r"\\", 1).replacen(r"\\?\", "", 1);
        Self::numbered(Path::new(&parent), &NEXT)
    }

    fn numbered(parent: &Path, next: &AtomicU32) -> Self {
        loop {
            let path = parent.join(format!("taskbarpop-rs-{}-{}", std::process::id(), next.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                // 程序編號會重複使用，以前沒刪掉的資料夾不能沿用。
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{}：{error}", path.display()),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 占用檔案一下子，放開前可以改內容。別人這段時間讀寫都會失敗。
pub fn busy(path: &Path, change: Option<&'static str>) -> std::thread::JoinHandle<()> {
    use std::io::{Seek, Write};
    use std::os::windows::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(path).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        if let Some(text) = change {
            file.set_len(0).unwrap();
            file.rewind().unwrap();
            file.write_all(text.as_bytes()).unwrap();
        }
    })
}

#[track_caller]
pub fn near(expected: f64, actual: f64, tolerance: f64) {
    assert!((expected - actual).abs() <= tolerance, "expected {expected}, got {actual}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_left_behind_by_someone_else_is_not_reused() {
        let parent = TempFolder::new();
        let old = parent.file(&format!("taskbarpop-rs-{}-0", std::process::id()));
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("settings.json"), "舊的").unwrap();
        let folder = TempFolder::numbered(parent.path(), &AtomicU32::new(0));
        assert_eq!(folder.path(), parent.file(&format!("taskbarpop-rs-{}-1", std::process::id())));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        drop(folder);
        assert_eq!(std::fs::read_to_string(old.join("settings.json")).unwrap(), "舊的");
    }
}
