//! 整個設定視窗：用沒有畫面的視窗按按鈕、打字，再看檔案與畫面。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::Root;
use gpui_kit::test::{ElementSnapshot, TestEventExt, TestInput, TestQueryExt, TestWindowExt};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, ElementId, ElementInputHandler, Entity, ExternalPaths, FileDropEvent, MouseButton,
    PlatformInput, Task, TestAppContext, Window, point, px, size,
};
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::document::GroupDocument;
use taskbarpop_core::language::{Language, LanguageChoice};
use taskbarpop_core::request::Request;
use taskbarpop_core::settings::{self, Settings, Style, Theme, WhenRunning};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::AutoStart;
use taskbarpop_shell::taskbar::PinState;

use crate::name_box::NameBox;
use crate::outside::{Choose, Open, Outside};
use crate::testing::{Bench, hold, write_shortcut};
use crate::welcome::PinStage;
use crate::window::{Keys, Page, SettingsWindow, Setup};
use crate::worker::Worker;

const GROUPS: &str = r#"{ "groups": [
  { "id": "dev", "name": "開發", "items": [
    { "name": "甲", "path": "D:\\x\\a.exe" }, { "name": "乙", "path": "D:\\x\\b.exe" }, { "name": "丙", "path": "D:\\x\\c.txt" } ] },
  { "id": "chat", "name": "通訊", "items": [ { "name": "丁", "path": "D:\\x\\d.exe" } ] },
  { "id": "empty", "name": "空的", "items": [] }
] }"#;

/// 對外的事都只記下來，結果由測試決定。
#[derive(Default)]
struct Calls {
    /// 選檔案的結果，用完之後當成取消。
    chosen: RefCell<VecDeque<Vec<PathBuf>>>,
    /// 還開著的選檔案視窗。
    choosing: RefCell<Option<futures::channel::oneshot::Receiver<Vec<PathBuf>>>>,
    asked: RefCell<Vec<Choose>>,
    opened: RefCell<Vec<Open>>,
    open_problem: RefCell<Option<String>>,
    sent: RefCell<Vec<Request>>,
    answers: RefCell<VecDeque<Task<bool>>>,
    apps: RefCell<Vec<Item>>,
    started: Cell<usize>,
}

struct Ui {
    bench: Bench,
    calls: Rc<Calls>,
    window: AnyWindowHandle,
    view: Entity<SettingsWindow>,
}

fn apps(names: &[&str]) -> Vec<Item> {
    names.iter().map(|name| Item::app(name, &format!("{name}!App"))).collect()
}

impl Ui {
    fn new(cx: &mut TestAppContext, groups: Option<&str>) -> Self {
        Self::with(cx, groups, false, |_, _| {})
    }

    fn with(cx: &mut TestAppContext, groups: Option<&str>, first_run: bool, prepare: impl FnOnce(&mut Bench, &Calls)) -> Self {
        let mut bench = Bench::new(cx, groups);
        let calls = Rc::new(Calls::default());
        prepare(&mut bench, &calls);
        cx.update(gpui_kit::init);
        let foreground = bench.foreground.clone();
        let setup = Setup {
            files: bench.files.clone(),
            taskbar: bench.taskbar.clone(),
            auto_start: AutoStart::new(r"Software\TaskbarPopTests\Run", r"Software\TaskbarPopTests\Approved", &bench.files.exe),
            keys: Keys { taskband: r"Software\TaskbarPopTests\Taskband".into(), theme: r"Software\TaskbarPopTests\Theme".into() },
            outside: outside(&calls),
            shell: Worker::start("測試的圖示"),
            is_foreground: Some(Rc::new(move |_| foreground.get())),
            first_run,
        };
        let mut view = None;
        let window = cx.open_window(size(px(900.), px(640.)), |window, cx| {
            let content = cx.new(|cx| SettingsWindow::new(setup, window, cx));
            view = Some(content.clone());
            Root::new(content, window, cx)
        });
        let mut ui = Self { bench, calls, window: window.into(), view: view.unwrap() };
        ui.act(|window, _| window.activate_window());
        ui.settle();
        ui
    }

    /// 已經排好的事都做完，畫面也重畫了。
    fn settle(&mut self) {
        let session = self.view.read_with(&self.bench.cx, |view, _| view.session.clone());
        self.bench.built(&session);
        self.act(|window, cx| window.render_frame(cx));
    }

