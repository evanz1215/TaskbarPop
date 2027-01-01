//! 群組頁的資料：存檔、捷徑、別處的改動，以及釘選。

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{App, Entity, Task, TestAppContext};
use taskbarpop_core::backup_file::{self, Backup};
use taskbarpop_core::config::{Group, Item, Target};
use taskbarpop_core::document::{GroupDocument, HotkeyResult};
use taskbarpop_core::hotkey::Hotkey;
use taskbarpop_core::request::Request;
use taskbarpop_core::safe_file;
use taskbarpop_core::settings::{self, AutoUpdate, Settings, Style, Theme};
use taskbarpop_core::testing::TempFolder;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::com::in_sta;
use taskbarpop_shell::shortcuts;
use taskbarpop_shell::taskbar::PinState;

use crate::session::{Created, Event, Session, Undo};
use crate::outside::write_icons;
use crate::testing::{Bench, backup_text, backups_of, hold, names_in, red_png, write_shortcut};

const TWO_GROUPS: &str = r#"{
  "groups": [
    {
      "id": "dev",
      "name": "開發",
      "note": "留著",
      "items": [
        { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer", "extra": 1 },
        { "path": "%WINDIR%\\notepad.exe" }
      ]
    },
    { "id": "chat", "name": "通訊", "items": [ { "name": "記事本", "path": "C:\\Windows\\notepad.exe" } ] }
  ]
}"#;

const PIN_GROUPS: &str = r#"{
  "groups": [
    { "id": "dev", "name": "開發", "items": [ { "name": "A", "path": "D:\\x\\a.exe" } ] },
    { "id": "chat", "name": "通訊", "items": [ { "name": "B", "path": "D:\\x\\b.exe" } ] },
    { "id": "empty", "name": "空的", "items": [] }
  ]
}"#;

const IN_USE: &str = "檔案正在被其他程式使用，或沒有寫入權限。";
const NO_ANSWER: &str = "Windows 還沒有回應。按「是」之後，勾選會自動更新。";
const ELSEWHERE: &str = "設定檔在別處改過，已重新載入，剛才的改動沒有存。";

fn settings_id() -> String {
    shortcuts::settings_app_id()
}

struct Test {
    bench: Bench,
    session: Entity<Session>,
}

impl Test {
    fn new(cx: &mut TestAppContext, groups: Option<&str>) -> Self {
        Self::with(cx, groups, |_| {})
    }

    fn with(cx: &mut TestAppContext, groups: Option<&str>, prepare: impl FnOnce(&mut Bench)) -> Self {
        let mut bench = Bench::new(cx, groups);
        prepare(&mut bench);
        let session = bench.open();
        Self { bench, session }
    }

    fn act<T>(&mut self, act: impl FnOnce(&mut Session, &mut gpui_kit::Context<Session>) -> T) -> T {
        let session = self.session.clone();
        self.bench.cx.update(|cx: &mut App| session.update(cx, act))
    }

    fn see<T>(&mut self, see: impl FnOnce(&Session) -> T) -> T {
        self.act(|session, _| see(session))
    }

    fn built(&mut self) {
        let session = self.session.clone();
        self.bench.built(&session);
    }

    fn save(&mut self) {
        assert!(self.act(Session::save_now));
        self.built();
    }

    fn rename(&mut self, name: &str) {
        self.act(|session, cx| session.rename_group(name, cx));
    }

    fn undo_last(&mut self) {
        let undo: Undo = self.bench.notices.borrow().last().unwrap().undo.clone().unwrap();
        self.act(|session, cx| session.undo(&undo, cx));
    }

    fn last_notice(&self) -> String {
        self.bench.texts().last().cloned().unwrap_or_default()
    }

    fn on_disk(&self) -> Vec<Group> {
        GroupDocument::load(&self.bench.files.groups).groups()
    }

    fn content(&self) -> String {
        std::fs::read_to_string(&self.bench.files.groups).unwrap()
    }

    fn write(&self, content: &str) {
        std::fs::write(&self.bench.files.groups, content).unwrap();
    }

    fn shortcuts(&self) -> Vec<String> {
        names_in(&self.bench.files.shortcuts)
    }

    fn start_menu(&self) -> Vec<String> {
        names_in(self.bench.files.start_menu.as_ref().unwrap())
    }

    fn group_names(&mut self) -> Vec<String> {
        self.see(|session| session.groups().iter().map(|g| g.name.clone()).collect())
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&Session) -> bool) {
        let session = self.session.clone();
        self.bench.until(what, |cx| done(session.read(cx)));
    }

    /* ---------- 釘選 ---------- */

    fn found(&self, state: PinState) {
        self.bench.taskbar.found.set(state);
    }

    /// 勾選並等到請求發出。
    fn ask(&mut self) {
        assert!(self.see(Session::can_change_pin));
        let before = self.bench.taskbar.requested.borrow().len();
        self.act(Session::request_pin);
        let taskbar = self.bench.taskbar.clone();
        self.until("發出請求", |_| taskbar.requested.borrow().len() > before);
        self.bench.cx.run_until_parked();
    }

    fn answer(&mut self, pinned: bool) {
        let last = self.bench.taskbar.answers.borrow().len() - 1;
        self.bench.taskbar.answer(last, pinned);
        let taskbar = self.bench.taskbar.clone();
        self.until("請求結束", |session| !session.is_pinning() && *taskbar.app_ids.borrow().last().unwrap() == settings_id());
        self.built();
    }

    /// 通知工作列有變動，回傳算出之後每次查詢從那時起算幾毫秒的函式。
    fn taskbar_changes(&mut self) -> impl Fn(&Test) -> Vec<u128> + use<> {
        let before = self.bench.taskbar.searched.borrow().len();
        let at = self.bench.cx.executor().now();
        self.act(Session::taskbar_changed);
        self.built();
        move |test: &Test| {
            let searched = test.bench.taskbar.searched.borrow();
            searched[before..].iter().map(|(_, time)| (*time - at).as_millis()).collect()
        }
    }

    /// 時間每次前進 100ms，每一步都等到查詢的結果更新了才繼續。
    fn pass(&mut self, milliseconds: u64) {
        for _ in 0..milliseconds / 100 {
            self.bench.advance(100);
            self.built();
        }
    }

    fn assert_shows(&mut self, pin: PinState) {
        assert_eq!(self.see(Session::pin), pin);
        assert!(self.see(Session::can_change_pin));
    }

    fn searches(&self) -> usize {
        self.bench.taskbar.searched.borrow().len()
    }
}

fn key(text: &str) -> Hotkey {
    Hotkey::parse(text).unwrap()
}

fn not_pinned(name: &str) -> String {
    format!("「{name}」沒有釘選。Windows 沒有跳出確認的話，請確定通知已開啟，或重新開機後再試。")
}

fn files(range: std::ops::RangeInclusive<i32>) -> Vec<Item> {
    range.map(|i| Item::path(&i.to_string(), &format!(r"D:\x\{i}.exe"))).collect()
}

#[gpui_kit::test]
fn new_group_gets_a_shortcut_with_its_first_app(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, None);
    assert_eq!(test.see(|s| s.selected_id().map(str::to_string)), None);
    assert!(!test.bench.files.groups.exists());

    test.act(Session::add_group);
    test.save();
    assert_eq!(test.on_disk().iter().map(|g| (g.name.as_str(), g.items.len())).collect::<Vec<_>>(), [("新群組", 0)]);
    assert!(test.shortcuts().is_empty());

    test.act(|s, cx| s.add_apps(&[Item::app("檔案總管", "Microsoft.Windows.Explorer")], cx));
    test.save();
    assert_eq!(test.shortcuts(), ["新群組.lnk"]);
    let id = test.see(|s| s.selected_id().unwrap().to_string());
    let link = in_sta(|| shortcuts::read(&test.bench.files.shortcuts.join("新群組.lnk")).unwrap());
    assert_eq!(link.arguments, format!("--group {id}"));
}

#[gpui_kit::test]
fn new_groups_are_numbered_and_selected(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    for _ in 0..3 {
        test.act(Session::add_group);
    }
    assert_eq!(test.group_names(), ["開發", "通訊", "新群組", "新群組 2", "新群組 3"]);
    assert_eq!(test.see(|s| s.selected().unwrap().name.clone()), "新群組 3");
}

#[gpui_kit::test]
fn typing_is_saved_once_after_a_pause_and_the_shortcut_follows(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工");
    test.bench.advance(300);
    test.rename("工作");
    test.bench.advance(399);
    assert_eq!(test.content(), TWO_GROUPS);

    test.bench.advance(1);
    assert_eq!(test.on_disk()[0].name, "工作");
    test.built();
    assert_eq!(test.shortcuts(), ["工作.lnk", "通訊.lnk"]);
}

