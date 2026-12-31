//! 群組頁的資料與操作：改動先留在記憶體，稍後存檔並重建捷徑；檔案在別處改過就重新載入。

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui_kit::{App, Context, EventEmitter, Task};
use taskbarpop_core::backup_file::{self, Backup};
use taskbarpop_core::config::{Group, Item, Target};
use taskbarpop_core::document::{AddResult, GroupDocument, HotkeyResult, RemovedGroup, RemovedItem, SaveResult, SetResult};
use taskbarpop_core::hotkey::{self, Hotkey, Unavailable};
use taskbarpop_core::json::Value;
use taskbarpop_core::request::Request;
use taskbarpop_core::settings::{self, Change, Settings};
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{safe_file, suggestions};
use taskbarpop_shell::error_log;
use taskbarpop_shell::presence::Presence;
use taskbarpop_shell::taskbar::PinState;

use crate::dropped_files::{self, to_item};
use crate::files::Files;
use crate::pin_request::{self, Answer};
use crate::shortcut_updater::{Import, ShortcutUpdater, left};
use crate::taskbar::{Taskbar, or_log};
use crate::watch::Watch;

const SAVE_DELAY: Duration = Duration::from_millis(400);
/// --exit 最多等 5 秒。關閉前的存檔遇到檔案被占用時會先用掉約 1 秒，再等捷徑 3 秒，還留 1 秒讓程序結束。
const SHORTCUT_TIMEOUT: Duration = Duration::from_secs(3);
/// 等圖片複製的時間從上面的 3 秒裡扣。
const ICON_TIMEOUT: Duration = Duration::from_secs(1);
/// Windows 說已經釘選後，工作列上的按鈕要過一下才會出現。
const TASKBAR_DELAY: Duration = Duration::from_secs(5);
/// 釘選的登錄變動後或剛釘選成功時，工作列上的按鈕可能還沒更新，所以在這段時間內多查幾次。
const FOLLOW_TIME: Duration = Duration::from_secs(2);
const FOLLOW_INTERVAL: Duration = Duration::from_millis(300);
/// 歡迎畫面查不到釘選狀態時，不能讓使用者一直等。
const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);

/// 在背景檢查這些目標還在不在，結果照同樣的順序；少給的當成沒有檢查。
pub type PresenceCheck = Rc<dyn Fn(Vec<Target>, &App) -> Task<Vec<Presence>>>;

/// 把要求交給常駐程式，結果是有沒有送到。
pub type SendRequest = Rc<dyn Fn(Request, &App) -> Task<bool>>;

/// 把匯入檔的圖示（檔名與內容）存進 custom-icons；不能用的略過。
pub type WriteIcons = Rc<dyn Fn(Vec<(String, Vec<u8>)>, &App) -> Task<()>>;

/// 畫面下方的提示。
#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    /// 按「復原」要做的事。
    pub undo: Option<Undo>,
    /// 按鈕改成打開捷徑資料夾。
    pub offers_folder: bool,
}

impl Notice {
    pub fn new(text: String) -> Self {
        Self { text, undo: None, offers_folder: false }
    }
}

#[derive(Clone, Debug)]
pub enum Undo {
    Group(String, RemovedGroup),
    Item(RemovedItem),
    Import(Box<Replaced>),
}

/// 匯入前的內容。
#[derive(Clone, Debug)]
pub struct Replaced {
    groups: Value,
    /// None 是匯入時設定沒有存成，不用換回去。
    settings: Option<Vec<Change>>,
}

/// 改動沒有存成的原因。
struct NotSaved {
    reason: String,
    /// 還沒存的改動因此不見時要說的整句話。
    text: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// 群組、項目或選擇變了，要重畫。改名不會通知，因為名稱欄正在使用。
    Changed,
    /// 只有圖示變了；各列都還在，不必重畫。
    IconsChanged,
    /// 釘選的狀態，或能不能改它，可能變了。
    PinChanged,
    /// 找不到的項目變了；各列都還在，不必重畫。
    PresenceChanged,
    /// 這些目標原本找不到，現在在了；圖示要重新載入。
    Returned(Vec<Target>),
    /// 快捷鍵，或它能不能用、有沒有通知到常駐程式，變了；各列都還在，不必重畫。
    HotkeysChanged,
    /// 匯入或復原匯入剛寫了 settings.json，要重讀。
    SettingsWritten,
    Noticed(Notice),
    /// 已經不等之後才釘選成功的群組。
    PinnedLate(String),
}

/// 建立 groups.json 的結果。
#[derive(Debug, PartialEq, Eq)]
pub enum Created {
    Saved,
    /// 已經有檔案，沒有動它，改成載入那一份。
    AlreadyThere,
    Failed(String),
}

struct IconChange {
    number: usize,
    group: String,
    item: Option<Item>,
    index: usize,
    import: Import,
    /// 抓回來的網站圖示存成的暫存檔，用完要刪掉；這種圖示不能用時不提示。
    fetched: Option<PathBuf>,
}

