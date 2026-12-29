//! 群組的全域快捷鍵：照設定檔向 Windows 註冊、按下時決定要做什麼，註冊不成的寫進狀態檔給設定視窗看。

use std::path::PathBuf;

use taskbarpop_core::config::{Config, Group};
use taskbarpop_core::hotkey::{self, Hotkey, Unavailable};
use taskbarpop_core::store::GroupStore;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::WM_HOTKEY;

/// Windows 給應用程式用的編號是 0 到 0xBFFF。
const LAST_ID: i32 = 0xBFFF;

/// 向 Windows 註冊的那一層；測試時換成假的。
pub trait Registrar {
    /// 回傳有沒有註冊成功，例如別的程式先用了就是 false。
    fn register(&mut self, id: i32, hotkey: Hotkey) -> bool;
    fn unregister(&mut self, id: i32);
}

/// 註冊在常駐程式的隱藏視窗上，按下時那個視窗會收到 WM_HOTKEY。要在建立視窗的執行緒呼叫。
pub struct OnWindow(pub HWND);

impl Registrar for OnWindow {
    fn register(&mut self, id: i32, hotkey: Hotkey) -> bool {
        // 按住不放時只算一次，才不會一直展開又收合。
        let mut modifiers = MOD_NOREPEAT;
        for (on, modifier) in [(hotkey.ctrl(), MOD_CONTROL), (hotkey.alt(), MOD_ALT), (hotkey.shift(), MOD_SHIFT)] {
            if on {
                modifiers |= modifier;
            }
        }
        unsafe { RegisterHotKey(Some(self.0), id, modifiers, hotkey.key().virtual_key()) }.is_ok()
    }

    fn unregister(&mut self, id: i32) {
        let _ = unsafe { UnregisterHotKey(Some(self.0), id) };
    }
}

/// 設定檔要的一組快捷鍵；id 是 None 代表註冊不成。
struct Wanted {
    group: String,
    hotkey: Hotkey,
    id: Option<i32>,
}

/// 目前註冊了哪些快捷鍵，各屬於哪個群組。
pub struct Hotkeys<R: Registrar> {
    registrar: R,
    status: PathBuf,
    /// 照設定檔的順序。
    wanted: Vec<Wanted>,
    last_id: i32,
    /// 狀態檔是不是已經寫成現在的內容；啟動後的第一次一定會寫。
    written: bool,
    finished: bool,
}

impl<R: Registrar> Hotkeys<R> {
    /// status 是狀態檔的位置。這時還不註冊，也不寫檔。
    pub fn new(registrar: R, status: PathBuf) -> Self {
        Self { registrar, status, wanted: Vec::new(), last_id: 0, written: false, finished: false }
    }

    /// 照設定檔增減：先取消不要的，再註冊新的；沒變的不動。上次註冊不成的每次都再試。
    /// 設定檔有錯而且一個群組都讀不到時，可能只是暫時讀不到，原本註冊的都留著。
    pub fn sync(&mut self, config: &Config) {
        if self.finished {
            return;
        }
        let unusable = !config.errors.is_empty() && config.groups.is_empty() && config.empty_groups.is_empty();
        let changed = !unusable && self.apply(&config.hotkeys);
        if changed || !self.written {
            self.write();
        }
    }

    /// 回傳註冊的內容或註冊不成的清單有沒有變。
    fn apply(&mut self, hotkeys: &[(String, Hotkey)]) -> bool {
        let before = self.unavailable();
        let mut changed = false;
        let stays = |old: &Wanted| hotkeys.iter().any(|(group, hotkey)| *group == old.group && *hotkey == old.hotkey);
        let (mut kept, dropped): (Vec<Wanted>, Vec<Wanted>) = std::mem::take(&mut self.wanted).into_iter().partition(stays);
        // 先全部取消：同一組快捷鍵換給另一個群組時，舊的不放掉新的就註冊不上。
        for id in dropped.into_iter().filter_map(|old| old.id) {
            self.registrar.unregister(id);
            changed = true;
        }
        let mut used: Vec<i32> = kept.iter().filter_map(|old| old.id).collect();
        for (group, hotkey) in hotkeys {
            let old = kept.iter().position(|old| old.group == *group && old.hotkey == *hotkey).map(|at| kept.swap_remove(at));
            let id = old.and_then(|old| old.id).or_else(|| {
                let id = self.next_id(&used);
                let registered = self.registrar.register(id, *hotkey);
                changed |= registered;
                registered.then(|| {
                    used.push(id);
                    id
                })
            });
            self.wanted.push(Wanted { group: group.clone(), hotkey: *hotkey, id });
        }
        changed || self.unavailable() != before
    }