    fn act<T>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> T) -> T {
        self.window.update(&mut self.bench.cx, |_, window, cx| act(window, cx)).unwrap()
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        self.act(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.act(|window, cx| window.press(key, cx));
        self.settle();
    }

    fn input(&mut self, text: &str) {
        self.act(|window, cx| window.input(text, cx));
        self.settle();
    }

    fn find(&mut self, id: impl Into<ElementId>) -> ElementSnapshot {
        self.act(|window, cx| {
            window.render_frame(cx);
            window.find(id)
        })
    }

    fn has(&mut self, id: impl Into<ElementId>) -> bool {
        self.act(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    fn labels(&mut self) -> Vec<String> {
        self.act(|window, cx| {
            window.render_frame(cx);
            window.elements().iter().filter_map(|element| element.label().map(str::to_string)).collect()
        })
    }

    fn see<T>(&mut self, see: impl FnOnce(&SettingsWindow, &App) -> T) -> T {
        self.view.read_with(&self.bench.cx, see)
    }

    fn go_to(&mut self, page: Page) {
        let view = self.view.clone();
        self.act(|window, cx| view.update(cx, |view, cx| view.go_to(page, window, cx)));
        self.settle();
    }

    fn notice(&mut self) -> Option<String> {
        self.see(|view, _| view.notice.as_ref().map(|notice| notice.text.clone()))
    }

    /// 存進檔案之後的群組。
    fn saved(&mut self) -> Vec<Group> {
        let session = self.see(|view, _| view.session.clone());
        self.act(|_, cx| session.update(cx, |session, cx| session.save_now(cx)));
        self.settle();
        GroupDocument::load(&self.bench.files.groups).groups().to_vec()
    }

    fn items(&mut self) -> Vec<String> {
        self.saved()[0].items.iter().map(|item| item.name.clone()).collect()
    }

    fn settings(&self) -> Settings {
        settings::load(&self.bench.files.settings)
    }

    fn group_name(&mut self) -> Entity<NameBox> {
        self.see(|view, cx| view.groups_page.read(cx).group_name.clone())
    }

    fn shown_group_name(&mut self) -> String {
        let name = self.group_name();
        self.act(|_, cx| name.read(cx).input.read(cx).value().to_string())
    }

    fn type_group_name(&mut self, text: &str) {
        let name = self.group_name();
        self.act(|window, cx| name.update(cx, |name, cx| name.focus_and_select_all(window, cx)));
        self.settle();
        self.input(text);
    }

    fn drop_files(&mut self, files: &[&str]) {
        let at = self.find("detail").bounds().center();
        let paths = ExternalPaths(files.iter().map(PathBuf::from).collect());
        self.act(|window, cx| {
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths }), cx);
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Pending { position: at }), cx);
            window.render_frame(cx);
        });
        assert!(self.see(|view, cx| view.groups_page.read(cx).drop_hint));
        self.act(|window, cx| {
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Submit { position: at }), cx);
        });
        self.settle();
    }

    fn preview(&mut self) -> Option<(Option<String>, Settings, bool)> {
        self.see(|view, cx| view.look_page.read(cx).preview.read(cx).shown())
    }

    fn stages(&mut self) -> Vec<PinStage> {
        self.see(|view, cx| view.welcome.as_ref().unwrap().read(cx).entries.iter().map(|entry| entry.stage).collect())
    }

    fn step(&mut self) -> Option<i32> {
        self.see(|view, cx| view.welcome.as_ref().map(|welcome| welcome.read(cx).step))
    }
}

fn outside(calls: &Rc<Calls>) -> Outside {
    let [a, b, c, d, e] = std::array::from_fn(|_| calls.clone());
    Outside {
        choose: Rc::new(move |what, _, cx| {
            a.asked.borrow_mut().push(what);
            if let Some(answer) = a.choosing.borrow_mut().take() {
                return cx.background_spawn(async move { answer.await.unwrap_or_default() });
            }
            Task::ready(a.chosen.borrow_mut().pop_front().unwrap_or_default())
        }),
        open: Rc::new(move |what, _| {
            b.opened.borrow_mut().push(what);
            Task::ready(b.open_problem.borrow().clone())
        }),
        send: Rc::new(move |request, _| {
            c.sent.borrow_mut().push(request);
            c.answers.borrow_mut().pop_front().unwrap_or(Task::ready(true))
        }),
        list_apps: Rc::new(move |_| Task::ready(d.apps.borrow().clone())),
        start_background: Rc::new(move || e.started.set(e.started.get() + 1)),
    }
}

/* ---------- 群組頁 ---------- */

#[gpui_kit::test]
fn typing_a_group_name_follows_the_list_and_is_saved(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_group_name("新名字");
    assert_eq!(ui.find(("group", 0usize)).label(), Some("新名字"));
    assert_eq!(ui.saved()[0].name, "新名字");
}

#[gpui_kit::test]
fn cleared_name_goes_back_after_leaving(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_group_name("改過");
    ui.press("ctrl-a");
    ui.press("backspace");
    assert_eq!(ui.shown_group_name(), "");
    ui.click(("group", 0usize));
    assert_eq!((ui.shown_group_name().as_str(), ui.saved()[0].name.as_str()), ("開發", "開發"));
}

#[gpui_kit::test]
fn name_stops_at_forty_characters(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_group_name(&"長".repeat(41));
    assert_eq!(ui.shown_group_name(), "長".repeat(40));
    assert_eq!(ui.saved()[0].name, "長".repeat(40));
}

#[gpui_kit::test]
fn long_name_from_the_file_goes_back_when_it_is_still_too_long(cx: &mut TestAppContext) {
    let long = "長".repeat(50);
    let mut ui = Ui::new(cx, Some(&GROUPS.replace("開發", &long)));
    ui.type_group_name(&"短".repeat(45));
    ui.click(("group", 0usize));
    assert_eq!(ui.shown_group_name(), long);
    assert_eq!(ui.notice(), Some(Texts::current().name_too_long(40)));
    assert_eq!(ui.saved()[0].name, long);
}

