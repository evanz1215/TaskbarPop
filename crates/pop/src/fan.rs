//! 一個展開的群組：動畫走到哪、點了什麼要做什麼、選單有哪幾項。視窗由執行檔那邊管理。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::settings::{Settings, Style, WhenRunning};
use taskbarpop_core::spring;
use taskbarpop_core::texts::Texts;

use crate::frame::Frame;
use crate::theme::Theme;
use crate::view::{Icon, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Opening,
    Open,
    Closing,
    /// 收合走完了，視窗可以關閉。
    Closed,
}

/// 使用者的操作要執行檔去做的事。
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// 使用者選了 App，item.admin 是這一次要不要用系統管理員身分；window 是要切換到的視窗，None 代表要啟動。
    /// 視窗關掉之後 Windows 就不允許切換到別的視窗，所以要馬上做。
    Choose { item: Item, window: Option<isize> },
    SaveStyle(Style),
    /// 存成之後要呼叫 admin_saved。
    SaveAdmin { item: Item, admin: bool },
    OpenSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    NewWindow,
    RunAsAdmin,
    AlwaysAsAdmin,
    Style(Style),
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// checked 是 None 代表不能打勾；keys 是靠右的按鍵說明。
    Item { command: Command, text: String, keys: Option<String>, checked: Option<bool> },
    Line,
}

pub struct Fan {
    pub group: Group,
    pub frame: Frame,
    pub view: View,
    icons: Vec<Arc<Icon>>,
    settings: Settings,
    theme: Theme,
    animate: bool,
    phase: Phase,
    started: Option<f64>,
    running: HashMap<Item, isize>,
    elevatable: HashSet<Item>,
    /// 展開之後才在選單改過的；項目本身要等下次展開才會更新。
    admin_changes: HashMap<Item, bool>,
    middle_pressed: Option<usize>,
}

