//! 請 Windows 把群組釘選到工作列。

use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SetCurrentProcessExplicitAppUserModelID};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, interface};

use crate::com::{in_sta, to_io};
use crate::taskbar::{self, PinState};
use crate::{error_log, folders, registry, shortcuts};

/// 等結果的部分，可以在背景執行緒做。使用者按「是」或已經釘選時是 true。
pub type Waiting = Box<dyn FnOnce() -> io::Result<bool> + Send>;

/// 測試時換成假的，不會真的跳出確認。
pub trait TaskbarPin: Send + Sync {
    /// 這個版本的 Windows 能不能由桌面程式請求釘選。
    fn is_supported(&self) -> bool;

    /// 現在請求會不會跳出確認。開始功能表剛放好捷徑時，要過一下才會是 true。
    fn is_allowed(&self) -> io::Result<bool>;

    /// 換掉這個程序的識別碼，釘選的就是這個識別碼在開始功能表的捷徑。
    fn use_app_id(&self, id: &str) -> io::Result<()>;

    /// 要在 UI 執行緒呼叫，而且視窗要在前景。
    fn request(&self, group: &str) -> io::Result<Waiting>;

    /// 直接改工作列，不會請使用者確認，也能取消釘選。只有 Windows 10 的做法是這樣。
    fn is_direct(&self) -> bool {
        false
    }

    /// 取消釘選；本來就沒有釘選時也是 true。is_direct 是 false 時不能呼叫。
    fn unpin(&self, _group: &str) -> Waiting {
        Box::new(|| Ok(false))
    }

    fn state(&self, group: &str) -> PinState;
}

pub fn for_this_windows() -> Box<dyn TaskbarPin> {
    if is_windows_10(windows_build()) {
        Box::new(Windows10 { start_menu: folders::start_menu(), pinned: folders::pinned() })
    } else {
        Box::new(Windows11)
    }
}

/// Windows 11 有正式的方法。
fn is_windows_10(build: u32) -> bool {
    build < 22000
}

fn windows_build() -> u32 {
    let path = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = registry::read_text(HKEY_LOCAL_MACHINE, path, "CurrentBuildNumber").ok().flatten();
    text.and_then(|build| build.parse().ok()).unwrap_or(u32::MAX)
}

pub struct Windows11;

// 有些版本的 Windows 要微軟核發的權杖才能用。判斷方式與值的名稱照微軟的文件：
// https://learn.microsoft.com/windows/apps/develop/windows-integration/pin-to-taskbar
const TOKEN_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\LimitedAccessFeatures\com.microsoft.windows.taskbar.pin";
const TOKEN_VALUE: &str = "4096B239A7295B635C090E647E867B5707DA6AB6CB78340B01FE4E0C8F4953D4";

fn needs_token(root: HKEY, path: &str) -> bool {
    registry::read_number(root, path, TOKEN_VALUE).ok().flatten().is_some_and(|value| value != 0)
}

impl TaskbarPin for Windows11 {
    // 舊版 Windows 沒有這個類別或介面，都當成不支援。
    fn is_supported(&self) -> bool {
        !needs_token(HKEY_LOCAL_MACHINE, TOKEN_KEY)
            && windows_core::factory::<TaskbarManager, ITaskbarManagerDesktopAppSupportStatics>().is_ok()
            && TaskbarManager::GetDefault().and_then(|manager| manager.IsSupported()).unwrap_or(false)
    }

    // 每次重新取得，識別碼換掉之後才一定是照新的判斷。
    fn is_allowed(&self) -> io::Result<bool> {
        TaskbarManager::GetDefault().and_then(|manager| manager.IsPinningAllowed()).map_err(to_io)
    }

    fn use_app_id(&self, id: &str) -> io::Result<()> {
        unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) }.map_err(to_io)
    }

    fn request(&self, _group: &str) -> io::Result<Waiting> {
        let operation = TaskbarManager::GetDefault().and_then(|manager| manager.RequestPinCurrentAppAsync()).map_err(to_io)?;
        Ok(Box::new(move || operation.join().map_err(to_io)))
    }

    fn state(&self, group: &str) -> PinState {
        taskbar::pin_state(group)
    }
}

