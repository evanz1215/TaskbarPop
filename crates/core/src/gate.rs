//! 展開中按同一個工作列圖示時，視窗會先失焦收合，之後才收到開啟要求；這裡判斷那個要求其實是要收合。

use std::time::Duration;

const WINDOW: Duration = Duration::from_millis(1000);

/// now 是單調遞增的時間。
#[derive(Default)]
pub struct ToggleGate {
    closed: Option<(String, Duration)>,
}

impl ToggleGate {
    pub fn closed_by_deactivation(&mut self, group: &str, cursor_over_own_button: bool, now: Duration) {
        self.closed = cursor_over_own_button.then(|| (group.to_string(), now));
    }

    pub fn should_open(&mut self, group: &str, now: Duration) -> bool {
        match self.closed.take() {
            Some((closed, at)) => closed != group || now.saturating_sub(at) > WINDOW,
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn closed(over_button: bool) -> ToggleGate {
        let mut gate = ToggleGate::default();
        gate.closed_by_deactivation("dev", over_button, ms(5000));
        gate
    }

    #[test]
    fn clicking_the_same_icon_closes_once_then_opens_again() {
        let mut gate = closed(true);
        assert!(!gate.should_open("dev", ms(5100)));
        assert!(gate.should_open("dev", ms(5200)));
    }

    #[test]
    fn only_requests_within_one_second_count_as_closing() {
        assert!(!closed(true).should_open("dev", ms(6000)));
        assert!(closed(true).should_open("dev", ms(6001)));
    }

    #[test]
    fn opens_when_nothing_was_closed_or_the_cursor_was_elsewhere() {
        assert!(ToggleGate::default().should_open("dev", ms(0)));
        assert!(closed(false).should_open("dev", ms(5001)));
    }

    #[test]
    fn opening_another_group_forgets_the_closed_one() {
        let mut gate = closed(true);
        assert!(gate.should_open("chat", ms(5100)));
        assert!(gate.should_open("dev", ms(5200)));
    }
}