impl Fan {
    pub fn new(group: Group, icons: Vec<Arc<Icon>>, settings: Settings, theme: Theme, frame: Frame, animate: bool) -> Self {
        let mut view = View::new(&group.items, &icons, &settings, theme, &frame, animate);
        if animate {
            view.pose_opening(0.0);
        }
        let phase = if animate { Phase::Opening } else { Phase::Open };
        Self {
            group,
            frame,
            view,
            icons,
            settings,
            theme,
            animate,
            phase,
            started: None,
            running: HashMap::new(),
            elevatable: HashSet::new(),
            admin_changes: HashMap::new(),
            middle_pressed: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn is_closing(&self) -> bool {
        matches!(self.phase, Phase::Closing | Phase::Closed)
    }

    /// 還有東西要動，每一格畫面都要呼叫 step。
    pub fn is_moving(&self) -> bool {
        matches!(self.phase, Phase::Opening | Phase::Closing)
    }

    /// 走到 now 這個時間；第一次呼叫是起點。
    pub fn step(&mut self, now: f64) {
        let elapsed = now - *self.started.get_or_insert(now);
        match self.phase {
            Phase::Opening => {
                self.view.pose_opening(elapsed);
                if elapsed >= spring::open_seconds(self.settings.feel) {
                    self.phase = Phase::Open;
                }
            }
            Phase::Closing => {
                self.view.pose_closing(elapsed);
                if elapsed >= spring::CLOSE_SECONDS {
                    self.phase = Phase::Closed;
                }
            }
            Phase::Open | Phase::Closed => {}
        }
    }

    /// now 是上一格畫面的時間：展開途中改成收合時接著算，才不會停頓。
    pub fn collapse(&mut self, now: f64) {
        if self.is_closing() {
            return;
        }
        self.view.begin_closing();
        (self.phase, self.started) = (Phase::Closing, Some(now));
        if !self.animate {
            self.phase = Phase::Closed;
        }
    }

    /// 開著的 App 與點它時要切換到的視窗，畫上小點。已經在收合就不理會。
    pub fn set_running(&mut self, running: HashMap<Item, isize>, now: f64) {
        if !self.is_closing() {
            self.running = running;
            self.mark_running(now);
        }
    }

    /// 可以用系統管理員身分啟動的 App，打開選單時才用到。
    pub fn set_elevatable(&mut self, items: HashSet<Item>) {
        self.elevatable = items;
    }

    fn mark_running(&mut self, now: f64) {
        let running: Vec<bool> = self.group.items.iter().map(|i| self.running.contains_key(i)).collect();
        self.view.set_running(&running, now);
    }

    fn is_admin(&self, item: &Item) -> bool {
        self.admin_changes.get(item).copied().unwrap_or(item.admin)
    }

    pub fn admin_saved(&mut self, item: Item, admin: bool) {
        self.admin_changes.insert(item, admin);
    }

    /// 用滑鼠左鍵、Enter 或輔助工具選了項目。
    pub fn choose(&mut self, index: usize, shift: bool, now: f64) -> Vec<Action> {
        if self.is_closing() {
            return Vec::new();
        }
        let item = &self.group.items[index];
        let switch = self.settings.when_running == WhenRunning::Switch && !shift;
        let window = self.running.get(item).copied().filter(|_| switch);
        let item = Item { admin: self.is_admin(item), ..item.clone() };
        self.collapse(now);
        vec![Action::Choose { item, window }]
    }

    /// 任何一個滑鼠鍵按下。中鍵在視窗外放開時收不到通知，所以每次按下都重新算。
    pub fn press(&mut self, middle_on: Option<usize>) {
        self.view.set_keyboard(false);
        self.middle_pressed = middle_on;
    }

    /// 中鍵在同一個項目上按下又放開，就再啟動一次，不管有沒有開著。
    pub fn release_middle(&mut self, on: Option<usize>, now: f64) -> Vec<Action> {
        let pressed = self.middle_pressed.take();
        match on {
            Some(index) if pressed == on && !self.is_closing() => {
                let item = self.group.items[index].clone();
                let admin = self.is_admin(&item);
                self.launch(item, admin, now)
            }
            _ => Vec::new(),
        }
    }

    // 選單收起時視窗可能剛好因失焦先開始收合，使用者按的這一下仍然算數。
    fn launch(&mut self, item: Item, admin: bool, now: f64) -> Vec<Action> {
        self.collapse(now);
        vec![Action::Choose { item: Item { admin, ..item }, window: None }]
    }

    /// 最上面有哪幾項依 App 而定；直接點就會啟動的不需要「開新視窗」。
    pub fn menu(&self, index: usize) -> Vec<Entry> {
        let texts = Texts::reload();
        let item = &self.group.items[index];
        let entry = |command, text, checked| Entry::Item { command, text, keys: None, checked };
        let mut entries = Vec::new();
        if self.settings.when_running == WhenRunning::Switch && self.running.contains_key(item) {
            entries.push(Entry::Item {
                command: Command::NewWindow,
                text: texts.open_new_window(),
                keys: Some(texts.open_new_window_keys()),
                checked: None,
            });
        }
        // 設定檔可以手寫，已經是「永遠」的一定要能取消；這時不需要只有這一次的那一項。
        let always = self.is_admin(item);
        if always || self.elevatable.contains(item) {
            if !always {
                entries.push(entry(Command::RunAsAdmin, texts.run_as_admin(), None));
            }
            entries.push(entry(Command::AlwaysAsAdmin, texts.always_run_as_admin(), Some(always)));
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        let styles = [texts.style_circle(), texts.style_fan(), texts.style_bare()];
        for (&style, text) in Style::ALL.iter().zip(styles) {
            entries.push(entry(Command::Style(style), text, Some(style == self.settings.style)));
        }
        entries.push(Entry::Line);
        entries.push(entry(Command::Settings, texts.settings_command(), None));
        entries
    }

    /// 在 index 這個項目的選單選了一項。
    pub fn command(&mut self, index: usize, command: Command, now: f64) -> Vec<Action> {
        let item = self.group.items[index].clone();
        let admin = self.is_admin(&item);
        match command {
            Command::NewWindow => self.launch(item, admin, now),
            Command::RunAsAdmin => self.launch(item, true, now),
            Command::AlwaysAsAdmin => vec![Action::SaveAdmin { item, admin: !admin }],
            Command::Style(style) => self.change_style(style, now),
            Command::Settings => {
                self.collapse(now);
                vec![Action::OpenSettings]
            }
        }
    }

    fn change_style(&mut self, style: Style, now: f64) -> Vec<Action> {
        if style == self.settings.style {
            return Vec::new();
        }
        if !self.is_closing() {
            self.settings.style = style;
            let focused = self.view.focused().filter(|_| self.view.keyboard());
            self.view = View::new(&self.group.items, &self.icons, &self.settings, self.theme, &self.frame, self.animate);
            self.phase = Phase::Open;
            self.mark_running(now);
            if focused.is_some() {
                self.view.focus(focused);
                self.view.set_keyboard(true);
            }
        }
        vec![Action::SaveStyle(style)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::{frame, icon};

    fn item(name: &str) -> Item {
        Item::app(name, name)
    }

    fn create(when_running: WhenRunning, first: Item, animate: bool) -> Fan {
        let group = Group { id: "dev".into(), name: "開發".into(), items: vec![first, item("乙")], icon: None };
        let settings = Settings { when_running, ..Default::default() };
        let theme = Theme { light: false, accent: 0xFF0067C0 };
        let icons = vec![icon(0xFFFF0000); 2];
        Fan::new(group, icons, settings, theme, frame(2, 1000.0, 48.0, 1.0), animate)
    }

    fn plain() -> Fan {
        create(WhenRunning::Switch, item("甲"), false)
    }

    fn only_first() -> HashMap<Item, isize> {
        HashMap::from([(item("甲"), 11)])
    }

    /// 選單顯示的文字；分隔線是「—」，打勾的前面有「✓」。
    fn menu(fan: &Fan, index: usize) -> Vec<String> {
        let show = |entry: Entry| match entry {
            Entry::Line => "—".to_string(),
            Entry::Item { text, keys, checked, .. } => {
                let check = if checked == Some(true) { "✓" } else { "" };
                format!("{check}{text}{}", keys.map(|k| format!("（{k}）")).unwrap_or_default())
            }
        };
        fan.menu(index).into_iter().map(show).collect()
    }

    const PLAIN: [&str; 5] = ["✓圓形底", "扇形底板", "只有圖示", "—", "設定…"];
    const NEW_WINDOW: &str = "開新視窗（Shift + 點選）";
    const ONCE: &str = "以系統管理員身分執行";
    const ALWAYS: &str = "永遠以系統管理員身分執行";

    fn with(top: &[&'static str]) -> Vec<&'static str> {
        if top.is_empty() { PLAIN.to_vec() } else { [top, &["—"], &PLAIN[..]].concat() }
    }

    fn chosen(item: Item, window: Option<isize>) -> Vec<Action> {
        vec![Action::Choose { item, window }]
    }

    #[test]
    fn chosen_app_comes_with_the_window_to_switch_to() {
        for (when_running, shift, index, expected) in [
            (WhenRunning::Switch, false, 0, Some(11)),
            (WhenRunning::Switch, false, 1, None),
            (WhenRunning::Switch, true, 0, None),
            (WhenRunning::Launch, false, 0, None),
            (WhenRunning::Launch, true, 0, None),
        ] {
            let mut fan = create(when_running, item("甲"), false);
            fan.set_running(only_first(), 0.0);
            assert_eq!((fan.view.is_running(0), fan.view.is_running(1)), (true, false));
            let item = fan.group.items[index].clone();
            assert_eq!(fan.choose(index, shift, 0.0), chosen(item, expected));
            assert_eq!(fan.phase(), Phase::Closed);
            assert!(fan.choose(index, shift, 0.0).is_empty(), "a closing group ignores clicks");
        }
    }

    #[test]
    fn menu_depends_on_the_app() {
        let mut fan = plain();
        assert_eq!(menu(&fan, 0), with(&[]));
        fan.set_running(only_first(), 0.0);
        assert_eq!(menu(&fan, 0), with(&[NEW_WINDOW]));
        assert_eq!(menu(&fan, 1), with(&[]));
        fan.set_elevatable(HashSet::from([item("甲"), item("乙")]));
        assert_eq!(menu(&fan, 0), with(&[NEW_WINDOW, ONCE, ALWAYS]));
        assert_eq!(menu(&fan, 1), with(&[ONCE, ALWAYS]));

        let mut fan = create(WhenRunning::Launch, item("甲"), false);
        fan.set_running(only_first(), 0.0);
        assert_eq!(menu(&fan, 0), with(&[]), "every click already launches");
    }

    #[test]
    fn running_once_as_administrator_launches_even_when_the_app_is_open() {
        let mut fan = plain();
        fan.set_running(only_first(), 0.0);
        let admin = Item { admin: true, ..item("甲") };
        assert_eq!(fan.command(0, Command::RunAsAdmin, 0.0), chosen(admin, None));
    }

    #[test]
    fn always_applies_only_after_it_was_saved_and_can_be_turned_off() {
        let mut fan = plain();
        fan.set_elevatable(HashSet::from([item("甲")]));
        let asked = vec![Action::SaveAdmin { item: item("甲"), admin: true }];
        assert_eq!(fan.command(0, Command::AlwaysAsAdmin, 0.0), asked);
        assert_eq!(menu(&fan, 0), with(&[ONCE, ALWAYS]));
        fan.admin_saved(item("甲"), true);
        assert_eq!(menu(&fan, 0), with(&["✓永遠以系統管理員身分執行"]));
        assert_eq!(fan.choose(0, false, 0.0), chosen(Item { admin: true, ..item("甲") }, None));

        // 設定檔可以手寫，App 不支援也要能取消。
        let admin = Item { admin: true, ..item("甲") };
        let mut fan = create(WhenRunning::Switch, admin.clone(), false);
        fan.set_running(HashMap::from([(admin.clone(), 11)]), 0.0);
        assert_eq!(menu(&fan, 0), with(&[NEW_WINDOW, "✓永遠以系統管理員身分執行"]));
        let asked = vec![Action::SaveAdmin { item: admin.clone(), admin: false }];
        assert_eq!(fan.command(0, Command::AlwaysAsAdmin, 0.0), asked);
        assert_eq!(fan.choose(0, false, 0.0), chosen(admin, Some(11)), "it is still switched to");
    }

    #[test]
    fn changing_the_style_keeps_dots_windows_and_focus() {
        for result_first in [true, false] {
            let mut fan = plain();
            if result_first {
                fan.set_running(only_first(), 0.0);
            }
            fan.view.move_focus(1);
            assert_eq!(fan.command(0, Command::Style(Style::Fan), 0.0), [Action::SaveStyle(Style::Fan)]);
            assert_eq!((fan.view.focused(), fan.view.keyboard()), (Some(0), true));
            if !result_first {
                fan.set_running(only_first(), 0.0);
            }
            assert!(fan.view.is_running(0));
            assert!(fan.command(0, Command::Style(Style::Fan), 0.0).is_empty(), "the current style reports nothing");
            assert_eq!(fan.choose(0, false, 0.0), chosen(item("甲"), Some(11)));
        }
    }

    #[test]
    fn commands_still_count_while_collapsing_and_late_results_do_not() {
        let mut fan = create(WhenRunning::Switch, item("甲"), true);
        fan.collapse(0.0);
        fan.set_running(only_first(), 0.0);
        assert!(!fan.view.is_running(0));
        assert_eq!(fan.command(0, Command::NewWindow, 0.0), chosen(item("甲"), None));
        assert_eq!(fan.command(0, Command::Settings, 0.0), [Action::OpenSettings]);
        assert_eq!(fan.phase(), Phase::Closing);
    }

    #[test]
    fn middle_click_launches_once_when_released_on_the_same_app() {
        for when_running in [WhenRunning::Switch, WhenRunning::Launch] {
            let mut fan = create(when_running, item("甲"), false);
            fan.set_running(only_first(), 0.0);
            fan.press(Some(0));
            assert!(fan.release_middle(Some(1), 0.0).is_empty());
            assert!(fan.release_middle(Some(0), 0.0).is_empty(), "the press was used up");
            fan.press(Some(0));
            fan.press(None);
            assert!(fan.release_middle(Some(0), 0.0).is_empty(), "another button came between");
            fan.press(Some(0));
            assert_eq!(fan.release_middle(Some(0), 0.0), chosen(item("甲"), None));
            fan.press(Some(0));
            assert!(fan.release_middle(Some(0), 0.0).is_empty(), "already collapsing");
        }
    }

    #[test]
    fn animation_runs_from_opening_to_closed() {
        let mut fan = create(WhenRunning::Switch, item("甲"), true);
        assert_eq!(fan.phase(), Phase::Opening);
        fan.step(5.0);
        fan.step(5.3);
        assert_eq!(fan.phase(), Phase::Opening);
        fan.step(5.62);
        assert!(fan.phase() == Phase::Open && !fan.is_moving());
        fan.collapse(6.0);
        fan.step(6.1);
        assert_eq!(fan.phase(), Phase::Closing);
        fan.step(6.22);
        assert_eq!(fan.phase(), Phase::Closed);
    }
}