#[gpui_kit::test]
fn text_still_being_composed_is_not_saved(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let name = ui.group_name();
    ui.act(|window, cx| name.update(cx, |name, cx| name.focus_and_select_all(window, cx)));
    let input = ui.act(|_, cx| name.read(cx).input.clone());
    let bounds = Bounds::default();
    ui.act(|window, cx| TestInput::new(ElementInputHandler::new(bounds, input.clone()), window).compose_text(None, "ㄒㄧㄣ", None, cx));
    assert_eq!(ui.saved()[0].name, "開發");
    ui.act(|window, cx| TestInput::new(ElementInputHandler::new(bounds, input), window).commit_text("新", cx));
    ui.settle();
    assert_eq!(ui.saved()[0].name, "新");
}

#[gpui_kit::test]
fn new_group_is_ready_to_be_named_and_removing_can_be_undone(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click("new-group");
    ui.input("遊戲");
    assert_eq!(ui.saved()[3].name, "遊戲");
    ui.click("delete-group");
    assert_eq!(ui.saved().len(), 3);
    assert!(ui.notice().unwrap().contains("遊戲"));
    ui.click("notice-button");
    assert_eq!(ui.saved()[3].name, "遊戲");
    assert_eq!(ui.notice(), None);
}

#[gpui_kit::test]
fn arrow_keys_select_groups_and_keep_the_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("group", 0usize));
    ui.press("down");
    ui.press("down");
    assert_eq!(ui.shown_group_name(), "空的");
    assert_eq!(ui.find(("group", 2usize)).focused(), Some(true));
    ui.press("home");
    assert_eq!(ui.shown_group_name(), "開發");
}

#[gpui_kit::test]
fn items_move_with_the_keyboard_and_the_focus_follows(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.act(|window, cx| {
        let position = window.find(("grip", 0usize)).bounds().center();
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_up(position, MouseButton::Left, cx);
    });
    ui.press("up");
    ui.press("down");
    assert_eq!(ui.items(), ["乙", "甲", "丙"]);
    assert_eq!(ui.find(("grip", 1usize)).focused(), Some(true));
    ui.press("down");
    ui.press("down");
    assert_eq!(ui.items(), ["乙", "丙", "甲"]);
}

#[gpui_kit::test]
fn items_move_by_dragging_and_escape_cancels(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let (from, to) = (ui.find(("grip", 0usize)).bounds().center(), ui.find(("grip", 2usize)).bounds().center());
    let below = to + point(px(0.), px(15.));
    ui.act(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(from + point(px(0.), px(20.)), Some(MouseButton::Left), cx);
        window.pointer_move(below, Some(MouseButton::Left), cx);
    });
    assert_eq!(ui.see(|view, cx| view.groups_page.read(cx).drag), Some((0, 3)));
    ui.act(|window, cx| window.pointer_up(below, MouseButton::Left, cx));
    ui.settle();
    assert_eq!(ui.items(), ["乙", "丙", "甲"]);
    ui.act(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(from + point(px(0.), px(20.)), Some(MouseButton::Left), cx);
        window.pointer_move(below, Some(MouseButton::Left), cx);
        window.press("escape", cx);
        window.pointer_up(below, MouseButton::Left, cx);
    });
    ui.settle();
    assert_eq!(ui.see(|view, cx| view.groups_page.read(cx).drag), None);
    assert_eq!(ui.items(), ["乙", "丙", "甲"]);
}

#[gpui_kit::test]
fn removing_an_item_moves_the_focus_and_can_be_undone(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("remove", 2usize));
    assert_eq!(ui.items(), ["甲", "乙"]);
    assert_eq!(ui.find(("remove", 1usize)).focused(), Some(true));
    ui.click("notice-button");
    assert_eq!(ui.items(), ["甲", "乙", "丙"]);
}

#[gpui_kit::test]
fn shield_switches_running_as_administrator_and_is_hidden_for_documents(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let started = std::time::Instant::now();
    while !ui.has(("admin", 0usize)) {
        assert!(started.elapsed().as_secs() < 20);
        ui.settle();
    }
    assert!(!ui.has(("admin", 2usize)));
    ui.click(("admin", 0usize));
    assert!(ui.saved()[0].items[0].admin);
    ui.click(("admin", 0usize));
    assert!(!ui.saved()[0].items[0].admin);
}

#[gpui_kit::test]
fn browsed_and_dropped_files_are_added(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let (a, b) = (ui.bench.home.0.file("一.txt"), ui.bench.home.0.file("二.txt"));
    for file in [&a, &b] {
        std::fs::write(file, "").unwrap();
    }
    ui.click("browse");
    assert_eq!(ui.items().len(), 3);
    ui.calls.chosen.borrow_mut().push_back(vec![a]);
    ui.click("browse");
    assert_eq!(ui.items(), ["甲", "乙", "丙", "一"]);
    ui.drop_files(&[b.to_str().unwrap()]);
    assert_eq!(ui.items(), ["甲", "乙", "丙", "一", "二"]);
    assert!(!ui.see(|view, cx| view.groups_page.read(cx).drop_hint));
    assert_eq!(*ui.calls.asked.borrow(), [Choose::Files, Choose::Files]);
}

