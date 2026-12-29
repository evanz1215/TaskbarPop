//! 錄製快捷鍵的規則：按下與放開一個個進來，回答要不要攔下，並說出錄到了什麼、為什麼不能用、什麼時候結束。
//! 按鍵用 Windows 的虛擬鍵碼表示，時間由呼叫的人給，所以這裡不碰 Windows。

use std::time::Duration;

use taskbarpop_core::hotkey::{Hotkey, Key};

const ESCAPE: u32 = 0x1B;

/// 一個鍵按下或放開。按住不放時會一直收到按下。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Down(u32),
    Up(u32),
}

/// 按著的輔助鍵，左右兩邊算同一個。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// 按到的組合為什麼不能用。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// 字母與數字要兩個輔助鍵。
    NeedsTwoModifiers,
    /// F1 到 F12 要搭配 Ctrl 或 Alt。
    NeedsCtrlOrAlt,
    AltF4,
    /// 只能用字母、數字與 F1 到 F12。
    UnsupportedKey,
    /// 不能用 Win 鍵。
    WinKey,
    /// 這個名稱的群組已經用了。
    UsedBy(String),
}

/// 交給畫面的結果。Cancelled、Stopped、Failed 之後不會再有別的，攔截也跟著拆掉。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// 按著的輔助鍵變了。
    Held(Modifiers),
    /// 按到不能用的組合，還在錄製。
    Refused(Refusal),
    /// 錄到了。攔截還會留到這次攔下的鍵都放開，最後會有 Stopped。
    Recorded(Hotkey),
    /// 按了 Esc，或太久沒有錄到。
    Cancelled,
    /// 錄到之後按鍵都放開了或等太久了，或是畫面要求停止。
    Stopped,
    /// 攔截裝不起來，沒有開始錄製。不是規則給的，是裝攔截的那一層給的。
    Failed,
}

/// 兩個期限；測試時換成很短的。
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// 開始之後這麼久還沒錄到就取消，鍵盤才不會一直被攔著。
    pub record: Duration,
    /// 錄到之後最多等這麼久讓按鍵放開。
    pub release: Duration,
}

