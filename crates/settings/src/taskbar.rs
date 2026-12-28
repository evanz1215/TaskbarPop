//! 釘選與查詢釘選狀態的非同步版本；測試時換成假的。

use std::cell::OnceCell;
use std::io;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui_kit::{App, AppContext, Task};
use taskbarpop_shell::error_log;
use taskbarpop_shell::pin::{self, TaskbarPin};
use taskbarpop_shell::taskbar::PinState;

pub trait Taskbar {
    /// Windows 能不能由程式請求釘選。
    fn is_supported(&self) -> bool;
    /// 釘選時不會跳出確認，直接改工作列，也能取消。
    fn is_direct(&self) -> bool;
    fn is_allowed(&self) -> io::Result<bool>;
    /// 換掉這個程序的識別碼，Windows 釘選的就是它在開始功能表的捷徑。
    fn use_app_id(&self, id: &str) -> io::Result<()>;
    /// 視窗要在前景。
    fn request(&self, group: &str, cx: &App) -> io::Result<Task<io::Result<bool>>>;
    fn unpin(&self, group: &str, cx: &App) -> Task<io::Result<bool>>;
    fn state(&self, group: &str, cx: &App) -> Task<PinState>;
}

pub struct RealTaskbar {
    pin: Arc<dyn TaskbarPin>,
    supported: OnceCell<bool>,
}

impl RealTaskbar {
    pub fn new() -> Self {
        Self { pin: pin::for_this_windows().into(), supported: OnceCell::new() }
    }
}

/// 可能等上好幾分鐘，所以用自己的執行緒，不占用共用的。
fn in_thread<T: Send + 'static>(cx: &App, lost: T, work: impl FnOnce() -> T + Send + 'static) -> Task<T> {
    let (sender, receiver) = oneshot::channel();
    std::thread::spawn(move || sender.send(work()));
    cx.background_spawn(async move { receiver.await.unwrap_or(lost) })
}

impl Taskbar for RealTaskbar {
    fn is_supported(&self) -> bool {
        *self.supported.get_or_init(|| self.pin.is_supported())
    }

    fn is_direct(&self) -> bool {
        self.pin.is_direct()
    }

    fn is_allowed(&self) -> io::Result<bool> {
        self.pin.is_allowed()
    }

    fn use_app_id(&self, id: &str) -> io::Result<()> {
        self.pin.use_app_id(id)
    }

    fn request(&self, group: &str, cx: &App) -> io::Result<Task<io::Result<bool>>> {
        let waiting = self.pin.request(group)?;
        Ok(in_thread(cx, Ok(false), waiting))
    }

    fn unpin(&self, group: &str, cx: &App) -> Task<io::Result<bool>> {
        in_thread(cx, Ok(false), self.pin.unpin(group))
    }

    fn state(&self, group: &str, cx: &App) -> Task<PinState> {
        let (pin, group) = (self.pin.clone(), group.to_string());
        in_thread(cx, PinState::Unknown, move || pin.state(&group))
    }
}

/// 結果；失敗時寫進記錄檔並當成沒有成功。
pub fn or_log(result: io::Result<bool>) -> bool {
    result.unwrap_or_else(|error| {
        error_log::write(error);
        false
    })
}
