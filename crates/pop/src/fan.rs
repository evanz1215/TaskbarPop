//! 一個展開的群組：動畫走到哪、點了什麼要做什麼、選單有哪幾項。視窗由執行檔那邊管理。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::settings::{Settings, Style, WhenRunning};
use taskbarpop_core::spring;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::window_match::{Listed, Opener};

use crate::frame::Frame;
use crate::raster::Bitmap;
use crate::theme::Theme;
use crate::view::{self, Icon, View};

/// 選單最多列出幾個視窗。
const LISTED_WINDOWS: usize = 9;
/// 選單上的視窗標題最多幾個字。
const TITLE_LENGTH: usize = 48;
/// 按鍵的名稱每種語言都一樣，和設定視窗顯示的快捷鍵相同，所以不放在語言檔。
const OPEN_ALL_KEYS: &str = "Ctrl+Enter";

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
    /// 從選單的視窗清單選了這個視窗；它已經關掉時什麼都不做，不啟動新的一份。
    SwitchTo(isize),
    /// 照順序啟動這些項目，各自的 item.admin 是要不要用系統管理員身分。
    LaunchAll(Vec<Item>),
    SaveStyle(Style),
    /// 存成之後要呼叫 admin_saved。
    SaveAdmin { item: Item, admin: bool },
    OpenSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// 視窗清單的第幾個，從 0 起算。
    Window(usize),
    NewWindow,
    RunAsAdmin,
    AlwaysAsAdmin,
    /// 啟動整組裡還沒開著的。
    OpenAll,
    Style(Style),
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// checked 是 None 代表不能打勾；keys 是靠右的按鍵說明；icon 是畫在文字前面的圖，原本的大小，由畫選單的那一邊縮小。
    Item { command: Command, text: String, keys: Option<String>, checked: Option<bool>, icon: Option<Arc<Bitmap>> },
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
    /// 哪些 App 開著查好了沒有；查好之前 running 是空的，不代表都沒開。
    searched: bool,
    /// 查好之前就要求全部開啟，查好後馬上做；收合了就取消。
    open_all_waiting: bool,
    /// 開著的 App 的全部視窗，由前到後。
    windows: HashMap<Item, Vec<Listed>>,
    elevatable: HashSet<Item>,
    /// 可以把檔案拖上去開啟的 App。
    openers: HashMap<Item, Opener>,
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
            searched: false,
            open_all_waiting: false,
            windows: HashMap::new(),
            elevatable: HashSet::new(),
            openers: HashMap::new(),
            admin_changes: HashMap::new(),
            middle_pressed: None,
        }
    }

    /// 用快捷鍵展開的：焦點直接停在第一個項目，並顯示焦點框。用滑鼠展開的不呼叫，要按了方向鍵才有。
    pub fn focus_first(&mut self) {
        if !self.view.is_empty() && !self.is_closing() {
            self.view.focus(Some(0));
            self.view.set_keyboard(true);
        }
    }

    /// 設定檔裡這一組現在應該有的內容，包含展開之後才在選單改過的。
    pub fn shown_group(&self) -> Group {
        let items = self.group.items.iter().map(|item| Item { admin: self.is_admin(item), ..item.clone() });
        Group { items: items.collect(), ..self.group.clone() }
    }

    /// 每個項目與畫面上的圖示。
    pub fn icons(&self) -> impl Iterator<Item = (Item, Arc<Icon>)> {
        self.shown_group().items.into_iter().zip(self.icons.iter().cloned())
    }

    /// 內容換成 group 的同一個群組，已經展開好，沒有動畫。原本就有的項目沿用圖示與小點，新的項目先用 icon。
    pub fn replaced(&self, group: Group, icon: &Arc<Icon>, frame: Frame, now: f64) -> Self {
        let shown = self.shown_group().items;
        let before: Vec<Option<usize>> = group.items.iter().map(|item| shown.iter().position(|old| old == item)).collect();
        let icons = before.iter().map(|&old| old.map_or(icon, |old| &self.icons[old]).clone()).collect();
        let mut fan = Self::new(group, icons, self.settings.clone(), self.theme, frame, self.animate);
        // 身分包含要不要用系統管理員身分，在選單改過的要換成新的。
        for (new, old) in fan.group.items.iter().zip(before) {
            let Some(old) = old.map(|old| &self.group.items[old]) else { continue };
            fan.running.extend(self.running.get(old).map(|&window| (new.clone(), window)));
            fan.windows.extend(self.windows.get(old).map(|windows| (new.clone(), windows.clone())));
            fan.elevatable.extend(self.elevatable.contains(old).then(|| new.clone()));
            fan.openers.extend(self.openers.get(old).map(|opener| (new.clone(), opener.clone())));
        }
        // 新的項目還沒查，所以 searched 重新算；還在等的要求留著。
        fan.open_all_waiting = self.open_all_waiting;
        fan.phase = Phase::Open;
        fan.view.settle();
        fan.mark_running(now);
        fan
    }

    /// 第 index 個項目的圖示。
    pub fn icon(&self, index: usize) -> &Arc<Icon> {
        &self.icons[index]
    }

    /// old 的第 from 個移到第 to 個之後成為現在這一份：焦點跟著原本的項目走。
    pub fn keep_focus(&mut self, old: &Fan, from: usize, to: usize) {
        self.view.focus(old.view.focused().map(|index| view::slot_after(index, from, to)));
        self.view.set_keyboard(old.view.keyboard());
    }

    /// 換上比視窗晚載入好的圖示；這一組沒有的項目不理會。
    pub fn set_icons(&mut self, loaded: &[(Item, Arc<Icon>)]) {
        for (index, item) in self.group.items.iter().enumerate() {
            if let Some((_, icon)) = loaded.iter().find(|(of, _)| of == item) {
                self.icons[index] = icon.clone();
                self.view.set_icon(index, icon);
            }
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
        self.open_all_waiting = false;
        self.view.begin_closing(now);
        (self.phase, self.started) = (Phase::Closing, Some(now));
        if !self.animate {
            self.phase = Phase::Closed;
        }
    }

    /// 開著的 App 與點它時要切換到的視窗，畫上小點。已經在收合就不理會。
    pub fn set_running(&mut self, running: HashMap<Item, isize>, now: f64) {
        if !self.is_closing() {
            self.running = running;
            self.searched = true;
            self.mark_running(now);
        }
    }

    /// 可以用系統管理員身分啟動的 App，打開選單時才用到。
    pub fn set_elevatable(&mut self, items: HashSet<Item>) {
        self.elevatable = items;
    }

    /// 可以把檔案拖上去開啟的 App。
    pub fn set_openers(&mut self, openers: HashMap<Item, Opener>) {
        self.openers = openers;
    }

    /// 檔案放在這個項目上要怎麼開啟；不是 App、還沒查好，或設成永遠以系統管理員身分執行的是 None。
    pub fn opener(&self, index: usize) -> Option<&Opener> {
        let item = self.group.items.get(index)?;
        self.openers.get(item).filter(|_| !self.is_admin(item))
    }

    /// 開著的 App 的全部視窗，由前到後；小點的數量與選單的視窗清單用。要在 set_running 之前呼叫。
    pub fn set_windows(&mut self, windows: HashMap<Item, Vec<Listed>>) {
        self.windows = windows;
    }

    fn mark_running(&mut self, now: f64) {
        let windows: Vec<usize> = self.group.items.iter().map(|i| self.window_count(i)).collect();
        self.view.set_running(&windows, now);
    }

    /// 開著的 App 至少算一個視窗，沒有清單時也一樣。
    fn window_count(&self, item: &Item) -> usize {
        if !self.running.contains_key(item) {
            return 0;
        }
        self.windows.get(item).map_or(1, |windows| windows.len().max(1))
    }

    /// 選單上列出的視窗：兩個以上才列，最多 LISTED_WINDOWS 個。
    fn listed(&self, item: &Item) -> &[Listed] {
        match self.windows.get(item) {
            Some(windows) if windows.len() >= 2 => &windows[..windows.len().min(LISTED_WINDOWS)],
            _ => &[],
        }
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

    /// 全部開啟要啟動的項目，照群組的順序；只有一個項目，或還沒查好哪些開著時是空的。
    /// 只有查得到視窗的 App 才算開著，所以資料夾、文件與網址一律在內。
    fn not_open(&self) -> Vec<Item> {
        if !self.searched || self.group.items.len() < 2 {
            return Vec::new();
        }
        let closed = self.group.items.iter().filter(|item| !self.running.contains_key(*item));
        closed.map(|item| Item { admin: self.is_admin(item), ..item.clone() }).collect()
    }

    /// 啟動整組裡還沒開著的。還沒查好哪些開著時先記著，查好後由 open_all_if_waiting 做。
    pub fn open_all(&mut self, now: f64) -> Vec<Action> {
        if self.is_closing() {
            return Vec::new();
        }
        self.open_all_waiting = !self.searched;
        self.launch_all(now)
    }

    /// set_running 之後呼叫：做查好之前記著的全部開啟。
    pub fn open_all_if_waiting(&mut self, now: f64) -> Vec<Action> {
        if self.open_all_waiting { self.open_all(now) } else { Vec::new() }
    }

    fn launch_all(&mut self, now: f64) -> Vec<Action> {
        let items = self.not_open();
        if items.is_empty() {
            return Vec::new();
        }
        self.collapse(now);
        vec![Action::LaunchAll(items)]
    }

    // 選單收起時視窗可能剛好因失焦先開始收合，使用者按的這一下仍然算數。
    fn launch(&mut self, item: Item, admin: bool, now: f64) -> Vec<Action> {
        self.collapse(now);
        vec![Action::Choose { item: Item { admin, ..item }, window: None }]
    }

    /// 最上面有哪幾項依 App 而定；直接點就會啟動的不需要「開新視窗」。
    /// 有兩個以上視窗的 App 先列出每個視窗，選了就切換過去；每一個前面都是這個項目的圖示，和展開畫面上的同一張。
    pub fn menu(&self, index: usize) -> Vec<Entry> {
        let texts = Texts::reload();
        let item = &self.group.items[index];
        let entry = |command, text, checked| Entry::Item { command, text, keys: None, checked, icon: None };
        let mut entries = Vec::new();
        let listed = self.listed(item);
        // 同一個 App 的視窗共用一張，只複製一次。
        let icon = self.icons.get(index).filter(|_| !listed.is_empty()).map(|icon| Arc::new(icon.image.clone()));
        for (number, window) in listed.iter().enumerate() {
            entries.push(Entry::Item {
                command: Command::Window(number),
                text: window_label(&window.title, &item.name),
                keys: None,
                checked: None,
                icon: icon.clone(),
            });
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        let above = entries.len();
        if self.settings.when_running == WhenRunning::Switch && self.running.contains_key(item) {
            entries.push(Entry::Item {
                command: Command::NewWindow,
                text: texts.open_new_window(),
                keys: Some(texts.open_new_window_keys()),
                checked: None,
                icon: None,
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
        if entries.len() > above {
            entries.push(Entry::Line);
        }
        let not_open = self.not_open().len();
        if not_open > 0 {
            entries.push(Entry::Item {
                command: Command::OpenAll,
                text: texts.open_all(not_open as i32),
                keys: Some(OPEN_ALL_KEYS.into()),
                checked: None,
                icon: None,
            });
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
            // 選單收起時可能已經開始收合，使用者選的這一下仍然算數。
            Command::Window(number) => match self.listed(&item).get(number).map(|window| window.handle) {
                Some(window) => {
                    self.collapse(now);
                    vec![Action::SwitchTo(window)]
                }
                None => Vec::new(),
            },
            Command::NewWindow => self.launch(item, admin, now),
            Command::RunAsAdmin => self.launch(item, true, now),
            Command::AlwaysAsAdmin => vec![Action::SaveAdmin { item, admin: !admin }],
            Command::OpenAll => self.launch_all(now),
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
            let zone = self.view.drop_zone();
            self.view = View::new(&self.group.items, &self.icons, &self.settings, self.theme, &self.frame, self.animate);
            self.view.set_drop_zone(zone);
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

/// 選單上的視窗名稱：沒有標題的用項目名稱，太長的截掉。& 留給畫選單的那一邊處理。
fn window_label(title: &str, item_name: &str) -> String {
    // 定位字元會被選單當成靠右的按鍵說明。
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let title = title.trim();
    if title.is_empty() {
        return item_name.to_string();
    }
    if title.chars().count() <= TITLE_LENGTH {
        return title.to_string();
    }
    title.chars().take(TITLE_LENGTH - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Move;
    use crate::view::tests::{frame, frame_of, icon};
    use taskbarpop_core::settings::{LayoutKind, Show};

    fn item(name: &str) -> Item {
        Item::app(name, name)
    }

    fn create(when_running: WhenRunning, first: Item, animate: bool) -> Fan {
        let group = Group { id: "dev".into(), name: "開發".into(), items: vec![first, item("乙")], icon: None };
        let settings = Settings { when_running, ..Default::default() };
        let theme = Theme { light: false, accent: 0xFF0067C0 };
        let icons = vec![icon(FIRST_ICON), icon(SECOND_ICON)];
        Fan::new(group, icons, settings, theme, frame(2, 1000.0, 48.0, 1.0), animate)
    }

    const FIRST_ICON: u32 = 0xFFFF0000;
    const SECOND_ICON: u32 = 0xFF00FF00;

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

    const PLAIN: [&str; 5] = ["✓圓形底", "共用底板", "只有圖示", "—", "設定…"];
    const NEW_WINDOW: &str = "開新視窗（Shift + 點選）";
    const ONCE: &str = "以系統管理員身分執行";
    const ALWAYS: &str = "永遠以系統管理員身分執行";

    fn with(top: &[&'static str]) -> Vec<&'static str> {
        if top.is_empty() { PLAIN.to_vec() } else { [top, &["—"], &PLAIN[..]].concat() }
    }

    /// 查好哪些開著之後，還有 count 個沒開著。
    fn with_all(top: &[&'static str], count: usize) -> Vec<String> {
        let all = format!("全部開啟（{count} 個）（Ctrl+Enter）");
        let top = if top.is_empty() { vec![] } else { [top, &["—"]].concat() };
        top.into_iter().chain([all.as_str(), "—"]).chain(PLAIN).map(String::from).collect()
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
        assert_eq!(menu(&fan, 0), with_all(&[NEW_WINDOW], 1));
        assert_eq!(menu(&fan, 1), with_all(&[], 1));
        fan.set_elevatable(HashSet::from([item("甲"), item("乙")]));
        assert_eq!(menu(&fan, 0), with_all(&[NEW_WINDOW, ONCE, ALWAYS], 1));
        assert_eq!(menu(&fan, 1), with_all(&[ONCE, ALWAYS], 1));

        let mut fan = create(WhenRunning::Launch, item("甲"), false);
        fan.set_running(only_first(), 0.0);
        assert_eq!(menu(&fan, 0), with_all(&[], 1), "every click already launches");
    }

    fn listed(handle: isize, title: &str) -> Listed {
        Listed { handle, title: title.into() }
    }

    /// 甲開著，視窗由前到後是這些標題，代號從 11 起算。
    fn with_windows(when_running: WhenRunning, titles: &[&str]) -> Fan {
        let mut fan = create(when_running, item("甲"), false);
        let windows = (11..).zip(titles).map(|(handle, title)| listed(handle, title)).collect();
        fan.set_windows(HashMap::from([(item("甲"), windows)]));
        fan.set_running(only_first(), 0.0);
        fan
    }

    #[test]
    fn app_with_several_windows_lists_them_above_everything_else() {
        let fan = with_windows(WhenRunning::Switch, &["甲.txt", "乙.txt"]);
        assert_eq!(menu(&fan, 0), with_all(&["甲.txt", "乙.txt", "—", NEW_WINDOW], 1));
        let commands: Vec<Option<Command>> = fan
            .menu(0)
            .into_iter()
            .take(4)
            .map(|entry| if let Entry::Item { command, .. } = entry { Some(command) } else { None })
            .collect();
        assert_eq!(commands, [Some(Command::Window(0)), Some(Command::Window(1)), None, Some(Command::NewWindow)]);
        assert_eq!(menu(&fan, 1), with_all(&[], 1), "the other app is not open");

        let mut fan = with_windows(WhenRunning::Switch, &["甲.txt", "乙.txt"]);
        fan.set_elevatable(HashSet::from([item("甲")]));
        assert_eq!(menu(&fan, 0), with_all(&["甲.txt", "乙.txt", "—", NEW_WINDOW, ONCE, ALWAYS], 1));

        // 只有一個視窗時和原本一模一樣。
        let fan = with_windows(WhenRunning::Switch, &["甲.txt"]);
        assert_eq!(menu(&fan, 0), with_all(&[NEW_WINDOW], 1));
        let fan = with_windows(WhenRunning::Launch, &["甲.txt"]);
        assert_eq!(menu(&fan, 0), with_all(&[], 1));

        // 每次點都啟動時，清單是唯一能切換的方式。
        let fan = with_windows(WhenRunning::Launch, &["甲.txt", "乙.txt"]);
        assert_eq!(menu(&fan, 0), with_all(&["甲.txt", "乙.txt"], 1));
    }

    /// 選單每一項前面的圖示是什麼顏色；沒有圖示的與分隔線是 None。
    fn menu_icons(fan: &Fan, index: usize) -> Vec<Option<u32>> {
        let colour = |entry: Entry| match entry {
            Entry::Item { icon: Some(icon), .. } => {
                assert_eq!((icon.width, icon.height), (96, 96), "the picture is handed over at its own size");
                assert!(icon.pixels.iter().all(|&pixel| pixel == icon.pixels[0]));
                Some(icon.pixels[0])
            }
            _ => None,
        };
        fan.menu(index).into_iter().map(colour).collect()
    }

    #[test]
    fn only_listed_windows_carry_the_icon_of_their_app() {
        let mut fan = with_windows(WhenRunning::Switch, &["甲.txt", "乙.txt"]);
        fan.set_elevatable(HashSet::from([item("甲")]));
        let mut expected = vec![None; 14];
        expected[..2].fill(Some(FIRST_ICON));
        assert_eq!(menu(&fan, 0).len(), 14);
        assert_eq!(menu_icons(&fan, 0), expected);
        assert_eq!(menu_icons(&fan, 1), [None; 7], "the other app has no list");

        // 是這個項目自己的那一張，不是第一個項目的。
        let mut fan = create(WhenRunning::Launch, item("甲"), false);
        fan.set_windows(HashMap::from([(item("乙"), vec![listed(21, "一"), listed(22, "二"), listed(23, "三")])]));
        fan.set_running(HashMap::from([(item("乙"), 21)]), 0.0);
        assert_eq!(menu_icons(&fan, 1), [vec![Some(SECOND_ICON); 3], vec![None; 8]].concat());
        assert_eq!(menu_icons(&fan, 0), [None; 7]);

        // 只有一個視窗時沒有清單，也就沒有圖示。
        let fan = with_windows(WhenRunning::Switch, &["甲.txt"]);
        assert_eq!(menu_icons(&fan, 0), [None; 9]);
    }

    #[test]
    fn choosing_a_listed_window_collapses_and_switches_to_exactly_that_one() {
        for when_running in [WhenRunning::Switch, WhenRunning::Launch] {
            let mut fan = with_windows(when_running, &["甲.txt", "乙.txt"]);
            // 清單上沒有的序號什麼都不做。
            assert_eq!(fan.command(0, Command::Window(2), 0.0), []);
            assert_eq!(fan.command(1, Command::Window(0), 0.0), []);
            assert_eq!(fan.phase(), Phase::Open);
            assert_eq!(fan.command(0, Command::Window(1), 0.0), [Action::SwitchTo(12)]);
            assert_eq!(fan.phase(), Phase::Closed);
        }
        // 只有一個視窗時沒有清單。
        let mut fan = with_windows(WhenRunning::Switch, &["甲.txt"]);
        assert_eq!(fan.command(0, Command::Window(0), 0.0), []);
        assert_eq!(fan.phase(), Phase::Open);
        // 選單收起時剛好開始收合，選的這一下仍然算數。
        let mut fan = create(WhenRunning::Switch, item("甲"), true);
        fan.set_windows(HashMap::from([(item("甲"), vec![listed(11, "甲.txt"), listed(12, "乙.txt")])]));
        fan.set_running(only_first(), 0.0);
        fan.collapse(0.0);
        assert_eq!(fan.command(0, Command::Window(0), 0.0), [Action::SwitchTo(11)]);
        assert_eq!(fan.phase(), Phase::Closing);
    }

    #[test]
    fn listed_windows_show_a_readable_title_and_at_most_nine() {
        let exactly = "字".repeat(48);
        let longer = "字".repeat(49);
        let cut = format!("{}…", "字".repeat(47));
        let fan = with_windows(WhenRunning::Launch, &["", "  ", &exactly, &longer, "A & B", "分\t頁"]);
        assert_eq!(menu(&fan, 0)[..7], ["甲", "甲", exactly.as_str(), cut.as_str(), "A & B", "分 頁", "—"]);

        let titles: Vec<String> = (1..=10).map(|number| format!("視窗 {number}")).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let mut fan = with_windows(WhenRunning::Launch, &titles);
        let shown = menu(&fan, 0);
        assert_eq!(shown[..10], [&titles[..9], &["—"]].concat());
        assert_eq!(shown.len(), 12 + PLAIN.len());
        assert_eq!(fan.command(0, Command::Window(9), 0.0), [], "the tenth window is not on the list");
        assert_eq!(fan.command(0, Command::Window(8), 0.0), [Action::SwitchTo(19)]);
    }

    #[test]
    fn dots_follow_the_number_of_windows() {
        let fan = with_windows(WhenRunning::Switch, &["甲.txt", "乙.txt", "丙.txt", "丁.txt", "戊.txt"]);
        assert_eq!((fan.view.windows(0), fan.view.windows(1)), (5, 0));
        // 開著但沒有清單的算一個。
        let mut fan = plain();
        fan.set_running(only_first(), 0.0);
        assert_eq!((fan.view.windows(0), fan.view.windows(1)), (1, 0));
        // 換風格之後數量留著。
        let mut fan = with_windows(WhenRunning::Switch, &["甲.txt", "乙.txt"]);
        fan.command(0, Command::Style(Style::Fan), 0.0);
        assert_eq!((fan.view.windows(0), fan.view.windows(1)), (2, 0));
    }

    #[test]
    fn hidden_dots_change_nothing_but_the_picture() {
        let draw = |fan: &mut Fan| {
            let mut image = Bitmap::new(fan.frame.pixels.width as usize, fan.frame.pixels.height as usize);
            fan.view.render(&mut image.canvas());
            image
        };
        let hidden = || {
            let group = Group { id: "dev".into(), name: "開發".into(), items: vec![item("甲"), item("乙")], icon: None };
            let settings = Settings { show_dots: Show::Off, ..Default::default() };
            let theme = Theme { light: false, accent: 0xFF0067C0 };
            Fan::new(group, vec![icon(FIRST_ICON), icon(SECOND_ICON)], settings, theme, frame(2, 1000.0, 48.0, 1.0), false)
        };
        let mut fan = hidden();
        fan.set_windows(HashMap::from([(item("甲"), vec![listed(11, "甲.txt"), listed(12, "乙.txt")])]));
        fan.set_running(only_first(), 0.0);
        assert_eq!((fan.view.windows(0), fan.view.windows(1)), (2, 0));
        assert!(draw(&mut fan) == draw(&mut hidden()));
        assert_eq!(menu(&fan, 0)[..4], ["甲.txt", "乙.txt", "—", NEW_WINDOW]);
        // 換風格之後仍然不畫。
        fan.command(0, Command::Style(Style::Fan), 0.0);
        let mut closed = hidden();
        closed.command(0, Command::Style(Style::Fan), 0.0);
        assert_eq!(fan.view.windows(0), 2);
        assert!(draw(&mut fan) == draw(&mut closed));
        assert_eq!(fan.choose(0, false, 0.0), chosen(item("甲"), Some(11)));
    }

    #[test]
    fn replaced_group_is_open_at_once_and_keeps_what_was_known() {
        const NEW: u32 = 0xFF0000FF;
        let mut fan = create(WhenRunning::Switch, item("甲"), true);
        fan.set_windows(HashMap::from([(item("甲"), vec![listed(11, "一"), listed(12, "二")])]));
        fan.set_running(only_first(), 0.0);
        fan.set_elevatable(HashSet::from([item("甲")]));
        fan.admin_saved(item("甲"), true);
        let admin = Item { admin: true, ..item("甲") };
        assert_eq!(fan.shown_group().items, [admin.clone(), item("乙")]);

        // 換過位置，再多一個新的。
        let items = vec![item("乙"), admin.clone(), item("丙")];
        let group = Group { items, ..fan.shown_group() };
        let mut new = fan.replaced(group.clone(), &icon(NEW), frame(3, 1000.0, 48.0, 1.0), 0.0);
        assert_eq!((new.phase(), new.is_moving(), &new.shown_group()), (Phase::Open, false, &group));
        assert_eq!([0, 1, 2].map(|i| new.view.windows(i)), [0, 2, 0]);
        let colours = |fan: &Fan| fan.icons().map(|(item, icon)| (item.name, icon.image.pixels[0])).collect::<Vec<_>>();
        let pair = |name: &str, colour| (name.to_string(), colour);
        assert_eq!(colours(&new), [pair("乙", SECOND_ICON), pair("甲", FIRST_ICON), pair("丙", NEW)]);
        assert_eq!(menu(&new, 1), with(&["一", "二", "—", NEW_WINDOW, "✓永遠以系統管理員身分執行"]));

        // 新的圖示載入好了；不在這一組的不理會。
        new.set_icons(&[(item("丁"), icon(FIRST_ICON)), (item("丙"), icon(SECOND_ICON))]);
        assert_eq!(colours(&new), [pair("乙", SECOND_ICON), pair("甲", FIRST_ICON), pair("丙", SECOND_ICON)]);
        assert_eq!(new.choose(1, false, 0.0), chosen(admin, Some(11)));
        assert_eq!(new.phase(), Phase::Closing);
    }

    #[test]
    fn focus_follows_its_item_to_the_new_order() {
        for keyboard in [true, false] {
            for (focused, expected) in [(Some(0), Some(1)), (Some(1), Some(0)), (None, None)] {
                let mut fan = plain();
                fan.view.focus(focused);
                fan.view.set_keyboard(keyboard);
                let group = Group { items: vec![item("乙"), item("甲")], ..fan.shown_group() };
                let mut new = fan.replaced(group, &icon(FIRST_ICON), fan.frame.clone(), 0.0);
                new.keep_focus(&fan, 0, 1);
                assert_eq!((new.view.focused(), new.view.keyboard()), (expected, keyboard));
                assert_eq!([0, 1].map(|i| new.icon(i).image.pixels[0]), [SECOND_ICON, FIRST_ICON]);
            }
        }
    }

    #[test]
    fn files_open_only_with_known_apps_that_are_not_always_administrator() {
        let program = |name: &str| Opener::Program(format!(r"C:\{name}.exe"));
        let mut fan = plain();
        assert_eq!([0, 1].map(|index| fan.opener(index)), [None; 2], "not known yet");
        fan.set_openers(HashMap::from([(item("甲"), program("甲"))]));
        assert_eq!([0, 1, 2].map(|index| fan.opener(index)), [Some(&program("甲")), None, None]);

        let items = vec![item("乙"), item("甲"), item("丙")];
        let new = fan.replaced(Group { items, ..fan.shown_group() }, &icon(FIRST_ICON), frame(3, 1000.0, 48.0, 1.0), 0.0);
        assert_eq!([0, 1, 2].map(|index| new.opener(index)), [None, Some(&program("甲")), None]);

        // 在選單改成永遠用系統管理員身分，再改回來。
        for admin in [true, false] {
            fan.admin_saved(item("甲"), admin);
            assert_eq!(fan.opener(0), (!admin).then_some(&program("甲")));
        }
        let admin = Item { admin: true, ..item("甲") };
        let mut fan = create(WhenRunning::Switch, admin.clone(), false);
        fan.set_openers(HashMap::from([(admin, program("甲"))]));
        assert_eq!(fan.opener(0), None);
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
        assert_eq!(menu(&fan, 0), with_all(&[NEW_WINDOW, "✓永遠以系統管理員身分執行"], 1));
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
            fan.view.move_focus(Move::Item(1));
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
    fn grid_only_moves_the_items_and_everything_else_works_as_before() {
        const ACCENT: u32 = 0xFF0067C0;
        let items: Vec<Item> = ["甲", "乙", "丙", "丁", "戊"].map(item).to_vec();
        let group = Group { id: "dev".into(), name: "開發".into(), items, icon: None };
        let settings = Settings { layout: LayoutKind::Grid, ..Default::default() };
        let theme = Theme { light: false, accent: ACCENT };
        let frame = frame_of(LayoutKind::Grid, 5, 1000.0, 48.0, 1.0);
        let mut fan = Fan::new(group, vec![icon(FIRST_ICON); 5], settings, theme, frame.clone(), false);
        fan.set_running(HashMap::from([(item("戊"), 15)]), 0.0);
        assert_eq!(menu(&fan, 0), with_all(&[], 4));
        assert_eq!(menu(&fan, 4), with_all(&[NEW_WINDOW], 4));

        // 上列的第 3 個往下是第 5 個；換風格之後焦點、小點與位置都留著。
        fan.view.focus(Some(2));
        fan.view.move_focus(Move::Row(1));
        for (style, dot) in [(Style::Circle, 21.0), (Style::Fan, 21.0), (Style::Bare, 26.0)] {
            let expected = if style == Style::Circle { vec![] } else { vec![Action::SaveStyle(style)] };
            assert_eq!(fan.command(4, Command::Style(style), 0.0), expected);
            assert_eq!((fan.view.focused(), fan.view.keyboard()), (Some(4), true));
            assert_eq!(fan.frame, frame);
            for (i, c) in frame.centers.iter().enumerate() {
                assert_eq!(fan.view.item_at(c.x, c.y), Some(i));
                assert_eq!(fan.view.item_at(c.x - 28.0, c.y), Some(i));
                assert_eq!(fan.view.item_at(c.x - 22.0, c.y - 22.0), None, "the corners between items are outside");
            }
            let mut image = Bitmap::new(frame.pixels.width as usize, frame.pixels.height as usize);
            fan.view.render(&mut image.canvas());
            let dots: Vec<bool> = frame.centers.iter().map(|c| image.at(c.x as usize, (c.y + dot) as usize) == ACCENT).collect();
            assert_eq!(dots, [false, false, false, false, true], "{style:?}");
        }
        assert_eq!(fan.choose(4, false, 0.0), chosen(item("戊"), Some(15)));
    }

    #[test]
    fn opened_by_hotkey_the_first_item_has_the_focus_ring_and_by_mouse_nothing_has() {
        for animate in [false, true] {
            // 用滑鼠點工作列展開的：沒有焦點，也沒有焦點框。
            let mut fan = create(WhenRunning::Switch, item("甲"), animate);
            assert_eq!((fan.view.focused(), fan.view.keyboard()), (None, false));

            fan.focus_first();
            assert_eq!((fan.view.focused(), fan.view.keyboard()), (Some(0), true));
            // 從第一個往右走是第二個，Enter 選到的是有焦點的那一個。
            fan.view.move_focus(Move::Item(1));
            assert_eq!((fan.view.focused(), fan.view.keyboard()), (Some(1), true));
            // 改用滑鼠之後焦點框就收起來。
            fan.press(None);
            assert!(!fan.view.keyboard());
        }
        // 已經在收合的不再給焦點。
        let mut fan = create(WhenRunning::Switch, item("甲"), true);
        fan.collapse(0.0);
        fan.focus_first();
        assert_eq!((fan.view.focused(), fan.view.keyboard()), (None, false));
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

    /// 甲與丁是 App，乙是資料夾，丙是網址，戊是設成永遠以系統管理員身分執行的 App；count 是取前幾個。
    fn mixed(count: usize, animate: bool) -> Fan {
        let admin = Item { admin: true, ..item("戊") };
        let items = vec![item("甲"), Item::path("乙", r"C:\乙"), Item::path("丙", "https://example.com"), item("丁"), admin];
        let group = Group { id: "dev".into(), name: "開發".into(), items: items[..count].to_vec(), icon: None };
        let theme = Theme { light: false, accent: 0xFF0067C0 };
        Fan::new(group, vec![icon(FIRST_ICON); count], Settings::default(), theme, frame(count, 1000.0, 48.0, 1.0), animate)
    }

    fn open(names: &[&str]) -> HashMap<Item, isize> {
        names.iter().map(|name| item(name)).zip(11..).collect()
    }

    /// 第 index 個項目的選單上「全部開啟」的位置與內容。
    fn open_all_entry(fan: &Fan, index: usize) -> Option<(usize, Entry)> {
        fan.menu(index).into_iter().enumerate().find(|(_, entry)| matches!(entry, Entry::Item { command: Command::OpenAll, .. }))
    }

    #[test]
    fn open_all_launches_what_is_not_open_in_order_and_collapses() {
        for by_menu in [true, false] {
            let mut fan = mixed(5, false);
            fan.set_elevatable(HashSet::from([item("丁")]));
            assert_eq!(open_all_entry(&fan, 0), None, "not known yet");
            fan.set_running(open(&["甲", "丁"]), 0.0);
            let entry = Entry::Item {
                command: Command::OpenAll,
                text: "全部開啟（3 個）".into(),
                keys: Some("Ctrl+Enter".into()),
                checked: None,
                icon: None,
            };
            // 在 App 相關的項目之後，樣式之前。
            assert_eq!(open_all_entry(&fan, 3), Some((4, entry.clone())));
            assert_eq!(menu(&fan, 3), with_all(&[NEW_WINDOW, ONCE, ALWAYS], 3));
            assert_eq!(open_all_entry(&fan, 1), Some((0, entry)));

            // 在選單改過的也算。
            fan.admin_saved(fan.group.items[1].clone(), true);
            let items = fan.group.items.clone();
            let expected = vec![Item { admin: true, ..items[1].clone() }, items[2].clone(), items[4].clone()];
            assert_eq!(expected.iter().map(|item| item.admin).collect::<Vec<_>>(), [true, false, true]);
            let actions = if by_menu { fan.command(0, Command::OpenAll, 0.0) } else { fan.open_all(0.0) };
            assert_eq!(actions, [Action::LaunchAll(expected)]);
            assert_eq!(fan.phase(), Phase::Closed);
            assert_eq!(fan.open_all(0.0), [], "already collapsed");
        }
    }

    #[test]
    fn open_all_does_nothing_for_a_single_item_or_when_everything_is_open() {
        for (count, running) in [(1, &[][..]), (1, &["甲"])] {
            let mut fan = mixed(count, false);
            fan.set_running(open(running), 0.0);
            assert_eq!((open_all_entry(&fan, 0), fan.open_all(0.0), fan.command(0, Command::OpenAll, 0.0)), (None, vec![], vec![]));
            assert_eq!(fan.phase(), Phase::Open);
        }
        let mut fan = plain();
        fan.set_running(open(&["甲", "乙"]), 0.0);
        assert_eq!((open_all_entry(&fan, 0), fan.open_all(0.0), fan.command(0, Command::OpenAll, 0.0)), (None, vec![], vec![]));
        assert_eq!(fan.phase(), Phase::Open);
    }

    #[test]
    fn open_all_waits_until_the_open_apps_are_known_unless_the_group_collapses() {
        let mut fan = mixed(5, false);
        assert_eq!(fan.open_all(0.0), []);
        assert_eq!((fan.phase(), fan.open_all_if_waiting(0.0)), (Phase::Open, vec![]), "still not known");
        // 等的時候換了內容也還記著。
        let mut fan = fan.replaced(fan.shown_group(), &icon(FIRST_ICON), fan.frame.clone(), 0.0);
        fan.set_running(open(&["甲", "丁"]), 0.0);
        let expected = [1, 2, 4].map(|index| fan.group.items[index].clone()).to_vec();
        assert_eq!(fan.open_all_if_waiting(0.0), [Action::LaunchAll(expected)]);
        assert_eq!(fan.phase(), Phase::Closed);

        // 沒有要求過就不做；查好後沒有東西要開也只做這一次。
        let mut fan = mixed(5, false);
        fan.set_running(open(&["甲"]), 0.0);
        assert_eq!((fan.open_all_if_waiting(0.0), fan.phase()), (vec![], Phase::Open));
        let mut fan = plain();
        assert_eq!(fan.open_all(0.0), []);
        fan.set_running(open(&["甲", "乙"]), 0.0);
        assert_eq!(fan.open_all_if_waiting(0.0), []);
        fan.set_running(open(&["甲"]), 0.0);
        assert_eq!((fan.open_all_if_waiting(0.0), fan.phase()), (vec![], Phase::Open));

        // 中途收合就取消。
        let mut fan = mixed(5, true);
        assert_eq!(fan.open_all(0.0), []);
        fan.collapse(0.0);
        fan.set_running(open(&["甲", "丁"]), 0.0);
        assert_eq!((fan.open_all_if_waiting(0.0), fan.phase()), (vec![], Phase::Closing));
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