impl IconChange {
    fn remove_fetched_file(&self) {
        if let Some(file) = &self.fetched {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub struct Session {
    files: Files,
    taskbar: Rc<dyn Taskbar>,
    is_foreground: Rc<dyn Fn(&App) -> bool>,
    shortcuts: ShortcutUpdater,
    document: Option<GroupDocument>,
    watch: Option<Watch>,
    groups: Rc<Vec<Group>>,
    selected: Option<String>,
    pin: PinState,
    built: Option<ShortcutContent>,
    has_shortcut: bool,
    presence: Option<PresenceCheck>,
    /// 最近一次檢查查到找不到的目標；還沒查完時是上一次的。
    missing: HashSet<Target>,
    /// 最近一次送去檢查的目標。
    checked: Vec<Target>,
    presence_checks: usize,
    resident: Option<SendRequest>,
    /// 有效的快捷鍵與群組的 id，還沒存檔的也算。
    hotkeys: Vec<(String, Hotkey)>,
    /// 檔案裡有效的快捷鍵：載入時的，或上次存檔後的。
    saved_hotkeys: Vec<(String, Hotkey)>,
    /// 最近一次通知常駐程式沒有送到，它用的還是舊的快捷鍵。
    unreached: bool,
    refreshes: usize,
    /// 常駐程式註冊不成的快捷鍵，照它寫的狀態檔。
    unavailable: Vec<Unavailable>,
    status_watch: Option<Watch>,
    icon_changes: Vec<IconChange>,
    icon_number: usize,
    icon_wait: Duration,
    save_timer: Option<Task<()>>,
    /// 整份換掉過幾次，包含復原。
    replacements: usize,
    next_check: Option<Task<()>>,
    after_pinning: Option<Task<()>>,
    pin_checks: usize,
    pinning: Option<String>,
    unpinning: bool,
    just_pinned: Option<(String, Instant)>,
    follow_from: Option<Instant>,
    followed: bool,
    closed: bool,
}

impl EventEmitter<Event> for Session {}

impl Session {
    /// is_foreground 是設定視窗是不是在前景。
    pub fn new(files: Files, taskbar: Rc<dyn Taskbar>, is_foreground: Rc<dyn Fn(&App) -> bool>) -> Self {
        Self {
            shortcuts: ShortcutUpdater::new(files.clone()),
            files,
            taskbar,
            is_foreground,
            document: None,
            watch: None,
            groups: Rc::default(),
            selected: None,
            pin: PinState::Unknown,
            built: None,
            has_shortcut: false,
            presence: None,
            missing: HashSet::new(),
            checked: Vec::new(),
            presence_checks: 0,
            resident: None,
            hotkeys: Vec::new(),
            saved_hotkeys: Vec::new(),
            unreached: false,
            refreshes: 0,
            unavailable: Vec::new(),
            status_watch: None,
            icon_changes: Vec::new(),
            icon_number: 0,
            icon_wait: Duration::ZERO,
            save_timer: None,
            replacements: 0,
            next_check: None,
            after_pinning: None,
            pin_checks: 0,
            pinning: None,
            unpinning: false,
            just_pinned: None,
            follow_from: None,
            followed: false,
            closed: false,
        }
    }

    /// 照檔案的順序，還沒放 App 的也在內；設定檔有錯時是空的。
    pub fn groups(&self) -> &Rc<Vec<Group>> {
        &self.groups
    }

    /// 有任何一項時不能編輯。
    pub fn errors(&self) -> &[String] {
        self.document.as_ref().map_or(&[], |document| &document.errors)
    }

    /// 開啟檔案之前是想要選到的群組；沒有任何群組時是 None。
    pub fn selected_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn selected(&self) -> Option<&Group> {
        self.find(self.selected.as_deref()?)
    }

    fn find(&self, group: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == group)
    }

    /// 指定怎麼檢查項目還在不在；沒有指定時不檢查，也就沒有標記。已經載入群組的話馬上查一次。
    pub fn use_presence_check(&mut self, check: PresenceCheck, cx: &mut Context<Self>) {
        self.presence = Some(check);
        if self.document.is_some() {
            self.check_presence(cx);
        }
    }

    /// 這個項目指到的檔案或 App 找不到了。還沒查完的不算。
    pub fn is_missing(&self, item: &Item) -> bool {
        self.missing.contains(&item.target)
    }

    pub fn has_missing(&self, group: &Group) -> bool {
        group.items.iter().any(|item| self.is_missing(item))
    }

    /// 指定怎麼通知常駐程式；沒有指定時不通知。
    pub fn use_resident(&mut self, send: SendRequest) {
        self.resident = Some(send);
    }

    /// 這個群組有效的快捷鍵，還沒存檔的也算。停用時沒有；手寫重複時後面那個群組沒有。
    pub fn hotkey(&self, group: &str) -> Option<Hotkey> {
        self.hotkeys.iter().find(|(id, _)| id == group).map(|(_, hotkey)| *hotkey)
    }

    /// 除了 group 以外的群組有效的快捷鍵與群組的名稱，還沒存檔的也算；錄製時用來當場看有沒有重複。
    pub fn hotkeys_of_others(&self, group: &str) -> Vec<(Hotkey, String)> {
        let name = |id: &String| self.find(id).map_or_else(|| id.clone(), |owner| owner.name.clone());
        self.hotkeys.iter().filter(|(id, _)| id != group).map(|(id, hotkey)| (*hotkey, name(id))).collect()
    }

    /// 這個群組存著的快捷鍵，用來顯示：停用或和別的群組重複而無效時也有，還沒存檔的也算。
    pub fn stored_hotkey(&self, group: &str) -> Option<Hotkey> {
        self.document.as_ref()?.stored_hotkey(group)
    }

    /// 這個群組的快捷鍵有沒有啟用；沒設過的是啟用。
    pub fn is_hotkey_enabled(&self, group: &str) -> bool {
        self.document.as_ref().is_none_or(|document| document.is_hotkey_enabled(group))
    }

    /// 啟用中、但是存著的快捷鍵已經被前面的群組有效使用而沒有作用時，那個群組的名稱。
    pub fn hotkey_taken_by(&self, group: &str) -> Option<String> {
        if !self.is_hotkey_enabled(group) || self.hotkey(group).is_some() {
            return None;
        }
        let stored = self.stored_hotkey(group)?;
        self.hotkeys_of_others(group).into_iter().find(|(used, _)| *used == stored).map(|(_, name)| name)
    }

    /// 設定群組的快捷鍵並啟用，None 是清除，不影響有沒有啟用；有改到就馬上存檔，常駐程式才會跟著換。別的群組已經用了同一組時不改。
    pub fn set_hotkey(&mut self, group: &str, hotkey: Option<Hotkey>, cx: &mut Context<Self>) -> HotkeyResult {
        self.change_hotkey(|document| document.set_hotkey(group, hotkey), cx)
    }

    /// 啟用或停用群組的快捷鍵，存著的組合不變；有改到就馬上存檔。啟用時別的群組已經用了同一組就不改。
    pub fn set_hotkey_enabled(&mut self, group: &str, enabled: bool, cx: &mut Context<Self>) -> HotkeyResult {
        self.change_hotkey(|document| document.set_hotkey_enabled(group, enabled), cx)
    }

    fn change_hotkey(&mut self, change: impl FnOnce(&mut GroupDocument) -> HotkeyResult, cx: &mut Context<Self>) -> HotkeyResult {
        let Some(document) = &mut self.document else { return HotkeyResult::NoGroup };
        let result = change(document);
        if result == HotkeyResult::Changed {
            self.edited(cx);
            cx.emit(Event::HotkeysChanged);
            self.save_now(cx);
        }
        result
    }

    /// 常駐程式註冊不成這個群組現在的快捷鍵，例如別的程式先用了。狀態檔列的是另一組時不算。
    pub fn hotkey_is_unavailable(&self, group: &str) -> bool {
        self.hotkey(group).is_some_and(|hotkey| self.unavailable.iter().any(|one| one.group == group && one.hotkey == hotkey))
    }

    /// 快捷鍵已經存檔，但是最近一次沒有通知到常駐程式。
    pub fn hotkeys_unreached(&self) -> bool {
        self.unreached
    }

    fn read_hotkey_status(&mut self, cx: &mut Context<Self>) {
        let unavailable = hotkey::read_status(&self.files.hotkeys);
        if unavailable != self.unavailable {
            self.unavailable = unavailable;
            cx.emit(Event::HotkeysChanged);
        }
    }

    /// 剛存檔之後呼叫：有效的快捷鍵和存檔前不同，或上次沒有通知到，就請常駐程式重新註冊。
    fn tell_resident_about_hotkeys(&mut self, cx: &mut Context<Self>) {
        let saved = self.document.as_ref().map(GroupDocument::hotkeys).unwrap_or_default();
        let changed = std::mem::replace(&mut self.saved_hotkeys, saved.clone()) != saved;
        if changed || self.unreached {
            self.refresh_resident(cx);
        }
    }

    fn refresh_resident(&mut self, cx: &mut Context<Self>) {
        let Some(send) = self.resident.clone() else { return };
        // 等待時又送了一次的話，只看最後那一次的結果。
        self.refreshes += 1;
        let (number, sent) = (self.refreshes, send(Request::Refresh, cx));
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |session, cx| {
                if number == session.refreshes && session.unreached == sent {
                    session.unreached = !sent;
                    cx.emit(Event::HotkeysChanged);
                }
            });
        })
        .detach();
    }

    /// 所有群組的目標，照順序，重複的只留一個。
    fn targets(&self) -> Vec<Target> {
        let mut seen = HashSet::new();
        let all = self.groups.iter().flat_map(|group| &group.items).map(|item| &item.target);
        all.filter(|target| seen.insert(*target)).cloned().collect()
    }

    /// 在背景重新檢查每個項目還在不在；查完之前標記維持原樣，畫面照常可以操作。
    pub fn check_presence(&mut self, cx: &mut Context<Self>) {
        let Some(check) = self.presence.clone().filter(|_| !self.closed) else { return };
        // 等待時又查了一次的話，只用最後那一次的結果。
        self.presence_checks += 1;
        let (number, targets) = (self.presence_checks, self.targets());
        self.checked = targets.clone();
        let found = check(targets.clone(), cx);
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |session, cx| {
                if session.closed || number != session.presence_checks {
                    return;
                }
                let (mut missing, mut returned) = (HashSet::new(), Vec::new());
                for (target, found) in targets.into_iter().zip(found) {
                    match found {
                        Presence::Missing => drop(missing.insert(target)),
                        Presence::Present if session.missing.contains(&target) => returned.push(target),
                        Presence::Present | Presence::Unchecked => {}
                    }
                }
                if !returned.is_empty() {
                    cx.emit(Event::Returned(returned));
                }
                if missing != session.missing {
                    session.missing = missing;
                    cx.emit(Event::PresenceChanged);
                }
            });
        })
        .detach();
    }

    /// 找不到的項目改成使用者選的檔案 file；名稱、圖示、管理員設定與位置都不變。群組裡已經有這個檔案時不改並提示。
    /// 選檔案時群組可能又改了，所以再找一次位置；已經不在就不改。item 與 index 是選檔案之前的。
    pub fn relocate_item(&mut self, group: &str, item: &Item, index: usize, file: &Path, cx: &mut Context<Self>) {
        let Some(at) = self.find(group).and_then(|now| place_of(now, item, index)) else { return };
        let Some(document) = &mut self.document else { return };
        match document.set_target(group, at, &Target::Path(file.to_string_lossy().into_owned())) {
            SetResult::Changed => {
                self.edited(cx);
                cx.emit(Event::Changed);
            }
            SetResult::AlreadyThere => self.notify(Texts::current().already_in_group(), cx),
            SetResult::NoItem => {}
        }
    }

    /// 選到的群組是否釘選在工作列上；還在查的時候也是不知道。
    pub fn pin(&self) -> PinState {
        self.pin
    }

    /// Windows 能不能由程式請求釘選；不能時要請使用者自己從捷徑釘選。
    pub fn can_request_pin(&self) -> bool {
        self.taskbar.is_supported()
    }

    pub fn pins_directly(&self) -> bool {
        self.taskbar.is_supported() && self.taskbar.is_direct()
    }

    /// 可以由這裡請求釘選：除了 Windows 要支援，還要有開始功能表的位置。
    pub fn can_put_on_taskbar(&self) -> bool {
        self.can_request_pin() && self.files.start_menu.is_some()
    }

    /// 選到的群組正在請 Windows 釘選。
    pub fn is_pinning(&self) -> bool {
        !self.unpinning && self.pinning.is_some() && self.pinning == self.selected
    }

    fn selected_has_apps(&self) -> bool {
        self.selected().is_some_and(|group| !group.items.is_empty())
    }

    /// 現在能不能勾選或取消「顯示在工作列」。同時只能有一個請求，所以別組在請求時也不能。
    pub fn can_change_pin(&self) -> bool {
        self.can_put_on_taskbar() && self.pinning.is_none() && self.pin != PinState::Unknown && self.selected_has_apps()
    }

    /// 捷徑已經做好，而且確定還沒釘選。
    pub fn can_pin(&self) -> bool {
        self.pin == PinState::NotPinned && self.has_shortcut && self.selected_has_apps()
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.start_watching(cx);
        self.read_hotkey_status(cx);
        self.load(cx);
        self.built = Some(ShortcutContent::of(&self.groups));
        self.rename_settings_shortcut(false, cx);
    }

    fn start_watching(&mut self, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let watch = Watch::file(&self.files.groups, cx, move |cx| {
            let _ = this.update(cx, |session, cx| session.check_file(cx));
        });
        self.watch = watch.inspect_err(|error| error_log::write(error)).ok();
        let this = cx.weak_entity();
        let status = Watch::file(&self.files.hotkeys, cx, move |cx| {
            let _ = this.update(cx, |session, cx| session.read_hotkey_status(cx));
        });
        self.status_watch = status.inspect_err(|error| error_log::write(error)).ok();
    }

    /// Texts::current() 剛換成別的語言、畫面也更新了：錯誤改用新的語言，再換設定捷徑的名稱。
    pub fn language_changed(&mut self, cx: &mut Context<Self>) {
        if self.document.is_none() || self.closed {
            return;
        }
        // 錯誤的文字在載入時就決定了。這時沒有可以編輯的東西，重新載入不會丟掉改動。
        if !self.errors().is_empty() {
            self.load(cx);
        }
        // 重建捷徑時不能用還沒存的名稱。沒有存成時原因已經通知了，內容也回到檔案的。
        self.save_now(cx);
        self.rename_settings_shortcut(true, cx);
    }

    /// 歡迎畫面用：建立 groups.json 並開始做捷徑。空的清單也會建立檔案。
    pub fn create(&mut self, groups: &[Group], cx: &mut Context<Self>) -> Created {
        let content = suggestions::file_content(groups);
        let written = safe_file::retry_while_busy(|| safe_file::write_new(&self.files.groups, content.as_bytes()));
        if let Err(error) = &written
            && !self.files.groups.exists()
        {
            error_log::write(error);
            return Created::Failed(safe_file::reason(error));
        }
        self.load(cx);
        if written.is_ok() {
            self.update_shortcuts(cx);
            Created::Saved
        } else {
            self.built = Some(ShortcutContent::of(&self.groups));
            Created::AlreadyThere
        }
    }

    /// 不等正在進行的釘選請求，它的捷徑也留著：使用者之後仍然可能按「是」。
    pub fn close(&mut self) {
        self.closed = true;
        self.watch = None;
        self.status_watch = None;
        self.next_check = None;
        self.after_pinning = None;
    }

    /// 找不到這一組時維持原本的選擇。
    pub fn select(&mut self, group: &str, cx: &mut Context<Self>) {
        if self.document.is_none() {
            self.selected = Some(group.into());
        } else if self.selected.as_deref() != Some(group) && self.find(group).is_some() {
            self.change_selection(Some(group.into()), cx);
        }
    }

    pub fn add_group(&mut self, cx: &mut Context<Self>) {
        let name = Texts::current().new_group_name();
        let names: HashSet<_> = self.groups.iter().map(|g| g.name.as_str()).collect();
        let mut candidates = std::iter::once(name.clone()).chain((2..).map(|number| format!("{name} {number}")));
        let free = candidates.find(|name| !names.contains(name.as_str())).expect("數字用不完");
        if let Some(id) = self.document.as_mut().and_then(|document| document.add_group(&free)) {
            self.edited(cx);
            self.change_selection(Some(id), cx);
        }
    }

    pub fn rename_group(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.edit(|document, group| document.rename_group(group, name)) {
            self.edited(cx);
        }
    }

    /// 改選到的群組；沒有選到或沒有改到時是 false。
    fn edit(&mut self, change: impl FnOnce(&mut GroupDocument, &str) -> bool) -> bool {
        let (Some(document), Some(group)) = (&mut self.document, &self.selected) else { return false };
        change(document, group)
    }

    /// 改完群組名稱、離開欄位後呼叫。
    pub fn group_renamed(&mut self, cx: &mut Context<Self>) {
        if self.pin == PinState::Pinned {
            self.notify(Texts::current().pin_again_to_rename(), cx);
        }
    }

    pub fn remove_group(&mut self, cx: &mut Context<Self>) {
        let Some(group) = self.selected().cloned() else { return };
        let Some(removed) = self.document.as_mut().and_then(|document| document.remove_group(&group.id)) else { return };
        let texts = Texts::current();
        let pinned = self.pin == PinState::Pinned;
        let text = if pinned { texts.pinned_group_deleted(&group.name) } else { texts.group_deleted(&group.name) };
        self.edited(cx);
        let next = self.groups.get(removed.index.min(self.groups.len().saturating_sub(1))).map(|g| g.id.clone());
        self.change_selection(next, cx);
        cx.emit(Event::Noticed(Notice { text, undo: Some(Undo::Group(group.id, removed)), offers_folder: false }));
    }

    pub fn undo(&mut self, undo: &Undo, cx: &mut Context<Self>) {
        if let Undo::Import(before) = undo {
            return self.undo_import(before, cx);
        }
        let Some(document) = &mut self.document else { return };
        match undo {
            Undo::Import(_) => {}
            Undo::Group(id, removed) => {
                if document.restore_group(removed) {
                    self.edited(cx);
                    self.change_selection(Some(id.clone()), cx);
                }
            }
            Undo::Item(removed) => match document.restore_item(removed) {
                AddResult::Added => {
                    self.edited(cx);
                    self.change_selection(Some(removed.group.clone()), cx);
                }
                // 移除後又加到滿，放不回去了。
                AddResult::Full => self.notify(dropped_files::not_added(1), cx),
                AddResult::AlreadyThere => self.notify(Texts::current().already_in_group(), cx),
                AddResult::NoGroup => {}
            },
        }
    }

    /* ---------- 匯出與匯入 ---------- */

    /// 要匯出的群組，還沒存檔的改動也在內；設定檔有錯時是 None。
    pub fn to_export(&self) -> Option<Value> {
        self.document.as_ref()?.to_export()
    }

    /// 整份換掉過幾次；等待的期間變了，就不能再用之前的群組與位置。
    pub fn replacements(&self) -> usize {
        self.replacements
    }

    /// 用匯入檔的內容換掉所有群組與設定，做完或停下來時都會通知。keep_admin 是 false 時不留下系統管理員的設定。
    /// 依序寫圖示、groups.json 與 settings.json；前面的沒有寫成就不寫後面的，圖示例外。
    pub fn import(&mut self, backup: Backup, keep_admin: bool, write_icons: WriteIcons, cx: &mut Context<Self>) -> Task<()> {
        let Backup { mut groups, settings, icons, .. } = backup;
        if !keep_admin {
            backup_file::remove_admin(&mut groups);
        }
        // 先看能不能存，不能就連圖示都不寫。
        if let Err(problem) = self.settle_changes(cx) {
            self.notify(Texts::current().not_imported(&problem), cx);
            return Task::ready(());
        }
        let written = write_icons(icons, cx);
        cx.spawn(async move |this, cx| {
            written.await;
            let _ = this.update(cx, |session, cx| {
                if session.closed {
                    return;
                }
                let refreshes = session.refreshes;
                session.replace_all(groups, &settings, cx);
                // 圖示檔可能剛放回來，常駐程式記住的是舊的；群組沒變時 groups.json 不會重寫，它看不出來。
                if session.refreshes == refreshes {
                    session.refresh_resident(cx);
                }
            });
        })
    }

    fn replace_all(&mut self, groups: Value, settings: &[Change], cx: &mut Context<Self>) {
        // 寫圖示的期間可能又有改動，例如剛抓到的網站圖示。
        let replaced = self.settle_changes(cx).and_then(|_| {
            let before = self.read_settings();
            Ok((before, self.replace_groups(groups, cx)?))
        });
        let (settings_before, groups) = match replaced {
            Ok(replaced) => replaced,
            Err(problem) => return self.notify(Texts::current().not_imported(&problem), cx),
        };
        let written = settings_before.and_then(|before| self.write_settings(settings, cx).map(|_| before));
        let (text, settings) = match written {
            Ok(before) => (Texts::current().imported(), Some(before.exported())),
            Err(error) => {
                let text = Texts::current().imported_groups_only(&safe_file::reason(&error));
                error_log::write(error);
                (text, None)
            }
        };
        let undo = Some(Undo::Import(Box::new(Replaced { groups, settings })));
        cx.emit(Event::Noticed(Notice { text, undo, offers_folder: false }));
    }

    fn undo_import(&mut self, before: &Replaced, cx: &mut Context<Self>) {
        if let Err(problem) = self.settle_changes(cx).and_then(|_| self.replace_groups(before.groups.clone(), cx)) {
            return self.notify(Texts::current().import_not_undone(&problem), cx);
        }
        let Some(settings) = &before.settings else { return };
        if let Err(error) = self.write_settings(settings, cx) {
            self.notify(Texts::current().only_groups_undone(&safe_file::reason(&error)), cx);
            error_log::write(error);
        }
    }

    /// 整份換掉之前：存好還沒寫入的改動，也不再等還在複製的圖示，它們是給現在的群組用的。不能換時是原因。
    fn settle_changes(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.write_groups(cx).map_err(|problem| problem.text)? {
            self.update_shortcuts(cx);
        }
        if !self.errors().is_empty() {
            return Err(Texts::current().groups_file_has_errors());
        }
        self.icon_changes.drain(..).for_each(|change| change.remove_fetched_file());
        Ok(())
    }

    /// 換掉所有群組並存檔，回傳原本的；存檔前一定會備份。沒有存成時檔案不變，結果是原因。
    fn replace_groups(&mut self, groups: Value, cx: &mut Context<Self>) -> Result<Value, String> {
        let before = self.document.as_mut().and_then(|document| document.replace_all(groups));
        let before = before.ok_or_else(|| Texts::current().groups_file_has_errors())?;
        self.write_groups(cx).map_err(|problem| problem.reason)?;
        self.replacements += 1;
        self.read_document();
        if self.selected().is_none() {
            self.change_selection(self.groups.first().map(|group| group.id.clone()), cx);
        } else {
            cx.emit(Event::Changed);
            self.check_pin(cx);
        }
        self.check_presence(cx);
        // 名稱與圖示的檔名沒變時，圖示檔也可能是剛放回來的。
        self.built = None;
        self.update_shortcuts(cx);
        Ok(before)
    }

    fn read_settings(&self) -> io::Result<Settings> {
        // 先確定讀得到，才不會把讀不到的當成預設值。
        safe_file::retry_while_busy(|| safe_file::read_or_none(&self.files.settings))?;
        let in_use = windows::Win32::Foundation::ERROR_SHARING_VIOLATION.0 as i32;
        settings::try_load(&self.files.settings).ok_or_else(|| io::Error::from_raw_os_error(in_use))
    }

    /// 備份現在的 settings.json 再改這幾欄。
    fn write_settings(&mut self, changes: &[Change], cx: &mut Context<Self>) -> io::Result<()> {
        settings::save_all(&self.files.settings, changes)?;
        // 語言可能換了，接著的提示就要用新的。
        if let Some(now) = settings::try_load(&self.files.settings) {
            Texts::use_language(now.language);
        }
        cx.emit(Event::SettingsWritten);
        Ok(())
    }

    pub fn add_apps(&mut self, items: &[Item], cx: &mut Context<Self>) {
        if let Some(group) = self.selected.clone() {
            self.add_to(&group, items, cx);
        }
    }

    fn add_to(&mut self, group: &str, items: &[Item], cx: &mut Context<Self>) {
        let Some(document) = &mut self.document else { return };
        let message = dropped_files::add(document, group, items);
        self.edited(cx);
        cx.emit(Event::Changed);
        if let Some(message) = message {
            self.notify(message, cx);
        }
    }

    /// 加到指定的群組，不管現在選到哪一組；那一組已經不在時不加入並提示。
    pub fn add_files(&mut self, group: &Group, paths: &[String], cx: &mut Context<Self>) {
        if self.find(&group.id).is_some() {
            let items: Vec<_> = paths.iter().map(|path| to_item(path)).collect();
            self.add_to(&group.id, &items, cx);
        } else {
            self.notify(Texts::current().files_not_added(&group.name), cx);
        }
    }

    /// 把網站加到指定的群組。有加進去時回它的位置與存下來的樣子；已經有了、放滿了或群組不在時是 None，原因已經通知。
    pub fn add_site(&mut self, group: &str, site: &Item, cx: &mut Context<Self>) -> Option<(usize, Item)> {
        let before = self.find(group)?.items.len();
        self.add_to(group, std::slice::from_ref(site), cx);
        let items = &self.find(group)?.items;
        (items.len() > before).then(|| (before, items[before].clone()))
    }

    pub fn rename_item(&mut self, index: usize, name: &str, cx: &mut Context<Self>) {
        if self.edit(|document, group| document.rename_item(group, index, name)) {
            self.edited(cx);
        }
    }

    /// 設定要不要永遠以系統管理員身分啟動，沒有改到時回 false。
    pub fn set_admin(&mut self, index: usize, admin: bool, cx: &mut Context<Self>) -> bool {
        let changed = self.edit(|document, group| document.set_admin(group, index, admin));
        if changed {
            self.edited(cx);
        }
        changed
    }

    /// 把群組或其中一個 App 的圖示換成使用者選的檔案。不能用時通知，原本的圖示不變。
    /// 複製圖片時群組可能又改了，所以複製完再找一次位置；已經不在就不換。
    /// item 是 None 時換群組的圖示；index 是選檔案時 App 的位置。
    pub fn change_icon(&mut self, group: &str, item: Option<Item>, index: usize, file: &Path, cx: &mut Context<Self>) {
        self.import_icon(group, item, index, file, false, cx);
    }

    /// 網站的圖示抓回來了：file 是暫存檔，這裡用完會刪掉。和使用者自己選圖片走同一條路，但不能用時不提示。
    /// 等待時使用者已經自己選了圖片，或那一項已經不在，就不換。
    pub fn use_site_icon(&mut self, group: &str, item: Item, index: usize, file: &Path, cx: &mut Context<Self>) {
        let now = self.find(group).and_then(|group| group.items.iter().find(|now| now.target == item.target));
        let has_none = now.is_some_and(|now| now.icon.is_none());
        let is_changing = self.icon_changes.iter().any(|c| c.group == group && c.item.as_ref().is_some_and(|i| i.target == item.target));
        if self.closed || !has_none || is_changing {
            let _ = std::fs::remove_file(file);
            return;
        }
        self.import_icon(group, Some(item), index, file, true, cx);
    }

    fn import_icon(&mut self, group: &str, item: Option<Item>, index: usize, file: &Path, fetched: bool, cx: &mut Context<Self>) {
        self.icon_number += 1;
        let (number, (import, copied)) = (self.icon_number, self.shortcuts.import_icon(file));
        let fetched = fetched.then(|| file.to_path_buf());
        self.icon_changes.push(IconChange { number, group: group.into(), item, index, import, fetched });
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        cx.spawn(async move |this, cx| {
            let _ = copied.await;
            let _ = this.update(cx, |session, cx| {
                // 關閉視窗時已經先換好，或是後來按了恢復，就不在清單裡了。
                let Some(at) = session.icon_changes.iter().position(|change| change.number == number) else { return };
                let change = session.icon_changes.remove(at);
                change.remove_fetched_file();
                if session.closed {
                    return;
                }
                match change.import.take(Duration::ZERO) {
                    Some(Ok(icon)) => session.set_icon(&change.group, change.item.as_ref(), change.index, Some(&icon), cx),
                    result => {
                        if let Some(Err(error)) = result {
                            error_log::write(error);
                        }
                        if change.fetched.is_none() {
                            session.notify(Texts::current().icon_not_changed(&name), cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// 關閉視窗前呼叫：還在複製的圖片最多等 1 秒，複製好就換上，之後再存檔。
    pub fn finish_icon_changes(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        for change in std::mem::take(&mut self.icon_changes) {
            let result = change.import.take(left(ICON_TIMEOUT, started));
            if result.is_some() {
                change.remove_fetched_file();
            }
            match result {
                Some(Ok(icon)) => self.set_icon(&change.group, change.item.as_ref(), change.index, Some(&icon), cx),
                Some(Err(error)) => error_log::write(error),
                // 視窗可能因為沒有存成而留著，複製好時再換。
                None => self.icon_changes.push(change),
            }
        }
        self.icon_wait = started.elapsed();
    }

    /// 恢復原本的圖示；參數和 change_icon 相同。
    pub fn restore_icon(&mut self, group: &str, item: Option<&Item>, index: usize, cx: &mut Context<Self>) {
        // 還在複製的圖片不能在恢復之後又換上。
        let is_other = |c: &IconChange| c.group != group || c.item.as_ref().map(|i| &i.target) != item.map(|i| &i.target);
        self.icon_changes.iter().filter(|c| !is_other(c)).for_each(IconChange::remove_fetched_file);
        self.icon_changes.retain(is_other);
        self.set_icon(group, item, index, None, cx);
    }

    fn set_icon(&mut self, group: &str, item: Option<&Item>, index: usize, icon: Option<&str>, cx: &mut Context<Self>) {
        let Some(now) = self.find(group) else { return };
        let at = item.map(|item| place_of(now, item, index));
        let Some(document) = &mut self.document else { return };
        let changed = match at {
            None => document.set_group_icon(group, icon),
            Some(Some(at)) => document.set_item_icon(group, at, icon),
            Some(None) => false,
        };
        if changed {
            self.edited(cx);
            cx.emit(Event::IconsChanged);
        }
    }

    /// to 是移動後的位置。位置超出範圍或沒有移動時回 false。
    pub fn move_item(&mut self, from: usize, to: usize, cx: &mut Context<Self>) -> bool {
        let moved = from != to && self.edit(|document, group| document.move_item(group, from, to));
        if moved {
            self.edited(cx);
            cx.emit(Event::Changed);
        }
        moved
    }

    pub fn remove_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(group) = self.selected() else { return };
        let (id, Some(name)) = (group.id.clone(), group.items.get(index).map(|item| item.name.clone())) else { return };
        let Some(removed) = self.document.as_mut().and_then(|document| document.remove_item(&id, index)) else { return };
        self.edited(cx);
        cx.emit(Event::Changed);
        let text = Texts::current().app_removed(&name);
        cx.emit(Event::Noticed(Notice { text, undo: Some(Undo::Item(removed)), offers_folder: false }));
    }

    /// 把還沒存的改動寫進檔案。改動沒有存成而被放棄時回 false，原因已經通知。
    pub fn save_now(&mut self, cx: &mut Context<Self>) -> bool {
        match self.save(cx) {
            Some(written) => {
                if written {
                    self.update_shortcuts(cx);
                }
                true
            }
            None => false,
        }
    }

    /// 有沒有寫檔；沒有存成時是 None。
    fn save(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        self.write_groups(cx).map_err(|problem| self.notify(problem.text, cx)).ok()
    }

    /// 有沒有寫檔。沒有存成時已經重新載入檔案，還沒有通知。
    fn write_groups(&mut self, cx: &mut Context<Self>) -> Result<bool, NotSaved> {
        self.save_timer = None;
        match self.document.as_mut().map_or(SaveResult::Unchanged, GroupDocument::save) {
            SaveResult::Saved => {
                self.tell_resident_about_hotkeys(cx);
                Ok(true)
            }
            SaveResult::Unchanged | SaveResult::Locked => Ok(false),
            SaveResult::ChangedElsewhere => {
                self.load(cx);
                let text = Texts::current().changed_elsewhere();
                Err(NotSaved { reason: text.clone(), text })
            }
            SaveResult::Failed { reason, error } => {
                error_log::write(error);
                self.load(cx);
                Err(NotSaved { text: Texts::current().not_saved(&reason), reason })
            }
        }
    }

    /// 等捷徑重建完，關閉視窗前要呼叫。時間到了還沒做完時回 false。
    pub fn wait_for_shortcuts(&self) -> bool {
        self.shortcuts.wait(SHORTCUT_TIMEOUT.saturating_sub(self.icon_wait))
    }

    #[cfg(test)]
    pub fn wait_for_all(&self, timeout: Duration) -> bool {
        self.shortcuts.wait(timeout)
    }

    /// 檔案的內容和載入時或自己上次存的不同時重新載入。
    pub fn check_file(&mut self, cx: &mut Context<Self>) {
        let Some(document) = &self.document else { return };
        let Ok(now) = safe_file::read_or_none(&self.files.groups) else { return self.try_again_later() };
        if document.is_up_to_date(now.as_deref()) {
            // 群組沒變，但檔案可能剛放回去或剛被刪掉。
            return self.check_presence(cx);
        }
        let editing = self.save_timer.is_some();
        self.load(cx);
        if editing {
            self.notify(Texts::current().changed_elsewhere(), cx);
        }
    }

    fn try_again_later(&self) {
        if let Some(watch) = &self.watch {
            watch.try_again_later();
        }
    }

    /// 重新查選到的群組有沒有釘選。
    pub fn check_pin(&mut self, cx: &mut Context<Self>) {
        self.look_for_pin(false, cx);
    }

    /// 工作列釘選的登錄剛變動：現在查一次，接下來 2 秒內再多查幾次。
    pub fn taskbar_changed(&mut self, cx: &mut Context<Self>) {
        if !self.closed {
            self.follow_taskbar(cx);
            self.look_for_pin(true, cx);
        }
    }

    /// 從現在起算 2 秒，每次查完都再排下一次。第一次由呼叫的人查。
    fn follow_taskbar(&mut self, cx: &App) {
        (self.follow_from, self.followed) = (Some(cx.background_executor().now()), false);
    }

    fn look_after(&self, delay: Duration, cx: &mut Context<Self>) -> Option<Task<()>> {
        Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |session, cx| session.look_for_pin(true, cx));
        }))
    }

    // 不因為結果變了就提前停：工作列可能短暫查不到按鈕，後面的查詢才能更正。
    fn plan_next_check(&mut self, cx: &mut Context<Self>) {
        // 第一次就查到逾時的話，時間已經過了，還是要再查一次。
        let Some(from) = self.follow_from else { return };
        if self.followed && cx.background_executor().now() - from >= FOLLOW_TIME {
            return;
        }
        self.followed = true;
        self.next_check = self.look_after(FOLLOW_INTERVAL, cx);
    }

    /// keep_known：查到不知道時維持原本的狀態。不是使用者的動作引起的查詢才用，勾選才不會無緣無故消失或停用。
    fn look_for_pin(&mut self, keep_known: bool, cx: &mut Context<Self>) {
        // 計時器可能在關閉之前就排入了。
        if self.closed {
            return;
        }
        self.pin_checks += 1;
        // 這一次查完才排下一次，查得慢時結果才不會被下一次蓋掉。
        self.next_check = None;
        let (check, started) = (self.pin_checks, cx.background_executor().now());
        let search = self.selected().map(|group| (self.taskbar.state(&group.id, cx), self.shortcuts.has_shortcut(&group.id)));
        cx.spawn(async move |this, cx| {
            let (pin, has_shortcut) = match search {
                Some((pin, shortcut)) => {
                    let has_shortcut = shortcut.await.unwrap_or_default();
                    (pin.await, has_shortcut)
                }
                None => (PinState::Unknown, false),
            };
            let _ = this.update(cx, |session, cx| session.pin_found(check, started, pin, has_shortcut, keep_known, cx));
        })
        .detach();
    }

    fn pin_found(&mut self, check: usize, started: Instant, mut pin: PinState, has_shortcut: bool, keep_known: bool, cx: &mut Context<Self>) {
        // 等待時又查了一次，例如選了別的群組，由那一次接著做。
        if self.closed || check != self.pin_checks {
            return;
        }
        self.plan_next_check(cx);
        // 請求進行中查到的可能還是舊的，結束後會再查。
        if self.is_pinning() {
            return;
        }
        let just_pinned = self.just_pinned.as_ref().filter(|(group, _)| Some(group) == self.selected.as_ref()).map(|(_, at)| *at);
        match just_pinned {
            Some(_) if pin == PinState::Pinned => {
                // 工作列已經更新，之後查到沒有釘選就是真的取消了。
                self.just_pinned = None;
                self.after_pinning = None;
            }
            Some(at) if started - at < TASKBAR_DELAY => {
                pin = PinState::Pinned;
                // 也可能是使用者剛釘上就取消，等到可以相信工作列時再查一次。
                let left = TASKBAR_DELAY.saturating_sub(cx.background_executor().now() - at);
                self.after_pinning = self.look_after(left, cx);
            }
            _ if pin == PinState::Unknown && keep_known => pin = self.pin,
            _ => {}
        }
        (self.pin, self.has_shortcut) = (pin, has_shortcut);
        cx.emit(Event::PinChanged);
    }

    /// 請 Windows 把選到的群組釘選到工作列，由使用者確認。沒有成功時通知原因。
    pub fn request_pin(&mut self, cx: &mut Context<Self>) {
        if self.can_change_pin()
            && self.pin != PinState::Pinned
            && let Some(group) = self.selected().cloned()
        {
            self.request_pin_for(&group, Texts::no_answer_from_windows, cx).detach();
        }
    }

    /// 請 Windows 釘選一個群組，不管選到哪一組，回傳有沒有成功。同時只能有一個請求，由呼叫的人確認。
    /// no_answer 是使用者太久沒有回應時的提示；之後才成功時發出 PinnedLate。
    pub fn request_pin_for(&mut self, group: &Group, no_answer: fn(Texts) -> String, cx: &mut Context<Self>) -> Task<bool> {
        self.pinning = Some(group.id.clone());
        cx.emit(Event::PinChanged);
        let group = group.clone();
        cx.spawn(async move |this, cx| {
            let pinned = Self::pin_group(&this, group, no_answer, cx).await.unwrap_or(false);
            let _ = this.update(cx, |session, cx| {
                session.pinning = None;
                if !session.closed {
                    cx.emit(Event::PinChanged);
                    session.check_pin(cx);
                }
            });
            pinned
        })
    }

    /// session 已經不在時是 None。
    async fn pin_group(this: &gpui_kit::WeakEntity<Self>, group: Group, no_answer: fn(Texts) -> String, cx: &mut gpui_kit::AsyncApp) -> Option<bool> {
        let id = &group.id;
        // 改動沒有存成或捷徑沒有做好時，原因已經通知了。
        let built = this.update(cx, |session, cx| session.save(cx).map(|_| session.rebuild_shortcuts(Some(id), cx))).ok()?;
        let Some(built) = built else { return Some(false) };
        if !built.await.unwrap_or(false) {
            Self::take_back(this, id, cx).await;
            return Some(false);
        }
        // 等待時可能又選了別的群組、改了名稱或刪除這一組，所以都用 id 找現在的內容。設定檔暫時有錯時還不算刪除。
        let taskbar = this.read_with(cx, |session, _| session.taskbar.clone()).ok()?;
        let can_ask = |cx: &mut gpui_kit::AsyncApp| {
            this.read_with(cx, |session, cx| {
                !session.closed && (!session.errors().is_empty() || session.find(id).is_some()) && (session.is_foreground)(cx)
            })
            .unwrap_or(false)
        };
        let answer = pin_request::ask(taskbar, id, can_ask, cx).await;
        let pinned = matches!(answer, Answer::Pinned);
        if this.read_with(cx, |session, _| session.closed).ok()? {
            return Some(pinned);
        }
        let current_name = |session: &Self| {
            session.find(id).map(|g| g.name.clone()).or_else(|| (!session.errors().is_empty()).then(|| group.name.clone()))
        };
        match answer {
            Answer::Pinned => this.update(cx, |session, cx| session.mark_pinned(id, cx)).ok()?,
            Answer::NotPinned => {
                Self::take_back(this, id, cx).await;
                this.update(cx, |session, cx| {
                    if let Some(name) = current_name(session) {
                        session.notify_not_pinned(&name, Texts::current().not_pinned(&name), cx);
                    }
                })
                .ok()?;
            }
            Answer::None(request) => this
                .update(cx, |session, cx| {
                    session.wait_for_late_answer(id.clone(), request, cx);
                    if let Some(name) = current_name(session) {
                        session.notify_not_pinned(&name, no_answer(Texts::current()), cx);
                    }
                })
                .ok()?,
        }
        Some(pinned)
    }

    /// 歡迎畫面用：查一個群組有沒有釘選。查到不知道就再查，超過 5 秒當成還沒有。
    pub fn is_pinned(&self, group: &str, cx: &mut Context<Self>) -> Task<bool> {
        let (taskbar, group) = (self.taskbar.clone(), group.to_string());
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let search = async {
                loop {
                    let state = cx.update(|cx| taskbar.state(&group, cx)).await;
                    if state != PinState::Unknown {
                        return state == PinState::Pinned;
                    }
                    executor.timer(FOLLOW_INTERVAL).await;
                    if this.read_with(cx, |session, _| session.closed).unwrap_or(true) {
                        return false;
                    }
                }
            };
            let timeout = executor.timer(SEARCH_TIMEOUT);
            futures::pin_mut!(search);
            match futures::future::select(search, timeout).await {
                futures::future::Either::Left((pinned, _)) => pinned,
                futures::future::Either::Right(_) => false,
            }
        })
    }

    /// 使用者取消勾選「顯示在工作列」時呼叫。Windows 沒有取消釘選的方法，或沒有成功時，說明怎麼自己取消。
    pub fn unpin(&mut self, cx: &mut Context<Self>) {
        if !self.pins_directly() {
            return self.notify(Texts::current().cannot_unpin(), cx);
        }
        let (true, Some(group)) = (self.can_change_pin(), self.selected.clone()) else { return };
        (self.pinning, self.unpinning) = (Some(group.clone()), true);
        cx.emit(Event::PinChanged);
        let taskbar = self.taskbar.clone();
        cx.spawn(async move |this, cx| {
            let unpinned = pin_request::unpin(taskbar, &group, cx).await;
            let _ = this.update(cx, |session, cx| {
                (session.pinning, session.unpinning) = (None, false);
                if session.closed {
                    return;
                }
                if unpinned {
                    if session.just_pinned.as_ref().is_some_and(|(id, _)| *id == group) {
                        session.just_pinned = None;
                    }
                    if session.selected.as_ref() == Some(&group) {
                        session.pin = PinState::NotPinned;
                    }
                    session.follow_taskbar(cx);
                } else {
                    session.notify(Texts::current().not_unpinned(), cx);
                }
                cx.emit(Event::PinChanged);
                session.check_pin(cx);
            });
        })
        .detach();
    }

    // 工作列更新較慢，先當成已經釘選。呼叫的人接著要查一次。
    fn mark_pinned(&mut self, group: &str, cx: &App) {
        self.just_pinned = Some((group.into(), cx.background_executor().now()));
        self.follow_taskbar(cx);
        if self.selected.as_deref() == Some(group) {
            self.pin = PinState::Pinned;
        }
    }

    fn wait_for_late_answer(&mut self, group: String, request: Task<io::Result<bool>>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // 已經不等了，失敗只要記下來。
            let pinned = or_log(request.await);
            let _ = this.update(cx, |session, cx| {
                if session.closed {
                    return;
                }
                if pinned {
                    session.mark_pinned(&group, cx);
                    cx.emit(Event::PinnedLate(group));
                }
                cx.emit(Event::PinChanged);
                session.check_pin(cx);
            });
        })
        .detach();
    }

    async fn take_back(this: &gpui_kit::WeakEntity<Self>, group: &str, cx: &mut gpui_kit::AsyncApp) {
        let Ok(done) = this.read_with(cx, |session, _| session.shortcuts.take_back(group)) else { return };
        // 要通知的是沒有釘選，多留一個捷徑不影響使用。
        if let Ok(Err(error)) = done.await {
            error_log::write(error);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.save_timer = None;
        // 改檔的那一邊也可能重畫了圖示，改回原樣時要真的重建。
        self.built = None;
        let document = GroupDocument::load(&self.files.groups);
        if let Some(problem) = &document.read_error {
            error_log::write(problem);
            self.try_again_later();
        }
        self.groups = Rc::new(document.groups());
        self.hotkeys = document.hotkeys();
        self.saved_hotkeys = self.hotkeys.clone();
        self.document = Some(document);
        // 設定檔暫時有錯時先記著，修好後才會回到同一組。
        if self.errors().is_empty() && self.selected().is_none() {
            self.selected = self.groups.first().map(|g| g.id.clone());
        }
        cx.emit(Event::Changed);
        self.check_pin(cx);
        self.check_presence(cx);
    }

    fn read_document(&mut self) {
        self.groups = Rc::new(self.document.as_ref().map(GroupDocument::groups).unwrap_or_default());
        self.hotkeys = self.document.as_ref().map(GroupDocument::hotkeys).unwrap_or_default();
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        self.read_document();
        // 有還沒查過的目標才查，也就是加了項目或重新指定之後；改名、調整順序與移除都不必。
        if self.targets().iter().any(|target| !self.checked.contains(target)) {
            self.check_presence(cx);
        }
        self.save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let _ = this.update(cx, |session, cx| session.save_now(cx));
        }));
    }

    fn change_selection(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        self.selected = group;
        // 查到之前不能沿用上一組的結果。
        self.pin = PinState::Unknown;
        cx.emit(Event::Changed);
        cx.emit(Event::PinChanged);
        self.check_pin(cx);
    }

    fn update_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.built.as_ref() == Some(&ShortcutContent::of(&self.groups)) {
            return;
        }
        let built = self.rebuild_shortcuts(None, cx);
        cx.spawn(async move |this, cx| {
            let _ = built.await;
            let _ = this.update(cx, |session, cx| session.check_pin(cx));
        })
        .detach();
    }

    /// pin 是要釘選的群組，它的捷徑也會放進開始功能表。失敗時是 false，原因已經通知。
    fn rebuild_shortcuts(&mut self, pin: Option<&str>, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let wanted = ShortcutContent::of(&self.groups);
        let icons_changed = self.built.as_ref().is_none_or(|built| built.icons != wanted.icons);
        self.built = Some(wanted);
        let updated = self.shortcuts.update(icons_changed, pin);
        let (sender, receiver) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let result = updated.await.unwrap_or_else(|_| Err(io::Error::from_raw_os_error(windows::Win32::Foundation::ERROR_OPERATION_ABORTED.0 as i32)));
            let done = result.is_ok();
            if let Err(error) = result {
                let _ = this.update(cx, |session, cx| {
                    // 下次存檔再試一次。
                    session.built = None;
                    session.shortcuts_failed(&error, cx);
                });
            }
            let _ = sender.send(done);
        })
        .detach();
        receiver
    }

    fn shortcuts_failed(&mut self, error: &io::Error, cx: &mut Context<Self>) {
        error_log::write(error);
        self.notify(Texts::current().shortcuts_not_updated(&safe_file::reason(error)), cx);
    }

    /// notify 是失敗時要不要提示；打開視窗時的那一次只寫進記錄檔。
    fn rename_settings_shortcut(&mut self, notify: bool, cx: &mut Context<Self>) {
        let renamed = self.shortcuts.rename_settings();
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = renamed.await {
                let _ = this.update(cx, |session, cx| {
                    if notify { session.shortcuts_failed(&error, cx) } else { error_log::write(&error) }
                });
            }
        })
        .detach();
    }

    /// 直接改工作列的做法沒有確認可以等，只能請使用者自己從捷徑釘選。
    fn notify_not_pinned(&self, name: &str, otherwise: String, cx: &mut Context<Self>) {
        cx.emit(Event::Noticed(if self.pins_directly() {
            Notice { text: Texts::current().not_pinned_open_folder(name), undo: None, offers_folder: true }
        } else {
            Notice::new(otherwise)
        }));
    }

    fn notify(&self, text: String, cx: &mut Context<Self>) {
        cx.emit(Event::Noticed(Notice::new(text)));
    }
}