    /// 每次都用新的編號：還在排隊的 WM_HOTKEY 才不會對到後來註冊的另一個群組。
    fn next_id(&mut self, used: &[i32]) -> i32 {
        loop {
            self.last_id = self.last_id % LAST_ID + 1;
            if !used.contains(&self.last_id) {
                return self.last_id;
            }
        }
    }

    /// 註冊不成的，照設定檔的順序。
    pub fn unavailable(&self) -> Vec<Unavailable> {
        let failed = self.wanted.iter().filter(|wanted| wanted.id.is_none());
        failed.map(|wanted| Unavailable { group: wanted.group.clone(), hotkey: wanted.hotkey }).collect()
    }

    /// 這個編號註冊給哪個群組。
    pub fn group_of(&self, id: i32) -> Option<&str> {
        self.wanted.iter().find(|wanted| wanted.id == Some(id)).map(|wanted| wanted.group.as_str())
    }

    /// 常駐程式要結束了：全部取消，狀態檔寫成空的。之後不再註冊。
    pub fn finish(&mut self) {
        if std::mem::replace(&mut self.finished, true) {
            return;
        }
        for id in std::mem::take(&mut self.wanted).into_iter().filter_map(|wanted| wanted.id) {
            self.registrar.unregister(id);
        }
        self.write();
    }

    // 寫不進去時下次再寫；設定視窗頂多少標示一個不能用的。
    fn write(&mut self) {
        self.written = hotkey::write_status(&self.status, &self.unavailable()).is_ok();
    }
}

/// 要求展開的群組現在是什麼狀況。
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Open(Group),
    /// 還沒放 App。
    Empty,
    Missing,
}

/// 按下快捷鍵之後要做的事。
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Expand(Group),
    /// 這個 id 的群組正展開著。
    Collapse(String),
    /// 還沒放 App 的群組：打開設定視窗並選到它。
    OpenSettings(String),
    Nothing,
}

/// 設定檔，以及照它註冊的快捷鍵。每次重新看設定檔都順便增減註冊，兩邊才不會對不上。
pub struct Groups<R: Registrar> {
    pub store: GroupStore,
    hotkeys: Hotkeys<R>,
    reread: bool,
}

impl<R: Registrar> Groups<R> {
    pub fn new(store: GroupStore, hotkeys: Hotkeys<R>) -> Self {
        Self { store, hotkeys, reread: false }
    }

    /// 設定檔有變就重新讀取，並照現在的內容增減快捷鍵。收到 refresh 與啟動時呼叫。
    pub fn refresh(&mut self) {
        self.reread |= self.store.refresh();
        self.hotkeys.sync(&self.store.config);
    }

    /// 上次問過之後有沒有重新讀過設定檔；照舊內容記住的東西要丟掉。
    pub fn take_reread(&mut self) -> bool {
        std::mem::take(&mut self.reread)
    }

    /// 有人要求展開群組：先重新看設定檔，再找這個群組。
    pub fn requested(&mut self, id: &str) -> Asked {
        self.refresh();
        let config = &self.store.config;
        let find = |list: &[Group]| list.iter().find(|group| group.id == id).cloned();
        if find(&config.empty_groups).is_some() {
            Asked::Empty
        } else {
            find(&config.groups).map_or(Asked::Missing, Asked::Open)
        }
    }

