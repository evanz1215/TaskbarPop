use std::sync::{Mutex, MutexGuard};

use taskbarpop_core::paths;
use taskbarpop_core::testing::TempFolder;

static LOCK: Mutex<()> = Mutex::new(());

/// 測試期間使用者資料夾換成暫存的；會用到它的測試一次只跑一個。
pub struct TestHome(pub TempFolder, #[allow(dead_code)] MutexGuard<'static, ()>);

impl TestHome {
    pub fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let folder = TempFolder::new();
        // 其他執行緒的測試不讀這個變數，標準函式庫自己的讀寫也有鎖。
        unsafe { std::env::set_var(paths::HOME_VARIABLE, folder.path()) };
        Self(folder, guard)
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        unsafe { std::env::remove_var(paths::HOME_VARIABLE) };
    }
}

/// 不能改環境變數的測試也要排隊。
pub fn without_home() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}