#[gpui_kit::test]
fn deleting_a_group_that_was_emptied_removes_its_shortcut(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    test.save();
    test.act(|s, cx| s.remove_item(1, cx));
    test.act(|s, cx| s.remove_item(0, cx));
    test.save();
    assert_eq!(test.shortcuts(), ["工作.lnk", "通訊.lnk"]);

    test.act(Session::remove_group);
    test.save();
    assert_eq!(test.shortcuts(), ["通訊.lnk"]);
}

#[gpui_kit::test]
fn deleting_a_group_emptied_before_opening_removes_its_shortcut(cx: &mut TestAppContext) {
    let old = r#"{ "groups": [ { "id": "old", "name": "以前的", "items": [] } ] }"#;
    let mut test = Test::with(cx, Some(old), |bench| write_shortcut(&bench.files.shortcuts, "old", "以前的", &bench.files.exe));
    assert_eq!(test.shortcuts(), ["以前的.lnk"]);
    test.act(Session::remove_group);
    test.save();
    assert!(test.shortcuts().is_empty());
}

#[gpui_kit::test]
fn only_names_and_the_first_four_apps_rebuild_the_shortcuts(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.add_apps(&files(1..=3), cx));
    test.save();
    assert_eq!(test.shortcuts().len(), 2);
    let folder = test.bench.files.shortcuts.clone();
    std::fs::remove_dir_all(&folder).unwrap();

    // 第五個 App 的名稱與位置都不影響群組圖示。
    test.act(|s, cx| s.rename_item(4, "改名", cx));
    test.act(|s, cx| s.add_apps(&files(6..=6), cx));
    assert!(test.act(|s, cx| s.move_item(5, 4, cx)));
    test.save();
    assert_eq!(test.on_disk()[0].items[4..].iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["6", "改名"]);
    assert!(test.shortcuts().is_empty());

    assert!(test.act(|s, cx| s.move_item(5, 0, cx)));
    test.save();
    assert_eq!(test.shortcuts().len(), 2);
}

#[gpui_kit::test]
fn renaming_an_empty_group_does_not_rebuild_the_shortcuts(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    test.act(Session::add_group);
    test.save();
    std::fs::remove_dir_all(&test.bench.files.shortcuts).unwrap();

    test.rename("還是空的");
    test.save();
    assert_eq!(test.on_disk()[2].name, "還是空的");
    assert!(test.shortcuts().is_empty());
}

#[gpui_kit::test]
fn removed_app_can_be_restored_in_place(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.rename_item(1, "筆記", cx));
    test.save();
    let before = test.content();

    test.act(|s, cx| s.remove_item(0, cx));
    test.save();
    assert_eq!(test.on_disk()[0].items.len(), 1);
    assert_eq!(test.last_notice(), "已移除「檔案總管」。");

    test.undo_last();
    test.save();
    assert_eq!(test.content(), before);
}

fn removed_group_can_be_restored(cx: &mut TestAppContext, pin: PinState, text: &str) {
    let mut test = Test::with(cx, Some(TWO_GROUPS), |bench| bench.taskbar.found.set(pin));
    test.rename("開發 ");
    test.act(|s, cx| s.rename_item(1, "筆記", cx));
    test.save();
    let before = test.content();

    test.act(Session::remove_group);
    test.save();
    assert_eq!(test.on_disk().iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["chat"]);
    assert_eq!(test.see(|s| s.selected_id().unwrap().to_string()), "chat");
    assert_eq!(test.last_notice(), text);

    test.undo_last();
    test.save();
    assert_eq!(test.content(), before);
    assert_eq!(test.see(|s| s.selected_id().unwrap().to_string()), "dev");
}

#[gpui_kit::test]
fn removed_group_can_be_restored_in_place(cx: &mut TestAppContext) {
    removed_group_can_be_restored(cx, PinState::Unknown, "已刪除「開發」。");
}

#[gpui_kit::test]
fn removed_pinned_group_mentions_the_taskbar(cx: &mut TestAppContext) {
    removed_group_can_be_restored(cx, PinState::Pinned, "已刪除「開發」。工作列上的圖示要自己取消釘選。");
}

#[gpui_kit::test]
fn restoring_into_a_full_group_or_twice_says_so(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.remove_item(0, cx));
    test.act(|s, cx| s.add_apps(&[Item::app("又加一次", "microsoft.windows.explorer")], cx));
    test.undo_last();
    assert_eq!(test.last_notice(), "這些已經在群組裡了。");

    test.act(|s, cx| s.remove_item(1, cx));
    test.act(|s, cx| s.add_apps(&files(1..=11), cx));
    test.undo_last();
    assert_eq!(test.see(|s| s.selected().unwrap().items.len()), 12);
    assert_eq!(test.last_notice(), "一個群組最多 12 個，有 1 個沒加入。");
}

#[gpui_kit::test]
fn files_go_to_the_given_group_or_nowhere(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    let dev = test.see(|s| s.selected().unwrap().clone());
    test.act(|s, cx| s.select("chat", cx));
    let new = [r"D:\x\新的.exe".to_string()];
    test.act(|s, cx| s.add_files(&dev, &new, cx));
    assert_eq!(test.see(|s| s.groups().iter().map(|g| g.items.len()).collect::<Vec<_>>()), [3, 1]);
    assert_eq!(test.see(|s| s.selected_id().unwrap().to_string()), "chat");
    assert!(test.bench.texts().is_empty());

    test.act(|s, cx| s.select("dev", cx));
    test.act(Session::remove_group);
    test.act(|s, cx| s.add_files(&dev, &new, cx));
    assert_eq!(test.last_notice(), "找不到「開發」，檔案沒有加入。");
}

#[gpui_kit::test]
fn change_made_elsewhere_wins_over_an_unsaved_one(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("沒存到");
    test.write(&TWO_GROUPS.replace("開發", "別處改的"));
    assert!(!test.act(Session::save_now));
    assert_eq!(test.group_names()[0], "別處改的");
    assert_eq!(test.last_notice(), ELSEWHERE);
    // 重新載入後可以接著改。
    test.rename("再改一次");
    test.save();
    assert_eq!(test.on_disk()[0].name, "再改一次");

    test.rename("又沒存到");
    test.write(TWO_GROUPS);
    test.act(Session::check_file);
    assert_eq!(test.group_names()[0], "開發");
    assert_eq!(test.bench.texts(), [ELSEWHERE, ELSEWHERE]);
}

#[gpui_kit::test]
fn change_made_elsewhere_shows_up_by_itself(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.select("chat", cx));
    test.write(&TWO_GROUPS.replace("通訊", "聊天"));
    let session = test.session.clone();
    test.bench.until_in_time("看到別處的改動", |cx| session.read(cx).selected().unwrap().name == "聊天");
    assert!(test.bench.texts().is_empty());
}

#[gpui_kit::test]
fn own_save_is_not_a_change_made_elsewhere(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    test.save();
    test.bench.events.borrow_mut().clear();
    // 看到檔案有動靜時呼叫的就是這個。
    test.act(Session::check_file);
    assert!(!test.bench.events.borrow().iter().any(|e| matches!(e, Event::Changed)));
    assert!(test.bench.texts().is_empty());
}

#[gpui_kit::test]
fn file_with_errors_locks_the_groups_until_it_is_fixed(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.select("chat", cx));
    for (content, error) in [
        (&b"{"[..], "groups.json 第 1 行第 2 個字附近的格式有誤。"),
        (&[0xB6, 0x7D][..], "groups.json 不是 UTF-8 編碼，請改用 UTF-8 重新存檔。"),
    ] {
        std::fs::write(&test.bench.files.groups, content).unwrap();
        test.act(Session::check_file);
        assert_eq!(test.see(|s| s.errors().to_vec()), [error]);
        assert!(test.group_names().is_empty());
        test.bench.events.borrow_mut().clear();
        test.act(Session::check_file);
        assert!(!test.bench.events.borrow().iter().any(|e| matches!(e, Event::Changed)), "只載入一次");
    }
    test.act(Session::add_group);
    assert!(test.act(Session::save_now));
    assert_eq!(std::fs::read(&test.bench.files.groups).unwrap(), [0xB6, 0x7D]);

    test.write(TWO_GROUPS);
    test.act(Session::check_file);
    assert_eq!(test.see(|s| s.selected_id().unwrap().to_string()), "chat");
}

#[gpui_kit::test]
fn change_is_kept_when_the_file_is_in_use_for_a_moment(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    let held = hold(&test.bench.files.groups);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    test.save();
    release.join().unwrap();
    assert_eq!(test.on_disk()[0].name, "工作");
    assert!(test.bench.texts().is_empty());
}

