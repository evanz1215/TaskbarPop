//! 同一個使用者、同一個資料夾只有一份常駐程式與一份設定視窗，靠具名互斥鎖分辨。

use std::io;

use taskbarpop_core::paths;
use taskbarpop_core::request::{InstanceNames, RESIDENT, SETTINGS, Ticks};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows_core::{HSTRING, PWSTR};

use crate::com::to_io;
use crate::handle::Handle;

pub fn resident() -> io::Result<InstanceNames> {
    Ok(InstanceNames::new(&user_id()?, &paths::home(), RESIDENT))
}

pub fn settings() -> io::Result<InstanceNames> {
    Ok(InstanceNames::new(&user_id()?, &paths::home(), SETTINGS))
}

/// 目前使用者的安全識別碼。
pub fn user_id() -> io::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(to_io)?;
        let token = Handle(token);
        // 識別碼的長度不固定，但有上限，這樣一定放得下；用 u64 才會對齊。
        let mut buffer = [0u64; 32];
        let mut size = 0;
        GetTokenInformation(token.0, TokenUser, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &mut size).map_err(to_io)?;
        sid_text((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

pub(crate) unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).map_err(to_io)?;
        let copy = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(copy)
    }
}

pub struct Mutex(Handle);

impl Mutex {
    /// 那一份用系統管理員身分執行時會是 PermissionDenied。
    pub fn open(name: &str) -> io::Result<Self> {
        unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.map(|h| Self(Handle(h))).map_err(to_io)
    }

    /// 擁有權屬於呼叫的執行緒，要由同一個執行緒放開。
    pub fn try_own(&self) -> bool {
        // 上一份沒有正常結束時是 ABANDONED，擁有權已經轉過來了。
        matches!(unsafe { WaitForSingleObject(self.0.0, 0) }, WAIT_OBJECT_0 | WAIT_ABANDONED)
    }

    pub fn release(&self) {
        let _ = unsafe { ReleaseMutex(self.0.0) };
    }
}

/// 有沒有這個互斥鎖，也就是那個程式在不在。
pub fn exists(name: &str) -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) } {
        Ok(handle) => {
            drop(Handle(handle));
            true
        }
        // 有這個互斥鎖，只是那一份是用系統管理員身分執行的。
        Err(error) => error.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// 目前的程序建立的時間，和要求裡的時間同樣的單位。
pub fn process_started() -> io::Result<Ticks> {
    let (mut created, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exited, kernel, user] = &mut other;
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, exited, kernel, user) }.map_err(to_io)?;
    Ok(ticks(created))
}

pub fn now() -> Ticks {
    ticks(unsafe { windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime() })
}

// Windows 的時間從 1601 年開始，要求裡的從西元 1 年開始。
fn ticks(time: FILETIME) -> Ticks {
    const YEAR_1601: Ticks = 504_911_232_000_000_000;
    YEAR_1601 + ((time.dwHighDateTime as i64) << 32 | time.dwLowDateTime as i64)
}

/// 等程序結束，時間到了還沒有就回 false；已經不在也算結束。
pub fn wait_for_exit(process: u32, timeout: std::time::Duration) -> bool {
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) } {
        Ok(handle) => unsafe { WaitForSingleObject(Handle(handle).0, timeout.as_millis() as u32) == WAIT_OBJECT_0 },
        Err(error) => error.code() != ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// 這個編號的程序還在，而且是這個程式：編號可能已經給了別的程式。name 是執行檔的名稱，不含副檔名。
pub fn is_program(process: u32, name: &str) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, process) else { return false };
        let process = Handle(process);
        // 別的程式還拿著它的代碼時，結束了的程序也打得開。
        if WaitForSingleObject(process.0, 0) != WAIT_TIMEOUT {
            return false;
        }
        let (mut path, mut length) = ([0; 1024], 1024);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).is_ok()
            && std::path::Path::new(&String::from_utf16_lossy(&path[..length as usize]))
                .file_stem()
                .is_some_and(|stem| stem.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_thread_owns_the_mutex() {
        let name = format!(r"Local\TaskbarPop-test-{:032x}", windows_core::GUID::new().unwrap().to_u128());
        assert!(!exists(&name));
        let mutex = Mutex::open(&name).unwrap();
        assert!(exists(&name) && mutex.try_own());
        let other = || std::thread::spawn({ let name = name.clone(); move || Mutex::open(&name).unwrap().try_own() }).join().unwrap();
        assert!(!other());
        mutex.release();
        // 那個執行緒沒有放開就結束了。
        assert!(other() && mutex.try_own());
        mutex.release();
        drop(mutex);
        assert!(!exists(&name));
    }

    #[test]
    fn user_and_times_are_known() {
        assert!(user_id().unwrap().starts_with("S-1-"));
        let (started, now) = (process_started().unwrap(), now());
        assert!(started < now && now - started < 600 * 10_000_000);
        // 2026 到 2100 年之間。
        assert!((639_000_000_000_000_000..662_000_000_000_000_000).contains(&now));
        assert!(!wait_for_exit(std::process::id(), std::time::Duration::ZERO));
        let own = std::env::current_exe().unwrap();
        assert!(is_program(std::process::id(), own.file_stem().unwrap().to_str().unwrap()));
        assert!(!is_program(std::process::id(), "TaskbarPop"));
        // 4 是 Windows 的 System，一定在執行，但是不是同一個程式。
        assert!(!is_program(4, "TaskbarPop"));
    }
}