/// Windows 10 沒有讓桌面程式請求釘選的公開方法，改用檔案總管自己的元件，不會跳出確認。
/// 介面的宣告照 Chromium 的 chrome/installer/util/taskbar_util.cc。不是正式的 API，失敗時使用者還是可以自己從捷徑釘選。
pub struct Windows10 {
    /// 放群組捷徑的開始功能表資料夾；None 時不能釘選。
    pub start_menu: Option<PathBuf>,
    /// Windows 放已釘選捷徑的資料夾。
    pub pinned: PathBuf,
}

const TASKBAND_PIN: GUID = GUID::from_u128(0x90AA3A4E_1CBA_4233_B8BB_535773D48449);
const EXPLORER_CALLER: i32 = 4;
const CHECK_INTERVAL: Duration = Duration::from_millis(200);

// 只用到最後一個，前面的方法只是占位置，不能呼叫，順序也不能改。
#[interface("0DD79AE2-D156-45D4-9EEB-3B549769E940")]
unsafe trait IPinnedList3: IUnknown {
    unsafe fn enum_objects(&self) -> HRESULT;
    unsafe fn get_pinnable_info(&self) -> HRESULT;
    unsafe fn is_pinnable(&self) -> HRESULT;
    unsafe fn resolve(&self) -> HRESULT;
    unsafe fn legacy_modify(&self) -> HRESULT;
    unsafe fn get_change_count(&self) -> HRESULT;
    unsafe fn is_pinned(&self) -> HRESULT;
    unsafe fn get_pinned_item(&self) -> HRESULT;
    unsafe fn get_app_id_for_pinned_item(&self) -> HRESULT;
    unsafe fn item_change_notify(&self) -> HRESULT;
    unsafe fn update_for_removed_items(&self) -> HRESULT;
    unsafe fn pin_shell_link(&self) -> HRESULT;
    unsafe fn get_pinned_item_for_app_id(&self) -> HRESULT;
    unsafe fn modify(&self, unpin: *const c_void, pin: *const c_void, caller: i32) -> HRESULT;
}

fn pinned_list() -> io::Result<IPinnedList3> {
    unsafe { CoCreateInstance(&TASKBAND_PIN, None, CLSCTX_INPROC_SERVER) }.map_err(to_io)
}

fn modify(shortcut: &Path, pin: bool) -> io::Result<()> {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(shortcut.as_os_str()));
        if item.is_null() {
            return Err(io::Error::new(io::ErrorKind::NotFound, shortcut.display().to_string()));
        }
        let (add, remove) = if pin { (item.cast_const().cast(), std::ptr::null()) } else { (std::ptr::null(), item.cast_const().cast()) };
        let result = pinned_list().and_then(|list| list.modify(remove, add, EXPLORER_CALLER).ok().map_err(to_io));
        ILFree(Some(item));
        result
    }
}

impl TaskbarPin for Windows10 {
    fn is_supported(&self) -> bool {
        in_sta(|| pinned_list().map(drop)).inspect_err(|error| error_log::write(error)).is_ok()
    }

    fn is_allowed(&self) -> io::Result<bool> {
        Ok(true)
    }

    // 釘選的是捷徑，和程序的識別碼無關。
    fn use_app_id(&self, _id: &str) -> io::Result<()> {
        Ok(())
    }

    fn is_direct(&self) -> bool {
        true
    }

    fn request(&self, group: &str) -> io::Result<Waiting> {
        let (group, pinned, start_menu) = (group.to_string(), self.pinned.clone(), self.start_menu.clone());
        Ok(Box::new(move || {
            in_sta(|| {
                if shortcuts::find(&pinned, &group)?.is_some() {
                    return Ok(true);
                }
                let shortcut = start_menu.map(|folder| shortcuts::find(&folder, &group)).transpose()?.flatten();
                shortcut.map(|path| modify(&path, true)).transpose().map(|done| done.is_some())
            })
        }))
    }