#[gpui_kit::test]
fn failed_save_goes_back_to_the_file(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    let held = hold(&test.bench.files.groups);
    assert!(!test.act(Session::save_now));
    drop(held);
    assert_eq!(test.last_notice(), format!("沒有存下來：{IN_USE}"));
    assert_eq!(test.content(), TWO_GROUPS);
    assert!(!test.bench.error_log().is_empty());
    // 剛才也讀不到，等一下會自己再讀。
    test.act(Session::check_file);
    assert_eq!(test.group_names()[0], "開發");
}

#[gpui_kit::test]
fn shortcuts_that_cannot_be_updated_are_explained_and_tried_again(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    std::fs::create_dir_all(&test.bench.files.icons).unwrap();
    let held = hold(&test.bench.files.icons.join("dev.ico"));
    test.rename("工作");
    test.save();
    assert_eq!(test.last_notice(), format!("捷徑沒有更新：{IN_USE}"));
    assert!(!test.bench.error_log().is_empty());
    drop(held);

    test.act(|s, cx| s.rename_item(1, "只改名稱", cx));
    test.save();
    assert_eq!(test.shortcuts(), ["工作.lnk", "通訊.lnk"]);
}

/// 上次沒有做完時留下的記號。
fn pending(bench: &Bench) -> std::path::PathBuf {
    bench.home.0.file("shortcuts.pending")
}

#[gpui_kit::test]
fn unfinished_shortcuts_are_made_again_when_the_window_opens(cx: &mut TestAppContext) {
    // 沒有記號時不重建。
    let test = Test::new(cx, Some(TWO_GROUPS));
    assert!(test.shortcuts().is_empty() && names_in(&test.bench.files.icons).is_empty());
    drop(test);

    let mut test = Test::with(cx, Some(TWO_GROUPS), |bench| std::fs::write(pending(bench), "上次的").unwrap());
    test.built();
    assert_eq!(test.shortcuts(), ["通訊.lnk", "開發.lnk"]);
    assert_eq!(names_in(&test.bench.files.icons), ["chat.ico", "dev.ico"]);
    assert!(!pending(&test.bench).exists());
    assert_eq!((test.bench.texts(), test.bench.error_log().as_str()), (vec![], ""));
}

#[gpui_kit::test]
fn unfinished_shortcuts_that_fail_again_are_only_logged(cx: &mut TestAppContext) {
    let mut held = None;
    let mut test = Test::with(cx, Some(TWO_GROUPS), |bench| {
        std::fs::write(pending(bench), "上次的").unwrap();
        std::fs::create_dir_all(&bench.files.icons).unwrap();
        held = Some(hold(&bench.files.icons.join("dev.ico")));
    });
    test.built();
    assert_eq!(test.shortcuts(), ["通訊.lnk"]);
    assert!(pending(&test.bench).exists() && !test.bench.error_log().is_empty());
    assert_eq!(test.bench.texts(), [""; 0]);
    // 下次存檔時再試，就算這次改的不影響捷徑。
    drop(held);
    test.act(|s, cx| s.rename_item(1, "只改名稱", cx));
    test.save();
    assert_eq!(test.shortcuts(), ["通訊.lnk", "開發.lnk"]);
    assert!(!pending(&test.bench).exists());
}

#[gpui_kit::test]
fn change_is_saved_and_shown_when_the_mark_cannot_be_written(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    std::fs::create_dir(pending(&test.bench)).unwrap();
    test.rename("工作");
    test.save();
    assert_eq!((test.on_disk()[0].name.as_str(), test.shortcuts()), ("工作", vec!["工作.lnk".to_string(), "通訊.lnk".into()]));
    assert_eq!(test.bench.texts(), [""; 0]);
    assert_eq!(test.bench.error_log().matches("\n\n").count(), 1, "{}", test.bench.error_log());
}

#[gpui_kit::test]
fn creating_never_overwrites(cx: &mut TestAppContext) {
    let mut bench = Bench::new(cx, None);
    let session = bench.session();
    let mut test = Test { bench, session };
    let group = Group { id: "g".into(), name: "遊戲".into(), items: files(1..=2), icon: None };
    assert_eq!(test.act(|s, cx| s.create(std::slice::from_ref(&group), cx)), Created::Saved);
    test.built();
    assert_eq!(test.shortcuts(), ["遊戲.lnk"]);
    let before = test.content();
    assert_eq!(test.act(|s, cx| s.create(&[], cx)), Created::AlreadyThere);
    assert_eq!(test.content(), before);
}

#[gpui_kit::test]
fn icon_is_copied_and_can_be_restored(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    let temp = TempFolder::new();
    let (bad, good) = (temp.file("壞的.png"), std::path::PathBuf::from(r"C:\Windows\explorer.exe"));
    std::fs::write(&bad, "不是圖片").unwrap();
    let item = test.see(|s| s.selected().unwrap().items[1].clone());

    test.act(|s, cx| s.change_icon("dev", Some(item.clone()), 1, &bad, cx));
    test.built();
    assert_eq!(test.last_notice(), "無法使用「壞的.png」，圖示沒有改變。");

    // 複製時順序改了，仍然換到同一個 App。
    test.act(|s, cx| s.change_icon("dev", Some(item.clone()), 1, &good, cx));
    test.act(|s, cx| s.move_item(1, 0, cx));
    test.built();
    let icons = |test: &mut Test| test.see(|s| s.selected().unwrap().items.iter().map(|i| i.icon.is_some()).collect::<Vec<_>>());
    assert_eq!(icons(&mut test), [true, false]);

    // 還沒複製好就恢復，之後不會又換上。
    test.act(|s, cx| s.change_icon("dev", Some(item.clone()), 0, &good, cx));
    test.act(|s, cx| s.restore_icon("dev", Some(&item), 0, cx));
    test.built();
    assert_eq!(icons(&mut test), [false, false]);

    // 關閉視窗前等它複製好。
    test.act(|s, cx| s.change_icon("chat", None, 0, &good, cx));
    test.act(Session::finish_icon_changes);
    test.save();
    assert!(test.on_disk()[1].icon.is_some());
}

/* ---------- 釘選 ---------- */

#[gpui_kit::test]
fn ticking_puts_the_shortcut_in_the_start_menu_and_asks_windows(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.assert_shows(PinState::NotPinned);
    test.ask();
    let group = shortcuts::app_id_for("dev");
    assert_eq!(*test.bench.taskbar.requested.borrow(), [group.clone()]);
    assert!(test.see(|s| s.is_pinning() && !s.can_change_pin()));
    test.answer(true);

    assert_eq!(test.start_menu(), ["開發.lnk"]);
    let files = test.bench.files.clone();
    in_sta(|| {
        let link = shortcuts::read(&files.start_menu.unwrap().join("開發.lnk")).unwrap();
        assert_eq!(link, shortcuts::read(&files.shortcuts.join("開發.lnk")).unwrap());
    });
    test.assert_shows(PinState::Pinned);
    assert_eq!(*test.bench.taskbar.app_ids.borrow(), [group, settings_id()]);
    assert!(test.bench.texts().is_empty());
}

#[gpui_kit::test]
fn taskbar_that_lags_behind_is_not_believed_for_five_seconds(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.answer(true);
    test.bench.advance(4900);
    test.act(Session::check_pin);
    test.built();
    test.assert_shows(PinState::Pinned);
    let before = test.searches();
    // 到 5 秒時自己再查一次。
    test.pass(100);
    assert_eq!(test.searches(), before + 1);
    test.assert_shows(PinState::NotPinned);
    test.pass(10_000);
    assert_eq!(test.searches(), before + 1);
}

#[gpui_kit::test]
fn group_unpinned_after_its_button_was_seen_unticks_at_once(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.found(PinState::Pinned);
    test.answer(true);
    test.pass(2500);
    test.assert_shows(PinState::Pinned);
    test.found(PinState::NotPinned);
    let _ = test.taskbar_changes();
    test.pass(500);
    test.assert_shows(PinState::NotPinned);
}

#[gpui_kit::test]
fn taskbar_change_is_followed_for_two_seconds_and_no_longer(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.taskbar.found.set(PinState::Pinned));
    let searches = test.taskbar_changes();
    test.pass(500);
    test.found(PinState::NotPinned);
    test.pass(1600);
    test.assert_shows(PinState::NotPinned);
    test.pass(10_000);
    assert_eq!(searches(&test), [0, 300, 600, 900, 1200, 1500, 1800, 2100]);

    // 又有變動時重新計時。
    let searches = test.taskbar_changes();
    test.pass(1000);
    test.act(Session::taskbar_changed);
    test.built();
    test.pass(12_000);
    assert_eq!(searches(&test), [0, 300, 600, 900, 1000, 1300, 1600, 1900, 2200, 2500, 2800, 3100]);
}