    /// 隱藏視窗收到的訊息。是 WM_HOTKEY 就先重新看設定檔，再照編號找群組；is_open 回答這個群組是不是正展開著。
    /// 其他訊息、對不到群組的編號、已經不存在的群組都是 Nothing。
    pub fn message(&mut self, message: u32, wparam: usize, is_open: impl FnOnce(&str) -> bool) -> Press {
        if message != WM_HOTKEY {
            return Press::Nothing;
        }
        self.refresh();
        let Some(id) = self.hotkeys.group_of(wparam as i32) else { return Press::Nothing };
        let config = &self.store.config;
        if let Some(group) = config.groups.iter().find(|group| group.id == id) {
            if is_open(id) { Press::Collapse(id.to_string()) } else { Press::Expand(group.clone()) }
        } else if config.empty_groups.iter().any(|group| group.id == id) {
            Press::OpenSettings(id.to_string())
        } else {
            Press::Nothing
        }
    }

    pub fn finish(&mut self) {
        self.hotkeys.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    use taskbarpop_core::config;
    use taskbarpop_core::testing::TempFolder;

    /// 假的註冊器：記下每一次呼叫，占用中的組合註冊不成。
    #[derive(Clone, Default)]
    struct Fake {
        calls: Rc<RefCell<Vec<String>>>,
        taken: Rc<RefCell<Vec<String>>>,
        /// 編號對到哪一組，取消時才寫得出是哪一組。
        ids: Rc<RefCell<Vec<(i32, String)>>>,
    }

    impl Fake {
        /// 上次問過之後的呼叫，照順序。
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut *self.calls.borrow_mut())
        }

        fn take(&self, hotkeys: &[&str]) {
            *self.taken.borrow_mut() = hotkeys.iter().map(|hotkey| hotkey.to_string()).collect();
        }

        /// 現在註冊著的編號與組合。
        fn registered(&self) -> Vec<(i32, String)> {
            self.ids.borrow().clone()
        }