#[gpui_kit::test]
fn browsed_files_go_to_the_group_whose_button_was_pressed(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let file = ui.bench.home.0.file("一.txt");
    std::fs::write(&file, "").unwrap();
    let (sender, receiver) = futures::channel::oneshot::channel();
    *ui.calls.choosing.borrow_mut() = Some(receiver);
    ui.click("browse");
    ui.click(("group", 1usize));
    sender.send(vec![file]).unwrap();
    ui.settle();
    let counts: Vec<_> = ui.saved().iter().map(|group| group.items.len()).collect();
    assert_eq!(counts, [4, 1, 0]);
}

#[gpui_kit::test]
fn full_group_cannot_take_more(cx: &mut TestAppContext) {
    let items: Vec<_> = (0..12).map(|n| format!(r#"{{ "name": "{n}", "path": "D:\\x\\{n}.exe" }}"#)).collect();
    let groups = format!(r#"{{ "groups": [ {{ "id": "a", "name": "滿", "items": [ {} ] }} ] }}"#, items.join(","));
    let mut ui = Ui::new(cx, Some(&groups));
    assert_eq!(ui.find("add-apps").disabled(), Some(true));
    assert_eq!(ui.find("browse").disabled(), Some(true));
    ui.click(("remove", 0usize));
    assert_ne!(ui.find("add-apps").disabled(), Some(true));
}

#[gpui_kit::test]
fn pin_box_follows_the_taskbar(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    assert_eq!(ui.find("pin").checked(), Some(false));
    ui.click("pin");
    assert_eq!(ui.find("pin").checked(), Some(true));
    assert_eq!(ui.find("pin").disabled(), Some(true));
    ui.bench.taskbar.answer(0, false);
    ui.settle();
    assert_eq!(ui.find("pin").checked(), Some(false));
    assert!(ui.notice().is_some());
    ui.click("pin");
    ui.bench.taskbar.found.set(PinState::Pinned);
    ui.bench.taskbar.answer(1, true);
    ui.settle();
    assert_eq!(ui.find("pin").checked(), Some(true));
    // 沒有 App 的群組不能釘選。
    ui.bench.taskbar.found.set(PinState::NotPinned);
    ui.click(("group", 2usize));
    assert_eq!(ui.find("pin").disabled(), Some(true));
}

#[gpui_kit::test]
fn folder_is_offered_when_windows_cannot_pin(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| {
        bench.taskbar.supported.set(false);
        write_shortcut(&bench.files.shortcuts, "dev", "開發", &bench.files.exe);
    });
    assert!(!ui.has("pin"));
    *ui.calls.open_problem.borrow_mut() = Some("打不開".into());
    ui.click("open-shortcuts");
    assert_eq!(*ui.calls.opened.borrow(), [Open::ShortcutsFolder]);
    assert_eq!(ui.notice().as_deref(), Some("打不開"));
}

#[gpui_kit::test]
fn errors_are_listed_instead_of_the_groups(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(r#"{ "groups": [ { "id": "壞 掉", "name": "x", "items": [] } ] }"#));
    assert!(!ui.has("new-group"));
    ui.click("open-groups-file");
    assert_eq!(*ui.calls.opened.borrow(), [Open::GroupsFile]);
}

#[gpui_kit::test]
fn notice_goes_away_after_seven_seconds(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("remove", 0usize));
    ui.bench.advance(6_900);
    assert!(ui.notice().is_some());
    ui.bench.advance(200);
    assert_eq!(ui.notice(), None);
}

/* ---------- 加入 App ---------- */

#[gpui_kit::test]
fn picked_apps_are_added_in_order_and_the_focus_returns(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |_, calls| *calls.apps.borrow_mut() = apps(&["Alpha", "Beta", "Gamma"]));
    ui.click("add-apps");
    ui.input("a");
    ui.click(("app", 2usize));
    ui.click(("app", 0usize));
    ui.click("add");
    assert_eq!(ui.items(), ["甲", "乙", "丙", "Gamma", "Alpha"]);
    assert_eq!(ui.find("add-apps").focused(), Some(true));
}

#[gpui_kit::test]
fn picker_searches_marks_added_apps_and_closes_with_escape(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |_, calls| *calls.apps.borrow_mut() = apps(&["Alpha", "Beta"]));
    ui.click("add-apps");
    ui.input("bet");
    assert!(ui.has(("app", 1usize)) && !ui.has(("app", 0usize)));
    ui.click(("app", 1usize));
    ui.press("escape");
    assert!(!ui.has("add"));
    assert_eq!(ui.items().len(), 3);
    ui.click("add-apps");
    ui.click(("app", 1usize));
    ui.click("add");
    ui.click("add-apps");
    assert_eq!(ui.find(("app", 1usize)).disabled(), Some(true));
    assert_eq!(ui.find(("app", 1usize)).label(), Some(format!("Beta, {}", Texts::current().added()).as_str()));
}