#[gpui_kit::test]
fn slow_searches_are_not_thrown_away(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.taskbar.found.set(PinState::Pinned));
    test.found(PinState::NotPinned);
    test.bench.taskbar.search_time.set(Duration::from_millis(500));
    let searches = test.taskbar_changes();
    test.pass(400);
    test.assert_shows(PinState::Pinned);
    test.pass(100);
    test.assert_shows(PinState::NotPinned);
    test.pass(10_000);
    assert_eq!(searches(&test), [0, 800, 1600]);

    // 第一次就查到逾時，還是要再查一次。
    test.found(PinState::Unknown);
    test.bench.taskbar.search_time.set(Duration::from_millis(2100));
    let searches = test.taskbar_changes();
    test.found(PinState::Pinned);
    test.bench.taskbar.search_time.set(Duration::ZERO);
    test.pass(2300);
    test.assert_shows(PinState::NotPinned);
    test.pass(100);
    test.assert_shows(PinState::Pinned);
    test.pass(10_000);
    assert_eq!(searches(&test), [0, 2400]);
}

#[gpui_kit::test]
fn search_from_elsewhere_does_not_start_a_second_round(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.bench.taskbar.search_time.set(Duration::from_millis(200));
    for (after, expected) in [(300, vec![0, 300, 800, 1300, 1800]), (100, vec![0, 100, 600, 1100, 1600, 2100])] {
        let searches = test.taskbar_changes();
        test.pass(after);
        // 第一個例子裡，自己排的那一次是查完後 300ms，還沒到。
        test.act(Session::check_pin);
        test.built();
        test.pass(12_000);
        assert_eq!(searches(&test), expected);
    }
}

#[gpui_kit::test]
fn taskbar_change_that_finds_nothing_keeps_what_was_known(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.taskbar.found.set(PinState::Pinned));
    test.found(PinState::Unknown);
    let _ = test.taskbar_changes();
    test.pass(3000);
    test.assert_shows(PinState::Pinned);
    test.act(Session::check_pin);
    test.built();
    assert!(test.see(|s| s.pin() == PinState::Unknown && !s.can_change_pin()));
}

#[gpui_kit::test]
fn nothing_is_searched_after_closing(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.answer(true);
    let _ = test.taskbar_changes();
    let before = test.searches();
    test.act(|s, _| s.close());
    test.bench.events.borrow_mut().clear();
    test.pass(10_000);
    test.act(Session::taskbar_changed);
    test.built();
    assert_eq!(test.searches(), before);
    assert!(test.bench.events.borrow().is_empty());
}

fn failure_takes_back_only_a_new_shortcut(cx: &mut TestAppContext, problem: &str, was_there: bool) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        let folder = bench.files.start_menu.clone().unwrap();
        write_shortcut(&folder, "chat", "通訊", &bench.files.exe);
        if was_there {
            write_shortcut(&folder, "dev", "開發", &bench.files.exe);
        }
    });
    let taskbar = test.bench.taskbar.clone();
    taskbar.allowed.set(problem != "不允許");
    taskbar.fails.set(problem == "出錯");
    test.bench.foreground.set(problem != "不在前景");
    match problem {
        "拒絕" => {
            test.ask();
            test.answer(false);
        }
        "出錯" => test.ask(),
        _ => {
            test.act(Session::request_pin);
            test.until("開始等 Windows 允許", |_| taskbar.app_ids.borrow().len() == 1);
            test.bench.advance(14_900);
            assert!(test.see(Session::is_pinning) && test.bench.texts().is_empty());
            assert!(test.start_menu().contains(&"開發.lnk".to_string()));
            test.bench.advance(200);
            assert!(taskbar.requested.borrow().is_empty());
        }
    }
    test.until("可以再試", Session::can_change_pin);
    assert_eq!(test.bench.texts(), [not_pinned("開發")], "{problem}");
    test.assert_shows(PinState::NotPinned);
    assert_eq!(test.start_menu(), if was_there { vec!["通訊.lnk", "開發.lnk"] } else { vec!["通訊.lnk"] });
    assert_eq!(*taskbar.app_ids.borrow(), [shortcuts::app_id_for("dev"), settings_id()]);
}

#[gpui_kit::test]
fn refused_request_takes_back_a_new_shortcut(cx: &mut TestAppContext) {
    failure_takes_back_only_a_new_shortcut(cx, "拒絕", false);
}
#[gpui_kit::test]
fn refused_request_keeps_an_old_shortcut(cx: &mut TestAppContext) {
    failure_takes_back_only_a_new_shortcut(cx, "拒絕", true);
}
#[gpui_kit::test]
fn failed_request_takes_back_a_new_shortcut(cx: &mut TestAppContext) {
    failure_takes_back_only_a_new_shortcut(cx, "出錯", false);
}
#[gpui_kit::test]
fn request_that_is_never_allowed_keeps_an_old_shortcut(cx: &mut TestAppContext) {
    failure_takes_back_only_a_new_shortcut(cx, "不允許", true);
}
#[gpui_kit::test]
fn request_without_the_foreground_takes_back_a_new_shortcut(cx: &mut TestAppContext) {
    failure_takes_back_only_a_new_shortcut(cx, "不在前景", false);
}

#[gpui_kit::test]
fn request_waits_until_windows_allows_it(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    let taskbar = test.bench.taskbar.clone();
    taskbar.allowed.set(false);
    test.act(Session::request_pin);
    test.until("開始等", |_| taskbar.app_ids.borrow().len() == 1);
    test.bench.advance(10_000);
    assert!(taskbar.requested.borrow().is_empty());
    taskbar.allowed.set(true);
    test.bench.advance(100);
    assert_eq!(taskbar.requested.borrow().len(), 1);
    test.answer(true);
    test.assert_shows(PinState::Pinned);
}

#[gpui_kit::test]
fn right_after_renaming_the_new_name_is_used(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.rename("工作");
    test.ask();
    // 同時只能有一個請求。
    test.act(Session::request_pin);
    test.act(|s, cx| s.select("chat", cx));
    test.act(Session::request_pin);
    test.act(|s, cx| s.select("dev", cx));
    test.built();
    assert_eq!(test.bench.taskbar.requested.borrow().len(), 1);
    assert_eq!(test.on_disk()[0].name, "工作");
    assert_eq!(test.start_menu(), ["工作.lnk"]);
    test.answer(false);
    assert_eq!(test.bench.texts(), [not_pinned("工作")]);
    assert!(!test.bench.files.start_menu.clone().unwrap().exists(), "空的資料夾要移除");
}

#[gpui_kit::test]
fn nothing_is_asked_when_saving_or_the_shortcut_fails(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.rename("工作");
    test.write(&PIN_GROUPS.replace("開發", "別處改的"));
    test.act(Session::request_pin);
    test.until("可以再試", Session::can_change_pin);
    assert_eq!(test.last_notice(), ELSEWHERE);

    std::fs::create_dir_all(&test.bench.files.icons).unwrap();
    let held = hold(&test.bench.files.icons.join("dev.ico"));
    test.act(Session::request_pin);
    test.until("可以再試", Session::can_change_pin);
    drop(held);
    assert_eq!(test.last_notice(), format!("捷徑沒有更新：{IN_USE}"));
    assert!(test.bench.taskbar.app_ids.borrow().is_empty());
    assert!(test.start_menu().is_empty());
}

#[gpui_kit::test]
fn closing_does_not_wait_and_keeps_the_shortcut(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.act(|s, _| s.close());
    test.bench.taskbar.answer(0, false);
    test.built();
    assert_eq!(test.start_menu(), ["開發.lnk"]);
    assert!(test.bench.texts().is_empty());
}

#[gpui_kit::test]
fn result_belongs_to_the_group_that_asked(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.act(|s, cx| s.select("chat", cx));
    test.built();
    assert!(test.see(|s| s.pin() == PinState::NotPinned && !s.can_change_pin() && !s.is_pinning()));
    test.bench.taskbar.answer(0, true);
    test.until("另一組可以勾選", Session::can_change_pin);
    test.assert_shows(PinState::NotPinned);
    test.act(|s, cx| s.select("dev", cx));
    test.built();
    test.assert_shows(PinState::Pinned);
}

#[gpui_kit::test]
fn group_deleted_while_waiting_loses_its_shortcut_quietly(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.act(Session::remove_group);
    test.save();
    assert!(test.start_menu().is_empty());
    test.answer(false);
    test.until("請求結束", Session::can_change_pin);
    assert_eq!(test.bench.texts(), ["已刪除「開發」。"]);
    test.undo_last();
    test.save();
    // 沒有釘選成功的就不該在開始功能表。
    assert!(test.start_menu().is_empty());
}

#[gpui_kit::test]
fn restored_group_gets_its_start_menu_shortcut_back(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.act(Session::remove_group);
    test.save();
    test.undo_last();
    test.save();
    assert_eq!(test.start_menu(), ["開發.lnk"]);
    test.answer(true);
    test.assert_shows(PinState::Pinned);
}