/// item 現在在群組裡的位置。手寫的設定檔可以有重複的 App，所以先看原本的位置 index。
fn place_of(now: &Group, item: &Item, index: usize) -> Option<usize> {
    let same = |i: &usize| now.items.get(*i).is_some_and(|now| now.target == item.target);
    std::iter::once(index).chain(0..now.items.len()).find(same)
}

/// 會影響捷徑與群組圖示的內容：群組名稱、前四個 App 與自訂的圖示。空群組的捷徑只會留著或刪掉，所以只看 id。
#[derive(PartialEq)]
struct ShortcutContent {
    names: Vec<(String, String)>,
    icons: Vec<(String, Option<String>, Vec<(Target, Option<String>)>)>,
    empty: Vec<String>,
}

impl ShortcutContent {
    fn of(groups: &[Group]) -> Self {
        let used = || groups.iter().filter(|g| !g.items.is_empty());
        let icons = |g: &Group| g.items.iter().take(4).map(|i| (i.target.clone(), i.icon.clone())).collect();
        Self {
            names: used().map(|g| (g.id.clone(), g.name.clone())).collect(),
            icons: used().map(|g| (g.id.clone(), g.icon.clone(), icons(g))).collect(),
            empty: groups.iter().filter(|g| g.items.is_empty()).map(|g| g.id.clone()).collect(),
        }
    }
}