#[gpui_kit::test]
fn picker_list_is_one_tab_stop_and_works_with_the_keyboard(cx: &mut TestAppContext) {
    let names: Vec<_> = (0..60).map(|n| format!("App {n:02}")).collect();
    let mut ui = Ui::with(cx, Some(GROUPS), false, |_, calls| *calls.apps.borrow_mut() = names.iter().map(|name| Item::app(name, name)).collect());
    ui.click("add-apps");
    ui.press("tab");
    assert_eq!(ui.find("app-list").focused(), Some(true));
    ui.press("space");
    ui.press("end");
    ui.press("space");
    assert_eq!(ui.find(("app", 59usize)).checked(), Some(true));
    ui.press("tab");
    assert_eq!(ui.find("cancel").focused(), Some(true));
    ui.click("add");
    assert_eq!(ui.items(), ["甲", "乙", "丙", "App 00", "App 59"]);
}

/* ---------- 外觀頁 ---------- */

#[gpui_kit::test]
fn choosing_a_look_saves_only_that_field_and_updates_the_preview(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    assert!(!ui.bench.files.settings.exists());
    assert_eq!(ui.preview().unwrap().0.as_deref(), Some("開發"));
    ui.click(("style", 1usize));
    assert_eq!(ui.settings(), Settings { style: Style::ALL[1], ..Default::default() });
    assert_eq!(ui.preview().unwrap().1.style, Style::ALL[1]);
    assert_eq!(ui.find(("style", 1usize)).checked(), Some(true));
    // 方向鍵也能選，到頭會繞到另一端。
    ui.press("up");
    ui.press("up");
    assert_eq!(ui.settings().style, Style::ALL[2]);
}

#[gpui_kit::test]
fn look_changed_elsewhere_is_shown(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    std::fs::write(&ui.bench.files.settings, r#"{ "theme": "dark", "style": "fan" }"#).unwrap();
    let view = ui.view.clone();
    ui.bench.until_in_time("預覽換成深色", |cx| {
        view.read(cx).look_page.read(cx).preview.read(cx).shown().is_some_and(|(_, look, light)| look.theme == Theme::Dark && !light)
    });
}

#[gpui_kit::test]
fn look_that_cannot_be_saved_goes_back(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    let held = hold(&ui.bench.files.settings);
    ui.click(("feel", 2usize));
    assert!(ui.notice().is_some());
    assert_eq!(ui.find(("feel", 2usize)).checked(), Some(false));
    drop(held);
}

#[gpui_kit::test]
fn preview_of_an_empty_group_uses_the_first_group_with_apps(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("group", 2usize));
    ui.go_to(Page::Look);
    assert_eq!(ui.preview().unwrap().0.as_deref(), Some("開發"));
    let mut ui = {
        drop(ui);
        Ui::new(cx, Some(r#"{ "groups": [] }"#))
    };
    ui.go_to(Page::Look);
    assert_eq!(ui.preview().unwrap().0, None);
}

/* ---------- 一般頁與語言 ---------- */

#[gpui_kit::test]
fn switching_to_open_windows_is_saved_both_ways(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::General);
    assert_eq!(ui.find("switch-windows").checked(), Some(true));
    ui.click("switch-windows");
    assert_eq!(ui.settings().when_running, WhenRunning::Launch);
    ui.click("switch-windows");
    assert_eq!(ui.settings().when_running, WhenRunning::Switch);
    // 用別的資料夾執行時不能改啟動項目；沒有更新功能時沒有更新的兩列。
    assert_eq!(ui.find("auto-start").disabled(), Some(true));
    assert!(!ui.has("auto-update") && !ui.has("update"));
}

#[gpui_kit::test]
fn setting_that_cannot_be_saved_goes_back(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::General);
    let held = hold(&ui.bench.files.settings);
    ui.click("switch-windows");
    assert!(ui.notice().is_some());
    assert_eq!(ui.find("switch-windows").checked(), Some(true));
    drop(held);
}

#[gpui_kit::test]
fn update_button_waits_and_reports_no_answer(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, calls| {
        bench.files.update_state = Some(bench.home.0.file("update.json"));
        calls.answers.borrow_mut().push_back(Task::ready(false));
    });
    ui.go_to(Page::General);
    ui.click("update");
    assert_eq!(*ui.calls.sent.borrow(), [Request::CheckUpdate]);
    assert_eq!(ui.notice(), Some(Texts::current().background_not_responding()));
    let (sender, receiver) = futures::channel::oneshot::channel::<bool>();
    let waiting = ui.bench.cx.update(|cx| cx.background_spawn(async move { receiver.await.unwrap_or(false) }));
    ui.calls.answers.borrow_mut().push_back(waiting);
    ui.act(|window, cx| window.press("tab", cx));
    ui.click("update");
    assert_eq!(ui.find("update").disabled(), Some(true));
    sender.send(true).unwrap();
    ui.settle();
    assert_ne!(ui.find("update").disabled(), Some(true));
}