fn no_answer_for_a_minute(cx: &mut TestAppContext, late: bool) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.bench.advance(59_900);
    assert!(test.see(Session::is_pinning) && test.bench.texts().is_empty());
    test.bench.advance(100);
    test.until("不再等", Session::can_change_pin);
    test.assert_shows(PinState::NotPinned);
    assert_eq!(test.bench.taskbar.app_ids.borrow().last(), Some(&settings_id()));

    test.bench.taskbar.answer(0, late);
    test.built();
    test.assert_shows(if late { PinState::Pinned } else { PinState::NotPinned });
    assert_eq!(test.bench.texts(), [NO_ANSWER]);
    assert_eq!(test.start_menu(), ["開發.lnk"]);
    let told = test.bench.events.borrow().iter().any(|e| matches!(e, Event::PinnedLate(id) if id == "dev"));
    assert_eq!(told, late);
}

#[gpui_kit::test]
fn late_success_still_counts(cx: &mut TestAppContext) {
    no_answer_for_a_minute(cx, true);
}
#[gpui_kit::test]
fn late_refusal_changes_nothing(cx: &mut TestAppContext) {
    no_answer_for_a_minute(cx, false);
}

#[gpui_kit::test]
fn unticking_only_explains_how_to_unpin(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.taskbar.found.set(PinState::Pinned));
    test.act(Session::unpin);
    test.assert_shows(PinState::Pinned);
    assert_eq!(test.last_notice(), "Windows 不讓程式取消釘選。請在工作列的圖示上按右鍵，選「從工作列取消釘選」。");
    assert!(test.bench.taskbar.unpinned.borrow().is_empty());
}

#[gpui_kit::test]
fn unpinning_directly_waits_at_most_ten_seconds(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        bench.taskbar.found.set(PinState::Pinned);
        bench.taskbar.direct.set(true);
    });
    let taskbar = test.bench.taskbar.clone();
    taskbar.unpin_answer.borrow_mut().push_back(None);
    test.act(Session::unpin);
    test.bench.advance(9_900);
    assert!(!test.see(Session::can_change_pin) && test.bench.texts().is_empty());
    test.bench.advance(100);
    test.built();
    test.assert_shows(PinState::Pinned);
    assert_eq!(test.bench.texts().len(), 1);

    test.found(PinState::NotPinned);
    test.act(Session::unpin);
    test.built();
    test.assert_shows(PinState::NotPinned);
    assert_eq!(*taskbar.unpinned.borrow(), ["dev", "dev"]);
    assert_eq!(test.bench.texts().len(), 1);

    // 剛釘選就取消，馬上相信。
    test.ask();
    test.answer(true);
    test.act(Session::unpin);
    test.built();
    test.assert_shows(PinState::NotPinned);

    // 直接改工作列的做法失敗時，改成請使用者從資料夾釘選。
    test.ask();
    test.answer(false);
    assert!(test.bench.notices.borrow().last().unwrap().offers_folder);
}

#[gpui_kit::test]
fn cannot_change_an_empty_group_or_without_a_start_menu(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.files.start_menu = None);
    assert!(!test.see(Session::can_change_pin) && !test.see(Session::can_put_on_taskbar));
    // 沒有捷徑時不提示。
    assert!(!test.see(Session::can_pin));
    test.rename("工作");
    test.save();
    assert!(test.see(Session::can_pin));
    test.act(|s, cx| s.select("empty", cx));
    test.built();
    assert!(!test.see(Session::can_pin) && !test.see(Session::can_change_pin));
}

#[gpui_kit::test]
fn renaming_a_pinned_group_asks_to_pin_again(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.act(Session::group_renamed);
    assert!(test.bench.texts().is_empty());
    test.found(PinState::Pinned);
    test.act(Session::check_pin);
    test.built();
    test.act(Session::group_renamed);
    assert_eq!(test.last_notice(), "工作列上的名稱要重新釘選才會更新。");
}

#[gpui_kit::test]
fn welcome_waits_at_most_five_seconds_for_the_state(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| bench.taskbar.found.set(PinState::Unknown));
    let pinned = std::rc::Rc::new(std::cell::Cell::new(None));
    let look = |test: &mut Test| {
        let task = test.act(|s, cx| s.is_pinned("dev", cx));
        let pinned = pinned.clone();
        pinned.set(None);
        test.bench.cx.update(|cx| cx.spawn(async move |_| pinned.set(Some(task.await))).detach());
    };
    look(&mut test);
    test.pass(4900);
    assert_eq!(pinned.get(), None);
    test.pass(100);
    assert_eq!(pinned.get(), Some(false));
    look(&mut test);
    test.pass(500);
    test.found(PinState::Pinned);
    test.pass(300);
    assert_eq!(pinned.get(), Some(true));
}

#[gpui_kit::test]
fn settings_shortcut_follows_the_language(cx: &mut TestAppContext) {
    use taskbarpop_core::language::{Language, LanguageChoice};
    use taskbarpop_core::texts::Texts;
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        std::fs::create_dir_all(&bench.files.shortcuts).unwrap();
        in_sta(|| shortcuts::write_settings(&bench.files.shortcuts, &bench.files.exe).unwrap());
    });
    let before = test.shortcuts();
    test.write("{");
    test.act(Session::check_file);
    Texts::use_language(LanguageChoice::Set(Language::En));
    test.act(Session::language_changed);
    test.built();
    assert!(test.see(|s| s.errors()[0].is_ascii()), "錯誤要換成新的語言");
    assert_eq!(test.shortcuts().len(), 1);
    assert_ne!(test.shortcuts(), before);
    assert!(safe_file::read_or_none(&test.bench.files.groups).unwrap().is_some());
}

#[gpui_kit::test]
fn typing_after_a_save_is_kept_when_the_file_cannot_be_read_for_a_moment(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.rename("工作");
    test.save();
    test.rename("工作二");
    let held = hold(&test.bench.files.groups);
    test.act(Session::check_file);
    drop(held);
    assert_eq!(test.group_names()[0], "工作二");
    assert!(test.bench.texts().is_empty());
    test.save();
    assert_eq!(test.on_disk()[0].name, "工作二");
}

#[gpui_kit::test]
fn only_files_left_out_for_lack_of_room_are_counted(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(TWO_GROUPS));
    test.act(|s, cx| s.add_apps(&files(1..=8), cx));
    let dev = test.see(|s| s.selected().unwrap().clone());
    // 7、8 已經有了，9、10 放得下，11 到 13 放不下。
    let paths: Vec<String> = files(7..=13).into_iter().map(|item| format!(r"D:\x\{}.exe", item.name)).collect();
    test.act(|s, cx| s.add_files(&dev, &paths, cx));
    assert_eq!(test.see(|s| s.selected().unwrap().items.len()), 12);
    assert_eq!(test.last_notice(), "一個群組最多 12 個，有 3 個沒加入。");
}

fn settings_shortcut_named_in_english(bench: &Bench) -> String {
    use taskbarpop_core::language::{Language, LanguageChoice};
    use taskbarpop_core::texts::Texts;
    std::fs::create_dir_all(&bench.files.shortcuts).unwrap();
    Texts::use_language(LanguageChoice::Set(Language::En));
    let files = bench.files.clone();
    let path = in_sta(|| shortcuts::write_settings(&files.shortcuts, &files.exe).unwrap());
    Texts::use_language(LanguageChoice::Set(Language::ZhHant));
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[gpui_kit::test]
fn opening_renames_the_settings_shortcut_but_never_brings_it_back(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        settings_shortcut_named_in_english(bench);
    });
    test.built();
    assert_eq!(test.shortcuts(), ["TaskbarPop 設定.lnk"]);
    drop(test);
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.built();
    assert!(test.shortcuts().is_empty());
}

#[gpui_kit::test]
fn settings_shortcut_that_cannot_be_renamed_at_opening_is_only_logged(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        settings_shortcut_named_in_english(bench);
        std::fs::write(bench.files.shortcuts.join("TaskbarPop 設定.lnk"), "mine").unwrap();
    });
    test.built();
    assert!(test.bench.texts().is_empty() && !test.bench.error_log().is_empty());
    assert!(test.shortcuts().contains(&"TaskbarPop Settings.lnk".to_string()));
    assert_eq!(std::fs::read(test.bench.files.shortcuts.join("TaskbarPop 設定.lnk")).unwrap(), b"mine");
}

#[gpui_kit::test]
fn group_that_took_the_settings_name_gives_it_back(cx: &mut TestAppContext) {
    // 舊版產生的群組捷徑可能用了這個名稱。
    let mut test = Test::with(cx, Some(&PIN_GROUPS.replace("開發", "TaskbarPop 設定")), |bench| {
        settings_shortcut_named_in_english(bench);
        write_shortcut(&bench.files.shortcuts, "dev", "TaskbarPop 設定", &bench.files.exe);
    });
    test.built();
    assert_eq!(test.shortcuts(), ["TaskbarPop 設定 (dev).lnk", "TaskbarPop 設定.lnk", "通訊.lnk"]);
    assert!(test.bench.error_log().is_empty(), "{}", test.bench.error_log());
}