impl Limits {
    pub const USUAL: Self = Self { record: Duration::from_secs(30), release: Duration::from_secs(2) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Win,
}

/// 左右兩邊算同一個；不分左右的鍵碼也認得。AltGr 是左 Ctrl 加右 Alt，照樣看成 Ctrl 與 Alt。
fn modifier(key: u32) -> Option<Modifier> {
    match key {
        0x11 | 0xA2 | 0xA3 => Some(Modifier::Ctrl),
        0x12 | 0xA4 | 0xA5 => Some(Modifier::Alt),
        0x10 | 0xA0 | 0xA1 => Some(Modifier::Shift),
        0x5B | 0x5C => Some(Modifier::Win),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// 每個按下都攔。
    Recording,
    /// 錄到了，等這次攔下的鍵放開，最晚等到這個時間。
    Releasing(Duration),
    Finished,
}

/// 一次錄製。時間都是開始錄製後過了多久。
pub struct Recorder {
    /// 別的群組已經有效使用的快捷鍵與群組的名稱。
    taken: Vec<(Hotkey, String)>,
    limits: Limits,
    state: State,
    /// 開始時已經按著、還沒放開的鍵。Windows 看過它們按下，所以放開不能攔。
    already_down: Vec<u32>,
    /// 這次攔下、還沒放開的鍵。Windows 沒看過它們按下，所以放開也要攔。
    swallowed: Vec<u32>,
    /// 上次說的輔助鍵。
    shown: Modifiers,
    reports: Vec<Report>,
}

impl Recorder {
    pub fn new(taken: Vec<(Hotkey, String)>, limits: Limits) -> Self {
        Self {
            taken,
            limits,
            state: State::Recording,
            already_down: Vec::new(),
            swallowed: Vec::new(),
            shown: Modifiers::default(),
            reports: Vec::new(),
        }
    }

    /// 開始時已經按著的鍵，例如用 Enter 開始錄製時的 Enter。要在第一個按鍵進來之前說。
    pub fn already_down(&mut self, keys: &[u32]) {
        self.already_down = keys.to_vec();
        self.report_modifiers();
    }

    /// 一個鍵按下或放開了，回答要不要攔下。
    pub fn key(&mut self, input: Input, at: Duration) -> bool {
        self.tick(at);
        match (self.state, input) {
            (State::Finished, _) => false,
            (State::Recording, Input::Down(key)) => {
                self.pressed(key, at);
                true
            }
            // 等放開的時候，這次沒攔過的鍵都放行。
            (State::Releasing(_), Input::Down(key)) => self.swallowed.contains(&key),
            (_, Input::Up(key)) => self.released(key),
        }
    }

    /// 時間到了沒：太久沒有錄到是取消，錄到之後太久沒有放開是停止。
    pub fn tick(&mut self, at: Duration) {
        match self.state {
            State::Recording if at >= self.limits.record => self.finish(Report::Cancelled),
            State::Releasing(until) if at >= until => self.finish(Report::Stopped),
            _ => {}
        }
    }

    /// 離下一個期限還有多久；已經結束時是 None。
    pub fn remaining(&self, at: Duration) -> Option<Duration> {
        match self.state {
            State::Recording => Some(self.limits.record.saturating_sub(at)),
            State::Releasing(until) => Some(until.saturating_sub(at)),
            State::Finished => None,
        }
    }

    /// 畫面要求停止：馬上結束，不等按鍵放開。
    pub fn stop(&mut self) {
        if self.state != State::Finished {
            self.finish(Report::Stopped);
        }
    }

    /// 上次問過之後的結果，照順序。
    pub fn take_reports(&mut self) -> Vec<Report> {
        std::mem::take(&mut self.reports)
    }

    fn pressed(&mut self, key: u32, at: Duration) {
        // 按住不放的重複。開始時已經按著的不算一次嘗試，這次攔下的在第一次按下時就算過了。
        if self.already_down.contains(&key) || self.swallowed.contains(&key) {
            return;
        }
        // 不管有沒有按著輔助鍵。
        if key == ESCAPE {
            return self.finish(Report::Cancelled);
        }
        self.swallowed.push(key);
        if modifier(key).is_some() {
            return self.report_modifiers();
        }
        match self.attempt(key) {
            Ok(hotkey) => {
                self.reports.push(Report::Recorded(hotkey));
                self.state = State::Releasing(at + self.limits.release);
            }
            Err(refusal) => self.reports.push(Report::Refused(refusal)),
        }
    }

    /// 放開要不要攔：只攔這次攔下的鍵。攔了 Windows 看過按下的鍵的放開，它會以為那個鍵一直按著。
    fn released(&mut self, key: u32) -> bool {
        let swallowed = self.swallowed.iter().position(|down| *down == key).map(|at| self.swallowed.remove(at)).is_some();
        // 開始時已經按著的鍵放開了，之後再按就是新的一次。
        self.already_down.retain(|down| *down != key);
        match self.state {
            State::Recording => self.report_modifiers(),
            State::Releasing(_) if swallowed && self.swallowed.is_empty() => self.finish(Report::Stopped),
            _ => {}
        }
        swallowed
    }

    /// 按著現在的輔助鍵再按這個鍵，是哪一組快捷鍵，或為什麼不能用。
    fn attempt(&self, key: u32) -> Result<Hotkey, Refusal> {
        if self.is_down(Modifier::Win) {
            return Err(Refusal::WinKey);
        }
        let Some(key) = Key::from_virtual_key(key) else { return Err(Refusal::UnsupportedKey) };
        let Modifiers { ctrl, alt, shift } = self.modifiers();
        let Some(hotkey) = Hotkey::new(ctrl, alt, shift, key) else {
            return Err(match key {
                Key::Character(_) => Refusal::NeedsTwoModifiers,
                Key::Function(4) if alt && !ctrl && !shift => Refusal::AltF4,
                Key::Function(_) => Refusal::NeedsCtrlOrAlt,
            });
        };
        match self.taken.iter().find(|(used, _)| *used == hotkey) {
            Some((_, group)) => Err(Refusal::UsedBy(group.clone())),
            None => Ok(hotkey),
        }
    }

    fn is_down(&self, wanted: Modifier) -> bool {
        self.already_down.iter().chain(&self.swallowed).any(|key| modifier(*key) == Some(wanted))
    }

    fn modifiers(&self) -> Modifiers {
        Modifiers { ctrl: self.is_down(Modifier::Ctrl), alt: self.is_down(Modifier::Alt), shift: self.is_down(Modifier::Shift) }
    }

    fn report_modifiers(&mut self) {
        let now = self.modifiers();
        if std::mem::replace(&mut self.shown, now) != now {
            self.reports.push(Report::Held(now));
        }
    }

    fn finish(&mut self, report: Report) {
        self.reports.push(report);
        self.state = State::Finished;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u32 = 0xA2;
    const RIGHT_CTRL: u32 = 0xA3;
    const ALT: u32 = 0xA4;
    const RIGHT_ALT: u32 = 0xA5;
    const SHIFT: u32 = 0xA0;
    const WIN: u32 = 0x5B;
    const ENTER: u32 = 0x0D;
    const HOME: u32 = 0x24;
    const NUMPAD_1: u32 = 0x61;
    const F1: u32 = 0x70;
    const F4: u32 = 0x73;
    const D: u32 = 'D' as u32;

    /// 開始錄製後一秒，離兩個期限都還很遠。
    const SOON: Duration = Duration::from_secs(1);

    fn milliseconds(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn hotkey(text: &str) -> Hotkey {
        Hotkey::parse(text).unwrap()
    }

    /// 「聊天」已經用了 Ctrl+Alt+2。
    fn recorder() -> Recorder {
        Recorder::new(vec![(hotkey("Ctrl+Alt+2"), "聊天".to_string())], Limits::USUAL)
    }

    /// 依序按下，回傳每一個有沒有攔下。
    fn press(recorder: &mut Recorder, keys: &[u32]) -> Vec<bool> {
        keys.iter().map(|key| recorder.key(Input::Down(*key), SOON)).collect()
    }

    fn release(recorder: &mut Recorder, keys: &[u32]) -> Vec<bool> {
        keys.iter().map(|key| recorder.key(Input::Up(*key), SOON)).collect()
    }

    fn held(ctrl: bool, alt: bool, shift: bool) -> Report {
        Report::Held(Modifiers { ctrl, alt, shift })
    }

    /// 按下這些鍵之後最後一個結果，以及每一個有沒有攔下。
    fn last_report(keys: &[u32]) -> (Option<Report>, Vec<bool>) {
        let mut recorder = recorder();
        let swallowed = press(&mut recorder, keys);
        (recorder.take_reports().pop(), swallowed)
    }

    #[test]
    fn ctrl_alt_d_is_recorded_and_every_press_is_swallowed() {
        let mut recorder = recorder();
        assert_eq!(press(&mut recorder, &[CTRL, ALT, D]), [true, true, true]);
        assert_eq!(recorder.take_reports(), [held(true, false, false), held(true, true, false), Report::Recorded(hotkey("Ctrl+Alt+D"))]);
    }

    #[test]
    fn combinations_that_cannot_be_used_are_refused_with_the_reason() {
        let refused = |reason| Some(Report::Refused(reason));
        assert_eq!(last_report(&[D]), (refused(Refusal::NeedsTwoModifiers), vec![true]));
        assert_eq!(last_report(&[CTRL, D]), (refused(Refusal::NeedsTwoModifiers), vec![true, true]));
        assert_eq!(last_report(&[SHIFT, F1]), (refused(Refusal::NeedsCtrlOrAlt), vec![true, true]));
        assert_eq!(last_report(&[F1]), (refused(Refusal::NeedsCtrlOrAlt), vec![true]));
        // F4 的按下要攔下，視窗才不會被關掉。
        assert_eq!(last_report(&[ALT, F4]), (refused(Refusal::AltF4), vec![true, true]));
        assert_eq!(last_report(&[CTRL, ALT, HOME]), (refused(Refusal::UnsupportedKey), vec![true, true, true]));
        assert_eq!(last_report(&[CTRL, ALT, NUMPAD_1]), (refused(Refusal::UnsupportedKey), vec![true, true, true]));
        assert_eq!(last_report(&[WIN, CTRL, ALT, D]), (refused(Refusal::WinKey), vec![true, true, true, true]));
        assert_eq!(last_report(&[CTRL, ALT, '2' as u32]), (refused(Refusal::UsedBy("聊天".to_string())), vec![true, true, true]));
    }

    #[test]
    fn recording_goes_on_after_a_refusal() {
        // 只按 D 被拒絕，放開後補上輔助鍵再按一次。
        let mut recorder = recorder();
        press(&mut recorder, &[D]);
        assert_eq!(recorder.take_reports(), [Report::Refused(Refusal::NeedsTwoModifiers)]);
        // 按著不放的重複不再說一次。
        assert_eq!(press(&mut recorder, &[D, D]), [true, true]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(release(&mut recorder, &[D]), [true]);
        assert_eq!(press(&mut recorder, &[CTRL, ALT, D]), [true, true, true]);
        assert_eq!(recorder.take_reports().pop(), Some(Report::Recorded(hotkey("Ctrl+Alt+D"))));

        // 別的群組用掉的那一組被拒絕；放開 2，Ctrl 與 Alt 還按著時按 3。
        let mut recorder = self::recorder();
        press(&mut recorder, &[CTRL, ALT, '2' as u32]);
        assert_eq!(recorder.take_reports().pop(), Some(Report::Refused(Refusal::UsedBy("聊天".to_string()))));
        assert_eq!(release(&mut recorder, &['2' as u32]), [true]);
        assert_eq!(press(&mut recorder, &['3' as u32]), [true]);
        assert_eq!(recorder.take_reports(), [Report::Recorded(hotkey("Ctrl+Alt+3"))]);

        // Win 放開之後就可以了。
        let mut recorder = self::recorder();
        press(&mut recorder, &[WIN, CTRL, ALT, D]);
        assert_eq!(recorder.take_reports().pop(), Some(Report::Refused(Refusal::WinKey)));
        assert_eq!(release(&mut recorder, &[D, WIN]), [true, true]);
        press(&mut recorder, &[D]);
        assert_eq!(recorder.take_reports(), [Report::Recorded(hotkey("Ctrl+Alt+D"))]);
    }

    #[test]
    fn escape_cancels_even_with_a_modifier_held() {
        assert_eq!(last_report(&[ESCAPE]), (Some(Report::Cancelled), vec![true]));

        let mut recorder = recorder();
        assert_eq!(press(&mut recorder, &[CTRL, ESCAPE]), [true, true]);
        assert_eq!(recorder.take_reports(), [held(true, false, false), Report::Cancelled]);
        // 取消之後什麼都不攔，也沒有結果。
        assert_eq!(press(&mut recorder, &[ALT, D]), [false, false]);
        assert_eq!(release(&mut recorder, &[ESCAPE, CTRL]), [false, false]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(recorder.remaining(SOON), None);
    }

    #[test]
    fn left_and_right_modifiers_are_the_same() {
        let recorded = |text| Some(Report::Recorded(hotkey(text)));
        assert_eq!(last_report(&[RIGHT_CTRL, RIGHT_ALT, 'Q' as u32]).0, recorded("Ctrl+Alt+Q"));
        // AltGr：左 Ctrl 加右 Alt。
        assert_eq!(last_report(&[CTRL, RIGHT_ALT, 'Q' as u32]).0, recorded("Ctrl+Alt+Q"));
        assert_eq!(last_report(&[0xA1, RIGHT_CTRL, 'K' as u32]).0, recorded("Ctrl+Shift+K"));

        // 兩邊都按著時，放開一邊還是按著。
        let mut recorder = recorder();
        press(&mut recorder, &[CTRL, RIGHT_CTRL]);
        release(&mut recorder, &[CTRL]);
        assert_eq!(recorder.take_reports(), [held(true, false, false)]);
        release(&mut recorder, &[RIGHT_CTRL]);
        assert_eq!(recorder.take_reports(), [held(false, false, false)]);
    }

    #[test]
    fn modifier_already_down_at_the_start_counts_and_its_release_is_let_through() {
        let mut recorder = recorder();
        recorder.already_down(&[SHIFT]);
        assert_eq!(recorder.take_reports(), [held(false, false, true)]);
        assert_eq!(press(&mut recorder, &[CTRL, 'K' as u32]), [true, true]);
        assert_eq!(recorder.take_reports(), [held(true, false, true), Report::Recorded(hotkey("Ctrl+Shift+K"))]);
        // Windows 看過 Shift 按下，放開也要讓它看到。
        assert_eq!(release(&mut recorder, &[SHIFT]), [false]);
        assert_eq!(release(&mut recorder, &['K' as u32, CTRL]), [true, true]);
        assert_eq!(recorder.take_reports(), [Report::Stopped]);
    }

    #[test]
    fn key_already_down_at_the_start_is_swallowed_without_being_an_attempt() {
        let mut recorder = recorder();
        recorder.already_down(&[ENTER]);
        // 按著 Enter 不放：一直收到按下，都攔下，但是不算按了不能用的鍵。
        assert_eq!(press(&mut recorder, &[ENTER, ENTER, ENTER]), [true, true, true]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(release(&mut recorder, &[ENTER]), [false]);
        assert_eq!(recorder.take_reports(), []);
        // 放開之後再按就是新的一次，這次連放開也攔。
        assert_eq!(press(&mut recorder, &[ENTER]), [true]);
        assert_eq!(recorder.take_reports(), [Report::Refused(Refusal::UnsupportedKey)]);
        assert_eq!(release(&mut recorder, &[ENTER]), [true]);

        // 開始時按著的是 Esc 也一樣，不會一開始就取消。
        let mut recorder = self::recorder();
        recorder.already_down(&[ESCAPE]);
        assert_eq!(press(&mut recorder, &[ESCAPE]), [true]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(release(&mut recorder, &[ESCAPE]), [false]);
        assert_eq!(press(&mut recorder, &[ESCAPE]), [true]);
        assert_eq!(recorder.take_reports(), [Report::Cancelled]);
    }

    #[test]
    fn held_modifiers_are_reported_as_they_change() {
        let mut recorder = recorder();
        press(&mut recorder, &[CTRL, ALT]);
        assert_eq!(recorder.take_reports(), [held(true, false, false), held(true, true, false)]);
        // 按住不放的重複不算變了。
        press(&mut recorder, &[ALT, ALT]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(release(&mut recorder, &[ALT]), [true]);
        assert_eq!(recorder.take_reports(), [held(true, false, false)]);
        press(&mut recorder, &[SHIFT]);
        release(&mut recorder, &[CTRL, SHIFT]);
        assert_eq!(recorder.take_reports(), [held(true, false, true), held(false, false, true), held(false, false, false)]);
        // Win 不是可以用的輔助鍵，不列出來。
        assert_eq!(press(&mut recorder, &[WIN]), [true]);
        assert_eq!(recorder.take_reports(), []);
    }

    #[test]
    fn thirty_seconds_without_a_hotkey_cancels() {
        let mut recorder = recorder();
        assert_eq!(recorder.remaining(Duration::ZERO), Some(Duration::from_secs(30)));
        // 按過不能用的組合不會重新算時間。
        assert!(recorder.key(Input::Down(D), milliseconds(29_000)));
        assert!(recorder.key(Input::Up(D), milliseconds(29_500)));
        assert_eq!(recorder.take_reports(), [Report::Refused(Refusal::NeedsTwoModifiers)]);
        recorder.tick(milliseconds(29_999));
        assert_eq!((recorder.take_reports(), recorder.remaining(milliseconds(29_999))), (vec![], Some(milliseconds(1))));
        recorder.tick(milliseconds(30_000));
        assert_eq!((recorder.take_reports(), recorder.remaining(milliseconds(30_000))), (vec![Report::Cancelled], None));
        // 只說一次。
        recorder.tick(milliseconds(31_000));
        recorder.stop();
        assert_eq!(recorder.take_reports(), []);

        // 時間到了才進來的按鍵不攔，就算還沒有人來看時間。
        let mut recorder = self::recorder();
        assert!(recorder.key(Input::Down(CTRL), milliseconds(29_999)));
        assert!(!recorder.key(Input::Down(ALT), milliseconds(30_000)));
        assert!(!recorder.key(Input::Up(CTRL), milliseconds(30_001)));
        assert_eq!(recorder.take_reports(), [held(true, false, false), Report::Cancelled]);
    }

    #[test]
    fn after_recording_only_the_swallowed_keys_stay_swallowed_until_they_are_released() {
        let mut recorder = recorder();
        press(&mut recorder, &[CTRL, ALT, D]);
        assert_eq!(recorder.take_reports().pop(), Some(Report::Recorded(hotkey("Ctrl+Alt+D"))));
        // 按著不放的重複還是攔下，不然會打進別的程式；但是不再有結果。
        assert_eq!(press(&mut recorder, &[D, D]), [true, true]);
        // 這次沒攔過的鍵放行，按下和放開都是。
        assert_eq!(press(&mut recorder, &['X' as u32, SHIFT, ESCAPE]), [false, false, false]);
        assert_eq!(release(&mut recorder, &['X' as u32, SHIFT, ESCAPE]), [false, false, false]);
        assert_eq!(release(&mut recorder, &[D, ALT]), [true, true]);
        assert_eq!(recorder.take_reports(), []);
        assert_eq!(recorder.remaining(SOON), Some(Duration::from_secs(2)));
        // 全部放開了。
        assert_eq!(release(&mut recorder, &[CTRL]), [true]);
        assert_eq!((recorder.take_reports(), recorder.remaining(SOON)), (vec![Report::Stopped], None));
        assert_eq!(press(&mut recorder, &[CTRL, D]), [false, false]);
        assert_eq!(release(&mut recorder, &[CTRL, D]), [false, false]);
        assert_eq!(recorder.take_reports(), []);
    }

    #[test]
    fn waiting_for_release_gives_up_after_two_seconds() {
        let mut recorder = recorder();
        press(&mut recorder, &[CTRL, ALT, D]);
        recorder.take_reports();
        // 一秒的時候錄到，所以等到三秒。
        recorder.tick(milliseconds(2_999));
        assert_eq!((recorder.take_reports(), recorder.remaining(milliseconds(2_999))), (vec![], Some(milliseconds(1))));
        assert!(recorder.key(Input::Down(D), milliseconds(2_999)));
        recorder.tick(milliseconds(3_000));
        assert_eq!((recorder.take_reports(), recorder.remaining(milliseconds(3_000))), (vec![Report::Stopped], None));
        // 之後才放開的不攔。
        assert!(!recorder.key(Input::Up(D), milliseconds(3_500)));
        assert!(!recorder.key(Input::Down(D), milliseconds(3_500)));
        assert_eq!(recorder.take_reports(), []);
    }

    #[test]
    fn stop_ends_at_once_without_waiting_for_release() {
        // 錄到了，按鍵還按著。
        let mut recorder = recorder();
        press(&mut recorder, &[CTRL, ALT, D]);
        recorder.take_reports();
        recorder.stop();
        assert_eq!((recorder.take_reports(), recorder.remaining(SOON)), (vec![Report::Stopped], None));
        assert_eq!(press(&mut recorder, &[D]), [false]);
        assert_eq!(release(&mut recorder, &[D, ALT, CTRL]), [false, false, false]);
        recorder.stop();
        assert_eq!(recorder.take_reports(), []);

        // 還在錄製。
        let mut recorder = self::recorder();
        press(&mut recorder, &[CTRL]);
        recorder.stop();
        assert_eq!(recorder.take_reports(), [held(true, false, false), Report::Stopped]);
        assert_eq!(press(&mut recorder, &[ALT, D]), [false, false]);
        assert_eq!(recorder.take_reports(), []);
    }
}