#[gpui_kit::test]
fn automatic_updates_are_on_by_default_and_switching_changes_nothing_else(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| {
        bench.files.update_state = Some(bench.home.0.file("update.json"));
        std::fs::write(&bench.files.settings, r#"{ "theme": "dark", "other": 1 }"#).unwrap();
    });
    ui.go_to(Page::General);
    assert_eq!(ui.find("auto-update").checked(), Some(true));
    ui.click("auto-update");
    assert_eq!(std::fs::read_to_string(&ui.bench.files.settings).unwrap(), "{ \"theme\": \"dark\", \"other\": 1, \"autoUpdate\": \"off\" }\n");
    ui.click("auto-update");
    assert_eq!(ui.settings(), Settings { theme: Theme::Dark, ..Default::default() });
}

#[gpui_kit::test]
fn update_progress_moves_and_stays_while_the_file_cannot_be_read(cx: &mut TestAppContext) {
    use taskbarpop_update::{manifest::Manifest, state::{State, Status}};
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    ui.go_to(Page::General);
    let path = ui.bench.files.update_state.clone().unwrap();
    let manifest = Manifest { version: "9.0.0".into(), size: 2_000_000, sha256: "a".repeat(64), signature: "AAAA".into() };
    let write = |percent| {
        let state = State { status: Status::Downloading, percent, manifest: Some(manifest.clone()), process_id: std::process::id(), ..Default::default() };
        state.write(&path, true).unwrap();
    };
    let shown = |ui: &mut Ui| ui.find("update-status").value().unwrap_or_default().to_string();
    let wait = |ui: &mut Ui, percent: i32| {
        let started = std::time::Instant::now();
        while shown(ui) != Texts::current().downloading_update("9.0.0", percent) {
            assert!(started.elapsed().as_secs() < 20, "{percent}：{}", shown(ui));
            std::thread::sleep(std::time::Duration::from_millis(5));
            ui.bench.advance(5);
        }
    };
    for percent in 1..=10 {
        write(percent);
    }
    wait(&mut ui, 10);
    let held = hold(&path);
    ui.bench.advance(300);
    assert_eq!(shown(&mut ui), Texts::current().downloading_update("9.0.0", 10));
    drop(held);
    write(80);
    wait(&mut ui, 80);
}

#[gpui_kit::test]
fn every_language_translates_every_page(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    for language in Language::ALL {
        let texts = Texts(language);
        ui.go_to(Page::General);
        let look = ui.see(|view, _| view.look.clone());
        ui.act(|_, cx| {
            look.update(cx, |look, cx| look.save(settings::Change::Language(LanguageChoice::Set(language)), cx)).unwrap();
        });
        ui.settle();
        let has = |ui: &mut Ui, text: String| assert!(ui.labels().contains(&text), "{language:?} 沒有「{text}」");
        has(&mut ui, texts.appearance_page());
        has(&mut ui, texts.switch_to_open_windows());
        has(&mut ui, texts.check_for_updates());
        ui.go_to(Page::Look);
        has(&mut ui, texts.style_circle());
        has(&mut ui, texts.play_again());
        ui.go_to(Page::Groups);
        has(&mut ui, texts.new_group());
        has(&mut ui, texts.display_name());
    }
}

#[gpui_kit::test]
fn selection_and_typing_survive_a_language_change(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("group", 1usize));
    ui.type_group_name("打到一半");
    std::fs::write(&ui.bench.files.settings, r#"{ "language": "en" }"#).unwrap();
    ui.bench.until_in_time("換成英文", |_| Texts::current() == Texts(Language::En));
    ui.settle();
    assert_eq!(ui.shown_group_name(), "打到一半");
    assert!(ui.labels().contains(&"打到一半".to_string()));
    assert_eq!(ui.saved()[1].name, "打到一半");
}

/// 從頭一直按 Tab，依序到了哪些元件，繞回第一個時停下。
fn tab_order(ui: &mut Ui) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    loop {
        ui.press("tab");
        let focused = ui.act(|window, _| {
            let elements = window.elements();
            let found = elements.iter().find(|element| element.try_focused().ok().flatten() == Some(true));
            found.map_or("?".into(), |element| element.author_id().or(element.label()).map_or_else(|| format!("{:?}", element.path().last().unwrap()), str::to_string))
        });
        if order.first() == Some(&focused) || order.len() > 60 {
            return order;
        }
        order.push(focused);
    }
}

#[gpui_kit::test]
fn everything_can_be_reached_with_the_tab_key(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    ui.act(|window, cx| window.blur(cx));
    let order = tab_order(&mut ui);
    assert_eq!(order.len(), 23, "{order:?}");
    assert_eq!(order[..4], ["群組", "開發", "新增群組", "更換群組圖示"]);
    assert_eq!(order[7..9], ["調整「甲」的順序", "更換「甲」的圖示"]);
    assert_eq!(order[21..], ["加入 App", "瀏覽檔案…"]);
    ui.go_to(Page::Look);
    assert_eq!(tab_order(&mut ui), ["外觀", "圓形底", "絲滑微彈", "跟隨系統", "再播一次"]);
    ui.go_to(Page::General);
    let order = ["一般", "語言（Language）", "切換到已開的視窗", "打開資料夾", "打開 groups.json", "自動更新", "檢查更新"];
    assert_eq!(tab_order(&mut ui), order);
    drop(ui);
    let mut ui = welcome(cx, browsers());
    assert_eq!(tab_order(&mut ui), ["Google Chrome", "下一步", "瀏覽器"]);
}