#[gpui_kit::test]
fn group_renamed_while_waiting_keeps_its_shortcut_up_to_date(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.rename("工作");
    test.save();
    assert_eq!(test.start_menu(), ["工作.lnk"]);
    test.answer(true);
    test.assert_shows(PinState::Pinned);
    assert_eq!(test.start_menu(), ["工作.lnk"]);
}

#[gpui_kit::test]
fn deleted_group_that_got_pinned_comes_back_with_its_shortcut(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.ask();
    test.act(Session::remove_group);
    test.save();
    test.answer(true);
    test.undo_last();
    test.save();
    assert_eq!(test.start_menu(), ["開發.lnk"]);
}

#[gpui_kit::test]
fn unpinning_one_group_does_not_change_another(cx: &mut TestAppContext) {
    let mut test = Test::with(cx, Some(PIN_GROUPS), |bench| {
        bench.taskbar.found.set(PinState::Pinned);
        bench.taskbar.direct.set(true);
        bench.taskbar.unpin_answer.borrow_mut().push_back(None);
    });
    test.act(Session::unpin);
    test.act(|s, cx| s.select("chat", cx));
    test.built();
    test.pass(11_000);
    test.assert_shows(PinState::Pinned);
    assert_eq!(*test.bench.taskbar.unpinned.borrow(), ["dev"]);
}

#[gpui_kit::test]
fn search_that_ends_after_closing_changes_nothing(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    test.bench.taskbar.search_time.set(Duration::from_millis(500));
    test.found(PinState::Pinned);
    let _ = test.taskbar_changes();
    test.act(|s, _| s.close());
    test.bench.events.borrow_mut().clear();
    test.pass(1000);
    assert_eq!(test.see(Session::pin), PinState::NotPinned);
    assert!(test.bench.events.borrow().is_empty());
}

/* ---------- 找不到的項目 ---------- */

fn file(path: &str) -> Target {
    Target::Path(path.into())
}

/// 每一組有沒有找不到的項目。
fn marks(test: &mut Test) -> Vec<bool> {
    test.see(|session| session.groups().iter().map(|group| session.has_missing(group)).collect())
}

#[gpui_kit::test]
fn missing_items_are_marked_once_the_check_comes_back(cx: &mut TestAppContext) {
    let mut test = Test::new(cx, Some(PIN_GROUPS));
    let presence = test.bench.presence.clone();
    let (a, b) = (file(r"D:\x\a.exe"), file(r"D:\x\b.exe"));
    // 檢查還沒回來：清單已經在，沒有標記，照常可以改和存。
    assert_eq!(*presence.asked.borrow(), [vec![a.clone(), b.clone()]]);
    assert_eq!(test.group_names(), ["開發", "通訊", "空的"]);
    assert_eq!(marks(&mut test), [false, false, false]);
    test.rename("工作");
    test.save();
    assert_eq!(test.on_disk()[0].name, "工作");
    // 改名不會動到目標，不必再查。
    assert_eq!(presence.asked.borrow().len(), 1);

    presence.answer(0, std::slice::from_ref(&a));
    test.bench.cx.run_until_parked();
    assert_eq!(marks(&mut test), [true, false, false]);
    assert_eq!(test.see(|s| (s.is_missing(&s.groups()[0].items[0]), s.is_missing(&s.groups()[1].items[0]))), (true, false));
    assert_eq!(test.bench.events.borrow().iter().filter(|e| matches!(e, Event::PresenceChanged)).count(), 1);

    // 回到視窗時群組沒變也會再查一次；查完之前標記維持原樣。
    test.act(Session::check_file);
    assert_eq!(*presence.asked.borrow(), [vec![a.clone(), b.clone()], vec![a.clone(), b.clone()]]);
    assert_eq!(marks(&mut test), [true, false, false]);
    presence.answer(1, &[]);
    test.bench.cx.run_until_parked();
    assert_eq!(marks(&mut test), [false, false, false]);
    // 只有原本找不到的 a 要重新載入圖示，一次。
    let returned = |test: &Test| -> Vec<Vec<Target>> {
        test.bench.events.borrow().iter().filter_map(|e| if let Event::Returned(targets) = e { Some(targets.clone()) } else { None }).collect()
    };
    assert_eq!(returned(&test), [vec![a.clone()]]);

    // 群組檔案在別處改過後，照新的內容重新檢查。
    test.write(&PIN_GROUPS.replace("b.exe", "c.exe"));
    test.act(Session::check_file);
    assert_eq!(presence.asked.borrow().len(), 3);
    assert_eq!(presence.asked.borrow()[2], [a.clone(), file(r"D:\x\c.exe")]);
    // 又查了一次的話，比較早的那一次晚回來也不算。
    test.act(Session::check_file);
    presence.answer(3, &[file(r"D:\x\c.exe")]);
    presence.answer(2, std::slice::from_ref(&a));
    test.bench.cx.run_until_parked();
    assert_eq!(marks(&mut test), [false, true, false]);
    assert_eq!(returned(&test).len(), 1);
}

