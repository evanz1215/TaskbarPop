//! 請 Windows 釘選一個群組，並等使用者確認。捷徑要先放進開始功能表。

use std::io;
use std::rc::Rc;
use std::time::Duration;

use futures::future::{Either, select};
use gpui_kit::{AsyncApp, Task};
use taskbarpop_shell::{error_log, shortcuts};

use crate::taskbar::{Taskbar, or_log};

/// 捷徑剛放進開始功能表時還不允許，要等 Windows 讀到它。
const ALLOW_TIMEOUT: Duration = Duration::from_secs(15);
const ALLOW_INTERVAL: Duration = Duration::from_millis(100);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// 不用等使用者確認。
const UNPIN_TIMEOUT: Duration = Duration::from_secs(10);

pub enum Answer {
    Pinned,
    /// Windows 回 false、出錯，或一直不允許而沒有發出請求。
    NotPinned,
    /// 已經發出，但是使用者太久沒有回應；裡面是還沒回來的請求。
    None(Task<io::Result<bool>>),
}

/// 沒有成功、出錯或太久沒有回應時是 false。
pub async fn unpin(taskbar: Rc<dyn Taskbar>, group: &str, cx: &mut AsyncApp) -> bool {
    let request = cx.update(|cx| taskbar.unpin(group, cx));
    match select(request, cx.background_executor().timer(UNPIN_TIMEOUT)).await {
        Either::Left((result, _)) => or_log(result),
        Either::Right(_) => {
            error_log::write("取消釘選太久沒有回應");
            false
        }
    }
}

/// 回來時，程序的識別碼已經換回設定視窗的。
/// can_ask 是群組還在，而且視窗在前景；不在時不發出請求，等待期間又可以了就繼續。
pub async fn ask(taskbar: Rc<dyn Taskbar>, group: &str, mut can_ask: impl FnMut(&mut AsyncApp) -> bool, cx: &mut AsyncApp) -> Answer {
    let result = match taskbar.use_app_id(&shortcuts::app_id_for(group)) {
        Ok(()) => wait(&taskbar, group, &mut can_ask, cx).await,
        Err(error) => Err(error),
    };
    let restored = taskbar.use_app_id(&shortcuts::settings_app_id());
    if let Err(error) = restored {
        error_log::write(error);
    }
    result.unwrap_or_else(|error| {
        error_log::write(error);
        Answer::NotPinned
    })
}

async fn wait(taskbar: &Rc<dyn Taskbar>, group: &str, can_ask: &mut impl FnMut(&mut AsyncApp) -> bool, cx: &mut AsyncApp) -> io::Result<Answer> {
    let executor = cx.background_executor().clone();
    let started = executor.now();
    while !(can_ask(cx) && taskbar.is_allowed()?) {
        if executor.now() - started >= ALLOW_TIMEOUT {
            return Ok(Answer::NotPinned);
        }
        executor.timer(ALLOW_INTERVAL).await;
    }
    let request = cx.update(|cx| taskbar.request(group, cx))?;
    Ok(match select(request, executor.timer(ANSWER_TIMEOUT)).await {
        Either::Left((pinned, _)) => if pinned? { Answer::Pinned } else { Answer::NotPinned },
        Either::Right((_, request)) => Answer::None(request),
    })
}