#[gpui_kit::test]
fn plain_texts_can_be_read_by_assistive_technology(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(r#"{ "groups": [] }"#));
    let texts = Texts::current();
    assert_eq!(ui.find("no-groups").value().map(str::to_string), Some(texts.no_groups()));
    ui.go_to(Page::General);
    let hint = gpui_kit::SharedString::from(format!("hint-{}", texts.auto_start()));
    assert_eq!(ui.find(hint).value().map(str::to_string), Some(texts.auto_start_hint()));
}

/* ---------- 視窗 ---------- */

#[gpui_kit::test]
fn opening_again_selects_the_group_and_closes_its_picker(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click("add-apps");
    let view = ui.view.clone();
    ui.act(|window, cx| view.update(cx, |view, cx| view.show_group(None, window, cx)));
    assert!(ui.has("add"));
    ui.act(|window, cx| view.update(cx, |view, cx| view.show_group(Some("chat"), window, cx)));
    ui.settle();
    assert!(!ui.has("add"));
    assert_eq!(ui.shown_group_name(), "通訊");
}

#[gpui_kit::test]
fn window_stays_open_when_it_cannot_save_unless_it_must_exit(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let held = hold(&ui.bench.files.groups);
    let name = ui.group_name();
    ui.act(|window, cx| name.update(cx, |name, cx| name.focus_and_select_all(window, cx)));
    ui.act(|window, cx| window.input("改名", cx));
    let view = ui.view.clone();
    assert!(!ui.act(|_, cx| view.update(cx, |view, cx| view.close(false, cx))));
    assert!(ui.notice().is_some());
    drop(held);
    assert!(ui.act(|_, cx| view.update(cx, |view, cx| view.close(true, cx))));
}

/* ---------- 歡迎畫面 ---------- */

const BROWSERS: [&str; 2] = ["Google Chrome", "Firefox"];

fn browsers() -> Vec<Item> {
    vec![Item::app(BROWSERS[0], "Chrome"), Item::app(BROWSERS[1], "Firefox-308046B0AF4A39CB")]
}

fn welcome(cx: &mut TestAppContext, installed: Vec<Item>) -> Ui {
    Ui::with(cx, None, true, |_, calls| *calls.apps.borrow_mut() = installed)
}

#[gpui_kit::test]
fn welcome_writes_what_is_ticked_and_goes_through_the_steps(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    assert_eq!(ui.step(), Some(1));
    assert_eq!(ui.find(("category", 0usize)).focused(), Some(true));
    assert_eq!(ui.find(("category", 0usize)).checked(), Some(true));
    ui.click(("app", 1usize));
    assert_eq!(ui.find(("category", 0usize)).checked(), Some(true));
    assert!(!ui.bench.files.groups.exists());
    ui.click("next");
    assert_eq!((ui.step(), ui.calls.started.get()), (Some(2), 1));
    let groups = GroupDocument::load(&ui.bench.files.groups).groups().to_vec();
    assert_eq!((groups.len(), groups[0].items.len()), (1, 1));
    assert_eq!(ui.stages(), [PinStage::NotPinned]);
    assert_eq!(ui.find("next").focused(), Some(true));
    ui.click(("put", 0usize));
    assert_eq!(ui.stages(), [PinStage::Waiting]);
    ui.bench.taskbar.answer(0, true);
    ui.settle();
    assert_eq!(ui.stages(), [PinStage::Pinned]);
    ui.click("next");
    ui.click("next");
    assert_eq!(ui.step(), None);
    assert_eq!(ui.find(("page", 0usize)).focused(), Some(true));
}

#[gpui_kit::test]
fn unticking_the_category_unticks_its_apps_and_makes_an_empty_file(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    ui.click(("category", 0usize));
    assert_eq!(ui.find(("app", 0usize)).checked(), Some(false));
    assert_eq!(ui.find("next").label(), Some(Texts::current().make_own_groups().as_str()));
    ui.click(("app", 0usize));
    assert_eq!(ui.find("next").label(), Some(Texts::current().next().as_str()));
    ui.click(("app", 0usize));
    ui.click("next");
    assert_eq!((ui.step(), ui.saved().len(), ui.calls.started.get()), (None, 0, 1));
}

#[gpui_kit::test]
fn holding_enter_goes_only_one_step(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, Vec::new());
    assert_eq!(ui.find("next").focused(), Some(true));
    drop(ui);
    let mut ui = welcome(cx, browsers());
    ui.click("next");
    ui.act(|window, cx| {
        for _ in 0..5 {
            window.key_down("enter", true, cx);
        }
        window.key_up("enter", cx);
    });
    ui.settle();
    assert_eq!(ui.step(), Some(2));
    ui.press("enter");
    assert_eq!(ui.step(), Some(3));
}