        fn id_of(&self, hotkey: &str) -> i32 {
            self.ids.borrow().iter().find(|(_, registered)| registered == hotkey).map(|(id, _)| *id).expect("沒有註冊這一組")
        }
    }

    impl Registrar for Fake {
        fn register(&mut self, id: i32, hotkey: Hotkey) -> bool {
            let text = hotkey.to_string();
            assert!(self.ids.borrow().iter().all(|(used, _)| *used != id), "編號 {id} 還在用");
            let free = !self.taken.borrow().contains(&text) && self.ids.borrow().iter().all(|(_, used)| *used != text);
            self.calls.borrow_mut().push(format!("{} {text}", if free { "register" } else { "refused" }));
            if free {
                self.ids.borrow_mut().push((id, text));
            }
            free
        }

        fn unregister(&mut self, id: i32) {
            let at = self.ids.borrow().iter().position(|(used, _)| *used == id).expect("取消了沒有註冊的編號");
            let (_, text) = self.ids.borrow_mut().remove(at);
            self.calls.borrow_mut().push(format!("unregister {text}"));
        }
    }

    /// 每個群組一筆：id 與快捷鍵（空字串是沒有設）；id 以 empty 開頭的是還沒放 App 的群組。
    fn text(groups: &[(&str, &str)]) -> String {
        let group = |&(id, hotkey): &(&str, &str)| {
            let hotkey = if hotkey.is_empty() { String::new() } else { format!(r#""hotkey":"{hotkey}","#) };
            let items = if id.starts_with("empty") { "" } else { r#"{"appId":"a"}"# };
            format!(r#"{{"id":"{id}",{hotkey}"items":[{items}]}}"#)
        };
        format!(r#"{{"groups":[{}]}}"#, groups.iter().map(group).collect::<Vec<_>>().join(","))
    }

    fn hotkeys(temp: &TempFolder) -> (Hotkeys<Fake>, Fake) {
        let fake = Fake::default();
        (Hotkeys::new(fake.clone(), temp.file("hotkeys.json")), fake)
    }

    fn status(temp: &TempFolder) -> String {
        std::fs::read_to_string(temp.file("hotkeys.json")).unwrap()
    }

    const NONE: &str = r#"{"unavailable":[]}"#;

    #[test]
    fn registrations_follow_the_settings_and_untouched_ones_are_left_alone() {
        let temp = TempFolder::new();
        let (mut hotkeys, fake) = hotkeys(&temp);
        let sync = |hotkeys: &mut Hotkeys<Fake>, groups: &[(&str, &str)]| hotkeys.sync(&config::parse(&text(groups)));

        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+1"), ("chat", "")]);
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1"]);
        let first = fake.id_of("Ctrl+Alt+1");
        assert_eq!((hotkeys.group_of(first), hotkeys.group_of(first + 1)), (Some("dev"), None));

        // 設定沒變：不呼叫 Windows。
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+1"), ("chat", "")]);
        sync(&mut hotkeys, &[("chat", ""), ("dev", " alt + ctrl + 1 ")]);
        assert_eq!(fake.calls(), [""; 0]);

        // 同一組換給另一個群組：先取消舊的，再註冊兩個新的。
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", "Ctrl+Alt+1")]);
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1", "register Ctrl+Alt+2", "register Ctrl+Alt+1"]);
        assert_eq!(hotkeys.group_of(first), None, "the old number is not used again");
        assert_eq!(hotkeys.group_of(fake.id_of("Ctrl+Alt+2")), Some("dev"));
        assert_eq!(hotkeys.group_of(fake.id_of("Ctrl+Alt+1")), Some("chat"));

        // 只動有變的那一個。
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", "Alt+F5"), ("mail", "Ctrl+Shift+M")]);
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1", "register Alt+F5", "register Ctrl+Shift+M"]);
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("mail", "Ctrl+Shift+M")]);
        assert_eq!(fake.calls(), ["unregister Alt+F5"]);

        // 結束時把已註冊的全部取消，之後不再註冊。
        hotkeys.finish();
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+2", "unregister Ctrl+Shift+M"]);
        assert_eq!(fake.registered(), []);
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2")]);
        hotkeys.finish();
        assert_eq!(fake.calls(), [""; 0]);
    }

    #[test]
    fn nothing_is_registered_when_no_group_has_a_hotkey() {
        let temp = TempFolder::new();
        let (mut hotkeys, fake) = hotkeys(&temp);
        // 寫錯的和不能用的組合都當成沒寫。
        for groups in [&[("dev", ""), ("chat", "")][..], &[("dev", "Ctrl+C"), ("empty", "Win+1")], &[]] {
            hotkeys.sync(&config::parse(&text(groups)));
        }
        hotkeys.finish();
        assert_eq!(fake.calls(), [""; 0]);
        assert_eq!(status(&temp), NONE);
    }

    #[test]
    fn status_file_lists_exactly_the_hotkeys_that_could_not_be_registered() {
        let temp = TempFolder::new();
        // 上次當掉留下來的舊內容。
        std::fs::write(temp.file("hotkeys.json"), r#"{"unavailable":[{"group":"old","hotkey":"Alt+F9"}]}"#).unwrap();
        let (mut hotkeys, fake) = hotkeys(&temp);
        let sync = |hotkeys: &mut Hotkeys<Fake>, groups: &[(&str, &str)]| hotkeys.sync(&config::parse(&text(groups)));
        const CHAT: &str = r#"{"unavailable":[{"group":"chat","hotkey":"Ctrl+Alt+1"}]}"#;

        // 啟動時重寫，就算沒有任何快捷鍵。
        sync(&mut hotkeys, &[("dev", "")]);
        assert_eq!(status(&temp), NONE);

        fake.take(&["Ctrl+Alt+1"]);
        let both = [("dev", "Ctrl+Alt+2"), ("chat", "Ctrl+Alt+1")];
        sync(&mut hotkeys, &both);
        assert_eq!(fake.calls(), ["register Ctrl+Alt+2", "refused Ctrl+Alt+1"]);
        assert_eq!(status(&temp), CHAT);
        assert_eq!(hotkeys.unavailable(), [Unavailable { group: "chat".into(), hotkey: Hotkey::parse("Ctrl+Alt+1").unwrap() }]);
        // 先寫暫存檔再取代：資料夾裡只有這一個檔。
        let files: Vec<String> = std::fs::read_dir(temp.path()).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(files, ["hotkeys.json"]);

        // 還是註冊不成：每次都再試，清單不變。
        sync(&mut hotkeys, &both);
        assert_eq!(fake.calls(), ["refused Ctrl+Alt+1"]);
        assert_eq!(status(&temp), CHAT);

        // 之後註冊成功就不再列出。
        fake.take(&[]);
        sync(&mut hotkeys, &both);
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1"]);
        assert_eq!(status(&temp), NONE);

        // 快捷鍵被清除。
        fake.take(&["Ctrl+Alt+1", "Alt+F5"]);
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", "Alt+F5"), ("mail", "Ctrl+Alt+1")]);
        assert_eq!(
            status(&temp),
            r#"{"unavailable":[{"group":"chat","hotkey":"Alt+F5"},{"group":"mail","hotkey":"Ctrl+Alt+1"}]}"#
        );
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", ""), ("mail", "Ctrl+Alt+1")]);
        assert_eq!(status(&temp), r#"{"unavailable":[{"group":"mail","hotkey":"Ctrl+Alt+1"}]}"#);
        // 群組被刪掉。
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", "")]);
        assert_eq!(status(&temp), NONE);

        // 結束時重寫成空的清單，就算當時還有註冊不成的。
        sync(&mut hotkeys, &[("dev", "Ctrl+Alt+2"), ("chat", "Alt+F5")]);
        assert_eq!(status(&temp), r#"{"unavailable":[{"group":"chat","hotkey":"Alt+F5"}]}"#);
        hotkeys.finish();
        assert_eq!(status(&temp), NONE);
    }

    fn groups(temp: &TempFolder) -> (Groups<Fake>, Fake) {
        let (hotkeys, fake) = hotkeys(temp);
        (Groups::new(GroupStore::new(temp.file("groups.json")), hotkeys), fake)
    }

    /// 每次寫的長度都不同，同一瞬間寫兩次也看得出檔案變了。
    fn save(path: &Path, groups: &[(&str, &str)], round: usize) {
        std::fs::write(path, text(groups) + &" ".repeat(round)).unwrap();
    }

    #[test]
    fn unreadable_settings_keep_what_was_registered_until_the_file_is_good_again() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let (mut groups, fake) = groups(&temp);
        save(&path, &[("dev", "Ctrl+Alt+1"), ("chat", "Ctrl+Alt+2")], 0);
        groups.refresh();
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1", "register Ctrl+Alt+2"]);
        let registered = fake.registered();

        // 格式有誤、沒有 groups 清單、檔案不見了：一個群組都讀不到，都不取消。
        for broken in [Some("{"), Some("{}"), None] {
            match broken {
                Some(content) => std::fs::write(&path, content).unwrap(),
                None => std::fs::remove_file(&path).unwrap(),
            }
            groups.refresh();
            groups.refresh();
            assert_eq!((groups.store.config.groups.len(), groups.store.config.errors.len()), (0, 1), "{broken:?}");
            assert_eq!(fake.calls(), [""; 0], "{broken:?}");
            assert_eq!(fake.registered(), registered, "{broken:?}");
        }

        // 檔案恢復正常後，下一次重新讀取才照新內容增減。
        save(&path, &[("dev", "Ctrl+Alt+1"), ("chat", "Alt+F5")], 1);
        assert_eq!(fake.calls(), [""; 0]);
        groups.refresh();
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+2", "register Alt+F5"]);

        // 讀得到而且真的一個群組都沒有，不算有錯：全部取消。
        save(&path, &[], 2);
        groups.refresh();
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1", "unregister Alt+F5"]);
        // 有錯但是還讀得到別的群組：照讀到的做。
        save(&path, &[("dev", "Ctrl+Alt+1")], 3);
        groups.refresh();
        std::fs::write(&path, r#"{"groups":[{"id":"BAD","hotkey":"Ctrl+Alt+1","items":[{"appId":"a"}]},{"id":"ok","items":[{"appId":"a"}]}]}"#).unwrap();
        groups.refresh();
        assert_eq!((groups.store.config.groups.len(), groups.store.config.errors.len()), (1, 1));
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1", "unregister Ctrl+Alt+1"]);
    }

    #[test]
    fn changed_settings_are_registered_on_the_next_request_press_or_refresh() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let (mut groups, fake) = groups(&temp);
        save(&path, &[("dev", "Ctrl+Alt+1")], 0);
        groups.refresh();
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1"]);
        assert!(groups.take_reread() && !groups.take_reread());

        // 下一次要求展開群組。
        save(&path, &[("dev", "Ctrl+Alt+2")], 1);
        assert_eq!(fake.calls(), [""; 0], "nothing watches the file");
        assert!(matches!(groups.requested("dev"), Asked::Open(group) if group.id == "dev"));
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1", "register Ctrl+Alt+2"]);
        assert!(groups.take_reread());
        assert_eq!(groups.requested("gone"), Asked::Missing);
        assert_eq!(fake.calls(), [""; 0]);
        assert!(!groups.take_reread());

        // 下一次按快捷鍵：按的是還註冊著的 Ctrl+Alt+2，但是設定檔已經把它換成 Ctrl+Alt+3 了。
        let pressed = fake.id_of("Ctrl+Alt+2");
        save(&path, &[("dev", "Ctrl+Alt+3"), ("empty", "Alt+F5")], 2);
        assert_eq!(groups.message(WM_HOTKEY, pressed as usize, |_| false), Press::Nothing);
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+2", "register Ctrl+Alt+3", "register Alt+F5"]);
        assert!(groups.take_reread());
        assert_eq!(groups.requested("empty"), Asked::Empty);

        // 收到 refresh。
        save(&path, &[("dev", ""), ("empty", "Alt+F5")], 3);
        groups.refresh();
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+3"]);
        assert!(groups.take_reread());

        // 設定檔沒改時，三種都不呼叫 Windows。
        groups.refresh();
        groups.requested("dev");
        groups.message(WM_HOTKEY, fake.id_of("Alt+F5") as usize, |_| false);
        assert_eq!(fake.calls(), [""; 0]);
        assert!(!groups.take_reread());
    }

    #[test]
    fn hotkey_message_expands_collapses_opens_settings_or_does_nothing() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let (mut groups, fake) = groups(&temp);
        save(&path, &[("dev", "Ctrl+Alt+1"), ("empty", "Ctrl+Alt+2"), ("chat", "Ctrl+Alt+3")], 0);
        groups.refresh();
        let id = |hotkey: &str| fake.id_of(hotkey) as usize;
        let (dev, empty, chat) = (id("Ctrl+Alt+1"), id("Ctrl+Alt+2"), id("Ctrl+Alt+3"));
        let open = RefCell::new(Vec::<String>::new());
        let asked = RefCell::new(Vec::<String>::new());
        let press = |groups: &mut Groups<Fake>, message: u32, wparam: usize| {
            groups.message(message, wparam, |group| {
                asked.borrow_mut().push(group.to_string());
                open.borrow().iter().any(|open| open == group)
            })
        };

        // 群組收著就展開。
        let expanded = press(&mut groups, WM_HOTKEY, dev);
        assert!(matches!(&expanded, Press::Expand(group) if group.id == "dev" && group.items.len() == 1), "{expanded:?}");
        // 展開著就收合；別的群組展開著不算。
        open.borrow_mut().push("dev".into());
        assert_eq!(press(&mut groups, WM_HOTKEY, dev), Press::Collapse("dev".into()));
        let other = press(&mut groups, WM_HOTKEY, chat);
        assert!(matches!(&other, Press::Expand(group) if group.id == "chat"), "{other:?}");
        assert_eq!(std::mem::take(&mut *asked.borrow_mut()), ["dev", "dev", "chat"]);
        // 還沒放 App 的群組：打開設定視窗並選到它。
        assert_eq!(press(&mut groups, WM_HOTKEY, empty), Press::OpenSettings("empty".into()));
        // 編號對不到任何群組；不是 WM_HOTKEY 的訊息就算帶著對得到的編號也不算。
        assert_eq!(press(&mut groups, WM_HOTKEY, 0), Press::Nothing);
        assert_eq!(press(&mut groups, WM_HOTKEY, chat + 1), Press::Nothing);
        assert_eq!(press(&mut groups, WM_HOTKEY + 1, dev), Press::Nothing);
        assert_eq!(press(&mut groups, 0, dev), Press::Nothing);

        // 群組已經不存在。設定檔壞掉時快捷鍵還註冊著，但是群組讀不到了。
        std::fs::write(&path, "{").unwrap();
        assert_eq!(press(&mut groups, WM_HOTKEY, dev), Press::Nothing);
        assert_eq!(press(&mut groups, WM_HOTKEY, empty), Press::Nothing);
        assert_eq!(fake.registered().len(), 3);
        // 群組被刪掉：按下時先重新讀取，它的快捷鍵也跟著取消了。
        save(&path, &[("empty", "Ctrl+Alt+2"), ("chat", "Ctrl+Alt+3")], 1);
        assert_eq!(press(&mut groups, WM_HOTKEY, dev), Press::Nothing);
        assert_eq!(fake.calls().last().map(String::as_str), Some("unregister Ctrl+Alt+1"));
        assert_eq!(asked.borrow().len(), 0, "nothing asks whether a missing group is open");
        let still = press(&mut groups, WM_HOTKEY, chat);
        assert!(matches!(&still, Press::Expand(group) if group.id == "chat"), "{still:?}");
    }

    #[test]
    fn hotkey_that_is_off_is_not_registered_and_does_not_expand() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let (mut groups, fake) = groups(&temp);
        let both = [("dev", "Ctrl+Alt+1"), ("chat", "Ctrl+Alt+2")];
        // 停用 dev，其他都不變。
        let off = text(&both).replace(r#""id":"dev","#, r#""id":"dev","hotkeyOff":true,"#);
        save(&path, &both, 0);
        groups.refresh();
        assert_eq!(fake.calls(), ["register Ctrl+Alt+1", "register Ctrl+Alt+2"]);
        let dev = fake.id_of("Ctrl+Alt+1") as usize;

        // 停用後才按到還註冊著的那一組：先重新讀取，取消註冊，不展開。
        std::fs::write(&path, &off).unwrap();
        assert_eq!(groups.message(WM_HOTKEY, dev, |_| false), Press::Nothing);
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1"]);
        // 從工作列還是可以展開，另一個群組的快捷鍵也不受影響。
        assert!(matches!(groups.requested("dev"), Asked::Open(group) if group.id == "dev"));
        let chat = groups.message(WM_HOTKEY, fake.id_of("Ctrl+Alt+2") as usize, |_| false);
        assert!(matches!(&chat, Press::Expand(group) if group.id == "chat"), "{chat:?}");
        assert_eq!(fake.calls(), [""; 0]);

        // 啟動時就停用的也不註冊；別的程式占用那一組時，狀態檔不列它。
        let temp = TempFolder::new();
        let (mut hotkeys, fake) = hotkeys(&temp);
        fake.take(&["Ctrl+Alt+1"]);
        hotkeys.sync(&config::parse(&off));
        assert_eq!(fake.calls(), ["register Ctrl+Alt+2"]);
        assert_eq!(status(&temp), NONE);
        // 同一組可以給後面的群組用，啟用後才註冊。
        fake.take(&[]);
        hotkeys.sync(&config::parse(&off.replace("Ctrl+Alt+2", "Ctrl+Alt+1")));
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+2", "register Ctrl+Alt+1"]);
        assert_eq!(hotkeys.group_of(fake.id_of("Ctrl+Alt+1")), Some("chat"));
        hotkeys.sync(&config::parse(&text(&both)));
        assert_eq!(fake.calls(), ["unregister Ctrl+Alt+1", "register Ctrl+Alt+1", "register Ctrl+Alt+2"]);
        assert_eq!(hotkeys.group_of(fake.id_of("Ctrl+Alt+1")), Some("dev"));
    }
}
