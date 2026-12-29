//! 檔案或登錄有動靜時在 UI 執行緒上通知，包含自己寫的；內容有沒有變由收到的人判斷。

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::future::{Either, select};
use futures::StreamExt;
use gpui_kit::{App, Task};
use taskbarpop_shell::com::to_io;
use taskbarpop_shell::error_log;
use taskbarpop_shell::handle::Handle;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows_core::HSTRING;

/// 存一次檔或改一次設定會有好幾個通知，中間可能短暫沒有檔案或只寫到一半。
const SETTLE: Duration = Duration::from_millis(200);
const RETRY: Duration = Duration::from_secs(1);

/// 丟掉時停止，還沒到的通知也取消。
pub struct Watch {
    signal: UnboundedSender<Duration>,
    stop: Arc<Handle>,
    thread: Option<JoinHandle<()>>,
    _notify: Task<()>,
}

type Notify = UnboundedSender<Duration>;

/// 還在看的執行緒有幾條。
#[cfg(test)]
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 測試用它確認暫存資料夾刪掉之前都停了：還在看的資料夾被刪掉時，執行緒會把「存取被拒」寫進當時的 error.log。
#[cfg(test)]
pub fn running() -> usize {
    RUNNING.load(std::sync::atomic::Ordering::SeqCst)
}

impl Watch {
    /// 資料夾不存在就沒有東西可以看，所以會建立它。
    pub fn file(path: &Path, cx: &App, changed: impl FnMut(&mut App) + 'static) -> io::Result<Self> {
        let folder = path.parent().unwrap_or(path).to_path_buf();
        std::fs::create_dir_all(&folder)?;
        // 先開始看才回去，之後讀到的內容才不會漏掉中間的變動。
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        let changes = unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder.as_os_str()), false, filter) }.map_err(to_io)?;
        let changes = Changes(changes);
        let path = path.to_path_buf();
        Self::start(cx, changed, move |stop, notify| {
            // 整個搬進執行緒，結束時才關閉。
            let changes = changes;
            let mut last = stamp(&path);
            while signaled(stop, changes.0) {
                // 同一個資料夾裡的其他檔案（例如下載中的安裝檔）一直在變，不能跟著一直重新等。
                let now = stamp(&path);
                if now != last || now.is_none() {
                    last = now;
                    let _ = notify.unbounded_send(SETTLE);
                }
                if let Err(error) = unsafe { FindNextChangeNotification(changes.0) } {
                    return error_log::write(to_io(error));
                }
            }
        })
    }

    /// HKEY_CURRENT_USER 底下的機碼。不存在時等它出現；看不了時只記錄。
    pub fn registry(path: &str, cx: &App, changed: impl FnMut(&mut App) + 'static) -> io::Result<Self> {
        let path = path.to_string();
        let first = Registration::new(&path)?;
        Self::start(cx, changed, move |stop, notify| follow_key(&path, first, stop, notify))
    }

    fn start(cx: &App, mut changed: impl FnMut(&mut App) + 'static, look: impl FnOnce(&Handle, &Notify) + Send + 'static) -> io::Result<Self> {
        let stop = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(to_io)?));
        let (signal, mut received) = unbounded();
        let notify = cx.spawn(async move |cx| {
            let timer = cx.background_executor().clone();
            while let Some(mut delay) = received.next().await {
                // 每個新的動靜都重新等。
                while let Either::Right((next, _)) = select(timer.timer(delay), received.next()).await {
                    let Some(next) = next else { return };
                    delay = next;
                }
                cx.update(|cx| changed(cx));
            }
        });
        #[cfg(test)]
        RUNNING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let thread = std::thread::spawn({
            let (stop, signal) = (stop.clone(), signal.clone());
            move || {
                look(&stop, &signal);
                #[cfg(test)]
                RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        Ok(Self { signal, stop, thread: Some(thread), _notify: notify })
    }

    /// 暫時讀不到，等一下再通知一次。
    pub fn try_again_later(&self) {
        let _ = self.signal.unbounded_send(RETRY);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn follow_key(path: &str, first: Registration, stop: &Handle, notify: &Notify) {
    let mut current = first;
    while signaled(stop, current.event.0) {
        let existed = current.is_target;
        // Windows 每登記一次只通知一次。先重新登記再通知，中間的變動才不會漏掉。
        current = match Registration::new(path) {
            Ok(next) => next,
            Err(error) => {
                let _ = notify.unbounded_send(SETTLE);
                return error_log::write(error);
            }
        };
        // 還在等機碼出現時，上層的其他變動和它無關。
        if existed || current.is_target {
            let _ = notify.unbounded_send(SETTLE);
        }
    }
}

/// 檔案換過內容就會不同；檔案不在或暫時讀不到時是 None。
fn stamp(path: &Path) -> Option<(SystemTime, SystemTime, u64)> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.modified().ok()?, file.created().ok()?, file.len()))
}

