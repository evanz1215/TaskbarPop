//! 決定現在能不能連線、能不能安裝的條件。每次都重新問，而且會在背景執行緒呼叫。

use std::time::Duration;

use taskbarpop_core::paths;
use taskbarpop_core::settings::{self, AutoUpdate};
use taskbarpop_shell::com::Sta;
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::*;

pub type Ask<T> = Box<dyn Fn() -> T + Send + Sync>;

pub struct Conditions {
    pub is_automatic: Ask<bool>,
    pub is_metered: Ask<bool>,
    pub idle_time: Ask<Duration>,
    pub is_full_screen: Ask<bool>,
    pub is_group_open: Ask<bool>,
    pub is_settings_open: Ask<bool>,
}

impl Conditions {
    pub fn for_current_user(is_group_open: Ask<bool>, is_settings_open: Ask<bool>) -> Self {
        Self {
            // 暫時讀不到時當成關閉，不能在不確定時自己連線。
            is_automatic: Box::new(|| settings::try_load(&paths::settings_file()).is_some_and(|s| s.auto_update == AutoUpdate::On)),
            is_metered: Box::new(is_metered),
            idle_time: Box::new(idle_time),
            is_full_screen: Box::new(is_full_screen),
            is_group_open,
            is_settings_open,
        }
    }
}

/// 多久沒有動鍵盤與滑鼠；問不到時當成正在使用。
fn idle_time() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return Duration::ZERO;
    }
    // 兩個都是約 49.7 天就從 0 開始的 32 位元毫秒數，相減時不管溢位才會對。
    Duration::from_millis(unsafe { GetTickCount() }.wrapping_sub(last.dwTime) as u64)
}

// 問不到時當成有，寧可晚一點再裝。
fn is_full_screen() -> bool {
    unsafe { SHQueryUserNotificationState() }.map_or(true, fills_screen)
}

/// 有程式占滿螢幕、全螢幕的 Direct3D 程式、簡報模式。鎖定畫面不算。
fn fills_screen(state: QUERY_USER_NOTIFICATION_STATE) -> bool {
    matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

/// 服務沒有執行時問不到，當成一般的網路，否則永遠不會更新。
fn is_metered() -> bool {
    let _sta = Sta::enter();
    let cost = || unsafe {
        let manager: INetworkCostManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let mut cost = 0;
        manager.GetCost(&mut cost, std::ptr::null())?;
        windows_core::Result::Ok(cost)
    };
    cost().is_ok_and(is_limited)
}

/// 有固定用量、照用量計費、超過用量或漫遊。
fn is_limited(cost: u32) -> bool {
    let limits = [NLM_CONNECTION_COST_FIXED, NLM_CONNECTION_COST_VARIABLE, NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING];
    limits.iter().any(|limit| cost & limit.0 as u32 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metered_and_full_screen_follow_windows() {
        for (cost, limited) in [(0, false), (1, false), (2, true), (4, true), (0x10001, true), (0x40001, true), (0x80001, false)] {
            assert_eq!(is_limited(cost), limited, "{cost:x}");
        }
        let busy: Vec<i32> = (1..=7).filter(|&state| fills_screen(QUERY_USER_NOTIFICATION_STATE(state))).collect();
        assert_eq!(busy, [2, 3, 4]);
        // 問得到就好，答案看當時的情況。
        let _ = (is_metered(), is_full_screen(), idle_time());
    }
}