#[gpui_kit::test]
fn refused_group_says_why_inside_the_welcome_page(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    ui.click("next");
    ui.click(("put", 0usize));
    ui.bench.taskbar.answer(0, false);
    ui.settle();
    assert_eq!((ui.stages(), ui.notice()), (vec![PinStage::NotPinned], None));
    assert!(ui.see(|view, cx| !view.welcome.as_ref().unwrap().read(cx).problem.is_empty()));
    ui.click("next");
    assert!(ui.see(|view, cx| view.welcome.as_ref().unwrap().read(cx).problem.is_empty()));
}

#[gpui_kit::test]
fn window_in_the_background_does_not_take_the_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, None, true, |bench, calls| {
        bench.foreground.set(false);
        *calls.apps.borrow_mut() = browsers();
    });
    assert_eq!(ui.find(("category", 0usize)).focused(), Some(false));
    ui.bench.foreground.set(true);
    let view = ui.view.clone();
    ui.act(|window, cx| view.update(cx, |view, cx| view.reveal(Some("chat"), window, cx)));
    ui.settle();
    assert_eq!(ui.step(), Some(1));
    assert_eq!(ui.find(("category", 0usize)).focused(), Some(true));
}

#[gpui_kit::test]
fn file_that_already_exists_skips_the_welcome_page(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), true, |_, _| {});
    assert_eq!((ui.step(), ui.calls.started.get()), (None, 1));
    drop(ui);
    // 沒有要求第一次啟動時，沒有檔案也不顯示。
    ui = Ui::new(cx, None);
    assert_eq!((ui.step(), ui.calls.started.get()), (None, 0));
}

#[gpui_kit::test]
fn groups_that_cannot_be_written_keep_the_first_step(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    // 暫存檔的位置被資料夾占用，檔案就寫不進去。
    let temp = format!("groups.json.{}-{}.tmp", std::process::id(), unsafe { windows::Win32::System::Threading::GetCurrentThreadId() });
    let temp = ui.bench.home.0.file(&temp);
    std::fs::create_dir(&temp).unwrap();
    ui.click("next");
    assert_eq!((ui.step(), ui.calls.started.get()), (Some(1), 0));
    assert!(ui.see(|view, cx| !view.welcome.as_ref().unwrap().read(cx).problem.is_empty()));
    std::fs::remove_dir(&temp).unwrap();
    ui.click("next");
    assert_eq!((ui.step(), ui.calls.started.get()), (Some(2), 1));
    assert_eq!(ui.saved().len(), 1);
}

#[gpui_kit::test]
fn file_made_elsewhere_during_the_welcome_page_is_used_and_not_changed(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    std::fs::write(&ui.bench.files.groups, GROUPS).unwrap();
    ui.click("next");
    assert_eq!((ui.step(), ui.calls.started.get()), (None, 1));
    assert_eq!(std::fs::read_to_string(&ui.bench.files.groups).unwrap(), GROUPS);
    assert_eq!(ui.shown_group_name(), "開發");
}

#[gpui_kit::test]
fn closing_the_welcome_page_early_writes_nothing(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, browsers());
    let view = ui.view.clone();
    assert!(ui.act(|_, cx| view.update(cx, |view, cx| view.close(false, cx))));
    assert!(!ui.bench.files.groups.exists() && !ui.bench.files.settings.exists());
    assert_eq!(ui.calls.started.get(), 0);
    drop(ui);

    let mut ui = welcome(cx, browsers());
    ui.click("next");
    let view = ui.view.clone();
    assert!(ui.act(|_, cx| view.update(cx, |view, cx| view.close(false, cx))));
    assert_eq!(GroupDocument::load(&ui.bench.files.groups).groups().len(), 1);
}

#[gpui_kit::test]
fn each_group_of_the_welcome_page_remembers_its_own_state(cx: &mut TestAppContext) {
    let mut ui = welcome(cx, [browsers(), vec![Item::app("Discord", "com.squirrel.Discord.Discord")]].concat());
    // 只有一部分類別預設勾選，這裡全部都要。
    for at in 0..2usize {
        if ui.find(("category", at)).checked() != Some(true) {
            ui.click(("category", at));
        }
    }
    ui.click("next");
    assert_eq!(ui.stages(), [PinStage::NotPinned; 2]);
    ui.click(("put", 0usize));
    ui.click(("put", 1usize));
    assert_eq!(ui.stages(), [PinStage::Waiting, PinStage::NotPinned]);
    assert_eq!(ui.bench.taskbar.requested.borrow().len(), 1);
    ui.bench.taskbar.answer(0, true);
    ui.settle();
    assert_eq!(ui.stages(), [PinStage::Pinned, PinStage::NotPinned]);
    // 一分鐘沒有回應可以再試；之後才按「是」也算數。
    ui.click(("put", 1usize));
    ui.bench.advance(60_100);
    ui.settle();
    assert_eq!(ui.stages(), [PinStage::Pinned, PinStage::NotPinned]);
    ui.bench.taskbar.answer(1, true);
    ui.settle();
    assert_eq!(ui.stages(), [PinStage::Pinned; 2]);
}