#[gpui_kit::test]
fn relocated_item_keeps_everything_but_its_path(cx: &mut TestAppContext) {
    let groups = r#"{ "groups": [ { "id": "dev", "name": "開發", "items": [
        { "name": "甲", "path": "D:\\x\\a.exe", "admin": true, "note": "留著" },
        { "name": "乙", "path": "D:\\x\\b.exe" } ] } ] }"#;
    let mut test = Test::new(cx, Some(groups));
    let presence = test.bench.presence.clone();
    let old = test.see(|session| session.groups()[0].items.clone());
    presence.answer(0, std::slice::from_ref(&old[0].target));
    test.bench.cx.run_until_parked();
    assert_eq!(test.see(|s| (s.is_missing(&old[0]), s.is_missing(&old[1]))), (true, false));

    // 選到群組裡已經有的：不改並提示，也不必再查。
    test.act(|s, cx| s.relocate_item("dev", &old[0], 0, Path::new(r"d:\X\B.exe"), cx));
    assert_eq!(test.bench.texts(), ["這些已經在群組裡了。"]);
    assert_eq!(test.see(|session| session.groups()[0].items.clone()), old);
    assert_eq!(presence.asked.borrow().len(), 1);

    // 選檔案時那一項被移到別的位置，還是改到它。
    assert!(test.act(|s, cx| s.move_item(0, 1, cx)));
    test.act(|s, cx| s.relocate_item("dev", &old[0], 0, Path::new(r"D:\new\b.exe"), cx));
    test.save();
    let moved = Item { target: file(r"D:\new\b.exe"), ..old[0].clone() };
    assert_eq!((moved.name.as_str(), moved.admin), ("甲", true));
    assert_eq!(test.on_disk()[0].items, [old[1].clone(), moved.clone()]);
    let content = test.content();
    assert!(content.contains(r#""path": "D:\\new\\b.exe""#) && content.contains(r#""note": "留著""#) && !content.contains("a.exe"), "{content}");
    // 新的位置還沒查過，先不標記，並且馬上去查。
    assert!(!test.see(|s| s.is_missing(&moved)));
    assert_eq!(presence.asked.borrow()[1], [old[1].target.clone(), moved.target.clone()]);
    assert_eq!(test.bench.texts().len(), 1);
}

/// 每次通知常駐程式都記下來，並回報有送到。
fn record_requests(test: &mut Test) -> Rc<RefCell<Vec<Request>>> {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let record = sent.clone();
    test.act(|s, _| {
        s.use_resident(Rc::new(move |request, _| {
            record.borrow_mut().push(request);
            Task::ready(true)
        }))
    });
    sent
}

#[gpui_kit::test]
fn turning_a_hotkey_off_and_on_is_saved_at_once_and_told_to_the_resident(cx: &mut TestAppContext) {
    let groups = PIN_GROUPS.replace(r#""id": "dev","#, r#""id": "dev", "hotkey": "Ctrl+Alt+1","#);
    let mut test = Test::new(cx, Some(&groups));
    let sent = record_requests(&mut test);
    let state = |test: &mut Test, group: &str| test.see(|s| (s.is_hotkey_enabled(group), s.hotkey(group), s.stored_hotkey(group)));
    let one = Some(key("Ctrl+Alt+1"));
    assert_eq!(state(&mut test, "dev"), (true, one, one));
    assert_eq!(state(&mut test, "chat"), (true, None, None));

    // 停用：馬上存檔、通知一次，組合還在。
    test.bench.events.borrow_mut().clear();
    assert_eq!(test.act(|s, cx| s.set_hotkey_enabled("dev", false, cx)), HotkeyResult::Changed);
    assert_eq!(state(&mut test, "dev"), (false, None, one));
    assert_eq!(test.bench.events.borrow().iter().filter(|e| matches!(e, Event::HotkeysChanged)).count(), 1);
    assert_eq!(test.content().matches(r#""hotkeyOff": true"#).count(), 1);
    assert_eq!(*sent.borrow(), [Request::Refresh]);
    assert_eq!(test.see(|s| s.hotkeys_of_others("chat")), []);

    // 啟用：這一欄消失，再通知一次。
    assert_eq!(test.act(|s, cx| s.set_hotkey_enabled("dev", true, cx)), HotkeyResult::Changed);
    assert_eq!(state(&mut test, "dev"), (true, one, one));
    assert!(!test.content().contains("hotkeyOff"));
    assert_eq!(*sent.borrow(), [Request::Refresh, Request::Refresh]);

    // 沒有組合時切換只存檔。
    assert_eq!(test.act(|s, cx| s.set_hotkey_enabled("chat", false, cx)), HotkeyResult::Changed);
    assert_eq!(state(&mut test, "chat"), (false, None, None));
    assert_eq!(test.content().matches(r#""hotkeyOff": true"#).count(), 1);
    assert_eq!(sent.borrow().len(), 2);
    assert_eq!(test.act(|s, cx| s.set_hotkey_enabled("gone", false, cx)), HotkeyResult::NoGroup);
}

#[gpui_kit::test]
fn hotkey_that_is_off_can_be_cleared_or_replaced_but_not_taken_back(cx: &mut TestAppContext) {
    let groups = PIN_GROUPS
        .replace(r#""id": "dev","#, r#""id": "dev", "hotkey": "Ctrl+Alt+2", "hotkeyOff": true,"#)
        .replace(r#""id": "chat","#, r#""id": "chat", "hotkey": "Ctrl+Alt+2","#);
    let mut test = Test::new(cx, Some(&groups));
    let sent = record_requests(&mut test);
    let (two, three) = (key("Ctrl+Alt+2"), key("Ctrl+Alt+3"));

    // 「通訊」已經在用：維持停用，不存檔。
    assert_eq!(test.act(|s, cx| s.set_hotkey_enabled("dev", true, cx)), HotkeyResult::UsedBy("chat".into()));
    assert_eq!(test.see(|s| (s.is_hotkey_enabled("dev"), s.hotkey("dev"), s.stored_hotkey("dev"))), (false, None, Some(two)));
    assert_eq!(test.content(), groups);
    assert_eq!(sent.borrow().len(), 0);

    // 停用時清除：仍然停用，有效的快捷鍵沒變所以不通知。
    assert_eq!(test.act(|s, cx| s.set_hotkey("dev", None, cx)), HotkeyResult::Changed);
    assert_eq!(test.see(|s| (s.is_hotkey_enabled("dev"), s.stored_hotkey("dev"))), (false, None));
    assert_eq!(test.content().matches(r#""hotkey": "#).count(), 1);
    assert_eq!(sent.borrow().len(), 0);

    // 停用時錄到新的組合：存檔並啟用，通知一次。
    assert_eq!(test.act(|s, cx| s.set_hotkey("dev", Some(three), cx)), HotkeyResult::Changed);
    assert_eq!(test.see(|s| (s.is_hotkey_enabled("dev"), s.hotkey("dev"))), (true, Some(three)));
    assert!(!test.content().contains("hotkeyOff"));
    let saved = GroupDocument::load(&test.bench.files.groups).hotkeys();
    assert_eq!(saved, [("dev".to_string(), three), ("chat".to_string(), two)]);
    assert_eq!(*sent.borrow(), [Request::Refresh]);
}

#[gpui_kit::test]
fn restored_group_makes_a_later_one_with_the_same_hotkey_ineffective(cx: &mut TestAppContext) {
    let groups = PIN_GROUPS.replace(r#""id": "dev","#, r#""id": "dev", "hotkey": "Ctrl+Alt+2","#);
    let mut test = Test::new(cx, Some(&groups));
    let two = key("Ctrl+Alt+2");
    test.act(Session::remove_group);
    assert_eq!(test.act(|s, cx| s.set_hotkey("chat", Some(two), cx)), HotkeyResult::Changed);
    assert_eq!(test.see(|s| s.hotkey("chat")), Some(two));

    test.undo_last();
    // 仍是啟用、組合也還在，但是由前面的「開發」使用。
    assert_eq!(test.see(|s| (s.is_hotkey_enabled("chat"), s.hotkey("chat"), s.stored_hotkey("chat"))), (true, None, Some(two)));
    assert_eq!(test.see(|s| s.hotkeys_of_others("chat")), [(two, "開發".to_string())]);
}

/* ---------- 匯入 ---------- */

const IMPORTED: &str = r#"{"groups":[{"id":"dev","name":"匯入的","items":[{"name":"X","path":"D:\\x\\x.exe","admin":true}]},{"id":"new","items":[]}],"extra":1.0}"#;
const DARK: &str = r#"{"theme":"dark","autoUpdate":"off","other":1}"#;
const LIGHT: &str = r#","settings":{"theme":"light","style":"fan","layout":"neon","autoUpdate":"on"}"#;

fn backup(groups: &str, rest: &str) -> Backup {
    backup_file::parse(backup_text(groups, rest).as_bytes()).unwrap()
}

impl Test {
    /// 匯入前的 settings.json 是 DARK。
    fn before_import(cx: &mut TestAppContext) -> Self {
        Self::with(cx, Some(TWO_GROUPS), |bench| std::fs::write(&bench.files.settings, DARK).unwrap())
    }

    fn import(&mut self, backup: Backup, keep_admin: bool) {
        let write = Rc::new(|icons: Vec<(String, Vec<u8>)>, _: &App| {
            in_sta(|| write_icons(&icons));
            Task::ready(())
        });
        self.act(|session, cx| session.import(backup, keep_admin, write, cx).detach());
        self.built();
    }

    fn settings_text(&self) -> String {
        std::fs::read_to_string(&self.bench.files.settings).unwrap()
    }

    fn settings(&self) -> Settings {
        settings::load(&self.bench.files.settings)
    }

    fn icon_files(&self) -> Vec<String> {
        names_in(&self.bench.home.0.file("custom-icons"))
    }
}

#[gpui_kit::test]
fn import_replaces_everything_after_a_backup_and_can_be_undone(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    // 這次開啟後已經存過一次檔，也就備份過一次；另外還有沒存的改動。
    test.rename("一");
    test.save();
    test.rename("二");
    test.import(backup(IMPORTED, LIGHT), false);
    assert_eq!(test.last_notice(), "已經匯入。舊的設定在 backups 資料夾裡。");
    assert_eq!(test.group_names(), ["匯入的", "new"]);
    assert_eq!(test.on_disk().iter().map(|group| group.name.clone()).collect::<Vec<_>>(), ["匯入的", "new"]);
    assert!(test.content().contains("\"extra\": 1.0") && !test.content().contains("admin"));
    // 不認得的 layout 與不能匯入的 autoUpdate 都不變。
    let expected = Settings { theme: Theme::Light, style: Style::Fan, auto_update: AutoUpdate::Off, ..Default::default() };
    assert_eq!(test.settings(), expected);
    let groups = backups_of(&test.bench.home, "groups");
    let before = groups.iter().find(|text| text.contains("\"二\"")).expect("匯入前的 groups.json 要有備份").clone();
    assert!(before.contains("\"note\": \"留著\"") && before.contains("\"extra\": 1") && before.contains("chat"));
    assert_eq!(backups_of(&test.bench.home, "settings"), [DARK]);

    // 匯入後又改了，還沒存就復原。
    test.rename("匯入後改的");
    test.undo_last();
    test.built();
    assert_eq!(test.content(), before);
    assert_eq!(test.group_names(), ["二", "通訊"]);
    assert_eq!(test.settings(), Settings { theme: Theme::Dark, auto_update: AutoUpdate::Off, ..Default::default() });
    assert!(test.settings_text().contains("\"other\": 1"));
    let groups = backups_of(&test.bench.home, "groups");
    assert!(groups.iter().any(|text| text.contains("\"匯入後改的\"")), "{groups:?}");
}

// 要不要自己連線由每台電腦各自決定，匯入檔關不掉它。
#[gpui_kit::test]
fn automatic_updates_stay_on_whatever_the_file_says(cx: &mut TestAppContext) {
    const ON: &str = r#"{"theme":"dark","autoUpdate":"on"}"#;
    let mut test = Test::with(cx, Some(TWO_GROUPS), |bench| std::fs::write(&bench.files.settings, ON).unwrap());
    test.import(backup(IMPORTED, r#","settings":{"theme":"light","autoUpdate":"off"}"#), false);
    assert_eq!((test.settings().theme, test.settings().auto_update), (Theme::Light, AutoUpdate::On));
    assert!(test.settings_text().contains("\"autoUpdate\": \"on\""), "{}", test.settings_text());
    test.undo_last();
    test.built();
    assert_eq!((test.settings().theme, test.settings().auto_update), (Theme::Dark, AutoUpdate::On));
    assert!(test.settings_text().contains("\"autoUpdate\": \"on\""), "{}", test.settings_text());
}

#[gpui_kit::test]
fn import_with_the_same_groups_still_imports_the_settings(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    test.import(backup(TWO_GROUPS, LIGHT), true);
    assert_eq!((test.content().as_str(), test.settings().theme), (TWO_GROUPS, Theme::Light));
    assert_eq!(backups_of(&test.bench.home, "groups"), [""; 0]);
    assert_eq!(backups_of(&test.bench.home, "settings"), [DARK]);
    test.undo_last();
    assert_eq!((test.content().as_str(), test.settings().theme), (TWO_GROUPS, Theme::Dark));
}

#[gpui_kit::test]
fn resident_is_told_once_after_each_import_that_wrote_icons(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let sent = record_requests(&mut test);
    // 群組相同，groups.json 不會重寫，但圖示檔可能剛放回來。
    test.import(backup(TWO_GROUPS, LIGHT), true);
    assert_eq!((test.content().as_str(), &*sent.borrow()), (TWO_GROUPS, &vec![Request::Refresh]));
    // 快捷鍵變了，存檔時已經送過。
    let with_hotkey = IMPORTED.replace(r#""id":"dev","#, r#""id":"dev","hotkey":"Ctrl+Alt+1","#);
    test.import(backup(&with_hotkey, ""), false);
    assert_eq!((test.see(|s| s.hotkey("dev")), sent.borrow().len()), (Some(key("Ctrl+Alt+1")), 2));
    // 群組沒有存成，但是圖示已經寫入。
    let held = hold(&test.bench.files.groups);
    test.import(backup(TWO_GROUPS, ""), false);
    drop(held);
    assert_eq!((test.last_notice(), sent.borrow().len()), (format!("沒有匯入：{IN_USE}"), 3));
    // 之前的改動沒有存成，什麼都還沒寫。
    test.act(|session, cx| session.check_file(cx));
    test.rename("還沒存");
    let held = hold(&test.bench.files.groups);
    test.import(backup(TWO_GROUPS, ""), false);
    drop(held);
    assert_eq!((test.last_notice(), sent.borrow().len()), (format!("沒有匯入：沒有存下來：{IN_USE}"), 3));
}

#[gpui_kit::test]
fn settings_stay_when_the_groups_cannot_be_imported(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let held = hold(&test.bench.files.groups);
    test.import(backup(IMPORTED, LIGHT), false);
    drop(held);
    assert_eq!(test.last_notice(), format!("沒有匯入：{IN_USE}"));
    assert!(test.bench.notices.borrow().last().unwrap().undo.is_none());
    assert_eq!((test.content().as_str(), test.settings_text().as_str()), (TWO_GROUPS, DARK));

    // 別處改過，但是這裡還沒重新載入。
    test.act(|session, cx| session.check_file(cx));
    test.write(PIN_GROUPS);
    test.import(backup(IMPORTED, LIGHT), false);
    assert_eq!(test.last_notice(), format!("沒有匯入：{ELSEWHERE}"));
    assert_eq!((test.content().as_str(), test.settings_text().as_str()), (PIN_GROUPS, DARK));
    assert_eq!(backups_of(&test.bench.home, "settings"), [""; 0]);
}

#[gpui_kit::test]
fn nothing_is_imported_when_the_last_change_cannot_be_saved(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let mut file = backup(&IMPORTED.replace(r#""items":[]"#, r#""icon":"a.png","items":[]"#), LIGHT);
    file.icons = vec![("a.png".into(), red_png())];
    test.rename("還沒存");
    let held = hold(&test.bench.files.groups);
    test.import(file, false);
    drop(held);
    assert_eq!(test.last_notice(), format!("沒有匯入：沒有存下來：{IN_USE}"));
    assert_eq!((test.content().as_str(), test.settings_text().as_str()), (TWO_GROUPS, DARK));
    assert_eq!(test.icon_files(), [""; 0]);
}

#[gpui_kit::test]
fn groups_are_kept_when_only_the_settings_cannot_be_imported(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let held = hold(&test.bench.files.settings);
    test.import(backup(IMPORTED, LIGHT), false);
    drop(held);
    assert_eq!(test.last_notice(), format!("群組已經匯入，但是外觀等設定沒有：{IN_USE}"));
    assert_eq!((test.group_names(), test.settings_text().as_str()), (vec!["匯入的".to_string(), "new".into()], DARK));
    let shown = test.bench.notices.borrow().len();
    test.undo_last();
    assert_eq!((test.group_names(), test.settings_text().as_str()), (vec!["開發".to_string(), "通訊".into()], DARK));
    assert_eq!(test.on_disk()[0].name, "開發");
    assert_eq!(test.bench.notices.borrow().len(), shown);
}

#[gpui_kit::test]
fn undoing_an_import_says_why_it_failed(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    test.import(backup(IMPORTED, LIGHT), false);
    let undo = test.bench.notices.borrow().last().unwrap().undo.clone().unwrap();
    let (groups, settings) = (test.content(), test.settings_text());
    let held = hold(&test.bench.files.groups);
    test.act(|session, cx| session.undo(&undo, cx));
    drop(held);
    assert_eq!(test.last_notice(), format!("沒有復原，舊的設定在 backups 資料夾裡。{IN_USE}"));
    assert_eq!((test.content(), test.settings_text()), (groups, settings.clone()));

    test.act(|session, cx| session.check_file(cx));
    let held = hold(&test.bench.files.settings);
    test.act(|session, cx| session.undo(&undo, cx));
    drop(held);
    assert_eq!(test.last_notice(), format!("群組已經復原，但是外觀等設定沒有。舊的設定在 backups 資料夾裡。{IN_USE}"));
    assert_eq!((test.on_disk()[0].name.as_str(), test.settings_text()), ("開發", settings));
}

#[gpui_kit::test]
fn administrator_items_are_kept_only_when_asked(cx: &mut TestAppContext) {
    for keep in [false, true] {
        let mut test = Test::before_import(cx);
        test.import(backup(IMPORTED, ""), keep);
        assert_eq!(test.on_disk()[0].items[0].admin, keep);
        // 檔案裡沒有設定時全部照舊。
        assert_eq!(test.settings_text(), DARK);
    }
}

#[gpui_kit::test]
fn icons_that_cannot_be_used_are_skipped_and_existing_ones_stay(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let folder = test.bench.home.0.file("custom-icons");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old.png"), "原本的").unwrap();
    let groups = r#"{"groups":[{"id":"g","icon":"good.png","items":[
        {"appId":"a","icon":"text.png"},{"appId":"b","icon":"old.png"},{"appId":"c","icon":"..\\a.png"},{"appId":"d","icon":"broken.png"}]}]}"#;
    let names = ["good.png", "text.png", "old.png"];
    let mut file = backup(groups, r#","icons":{"..\\a.png":"AQI=","broken.png":"?"}"#);
    assert_eq!(file.icons, []);
    file.icons = names.iter().map(|name| (name.to_string(), if *name == "text.png" { b"text".to_vec() } else { red_png() })).collect();
    let around = names_in(test.bench.home.0.path());
    test.import(file, false);
    assert_eq!(test.icon_files(), ["good.png", "old.png"]);
    assert_eq!(std::fs::read(folder.join("good.png")).unwrap(), red_png());
    assert_eq!(std::fs::read_to_string(folder.join("old.png")).unwrap(), "原本的");
    assert_eq!(test.on_disk()[0].items.len(), 4);
    let new: Vec<_> = names_in(test.bench.home.0.path()).into_iter().filter(|name| !around.contains(name)).collect();
    // 圖示與捷徑是照新的群組重建的。
    assert_eq!(new, ["backups", "error.log", "icons", "shortcuts"]);
}

#[gpui_kit::test]
fn picture_still_being_copied_is_not_used_for_the_imported_group(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    let picture = test.bench.home.0.file("red.png");
    std::fs::write(&picture, red_png()).unwrap();
    test.act(|session, cx| session.change_icon("dev", None, 0, &picture, cx));
    test.import(backup(IMPORTED, ""), false);
    test.save();
    assert_eq!((test.on_disk()[0].name.as_str(), test.on_disk()[0].icon.as_deref()), ("匯入的", None));
}

#[gpui_kit::test]
fn notice_uses_the_imported_language(cx: &mut TestAppContext) {
    let mut test = Test::before_import(cx);
    test.import(backup(IMPORTED, r#","settings":{"language":"en"}"#), false);
    assert_eq!(test.last_notice(), Texts(taskbarpop_core::language::Language::En).imported());
}