    fn unpin(&self, group: &str) -> Waiting {
        let (group, pinned) = (group.to_string(), self.pinned.clone());
        Box::new(move || {
            in_sta(|| {
                let mut found = shortcuts::find(&pinned, &group)?;
                if found.is_none() {
                    // 檔案總管正在改檔案時可能讀不到，看起來像沒有釘選，所以隔一下再看一次。
                    std::thread::sleep(CHECK_INTERVAL);
                    found = shortcuts::find(&pinned, &group)?;
                }
                let Some(shortcut) = found else { return Ok(true) };
                modify(&shortcut, false)?;
                // 真的從資料夾消失才算成功。
                for _ in 0..15 {
                    if !shortcut.exists() {
                        return Ok(true);
                    }
                    std::thread::sleep(CHECK_INTERVAL);
                }
                Ok(false)
            })
        })
    }

    /// Windows 10 會為每個釘選的項目留一份捷徑，取消時刪掉，所以直接看資料夾。
    fn state(&self, group: &str) -> PinState {
        match in_sta(|| shortcuts::find(&self.pinned, group)) {
            Ok(Some(_)) => PinState::Pinned,
            Ok(None) => PinState::NotPinned,
            // 讀到一半時檔案總管可能正在改。
            Err(_) => PinState::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::TestKey;
    use taskbarpop_core::testing::TempFolder;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD};

    #[test]
    fn real_taskbar_can_be_asked_from_a_desktop_program() {
        // GitHub 的電腦是 Windows Server，沒有這個功能。
        if is_windows_10(windows_build()) || crate::testing::is_windows_server() {
            return;
        }
        assert!(Windows11.is_supported());
        // 測試程式沒有開始功能表的捷徑，也沒有釘選。
        assert!(!Windows11.is_allowed().unwrap());
        assert!(!TaskbarManager::GetDefault().unwrap().IsCurrentAppPinnedAsync().unwrap().join().unwrap());
    }

    #[test]
    fn token_is_needed_only_when_windows_says_so() {
        let key = TestKey::new();
        assert!(!needs_token(HKEY_CURRENT_USER, &key.0));
        for (value, needed) in [(0u32, false), (1, true)] {
            registry::write(HKEY_CURRENT_USER, &key.0, TOKEN_VALUE, REG_DWORD, &value.to_le_bytes()).unwrap();
            assert_eq!(needs_token(HKEY_CURRENT_USER, &key.0), needed);
        }
    }

    #[test]
    fn only_windows_10_uses_its_own_way() {
        assert!(is_windows_10(19045) && !is_windows_10(22000) && !is_windows_10(26300));
    }

    #[test]
    fn windows_10_follows_the_folder_of_pinned_shortcuts() {
        let temp = TempFolder::new();
        let pin = Windows10 { start_menu: Some(temp.file("start")), pinned: temp.file("pinned") };
        assert_eq!(pin.state("dev"), PinState::NotPinned);
        std::fs::create_dir(&pin.pinned).unwrap();
        // 檔案總管可能換掉檔名，所以看內容。
        let link = pin.pinned.join("別的名稱.lnk");
        in_sta(|| shortcuts::write(&link, "dev", Path::new(r"D:\x\TaskbarPop.exe"), Path::new("")).unwrap());
        assert_eq!((pin.state("dev"), pin.state("chat")), (PinState::Pinned, PinState::NotPinned));
        // 已經釘選、沒有捷徑或本來就沒有釘選，都不會動到工作列。
        assert!(pin.request("dev").unwrap()().unwrap());
        assert!(!pin.request("chat").unwrap()().unwrap());
        assert!(pin.unpin("chat")().unwrap());
        assert!(link.exists());
    }
}