/// 有動靜時是 true，要停止時是 false。
fn signaled(stop: &Handle, changed: HANDLE) -> bool {
    unsafe { WaitForMultipleObjects(&[stop.0, changed], false, INFINITE) == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) }
}

struct Changes(HANDLE);

unsafe impl Send for Changes {}

impl Drop for Changes {
    fn drop(&mut self) {
        let _ = unsafe { FindCloseChangeNotification(self.0) };
    }
}

struct Key(HKEY);

impl Key {
    fn open(path: &str) -> io::Result<Option<Self>> {
        let mut key = HKEY::default();
        match unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut key) } {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            error => Err(io::Error::from_raw_os_error(error.0 as i32)),
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// 一次登記，最多通知一次。
struct Registration {
    _key: Key,
    event: Handle,
    /// false 時看的是上層，在等機碼出現。
    is_target: bool,
}

unsafe impl Send for Registration {}

impl Registration {
    /// 每次都從頭找，機碼被刪掉或重建後才會看到對的那一個。
    fn new(target: &str) -> io::Result<Self> {
        loop {
            let (mut path, mut missing) = (target, None);
            let key = loop {
                // 空字串是 HKEY_CURRENT_USER 本身，一定打得開。
                if let Some(key) = Key::open(path)? {
                    break key;
                }
                missing = Some(path);
                path = path.rfind('\\').map_or("", |at| &path[..at]);
            };
            let event = Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(to_io)?);
            // 登記的執行緒不一定是等的那一條。
            let mut filter = REG_NOTIFY_THREAD_AGNOSTIC | REG_NOTIFY_CHANGE_NAME;
            if missing.is_none() {
                filter |= REG_NOTIFY_CHANGE_LAST_SET;
            }
            match unsafe { RegNotifyChangeKeyValue(key.0, false, filter, Some(event.0), true) } {
                // 登記上層之前，下一層可能剛好建立了，那就不會再收到通知。
                ERROR_SUCCESS if missing.is_none_or(|path| matches!(Key::open(path), Ok(None))) => {
                    return Ok(Self { _key: key, event, is_target: missing.is_none() });
                }
                ERROR_SUCCESS | ERROR_KEY_DELETED => {}
                error => return Err(io::Error::from_raw_os_error(error.0 as i32)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use futures::channel::mpsc::UnboundedReceiver;
    use taskbarpop_shell::registry;

    struct TestKey(String);

    impl TestKey {
        fn new() -> Self {
            Self(format!(r"Software\TaskbarPop-watch-test-{:032x}", windows_core::GUID::new().unwrap().to_u128()))
        }
        fn delete(&self) {
            assert!(self.0.starts_with(r"Software\TaskbarPop-watch-test-"));
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
        }
        fn write(&self, value: &str) {
            registry::write_text(HKEY_CURRENT_USER, &format!(r"{}\Run", self.0), "a", value).unwrap();
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            self.delete();
        }
    }

    /// 等到有通知，再等它們停下來。
    fn noticed(received: &mut UnboundedReceiver<Duration>) {
        assert!(block_on(received.next()).is_some());
        std::thread::sleep(Duration::from_millis(50));
        while received.try_recv().is_ok() {}
    }

    #[test]
    fn registry_changes_are_noticed_even_when_the_key_comes_and_goes() {
        let key = TestKey::new();
        let path = format!(r"{}\Run", key.0);
        let stop = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.unwrap()));
        let (signal, mut received) = unbounded();
        let first = Registration::new(&path).unwrap();
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || follow_key(&path, first, &stop, &signal)
        });
        assert!(Key::open(&key.0).unwrap().is_none(), "watching doesn't create the key");
        for change in [Some("出現"), Some("改了"), None, Some("又出現")] {
            match change {
                Some(value) => key.write(value),
                None => key.delete(),
            }
            noticed(&mut received);
        }
        unsafe { SetEvent(stop.0) }.unwrap();
        thread.join().unwrap();
        key.write("沒人看了");
        assert_eq!(block_on(received.next()), None);
    }
}
