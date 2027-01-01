//! 整個設定視窗：用沒有畫面的視窗按按鈕、打字，再看檔案與畫面。

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;
use gpui_kit::component::Root;
use gpui_kit::test::{ElementSnapshot, TestEventExt, TestInput, TestQueryExt, TestWindowExt};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, DevicePixels, ElementId, ElementInputHandler, Entity, ExternalPaths, FileDropEvent, Font, FontId,
    FontMetrics, FontRun, GlyphId, LineLayout, MouseButton, NoopTextSystem, Pixels, PlatformInput, PlatformTextSystem, RenderGlyphParams,
    RenderImage, ScrollDelta, ShapedGlyph, SharedString, Size, Task, TestAppContext, TextRenderingMode, VisualTestContext, Window, point, px,
    size,
};
use taskbarpop_core::backup_file;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::document::GroupDocument;
use taskbarpop_core::hotkey::{self, Hotkey, Unavailable};
use taskbarpop_core::language::{Language, LanguageChoice};
use taskbarpop_core::request::Request;
use taskbarpop_core::settings::{self, CollapseOnLeave, LayoutKind, Settings, Show, Style, Theme, WhenRunning};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::{AutoStart, VALUE_NAME};
use taskbarpop_shell::com::in_sta;
use taskbarpop_shell::presence::{self, Presence};
use taskbarpop_shell::registry;
use taskbarpop_shell::taskbar::PinState;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
use windows_core::{GUID, HSTRING};

use crate::diagnostics::{self, LogSummary, Screen, System};
use crate::hotkey_recorder::{Input, Limits, Recorder, Report};
use crate::icons::Icons;
use crate::key_hook::Stop;
use crate::name_box::NameBox;
use crate::outside::{self, Choose, Open, Outside};
use crate::testing::{Bench, backup_text, backups_of, hold, names_in, red_png, write_shortcut};
use crate::welcome::PinStage;
use crate::window::{Keys, Page, SettingsWindow, Setup};
use crate::worker::Worker;

const GROUPS: &str = r#"{ "groups": [
  { "id": "dev", "name": "開發", "items": [
    { "name": "甲", "path": "D:\\x\\a.exe" }, { "name": "乙", "path": "D:\\x\\b.exe" }, { "name": "丙", "path": "D:\\x\\c.txt" } ] },
  { "id": "chat", "name": "通訊", "items": [ { "name": "丁", "path": "D:\\x\\d.exe" } ] },
  { "id": "empty", "name": "空的", "items": [] }
] }"#;

/// 假的錄製來源做的一次錄製。按鍵由測試送進去，走的是和真的攔截相同的那一份規則，所以不碰真的鍵盤。
struct FakeRecording {
    /// 開始時交給規則的：別的群組用掉的快捷鍵與群組的名稱。
    taken: Vec<(Hotkey, String)>,
    recorder: RefCell<Recorder>,
    reports: UnboundedSender<Report>,
    /// 規則還沒結束時，畫面要求停止了幾次。
    stop_requests: Cell<usize>,
    /// 畫面已經放掉這一次，不再收它的結果。
    released: Cell<bool>,
}

impl FakeRecording {
    /// 開始錄製後一秒，離規則的兩個期限都還很遠。
    const SOON: Duration = Duration::from_secs(1);

    /// 還攔著按鍵。
    fn is_running(&self) -> bool {
        self.recorder.borrow().remaining(Self::SOON).is_some()
    }

    /// 把規則剛說的結果交給畫面。
    fn forward(&self) {
        for report in self.recorder.borrow_mut().take_reports() {
            let _ = self.reports.unbounded_send(report);
        }
    }
}

/// 對外的事都只記下來，結果由測試決定。
#[derive(Default)]
struct Calls {
    /// 選檔案的結果，用完之後當成取消。
    chosen: RefCell<VecDeque<Vec<PathBuf>>>,
    /// 還開著的選檔案視窗。
    choosing: RefCell<Option<futures::channel::oneshot::Receiver<Vec<PathBuf>>>>,
    asked: RefCell<Vec<Choose>>,
    /// 匯出檔要存在哪裡，用完之後當成取消。
    save_to: RefCell<VecDeque<PathBuf>>,
    /// 每次選匯出檔的位置時預設的檔名。
    save_names: RefCell<Vec<String>>,
    opened: RefCell<Vec<Open>>,
    open_problem: RefCell<Option<String>>,
    sent: RefCell<Vec<Request>>,
    answers: RefCell<VecDeque<Task<bool>>>,
    apps: RefCell<Vec<Item>>,
    started: Cell<usize>,
    /// 向哪些網站要過圖示。
    fetched: RefCell<Vec<String>>,
    /// 還沒回來的網站圖示；沒有準備時是馬上回答抓不到。
    site_icons: RefCell<VecDeque<futures::channel::oneshot::Receiver<Option<PathBuf>>>>,
    /// 真的去看項目的檔案在不在；平常當成都在。
    checks_presence: Cell<bool>,
    /// 診斷資訊裡關於這台電腦的部分。
    system: RefCell<System>,
    described: Cell<usize>,
    /// 開機自動啟動要看的登錄機碼；沒有指定時用大家共用、沒有人會寫的那一個。
    auto_start_key: RefCell<Option<String>>,
    /// 每開始錄製一次快捷鍵記一筆；啟動不了的不算。
    recordings: RefCell<Vec<Rc<FakeRecording>>>,
    /// 同一時間最多有幾次錄製還攔著按鍵。
    most_running: Cell<usize>,
    /// 開始錄製時已經按著的鍵，例如用 Enter 開始時的 Enter。
    down_at_start: RefCell<Vec<u32>>,
    /// 攔截裝不起來。
    recording_fails: Cell<bool>,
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
        let auto_start_key = calls.auto_start_key.borrow().clone().unwrap_or_else(|| r"Software\TaskbarPopTests".into());
        cx.update(gpui_kit::init);
        let foreground = bench.foreground.clone();
        let setup = Setup {
            files: bench.files.clone(),
            taskbar: bench.taskbar.clone(),
            auto_start: AutoStart::new(&format!(r"{auto_start_key}\Run"), &format!(r"{auto_start_key}\Approved"), &bench.files.exe),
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
        let opened = ui.view.downgrade();
        ui.bench.close_at_end(move |cx| {
            let _ = opened.update(cx, |view, cx| view.stop_watching(cx));
        });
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

    /// 把檔案拖到群組那一格的中央放開。前一個動作是按鍵或打字時放不進去：gpui 在最後一次輸入是鍵盤時不把任何東西當成
    /// 滑鼠指著的，拖放的通知又不算滑鼠輸入，要先有一次滑鼠移動或按下才收得到。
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

    /// 打開加入網站的面板並輸入網址。
    fn type_site(&mut self, address: &str) {
        self.click("add-site");
        self.input(address);
    }

    /// 之後要求抓網站圖示時先不回答，等測試送出結果。
    fn hold_site_icon(&mut self) -> futures::channel::oneshot::Sender<Option<PathBuf>> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        self.calls.site_icons.borrow_mut().push_back(receiver);
        sender
    }

    /// 第一組最後一項的自訂圖示，還沒存檔的也算。
    fn last_icon(&mut self) -> Option<String> {
        self.see(|view, cx| view.session.read(cx).groups()[0].items.last().unwrap().icon.clone())
    }

    fn red_picture(&mut self, name: &str) -> PathBuf {
        let file = self.bench.home.0.file(name);
        std::fs::write(&file, red_png()).unwrap();
        file
    }

    fn preview(&mut self) -> Option<(Option<String>, Settings, bool)> {
        self.see(|view, cx| view.look_page.read(cx).preview.read(cx).shown())
    }

    /// 視窗回到前面時做的事：看群組檔案有沒有變，再查一次項目還在不在。
    fn come_back(&mut self) {
        let session = self.see(|view, _| view.session.clone());
        self.act(|_, cx| session.update(cx, |session, cx| session.check_file(cx)));
        self.settle();
    }

    fn stages(&mut self) -> Vec<PinStage> {
        self.see(|view, cx| view.welcome.as_ref().unwrap().read(cx).entries.iter().map(|entry| entry.stage).collect())
    }

    fn step(&mut self) -> Option<i32> {
        self.see(|view, cx| view.welcome.as_ref().map(|welcome| welcome.read(cx).step))
    }
}

fn outside(calls: &Rc<Calls>) -> Outside {
    let [a, b, c, d, e, f, g, h, i, j] = std::array::from_fn(|_| calls.clone());
    Outside {
        choose: Rc::new(move |what, _, cx| {
            a.asked.borrow_mut().push(what);
            if let Some(answer) = a.choosing.borrow_mut().take() {
                return cx.background_spawn(async move { answer.await.unwrap_or_default() });
            }
            Task::ready(a.chosen.borrow_mut().pop_front().unwrap_or_default())
        }),
        choose_save: Rc::new(move |name, _, _| {
            j.save_names.borrow_mut().push(name);
            Task::ready(j.save_to.borrow_mut().pop_front())
        }),
        // 檔案都在測試的暫存資料夾裡，所以真的讀寫。
        write_backup: Rc::new(|path, groups, settings, _| Task::ready(Some(outside::write_backup(&path, groups, &settings)))),
        read_backup: Rc::new(|path, _| Task::ready(Some(outside::read_backup(&path)))),
        write_icons: Rc::new(|icons, _| {
            in_sta(|| outside::write_icons(&icons));
            Task::ready(())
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
        fetch_site_icon: Rc::new(move |address, cx| {
            f.fetched.borrow_mut().push(address);
            match f.site_icons.borrow_mut().pop_front() {
                Some(answer) => cx.background_spawn(async move { answer.await.ok().flatten() }),
                None => Task::ready(None),
            }
        }),
        check_presence: Rc::new(move |targets, _| {
            let real = g.checks_presence.get();
            Task::ready(if real { in_sta(|| presence::check_all(&targets)) } else { vec![Presence::Present; targets.len()] })
        }),
        describe_system: Rc::new(move |_| {
            h.described.set(h.described.get() + 1);
            Task::ready(h.system.borrow().clone())
        }),
        record_hotkey: Rc::new(move |taken| {
            let (reports, received) = futures::channel::mpsc::unbounded();
            if i.recording_fails.get() {
                let _ = reports.unbounded_send(Report::Failed);
                return (received, Stop::new(|| {}));
            }
            let mut recorder = Recorder::new(taken.clone(), Limits::USUAL);
            recorder.already_down(&i.down_at_start.borrow());
            let recording =
                Rc::new(FakeRecording { taken, recorder: RefCell::new(recorder), reports, stop_requests: Cell::new(0), released: Cell::new(false) });
            recording.forward();
            i.recordings.borrow_mut().push(recording.clone());
            let running = i.recordings.borrow().iter().filter(|one| one.is_running()).count();
            i.most_running.set(i.most_running.get().max(running));
            // 和真的一樣：畫面丟掉 Stop 就是要求停止，規則已經自己結束的話就沒有事要做。
            let stop = Stop::new(move || {
                recording.released.set(true);
                if recording.is_running() {
                    recording.stop_requests.set(recording.stop_requests.get() + 1);
                    recording.recorder.borrow_mut().stop();
                    recording.forward();
                }
            });
            (received, stop)
        }),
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
fn forty_emoji_stay_after_leaving_the_name(cx: &mut TestAppContext) {
    let forty = "😀".repeat(40);
    for typed in [40, 41] {
        let mut ui = Ui::new(cx, Some(GROUPS));
        ui.type_group_name(&"😀".repeat(typed));
        ui.click(("group", 0usize));
        assert_eq!((ui.shown_group_name(), ui.notice()), (forty.clone(), None), "{typed}");
        assert_eq!(ui.saved()[0].name, forty, "{typed}");
    }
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
    assert_eq!(ui.find("add-site").disabled(), Some(true));
    ui.click(("remove", 0usize));
    assert_ne!(ui.find("add-apps").disabled(), Some(true));
    assert_ne!(ui.find("add-site").disabled(), Some(true));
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

/* ---------- 快捷鍵 ---------- */

const HOTKEY_GROUPS: &str = r#"{ "groups": [
  { "id": "dev", "name": "開發", "hotkey": "Ctrl+Alt+1", "items": [ { "name": "甲", "path": "D:\\x\\a.exe" } ] },
  { "id": "chat", "name": "聊天", "hotkey": "Ctrl+Shift+K", "items": [ { "name": "丁", "path": "D:\\x\\d.exe" } ] },
  { "id": "empty", "name": "空的", "items": [] }
] }"#;

/// 「開發」還沒有快捷鍵，「聊天」用了 Ctrl+Alt+2。
const RECORD_GROUPS: &str = r#"{ "groups": [
  { "id": "dev", "name": "開發", "items": [ { "name": "甲", "path": "D:\\x\\a.exe" } ] },
  { "id": "chat", "name": "聊天", "hotkey": "Ctrl+Alt+2", "items": [ { "name": "丁", "path": "D:\\x\\d.exe" } ] },
  { "id": "empty", "name": "空的", "items": [] }
] }"#;

const CLICK_TO_SET: &str = "按一下設定";
const PRESS_KEYS: &str = "請按下快捷鍵…";
const ESC_CANCELS: &str = "按 Esc 取消";
const USED_BY_CHAT: &str = "「聊天」已經用了這組快捷鍵。";
const CANNOT_RECORD: &str = "現在沒辦法錄製快捷鍵。";
const UNAVAILABLE: &str = "這組快捷鍵無法使用，可能已經被別的程式用了。";
const UNREACHED: &str = "已經存好，但是通知不到 TaskbarPop，重新啟動它之後才會生效。";
const NEEDS_AUTO_START: &str = "TaskbarPop 沒在執行時快捷鍵沒有作用，建議開啟「開機時自動啟動」。";

// Windows 的虛擬鍵碼。
const CTRL: u32 = 0xA2;
const ALT: u32 = 0xA4;
const SHIFT: u32 = 0xA0;
const WIN: u32 = 0x5B;
const ENTER: u32 = 0x0D;
const SPACE: u32 = 0x20;
const ESCAPE: u32 = 0x1B;
const HOME: u32 = 0x24;
const F1: u32 = 0x70;
const F4: u32 = 0x73;

/// 字母與數字的虛擬鍵碼就是它的字元。
fn vk(character: char) -> u32 {
    character as u32
}

/// 這個測試自己的登錄機碼，在 HKEY_CURRENT_USER 底下；丟掉時刪除。
struct TestKey(String);

impl TestKey {
    fn new() -> Self {
        Self(format!(r"Software\TaskbarPop-settings-test-{:032x}", GUID::new().unwrap().to_u128()))
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        assert!(self.0.starts_with(r"Software\TaskbarPop-settings-test-"));
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
    }
}

/// 等檔案的通知到了、畫面也跟著變；時鐘一起走，最多等 20 秒。
fn wait_for(ui: &mut Ui, what: &str, mut done: impl FnMut(&mut Ui) -> bool) {
    let started = std::time::Instant::now();
    while !done(ui) {
        assert!(started.elapsed().as_secs() < 20, "等不到：{what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
        ui.bench.advance(5);
    }
}

fn unavailable(list: &[(&str, &str)]) -> Vec<Unavailable> {
    list.iter().map(|(group, keys)| Unavailable { group: group.to_string(), hotkey: Hotkey::parse(keys).unwrap() }).collect()
}

impl Ui {
    /// 畫面上那一段文字；沒有顯示時是 None。
    fn text(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.has(id.clone()).then(|| self.find(id).value().unwrap_or_default().to_string())
    }

    /// 快捷鍵欄位給輔助工具的值：現在的組合，或欄位裡的那句話。
    fn field_value(&mut self) -> String {
        self.find("hotkey-field").value().unwrap_or_default().to_string()
    }

    /// 欄位裡現在畫的鍵帽，照順序。
    fn keycaps(&mut self) -> Vec<String> {
        let mut caps = Vec::new();
        while let Some(cap) = self.text(("hotkey-cap", caps.len())) {
            caps.push(cap);
        }
        caps
    }

    /// 欄位正在等使用者按快捷鍵。
    fn is_recording(&mut self) -> bool {
        self.has("hotkey-prompt")
    }

    /// 到現在開始過的錄製。
    fn recordings(&self) -> Vec<Rc<FakeRecording>> {
        self.calls.recordings.borrow().clone()
    }

    /// 最近開始的那一次錄製。
    fn recording(&self) -> Rc<FakeRecording> {
        self.calls.recordings.borrow().last().cloned().expect("開始過錄製")
    }

    /// 假裝使用者按下或放開一個鍵：交給最近那一次錄製的規則，結果送給畫面。回傳這個鍵有沒有被攔下；攔下的到不了視窗。
    fn send_key(&mut self, input: Input) -> bool {
        let recording = self.recording();
        let swallowed = recording.recorder.borrow_mut().key(input, FakeRecording::SOON);
        recording.forward();
        self.settle();
        swallowed
    }

    /// 照順序按下這些鍵，都不放開。還攔著按鍵時每一個都會被攔下。
    fn hold_keys(&mut self, keys: &[u32]) {
        for key in keys {
            assert!(self.send_key(Input::Down(*key)), "按下 {key:#x} 沒有被攔下");
        }
    }

    /// 把按著的鍵反過來一個個放開。
    fn release_keys(&mut self, keys: &[u32]) {
        for key in keys.iter().rev() {
            self.send_key(Input::Up(*key));
        }
    }

    /// 按欄位開始錄製，按下這組快捷鍵再全部放開。
    fn record(&mut self, keys: &[u32]) {
        self.click("hotkey-field");
        assert!(self.is_recording());
        self.hold_keys(keys);
        self.release_keys(keys);
        assert!(!self.recording().is_running());
    }

    /// 輔助工具對欄位做 Click 動作。gpui 沒有讓測試送出這種動作的方法，所以直接呼叫欄位收到它時呼叫的函式。
    fn click_field_by_tool(&mut self) {
        let hotkey_box = self.see(|view, _| view.hotkey_box.clone()).unwrap();
        self.act(|window, cx| hotkey_box.update(cx, |hotkey_box, cx| hotkey_box.toggle_recording(window, cx)));
        self.settle();
    }

    /// 按群組頁的小按鈕打開快捷鍵的彈窗。
    fn open_box(&mut self) {
        self.click("hotkey-button");
        assert!(self.has("hotkey-box"));
    }

    /// 群組頁的小按鈕上寫的字，也是給輔助工具的值。
    fn button_text(&mut self) -> String {
        self.find("hotkey-button").value().unwrap_or_default().to_string()
    }

    fn key_down(&mut self, key: &str, is_held: bool) {
        self.act(|window, cx| window.key_down(key, is_held, cx));
        self.settle();
    }

    fn key_up(&mut self, key: &str) {
        self.act(|window, cx| window.key_up(key, cx));
        self.settle();
    }

    fn click_at(&mut self, at: gpui_kit::Point<Pixels>) {
        self.act(|window, cx| {
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
        self.settle();
    }

    /// 視窗不再是作用中的，例如使用者切到別的程式。
    fn deactivate(&mut self) {
        VisualTestContext::from_window(self.window, &self.bench.cx).deactivate_window();
        self.settle();
    }

    fn activate(&mut self) {
        self.act(|window, _| window.activate_window());
        self.settle();
    }

    fn groups_text(&self) -> String {
        std::fs::read_to_string(&self.bench.files.groups).unwrap()
    }

    /// 存進檔案之後有效的快捷鍵，寫成「群組的 id=快捷鍵」。
    fn saved_hotkeys(&mut self) -> Vec<String> {
        self.saved();
        GroupDocument::load(&self.bench.files.groups).hotkeys().into_iter().map(|(id, keys)| format!("{id}={keys}")).collect()
    }

    /// 送給常駐程式的要求。
    fn sent(&self) -> Vec<Request> {
        self.calls.sent.borrow().clone()
    }
}

#[gpui_kit::test]
fn hotkey_is_recorded_in_the_box_saved_at_once_and_the_resident_is_told(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    // 群組頁上只有小按鈕，欄位在彈窗裡。
    assert!(!ui.has("hotkey-box") && !ui.has("hotkey-field"));
    assert_eq!(ui.find("hotkey-button").label(), Some("快捷鍵"));
    assert_eq!(ui.button_text(), "快捷鍵");
    ui.open_box();
    assert_eq!(ui.find("hotkey-box").label(), Some("「開發」的快捷鍵"));
    assert_eq!(ui.text("hotkey-title").as_deref(), Some("「開發」的快捷鍵"));
    // 焦點在勾選框，沒有開始錄製。
    let enable = ui.find("hotkey-enable");
    assert_eq!((enable.label(), enable.checked(), enable.focused()), (Some("啟用快捷鍵"), Some(true), Some(true)));
    // 還沒設定：欄位裡是一句提示，沒有鍵帽，也沒有清除鈕。
    assert_eq!(ui.find("hotkey-field").label(), Some("快捷鍵"));
    assert_eq!(ui.field_value(), CLICK_TO_SET);
    assert_eq!(ui.text("hotkey-empty").as_deref(), Some(CLICK_TO_SET));
    assert!(ui.keycaps().is_empty());
    assert!(!ui.has("hotkey-clear") && !ui.is_recording());
    assert_eq!(ui.recordings().len(), 0);

    // 按欄位就開始錄製，並把別的群組用掉的快捷鍵與群組的名稱交給規則。
    ui.click("hotkey-field");
    assert_eq!(ui.text("hotkey-prompt").as_deref(), Some(PRESS_KEYS));
    assert_eq!(ui.text("hotkey-escape").as_deref(), Some(ESC_CANCELS));
    assert_eq!(ui.field_value(), PRESS_KEYS);
    assert_eq!(ui.find("hotkey-field").description(), Some(ESC_CANCELS));
    assert_eq!(ui.text("hotkey-empty"), None);
    assert_eq!(ui.recordings().len(), 1);
    assert_eq!(ui.recording().taken, [(Hotkey::parse("Ctrl+Alt+2").unwrap(), "聊天".to_string())]);

    // 按著的輔助鍵馬上畫成鍵帽。
    assert!(ui.send_key(Input::Down(CTRL)));
    assert_eq!(ui.keycaps(), ["Ctrl"]);
    assert!(ui.send_key(Input::Down(ALT)));
    assert_eq!(ui.keycaps(), ["Ctrl", "Alt"]);
    assert!(ui.is_recording());
    assert_eq!(ui.groups_text(), RECORD_GROUPS);
    assert_eq!(ui.sent(), []);

    // 再按下 1：錄到了，馬上寫進檔案並通知一次，彈窗還開著。
    assert!(ui.send_key(Input::Down(vk('1'))));
    assert_eq!(ui.keycaps(), ["Ctrl", "Alt", "1"]);
    assert_eq!(ui.field_value(), "Ctrl+Alt+1");
    assert!(!ui.is_recording() && ui.has("hotkey-box"));
    assert!(ui.groups_text().contains(r#""hotkey": "Ctrl+Alt+1""#), "{}", ui.groups_text());
    assert_eq!(ui.sent(), [Request::Refresh]);
    // 攔截留到按鍵都放開；先拆掉的話，Windows 會只看到這幾個鍵放開。
    assert!(ui.recording().is_running());
    for (key, still_running) in [(vk('1'), true), (ALT, true), (CTRL, false)] {
        assert!(ui.send_key(Input::Up(key)), "放開 {key:#x} 也要攔下");
        assert_eq!(ui.recording().is_running(), still_running, "{key:#x}");
    }
    // 是規則自己結束的，畫面沒有要求停止，只是放掉了這一次。
    assert_eq!((ui.recording().released.get(), ui.recording().stop_requests.get()), (true, 0));
    assert_eq!((ui.field_value().as_str(), ui.keycaps().len(), ui.is_recording()), ("Ctrl+Alt+1", 3, false));
    assert_eq!(ui.recordings().len(), 1);
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+1", "chat=Ctrl+Alt+2"]);
    assert_eq!(ui.sent(), [Request::Refresh]);

    // 關閉後小按鈕寫著新的組合。改名、加 App 都不影響快捷鍵，存檔後不用通知。
    ui.click("hotkey-done");
    assert_eq!((ui.has("hotkey-box"), ui.button_text().as_str()), (false, "Ctrl+Alt+1"));
    ui.type_group_name("新名字");
    assert_eq!(ui.saved()[0].name, "新名字");
    let file = ui.bench.home.0.file("一.txt");
    std::fs::write(&file, "").unwrap();
    ui.calls.chosen.borrow_mut().push_back(vec![file]);
    ui.click("browse");
    assert_eq!(ui.items(), ["甲", "一"]);
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+1", "chat=Ctrl+Alt+2"]);
    assert_eq!(ui.sent(), [Request::Refresh]);

    // 清除：回到還沒設定的樣子，欄位從檔案消失，再通知一次。焦點交給快捷鍵欄位，但是不開始錄製。
    ui.open_box();
    assert_eq!(ui.find("hotkey-clear").label(), Some("清除"));
    ui.click("hotkey-clear");
    assert_eq!(ui.field_value(), CLICK_TO_SET);
    assert!(ui.keycaps().is_empty());
    assert!(!ui.has("hotkey-clear") && ui.has("hotkey-box"));
    assert_eq!(ui.find("hotkey-field").focused(), Some(true));
    assert_eq!((ui.is_recording(), ui.recordings().len()), (false, 1));
    assert!(!ui.groups_text().contains("Ctrl+Alt+1"), "{}", ui.groups_text());
    assert_eq!(ui.sent(), [Request::Refresh, Request::Refresh]);
    assert_eq!(ui.saved_hotkeys(), ["chat=Ctrl+Alt+2"]);
    assert_eq!(ui.sent(), [Request::Refresh, Request::Refresh]);
}

#[gpui_kit::test]
fn hotkeys_that_are_turned_off_are_free_for_other_groups(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(&RECORD_GROUPS.replace(r#""id": "chat","#, r#""id": "chat", "hotkeyOff": true,"#)));
    ui.open_box();
    ui.click("hotkey-field");
    assert_eq!(ui.recording().taken, []);
    ui.hold_keys(&[CTRL, ALT, vk('2')]);
    assert_eq!((ui.field_value().as_str(), ui.text("hotkey-refused")), ("Ctrl+Alt+2", None));
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+2"]);
}

#[gpui_kit::test]
fn enter_or_space_on_the_field_starts_recording_and_holding_the_key_starts_it_only_once(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.open_box();
    ui.press("tab");
    assert_eq!(ui.find("hotkey-field").focused(), Some(true));
    assert!(!ui.is_recording() && ui.recordings().is_empty());
    for (count, (name, code)) in [("enter", ENTER), ("space", SPACE)].into_iter().enumerate() {
        // 開始錄製的那個鍵這時還按著，攔截一裝好就知道。
        *ui.calls.down_at_start.borrow_mut() = vec![code];
        ui.key_down(name, false);
        assert_eq!((ui.is_recording(), ui.field_value().as_str(), ui.recordings().len()), (true, PRESS_KEYS, count + 1), "{name}");
        // 按著不放：重複的按下被攔下、到不了欄位，也不算按了一組快捷鍵。
        for _ in 0..3 {
            assert!(ui.send_key(Input::Down(code)), "{name}");
        }
        assert_eq!((ui.is_recording(), ui.text("hotkey-refused"), ui.recordings().len()), (true, None, count + 1), "{name}");
        // 放開沒有被攔下，視窗會收到；不能當成又按了一次欄位而結束錄製。
        assert!(!ui.send_key(Input::Up(code)), "{name}");
        ui.key_up(name);
        assert_eq!((ui.is_recording(), ui.recording().is_running(), ui.recordings().len()), (true, true, count + 1), "{name}");
        // 取消之後攔截已經拆掉。這時同一個鍵按著不放的重複會到欄位，不能又開始一次。
        assert!(ui.send_key(Input::Down(ESCAPE)), "{name}");
        assert_eq!((ui.is_recording(), ui.recording().is_running()), (false, false), "{name}");
        ui.key_down(name, true);
        assert_eq!((ui.is_recording(), ui.recordings().len()), (false, count + 1), "{name}");
        ui.key_up(name);
        assert_eq!(ui.find("hotkey-field").focused(), Some(true), "{name}");
    }
    assert_eq!(ui.calls.most_running.get(), 1);
    assert_eq!(ui.groups_text(), RECORD_GROUPS);
    assert_eq!(ui.sent(), []);
}

#[gpui_kit::test]
fn recording_ends_without_saving_when_it_is_cancelled_or_left(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    // 開始錄製並按著一個輔助鍵，再用各種方式離開。
    let start = |ui: &mut Ui, how: &str| {
        let before = ui.recordings().len();
        if !ui.has("hotkey-box") {
            ui.open_box();
        }
        ui.click("hotkey-field");
        ui.hold_keys(&[CTRL]);
        assert_eq!((ui.is_recording(), ui.keycaps(), ui.recordings().len()), (true, vec!["Ctrl".to_string()], before + 1), "{how}");
    };
    // 每一種都一樣：攔截拆掉了、沒有留下說明、檔案沒變、沒有通知。stop_requests 是畫面要求停止的次數。
    let ended = |ui: &mut Ui, how: &str, stop_requests: usize, still_open: bool| {
        let recording = ui.recording();
        assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, stop_requests), "{how}");
        assert_eq!((ui.is_recording(), ui.text("hotkey-refused"), ui.has("hotkey-box")), (false, None, still_open), "{how}");
        if still_open {
            assert_eq!(ui.field_value(), CLICK_TO_SET, "{how}");
        }
        assert_eq!(ui.groups_text(), RECORD_GROUPS, "{how}");
        assert_eq!(ui.sent(), [], "{how}");
    };
    let field_focused = |ui: &mut Ui| ui.find("hotkey-field").focused() == Some(true);

    // Esc：規則自己取消，畫面不用要求停止。
    start(&mut ui, "Esc");
    assert!(ui.send_key(Input::Down(ESCAPE)));
    ended(&mut ui, "Esc", 0, true);
    assert!(field_focused(&mut ui));
    ui.key_up("escape");

    // 彈窗的空白處不能取得焦點，焦點還在欄位上，照樣要結束。
    start(&mut ui, "按彈窗空白處");
    let blank = point(ui.bounds("hotkey-box").left() + px(20.), ui.bounds("hotkey-done").center().y);
    ui.click_at(blank);
    ended(&mut ui, "按彈窗空白處", 1, true);
    assert!(field_focused(&mut ui));

    start(&mut ui, "按變暗的背景");
    ui.click_at(point(px(5.), px(5.)));
    ended(&mut ui, "按變暗的背景", 1, true);
    // 沒在錄製時按背景也不關閉，之後 Esc 還是有用。
    ui.click_at(point(px(5.), px(5.)));
    assert!(ui.has("hotkey-box"));
    ui.press("escape");
    assert!(!ui.has("hotkey-box"));

    // 沒有按滑鼠，焦點被移到別處。
    start(&mut ui, "焦點移走");
    let name = ui.group_name();
    ui.act(|window, cx| name.update(cx, |name, cx| name.focus_and_select_all(window, cx)));
    ui.settle();
    ended(&mut ui, "焦點移走", 1, true);

    // 視窗不再是作用中的。
    start(&mut ui, "視窗不在最上層");
    ui.deactivate();
    ended(&mut ui, "視窗不在最上層", 1, true);
    ui.activate();

    // 錄製中再按一次欄位。
    start(&mut ui, "再按一次欄位");
    ui.click("hotkey-field");
    ended(&mut ui, "再按一次欄位", 1, true);
    assert!(field_focused(&mut ui));

    start(&mut ui, "完成");
    ui.click("hotkey-done");
    ended(&mut ui, "完成", 1, false);
    assert_eq!(ui.find("hotkey-button").focused(), Some(true));

    // 選到另一個群組，例如從工作列打開了另一組的設定；選同一組時彈窗留著。
    start(&mut ui, "換群組");
    let view = ui.view.clone();
    let show = |ui: &mut Ui, group: &str| {
        ui.act(|window, cx| view.update(cx, |view, cx| view.show_group(Some(group), window, cx)));
        ui.settle();
    };
    show(&mut ui, "dev");
    assert!(ui.is_recording());
    show(&mut ui, "chat");
    ended(&mut ui, "換群組", 1, false);
    assert_eq!((ui.shown_group_name().as_str(), ui.button_text().as_str()), ("聊天", "Ctrl+Alt+2"));
    ui.click(("group", 0usize));

    // 關閉視窗：關的當下就拆掉，不等畫面再畫一次。
    start(&mut ui, "關閉視窗");
    assert!(ui.act(|_, cx| view.update(cx, |view, cx| view.close(false, cx))));
    let last = ui.recording();
    assert_eq!((last.is_running(), last.released.get(), last.stop_requests.get()), (false, true, 1));
    ended(&mut ui, "關閉視窗", 1, false);
    // 從頭到尾同一時間最多只有一個攔截，也沒有哪一個留著。
    assert_eq!(ui.calls.most_running.get(), 1);
    assert_eq!(ui.recordings().iter().filter(|one| one.is_running() || !one.released.get()).count(), 0);
    assert_eq!(ui.recordings().len(), 9);
}

#[gpui_kit::test]
fn box_closes_when_its_group_is_removed_elsewhere(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.open_box();
    ui.click("hotkey-field");
    ui.hold_keys(&[CTRL]);
    let elsewhere = r#"{ "groups": [ { "id": "chat", "name": "聊天", "hotkey": "Ctrl+Alt+2", "items": [] } ] }"#;
    std::fs::write(&ui.bench.files.groups, elsewhere).unwrap();
    ui.come_back();
    let recording = ui.recording();
    assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, 1));
    assert_eq!((ui.has("hotkey-box"), ui.shown_group_name().as_str()), (false, "聊天"));
    assert_eq!(ui.groups_text(), elsewhere);
    assert_eq!(ui.sent(), []);
}

#[gpui_kit::test]
fn escape_that_cancelled_recording_does_not_close_the_box_until_it_is_pressed_again(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    // Windows 沒看過被攔下的那一次按下，所以第一次重複可能沒有標成重複。
    for first_repeat_is_marked in [true, false] {
        ui.open_box();
        ui.click("hotkey-field");
        assert!(ui.send_key(Input::Down(ESCAPE)));
        assert_eq!((ui.is_recording(), ui.has("hotkey-box")), (false, true));
        for is_held in [first_repeat_is_marked, true, true] {
            ui.key_down("escape", is_held);
            assert!(ui.has("hotkey-box"), "{first_repeat_is_marked} {is_held}");
        }
        ui.key_up("escape");
        assert!(ui.has("hotkey-box"));
        ui.key_down("escape", false);
        assert!(!ui.has("hotkey-box"));
        ui.key_up("escape");
        assert_eq!(ui.find("hotkey-button").focused(), Some(true));
    }

    // 攔截還沒裝好，Esc 到了視窗：只取消錄製。
    ui.open_box();
    ui.click("hotkey-field");
    for is_held in [false, true] {
        ui.key_down("escape", is_held);
        assert_eq!((ui.is_recording(), ui.has("hotkey-box")), (false, true), "{is_held}");
    }
    assert_eq!((ui.recording().is_running(), ui.recording().stop_requests.get()), (false, 1));
    ui.key_up("escape");
    ui.press("escape");
    assert!(!ui.has("hotkey-box"));
    assert_eq!(ui.recordings().len(), 3);
    assert_eq!(ui.groups_text(), RECORD_GROUPS);
    assert_eq!(ui.sent(), []);
}

#[gpui_kit::test]
fn keys_stay_intercepted_after_recording_until_they_are_released_or_the_field_is_left(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.open_box();
    // 錄到之後還沒放開就再按欄位：先停掉舊的攔截，再開始新的，同一時間只有一個。
    ui.click("hotkey-field");
    ui.hold_keys(&[CTRL, ALT, vk('7')]);
    let first = ui.recording();
    assert_eq!((ui.field_value().as_str(), first.is_running(), first.stop_requests.get()), ("Ctrl+Alt+7", true, 0));
    ui.click("hotkey-field");
    assert_eq!((first.is_running(), first.released.get(), first.stop_requests.get()), (false, true, 1));
    assert_eq!((ui.recordings().len(), ui.is_recording(), ui.recording().is_running()), (2, true, true));
    assert_eq!(ui.calls.most_running.get(), 1);
    // 新的這一次按 Esc 取消，剛才存好的還在。
    assert!(ui.send_key(Input::Down(ESCAPE)));
    assert_eq!((ui.field_value().as_str(), ui.keycaps(), ui.is_recording()), ("Ctrl+Alt+7", vec!["Ctrl".to_string(), "Alt".into(), "7".into()], false));
    assert_eq!(ui.sent(), [Request::Refresh]);

    // 錄到之後還沒放開，視窗就不再是作用中的，或按了「完成」：攔截馬上拆掉，快捷鍵已經存好了。
    for (count, (digit, finishes)) in [('8', false), ('9', true)].into_iter().enumerate() {
        ui.click("hotkey-field");
        ui.hold_keys(&[CTRL, ALT, vk(digit)]);
        let recording = ui.recording();
        assert_eq!((recording.is_running(), recording.stop_requests.get()), (true, 0));
        if finishes {
            ui.click("hotkey-done");
        } else {
            ui.deactivate();
        }
        assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, 1));
        assert_eq!((ui.has("hotkey-box"), ui.button_text()), (!finishes, format!("Ctrl+Alt+{digit}")));
        assert!(ui.groups_text().contains(&format!(r#""hotkey": "Ctrl+Alt+{digit}""#)), "{}", ui.groups_text());
        assert_eq!(ui.sent().len(), count + 2);
        ui.activate();
    }
    assert_eq!((ui.recordings().len(), ui.calls.most_running.get()), (4, 1));
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+9", "chat=Ctrl+Alt+2"]);
}

#[gpui_kit::test]
fn box_says_why_a_combination_cannot_be_used_and_keeps_recording(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.open_box();
    ui.click("hotkey-field");
    assert_eq!(ui.text("hotkey-refused"), None);
    for (keys, reason) in [
        (vec![SHIFT, vk('A')], "字母與數字要搭配兩個輔助鍵，其中要有 Ctrl 或 Alt。"),
        (vec![CTRL, ALT, vk('2')], USED_BY_CHAT),
        (vec![CTRL, ALT, HOME], "只能用字母、數字與 F1 到 F12。"),
        (vec![WIN, CTRL, ALT, vk('D')], "不能使用 Win 鍵。"),
        (vec![ALT, F4], "Alt+F4 是關閉視窗用的，不能當快捷鍵。"),
        (vec![SHIFT, F1], "要搭配 Ctrl 或 Alt。"),
    ] {
        ui.hold_keys(&keys);
        assert_eq!((ui.text("hotkey-refused").as_deref(), ui.is_recording()), (Some(reason), true));
        // 放開之後原因還在，也還在錄製，可以直接再按一次。
        ui.release_keys(&keys);
        assert_eq!((ui.text("hotkey-refused").as_deref(), ui.is_recording()), (Some(reason), true));
        assert_eq!(ui.field_value(), PRESS_KEYS, "{reason}");
        assert_eq!(ui.groups_text(), RECORD_GROUPS, "{reason}");
    }
    let recording = ui.recording();
    assert_eq!((ui.recordings().len(), recording.is_running(), recording.stop_requests.get()), (1, true, 0));
    assert_eq!(ui.sent(), []);

    // 換成沒有人用的組合：存檔，原因消失，錄製結束。
    ui.hold_keys(&[CTRL, ALT, vk('3')]);
    assert_eq!((ui.field_value().as_str(), ui.text("hotkey-refused"), ui.is_recording()), ("Ctrl+Alt+3", None, false));
    assert!(ui.groups_text().contains(r#""hotkey": "Ctrl+Alt+3""#), "{}", ui.groups_text());
    ui.release_keys(&[CTRL, ALT, vk('3')]);
    assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, 0));
    assert_eq!(ui.text("hotkey-refused"), None);
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+3", "chat=Ctrl+Alt+2"]);
    assert_eq!(ui.sent(), [Request::Refresh]);
}

#[gpui_kit::test]
fn combination_taken_elsewhere_during_recording_is_refused_when_it_is_saved(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.open_box();
    ui.click("hotkey-field");
    assert_eq!(ui.recording().taken, [(Hotkey::parse("Ctrl+Alt+2").unwrap(), "聊天".to_string())]);
    // 開始錄製之後，別處把「聊天」改成 Ctrl+Alt+5；規則手上的清單還是開始時的。
    let elsewhere = RECORD_GROUPS.replace("Ctrl+Alt+2", "Ctrl+Alt+5");
    std::fs::write(&ui.bench.files.groups, &elsewhere).unwrap();
    ui.come_back();
    assert!(ui.is_recording());
    // 規則放行了，存檔時才發現重複：不改，原因寫在欄位下方，錄製結束。
    ui.hold_keys(&[CTRL, ALT, vk('5')]);
    assert_eq!(ui.text("hotkey-refused").as_deref(), Some(USED_BY_CHAT));
    assert_eq!((ui.field_value().as_str(), ui.is_recording()), (CLICK_TO_SET, false));
    ui.release_keys(&[CTRL, ALT, vk('5')]);
    let recording = ui.recording();
    assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, 0));
    // 按鍵放開後原因還在，使用者才看得到。
    assert_eq!(ui.text("hotkey-refused").as_deref(), Some(USED_BY_CHAT));
    assert_eq!(ui.groups_text(), elsewhere);
    assert_eq!(ui.saved_hotkeys(), ["chat=Ctrl+Alt+5"]);
    assert_eq!(ui.sent(), []);
    // 再按一次欄位重新開始，原因就消失。
    ui.click("hotkey-field");
    assert_eq!((ui.text("hotkey-refused"), ui.is_recording()), (None, true));
    assert_eq!(ui.recording().taken, [(Hotkey::parse("Ctrl+Alt+5").unwrap(), "聊天".to_string())]);
}

#[gpui_kit::test]
fn box_says_so_when_recording_cannot_start(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(RECORD_GROUPS), false, |_, calls| calls.recording_fails.set(true));
    ui.open_box();
    ui.click("hotkey-field");
    assert_eq!(ui.text("hotkey-refused").as_deref(), Some(CANNOT_RECORD));
    assert_eq!((ui.field_value().as_str(), ui.is_recording(), ui.recordings().len()), (CLICK_TO_SET, false, 0));
    assert_eq!(ui.find("hotkey-field").focused(), Some(true));
    // 用鍵盤開始也一樣。
    ui.key_down("enter", false);
    ui.key_up("enter");
    assert_eq!((ui.text("hotkey-refused").as_deref(), ui.is_recording()), (Some(CANNOT_RECORD), false));
    assert_eq!(ui.groups_text(), RECORD_GROUPS);
    assert_eq!(ui.sent(), []);
    // 之後裝得起來了：說明消失，可以錄製。
    ui.calls.recording_fails.set(false);
    ui.click("hotkey-field");
    assert_eq!((ui.text("hotkey-refused"), ui.is_recording(), ui.recordings().len()), (None, true, 1));
}

#[gpui_kit::test]
fn recording_does_not_start_while_the_window_is_in_the_background(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(RECORD_GROUPS), false, |_, calls| calls.recording_fails.set(true));
    // 先讓欄位下方有一句說明，焦點放在勾選框；沒有開始錄製的話，這兩樣都不會變。
    ui.open_box();
    ui.click("hotkey-field");
    ui.press("shift-tab");
    assert_eq!(ui.find("hotkey-enable").focused(), Some(true));
    ui.calls.recording_fails.set(false);
    ui.deactivate();
    let mut seen = Vec::new();
    for way in ["輔助工具", "滑鼠", "Enter"] {
        match way {
            "輔助工具" => ui.click_field_by_tool(),
            "滑鼠" => ui.click("hotkey-field"),
            _ => ui.press("enter"),
        }
        let note = ui.text("hotkey-refused").unwrap_or_default();
        seen.push((way, ui.recordings().len(), ui.field_value(), note, ui.find("hotkey-field").focused()));
        // 不該開始的卻開始了就取消，才看得出另外兩種會不會也開始。
        if ui.is_recording() {
            ui.send_key(Input::Down(ESCAPE));
        }
    }
    // 開始錄製的次數都是 0。用滑鼠按下時焦點本來就會移到欄位，和錄製無關。
    let untouched = |way, focused| (way, 0, CLICK_TO_SET.to_string(), CANNOT_RECORD.to_string(), Some(focused));
    assert_eq!(seen, [untouched("輔助工具", false), untouched("滑鼠", true), untouched("Enter", true)]);

    // 視窗回到作用中：不會自己開始，同樣的動作就會開始。
    ui.activate();
    assert_eq!((ui.recordings().len(), ui.is_recording()), (0, false));
    ui.click_field_by_tool();
    assert_eq!((ui.recordings().len(), ui.is_recording(), ui.field_value().as_str()), (1, true, PRESS_KEYS));
    assert_eq!((ui.text("hotkey-refused"), ui.find("hotkey-field").focused()), (None, Some(true)));
    assert_eq!(ui.groups_text(), RECORD_GROUPS);
    assert_eq!(ui.sent(), []);
}

#[gpui_kit::test]
fn deleting_a_group_with_a_hotkey_and_undoing_it_both_tell_the_resident(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    assert_eq!(ui.button_text(), "Ctrl+Alt+1");
    ui.click("delete-group");
    // 還沒存檔，常駐程式讀到的還是舊的，所以還不通知。
    assert_eq!(ui.sent(), []);
    assert_eq!(ui.saved_hotkeys(), ["chat=Ctrl+Shift+K"]);
    assert_eq!(ui.sent(), [Request::Refresh]);
    ui.click("notice-button");
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+1", "chat=Ctrl+Shift+K"]);
    assert_eq!(ui.sent(), [Request::Refresh, Request::Refresh]);
    assert_eq!(ui.button_text(), "Ctrl+Alt+1");
    // 沒有再變就不再通知。
    ui.saved();
    assert_eq!(ui.sent(), [Request::Refresh, Request::Refresh]);
}

#[gpui_kit::test]
fn unticking_turns_the_hotkey_off_and_keeps_the_combination(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    let state = |ui: &mut Ui| {
        let hotkey_box = ui.see(|view, _| view.hotkey_box.clone()).unwrap();
        let opacity = ui.act(|_, cx| hotkey_box.read(cx).field_opacity(cx));
        (ui.find("hotkey-enable").checked().unwrap(), ui.field_value(), opacity, ui.button_text(), ui.sent().len())
    };
    let expected = |on, field: &str, opacity: f32, button: &str, sent: usize| (on, field.to_string(), opacity, button.to_string(), sent);
    ui.open_box();
    assert_eq!(state(&mut ui), expected(true, "Ctrl+Alt+1", 1., "Ctrl+Alt+1", 0));

    // 取消勾選：馬上存檔並通知一次，組合還在，欄位變淡。
    ui.click("hotkey-enable");
    assert_eq!(state(&mut ui), expected(false, "Ctrl+Alt+1", 0.5, "Ctrl+Alt+1（已停用）", 1));
    assert!(ui.groups_text().contains(r#""hotkeyOff": true"#) && ui.groups_text().contains(r#""hotkey": "Ctrl+Alt+1""#), "{}", ui.groups_text());
    assert_eq!(ui.saved_hotkeys(), ["chat=Ctrl+Shift+K"]);

    // 勾回來，用鍵盤也可以。
    ui.press("space");
    assert_eq!(state(&mut ui), expected(true, "Ctrl+Alt+1", 1., "Ctrl+Alt+1", 2));
    assert!(!ui.groups_text().contains("hotkeyOff"), "{}", ui.groups_text());
    ui.click("hotkey-enable");
    assert_eq!(ui.sent().len(), 3);

    // 停用時錄到新的組合就同時啟用；錄製中欄位不變淡。
    ui.click("hotkey-field");
    assert_eq!(state(&mut ui), expected(false, PRESS_KEYS, 1., "Ctrl+Alt+1（已停用）", 3));
    ui.hold_keys(&[CTRL, ALT, vk('3')]);
    ui.release_keys(&[CTRL, ALT, vk('3')]);
    assert_eq!(state(&mut ui), expected(true, "Ctrl+Alt+3", 1., "Ctrl+Alt+3", 4));
    assert!(!ui.groups_text().contains("hotkeyOff"), "{}", ui.groups_text());

    // 停用時清除：組合不見，仍然停用。有效的快捷鍵沒變，所以不通知。
    ui.click("hotkey-enable");
    ui.click("hotkey-clear");
    assert_eq!(state(&mut ui), expected(false, CLICK_TO_SET, 0.5, "快捷鍵", 5));
    assert!(ui.groups_text().contains(r#""hotkeyOff": true"#) && !ui.groups_text().contains("Ctrl+Alt"), "{}", ui.groups_text());

    // 沒有組合時切換只存檔。
    ui.click("hotkey-enable");
    assert_eq!(state(&mut ui), expected(true, CLICK_TO_SET, 1., "快捷鍵", 5));
    assert!(!ui.groups_text().contains("hotkeyOff"), "{}", ui.groups_text());
    ui.click("hotkey-enable");
    assert_eq!(state(&mut ui), expected(false, CLICK_TO_SET, 0.5, "快捷鍵", 5));
    assert!(ui.groups_text().contains(r#""hotkeyOff": true"#), "{}", ui.groups_text());

    // 錄製中按勾選框：錄製先停止，再切換。
    ui.click("hotkey-field");
    ui.hold_keys(&[CTRL]);
    ui.click("hotkey-enable");
    let recording = ui.recording();
    assert_eq!((recording.is_running(), recording.released.get(), recording.stop_requests.get()), (false, true, 1));
    assert_eq!(state(&mut ui), expected(true, CLICK_TO_SET, 1., "快捷鍵", 5));
}

#[gpui_kit::test]
fn combination_used_by_another_group_cannot_be_turned_on_until_a_new_one_is_recorded(cx: &mut TestAppContext) {
    let groups = RECORD_GROUPS.replace(r#""id": "dev","#, r#""id": "dev", "hotkey": "Ctrl+Alt+2", "hotkeyOff": true,"#);
    let mut ui = Ui::new(cx, Some(&groups));
    assert_eq!((ui.button_text().as_str(), ui.has("hotkey-warning")), ("Ctrl+Alt+2（已停用）", false));
    ui.open_box();
    assert_eq!((ui.find("hotkey-enable").checked(), ui.text("hotkey-refused")), (Some(false), None));
    ui.click("hotkey-enable");
    assert_eq!((ui.find("hotkey-enable").checked(), ui.text("hotkey-refused").as_deref()), (Some(false), Some(USED_BY_CHAT)));
    assert_eq!(ui.groups_text(), groups);
    assert_eq!(ui.sent(), []);
    ui.record(&[CTRL, ALT, vk('3')]);
    assert_eq!((ui.find("hotkey-enable").checked(), ui.text("hotkey-refused")), (Some(true), None));
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+3", "chat=Ctrl+Alt+2"]);
    assert_eq!(ui.sent(), [Request::Refresh]);
}

#[gpui_kit::test]
fn combination_that_lost_to_a_restored_group_is_still_shown_with_the_reason(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(RECORD_GROUPS));
    ui.click(("group", 1usize));
    ui.click("delete-group");
    // 刪掉「聊天」之後選到後面的「空的」，把同一組錄給它。
    assert_eq!(ui.shown_group_name(), "空的");
    ui.open_box();
    ui.record(&[CTRL, ALT, vk('2')]);
    assert_eq!((ui.field_value().as_str(), ui.text("hotkey-refused")), ("Ctrl+Alt+2", None));
    ui.click("hotkey-done");
    assert_eq!((ui.button_text().as_str(), ui.has("hotkey-warning")), ("Ctrl+Alt+2", false));
    ui.click("notice-button");
    assert_eq!((ui.shown_group_name().as_str(), ui.button_text().as_str(), ui.has("hotkey-warning")), ("聊天", "Ctrl+Alt+2", false));
    assert_eq!(ui.saved_hotkeys(), ["chat=Ctrl+Alt+2"]);

    ui.click(("group", 2usize));
    assert_eq!((ui.shown_group_name().as_str(), ui.button_text().as_str(), ui.has("hotkey-warning")), ("空的", "Ctrl+Alt+2", true));
    assert_eq!(ui.find("hotkey-button").description(), Some(USED_BY_CHAT));
    ui.open_box();
    assert_eq!((ui.field_value().as_str(), ui.find("hotkey-enable").checked()), ("Ctrl+Alt+2", Some(true)));
    assert_eq!(ui.text("hotkey-refused").as_deref(), Some(USED_BY_CHAT));
    // 沒有有效的快捷鍵，不用提醒自動啟動。
    assert_eq!((ui.text("hotkey-auto-start"), ui.text("hotkey-unavailable")), (None, None));
}

#[gpui_kit::test]
fn enter_that_opens_the_box_changes_nothing_in_it_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    ui.act(|window, cx| window.blur(cx));
    for _ in 0..40 {
        if ui.find("hotkey-button").focused() == Some(true) {
            break;
        }
        ui.press("tab");
    }
    assert_eq!(ui.find("hotkey-button").focused(), Some(true));
    ui.key_down("enter", false);
    ui.key_up("enter");
    assert!(ui.has("hotkey-box"));
    let enable = ui.find("hotkey-enable");
    assert_eq!((enable.checked(), enable.focused(), ui.recordings().len()), (Some(true), Some(true), 0));
    ui.press("escape");
    assert_eq!((ui.has("hotkey-box"), ui.find("hotkey-button").focused()), (false, Some(true)));
    assert_eq!(ui.groups_text(), HOTKEY_GROUPS);
    assert_eq!(ui.sent(), []);
}

#[gpui_kit::test]
fn hotkey_is_saved_even_when_the_resident_cannot_be_told(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |_, calls| calls.answers.borrow_mut().push_back(Task::ready(false)));
    ui.open_box();
    assert_eq!((ui.text("hotkey-unreached"), ui.has("hotkey-warning")), (None, false));
    ui.record(&[CTRL, ALT, vk('1')]);
    assert_eq!(ui.sent(), [Request::Refresh]);
    assert_eq!(ui.field_value(), "Ctrl+Alt+1");
    assert_eq!((ui.text("hotkey-unreached").as_deref(), ui.has("hotkey-warning")), (Some(UNREACHED), true));
    assert!(ui.groups_text().contains(r#""hotkey": "Ctrl+Alt+1""#), "{}", ui.groups_text());
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+1"]);
    assert_eq!(ui.sent(), [Request::Refresh]);

    // 再存一次，這次送到了，說明與記號就消失。
    ui.record(&[CTRL, ALT, vk('3')]);
    assert_eq!(ui.sent(), [Request::Refresh, Request::Refresh]);
    assert_eq!(ui.field_value(), "Ctrl+Alt+3");
    assert_eq!((ui.text("hotkey-unreached"), ui.has("hotkey-warning")), (None, false));
    assert_eq!(ui.saved_hotkeys(), ["dev=Ctrl+Alt+3"]);
}

#[gpui_kit::test]
fn hotkey_that_could_not_be_registered_is_marked_while_the_status_file_lists_it(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    let status = ui.bench.files.hotkeys.clone();
    let write = |list: &[(&str, &str)]| hotkey::write_status(&status, &unavailable(list)).unwrap();
    // 小按鈕的記號與說明，還有彈窗裡的那一句。
    let marked = |ui: &mut Ui| (ui.has("hotkey-warning"), ui.find("hotkey-button").description().map(str::to_string), ui.text("hotkey-unavailable"));
    let (shown, hidden) = ((true, Some(UNAVAILABLE.to_string()), Some(UNAVAILABLE.to_string())), (false, None, None));
    ui.open_box();
    assert_eq!(marked(&mut ui), hidden);

    write(&[("dev", "Ctrl+Alt+1")]);
    wait_for(&mut ui, "標示無法使用", |ui| ui.has("hotkey-unavailable"));
    assert_eq!(marked(&mut ui), shown);
    // 停用後不再標示，啟用後又有。
    ui.click("hotkey-enable");
    assert_eq!(marked(&mut ui), hidden);
    ui.click("hotkey-enable");
    assert_eq!(marked(&mut ui), shown);
    // 只標示那一個群組。
    ui.click("hotkey-done");
    ui.click(("group", 1usize));
    ui.open_box();
    assert_eq!((ui.field_value().as_str(), marked(&mut ui)), ("Ctrl+Shift+K", hidden.clone()));
    ui.click("hotkey-done");
    ui.click(("group", 0usize));
    ui.open_box();
    assert_eq!(marked(&mut ui), shown);

    // 狀態檔列的是這個群組以前的另一組快捷鍵，和現在的無關。
    write(&[("dev", "Ctrl+Alt+2")]);
    wait_for(&mut ui, "舊的快捷鍵不標示", |ui| !ui.has("hotkey-unavailable"));
    assert_eq!(marked(&mut ui), hidden);
    write(&[("chat", "Ctrl+Alt+1"), ("dev", "Ctrl+Alt+1")]);
    wait_for(&mut ui, "又標示無法使用", |ui| ui.has("hotkey-unavailable"));
    // 不再列出後說明就消失，不用重開視窗。
    write(&[]);
    wait_for(&mut ui, "說明消失", |ui| !ui.has("hotkey-unavailable"));
    assert_eq!((ui.field_value().as_str(), marked(&mut ui)), ("Ctrl+Alt+1", hidden));
}

#[gpui_kit::test]
fn auto_start_is_suggested_only_for_a_working_hotkey_while_it_is_off(cx: &mut TestAppContext) {
    let key = TestKey::new();
    let mut ui = Ui::with(cx, Some(HOTKEY_GROUPS), false, |_, calls| *calls.auto_start_key.borrow_mut() = Some(key.0.clone()));
    // 提示和「前往設定」一起出現、一起消失。
    let suggested = |ui: &mut Ui| (ui.text("hotkey-auto-start"), ui.has("hotkey-open-general"));
    let (shown, hidden) = ((Some(NEEDS_AUTO_START.to_string()), true), (None, false));
    // 群組頁上沒有這句提示。
    assert_eq!(suggested(&mut ui), hidden);
    ui.open_box();
    assert_eq!(suggested(&mut ui), shown);
    // 停用時不用提醒。
    ui.click("hotkey-enable");
    assert_eq!(suggested(&mut ui), hidden);
    ui.click("hotkey-enable");
    assert_eq!(suggested(&mut ui), shown);
    // 沒有快捷鍵的群組也不用。
    ui.click("hotkey-done");
    ui.click(("group", 2usize));
    ui.open_box();
    assert_eq!((ui.field_value().as_str(), suggested(&mut ui)), (CLICK_TO_SET, hidden.clone()));
    ui.click("hotkey-done");
    ui.click(("group", 0usize));
    ui.open_box();
    assert_eq!(suggested(&mut ui), shown);

    // 彈窗開著時在別處打開自動啟動：回到視窗時重讀，提示消失。
    ui.deactivate();
    registry::write_text(HKEY_CURRENT_USER, &format!(r"{}\Run", key.0), VALUE_NAME, "x").unwrap();
    ui.activate();
    assert_eq!((ui.field_value().as_str(), suggested(&mut ui)), ("Ctrl+Alt+1", hidden));
    // 又關掉，換頁再回來也會重讀。
    ui.click("hotkey-done");
    registry::delete(HKEY_CURRENT_USER, &format!(r"{}\Run", key.0), VALUE_NAME).unwrap();
    ui.go_to(Page::General);
    ui.go_to(Page::Groups);
    ui.open_box();
    assert_eq!(suggested(&mut ui), shown);
}

#[gpui_kit::test]
fn auto_start_that_was_already_on_is_known_when_the_box_opens(cx: &mut TestAppContext) {
    let key = TestKey::new();
    registry::write_text(HKEY_CURRENT_USER, &format!(r"{}\Run", key.0), VALUE_NAME, "x").unwrap();
    let mut ui = Ui::with(cx, Some(HOTKEY_GROUPS), false, |_, calls| *calls.auto_start_key.borrow_mut() = Some(key.0.clone()));
    ui.open_box();
    assert_eq!(ui.field_value(), "Ctrl+Alt+1");
    assert_eq!((ui.text("hotkey-auto-start"), ui.has("hotkey-open-general")), (None, false));
}

#[gpui_kit::test]
fn button_after_the_auto_start_note_goes_to_the_general_page(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    ui.open_box();
    assert_eq!(ui.find("hotkey-open-general").label(), Some("前往設定"));
    assert_eq!((ui.has("switch-windows"), ui.find(("page", 2usize)).selected()), (false, Some(false)));
    ui.click("hotkey-open-general");
    // 彈窗關閉，換成一般頁，焦點在側邊欄的「一般」。
    assert_eq!((ui.has("switch-windows"), ui.has("hotkey-box"), ui.has("hotkey-button")), (true, false, false));
    let general = ui.find(("page", 2usize));
    assert_eq!((general.label(), general.selected(), general.focused()), (Some("一般"), Some(true), Some(true)));
}

#[gpui_kit::test]
fn files_dropped_on_a_group_showing_its_hotkey_are_added(cx: &mut TestAppContext) {
    let groups = GROUPS.replace(r#""id": "dev","#, r#""id": "dev", "hotkey": "Ctrl+Alt+1","#);
    let mut ui = Ui::new(cx, Some(&groups));
    let file = ui.bench.home.0.file("一.txt");
    std::fs::write(&file, "").unwrap();
    assert_eq!(ui.button_text(), "Ctrl+Alt+1");
    assert_eq!(ui.items(), ["甲", "乙", "丙"]);
    ui.drop_files(&[file.to_str().unwrap()]);
    assert_eq!(ui.items(), ["甲", "乙", "丙", "一"]);
    assert!(!ui.see(|view, cx| view.groups_page.read(cx).drop_hint));
}

/// 四句說明的識別碼，照畫面上的順序。
const NOTES: [&str; 4] = ["hotkey-refused", "hotkey-unavailable", "hotkey-unreached", "hotkey-auto-start"];

impl Ui {
    fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        self.find(id).bounds()
    }

    /// 標題區只有兩列：名稱與刪除，下面是工作列的勾選框與快捷鍵的小按鈕，右緣不超過刪除鈕。
    fn header_has_two_rows(&mut self) {
        let (name, delete, button) = (self.bounds("group-name-box"), self.bounds("delete-group"), self.bounds("hotkey-button"));
        assert!(name.bottom() <= button.top(), "{button:?} 沒有在名稱 {name:?} 的下面");
        // 小按鈕靠右。
        let apart = f32::from(delete.right() - button.right());
        assert!((0. ..=1.).contains(&apart), "{button:?} 沒有靠到 {delete:?} 的右緣");
        if self.has("pin") {
            let pin = self.bounds("pin");
            assert!(pin.right() <= button.left(), "{pin:?} 和 {button:?} 疊在一起");
            let apart = f32::from(pin.center().y - button.center().y).abs();
            assert!(apart <= 2., "{pin:?} 和 {button:?} 的中心差 {apart}");
        }
        for id in ["hotkey-field", "hotkey-auto-start", "hotkey-unreached", "hotkey-unavailable", "hotkey-refused"] {
            assert!(!self.has(id), "群組頁上不該有 {id}");
        }
    }

    /// 彈窗寬 380、在視窗正中間，裡面的東西都沒有超出。
    fn box_is_centered_and_holds(&mut self, ids: &[&'static str]) {
        let panel = self.bounds("hotkey-box");
        assert_eq!(f32::from(panel.size.width), 380.);
        let center = panel.center();
        assert!(f32::from(center.x - px(450.)).abs() <= 2. && f32::from(center.y - px(320.)).abs() <= 2., "{panel:?} 不在正中間");
        assert!(f32::from(panel.top()) >= 0. && f32::from(panel.bottom()) <= 640., "{panel:?} 超出視窗");
        for id in ["hotkey-title", "hotkey-enable", "hotkey-field", "hotkey-done"].iter().chain(ids) {
            let inside = self.bounds(*id);
            let fits = inside.left() >= panel.left() && inside.right() <= panel.right() && inside.top() >= panel.top() && inside.bottom() <= panel.bottom();
            assert!(fits && f32::from(inside.size.height) > 0., "{id} {inside:?} 超出彈窗 {panel:?}");
        }
    }

    /// 這些元件從上到下排，沒有疊在一起。
    fn goes_down_in_order(&mut self, ids: &[&'static str]) {
        for pair in ids.windows(2) {
            let (above, below) = (self.bounds(pair[0]), self.bounds(pair[1]));
            assert!(f32::from(above.bottom()) <= f32::from(below.top()) + 0.5, "{} {above:?} 沒有在 {} {below:?} 的上面", pair[0], pair[1]);
        }
    }

    fn use_language(&mut self, language: Language) {
        let look = self.see(|view, _| view.look.clone());
        self.act(|_, cx| {
            look.update(cx, |look, cx| look.save(settings::Change::Language(LanguageChoice::Set(language)), cx)).unwrap();
        });
        self.settle();
    }
}

/// 有快捷鍵、放滿 12 個 App 的群組；等一下要錄的 Ctrl+Alt+3 註冊不成，存檔時也通知不到常駐程式。
fn ui_with_every_note(cx: &mut TestAppContext) -> Ui {
    let items: Vec<_> = (0..12).map(|n| format!(r#"{{ "name": "{n}", "path": "D:\\x\\{n}.exe" }}"#)).collect();
    let groups = format!(r#"{{ "groups": [ {{ "id": "dev", "name": "開發", "hotkey": "Ctrl+Alt+1", "items": [ {} ] }} ] }}"#, items.join(","));
    Ui::with(cx, Some(&groups), false, |bench, calls| {
        hotkey::write_status(&bench.files.hotkeys, &unavailable(&[("dev", "Ctrl+Alt+3")])).unwrap();
        calls.answers.borrow_mut().push_back(Task::ready(false));
    })
}

#[gpui_kit::test]
fn box_with_every_note_stays_in_the_middle_of_the_window(cx: &mut TestAppContext) {
    let mut ui = ui_with_every_note(cx);
    let whole = ui.act(|window, _| window.viewport_size());
    assert_eq!((f32::from(whole.width), f32::from(whole.height)), (900., 640.));
    let notes = |ui: &mut Ui| NOTES.map(|id| ui.text(id).unwrap_or_default());
    let order = ["hotkey-title", "hotkey-enable", "hotkey-field", NOTES[0], NOTES[1], NOTES[2], NOTES[3], "hotkey-open-general", "hotkey-done"];
    ui.open_box();
    ui.box_is_centered_and_holds(&["hotkey-clear", "hotkey-auto-start", "hotkey-open-general"]);
    ui.record(&[CTRL, ALT, vk('3')]);
    // 錄製啟動不了：多一行原因，四句說明都在，欄位旁邊還有清除鈕。
    ui.calls.recording_fails.set(true);
    ui.click("hotkey-field");
    assert_eq!((ui.field_value().as_str(), ui.is_recording()), ("Ctrl+Alt+3", false));
    assert_eq!(notes(&mut ui), [CANNOT_RECORD, UNAVAILABLE, UNREACHED, NEEDS_AUTO_START]);
    ui.box_is_centered_and_holds(&["hotkey-clear", "hotkey-open-general"]);
    ui.box_is_centered_and_holds(&NOTES);
    ui.goes_down_in_order(&order);
    assert!(ui.bounds("hotkey-field").right() <= ui.bounds("hotkey-clear").left());

    // 錄製中欄位最大：三個鍵帽加兩句提示，下面是按錯的原因。
    ui.calls.recording_fails.set(false);
    ui.click("hotkey-field");
    ui.hold_keys(&[CTRL, ALT, SHIFT, HOME]);
    assert_eq!(ui.keycaps(), ["Ctrl", "Alt", "Shift"]);
    assert_eq!(notes(&mut ui), ["只能用字母、數字與 F1 到 F12。", UNAVAILABLE, UNREACHED, NEEDS_AUTO_START]);
    ui.box_is_centered_and_holds(&["hotkey-prompt", "hotkey-escape"]);
    ui.goes_down_in_order(&order);

    // 群組頁還是兩列，下面的按鈕都看得到。
    ui.click("hotkey-done");
    assert!(ui.has("hotkey-warning"));
    ui.header_has_two_rows();
    for id in ["add-apps", "browse", "add-site"] {
        let bounds = ui.bounds(id);
        assert!(f32::from(bounds.size.height) > 0. && f32::from(bounds.bottom()) <= 640., "{id} 超出視窗：{bounds:?}");
    }
}

#[gpui_kit::test]
fn header_has_two_rows_whatever_the_hotkey_button_says(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    let (icon, name, delete) = (ui.bounds("group-icon"), ui.bounds("group-name-box"), ui.bounds("delete-group"));
    // 圖示和名稱欄之間只剩間隔，放不下「名稱」兩個字。
    let gap = f32::from(name.left() - icon.right());
    assert!((0. ..=12.).contains(&gap), "圖示 {icon:?} 和名稱欄 {name:?} 之間有 {gap}");
    assert!(name.right() <= delete.left(), "{name:?} 沒有在 {delete:?} 的左邊");
    for other in [icon, delete] {
        let apart = f32::from(other.center().y - name.center().y).abs();
        assert!(apart <= 2., "{other:?} 和名稱欄 {name:?} 沒有對齊");
    }
    // 看不到「名稱」了，輔助工具還是讀得到。
    let labels: Vec<_> = ui.act(|window, cx| {
        window.render_frame(cx);
        window.within("group-name-box").elements().iter().filter_map(|element| element.label().map(str::to_string)).collect()
    });
    assert_eq!(labels, ["名稱"]);

    let button = |ui: &mut Ui| (ui.find("hotkey-button").label().map(str::to_string), ui.button_text());
    let says = |text: &str| (Some("快捷鍵".to_string()), text.to_string());
    assert_eq!(button(&mut ui), says("Ctrl+Alt+1"));
    ui.header_has_two_rows();
    ui.open_box();
    ui.click("hotkey-enable");
    ui.click("hotkey-done");
    assert_eq!(button(&mut ui), says("Ctrl+Alt+1（已停用）"));
    ui.header_has_two_rows();
    // 沒設時，不論啟用或停用都一樣。
    ui.click(("group", 2usize));
    assert_eq!(button(&mut ui), says("快捷鍵"));
    ui.header_has_two_rows();
    ui.open_box();
    ui.click("hotkey-enable");
    ui.click("hotkey-done");
    assert_eq!(button(&mut ui), says("快捷鍵"));
    assert!(ui.groups_text().contains(r#""hotkeyOff": true"#), "{}", ui.groups_text());
}

#[gpui_kit::test]
fn hotkey_button_stays_on_the_right_when_windows_cannot_pin(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(HOTKEY_GROUPS), false, |bench, _| bench.taskbar.supported.set(false));
    assert!(!ui.has("pin"));
    ui.header_has_two_rows();
    // 沒有留下空的一列。
    let gap = f32::from(ui.bounds("hotkey-button").top() - ui.bounds("group-name-box").bottom());
    assert!(gap <= 16., "名稱欄和快捷鍵之間空了 {gap}");
}

#[gpui_kit::test]
fn long_german_texts_stay_inside_the_header_and_the_box(cx: &mut TestAppContext) {
    let mut ui = ui_with_every_note(cx);
    ui.use_language(Language::De);
    ui.open_box();
    ui.record(&[CTRL, ALT, vk('3')]);
    ui.calls.recording_fails.set(true);
    ui.click("hotkey-field");
    ui.box_is_centered_and_holds(&NOTES);
    ui.box_is_centered_and_holds(&["hotkey-clear", "hotkey-open-general"]);
    assert_eq!(ui.find("hotkey-open-general").label(), Some("Einstellungen öffnen"));
    ui.goes_down_in_order(&["hotkey-field", NOTES[0], NOTES[1], NOTES[2], NOTES[3], "hotkey-open-general", "hotkey-done"]);

    // 錄製中最長：三個鍵帽加兩句提示，都還在欄位裡面。
    ui.calls.recording_fails.set(false);
    ui.click("hotkey-field");
    ui.hold_keys(&[CTRL, ALT, SHIFT]);
    assert_eq!(ui.keycaps(), ["Ctrl", "Alt", "Shift"]);
    assert_eq!(ui.text("hotkey-prompt").as_deref(), Some("Drücken Sie die Tastenkombination…"));
    assert_eq!(ui.text("hotkey-escape").as_deref(), Some("Zum Abbrechen Esc drücken"));
    ui.box_is_centered_and_holds(&["hotkey-prompt", "hotkey-escape"]);
    let field = ui.bounds("hotkey-field");
    for id in ["hotkey-prompt", "hotkey-escape"] {
        let inside = ui.bounds(id);
        let fits = inside.left() >= field.left() && inside.right() <= field.right() && inside.top() >= field.top() && inside.bottom() <= field.bottom();
        assert!(fits, "{id} {inside:?} 超出欄位 {field:?}");
    }

    // 小按鈕最長的樣子：停用的四個鍵。
    ui.hold_keys(&[vk('3')]);
    ui.release_keys(&[CTRL, ALT, SHIFT, vk('3')]);
    ui.click("hotkey-enable");
    ui.click("hotkey-done");
    assert_eq!(ui.button_text(), "Ctrl+Alt+Shift+3 (deaktiviert)");
    ui.header_has_two_rows();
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

/* ---------- 加入網站 ---------- */

#[gpui_kit::test]
fn site_box_has_three_fields_and_says_which_are_optional(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click("add-site");
    let read = |ui: &mut Ui, id: &'static str| ui.find(id).value().map(str::to_string).unwrap_or_default();
    assert_eq!(read(&mut ui, "site-title"), "加入網站到「開發」");
    assert_eq!(read(&mut ui, "site-address-label"), "網址");
    assert_eq!(read(&mut ui, "site-name-label"), "名稱（選填）");
    assert_eq!(read(&mut ui, "site-name-hint"), "留空的話，會用網站的名稱。");
    assert_eq!(read(&mut ui, "site-icon-label"), "圖示（選填）");
    assert_eq!(read(&mut ui, "site-icon-hint"), "沒選的話，會試著使用網站的圖示。");
    assert!(ui.has("site-address") && ui.has("site-name") && ui.has("site-icon"));
    // 焦點一開始在網址欄，按 Tab 只會在面板裡繞。有自己識別碼的輸入欄，tab_order 列出的是識別碼。
    ui.input("github.com");
    assert_eq!(tab_order(&mut ui), [r#"Name("site-name")"#, "選擇圖片…", "取消", "加入", r#"Name("site-address")"#]);
}

#[gpui_kit::test]
fn site_is_added_with_the_host_as_its_name_once_the_address_is_fine(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click("add-site");
    let problem = |ui: &mut Ui| ui.has("site-problem").then(|| ui.find("site-problem").value().unwrap_or_default().to_string());
    assert_eq!((ui.find("site-add").disabled(), problem(&mut ui)), (Some(true), None));
    for (address, reason) in [("steam://run/1", "只能加入 http 或 https 開頭的網址。"), ("a b.com", "這不是可以用的網址。"), ("https://", "這不是可以用的網址。")] {
        ui.input(address);
        assert_eq!((ui.find("site-add").disabled(), problem(&mut ui)), (Some(true), Some(reason.to_string())), "{address}");
        // 不能按的時候按 Enter 也不會加入。
        ui.press("enter");
        assert!(ui.has("site-add"), "{address}");
        ui.press("ctrl-a");
        ui.press("backspace");
    }
    ui.input("github.com");
    assert_ne!(ui.find("site-add").disabled(), Some(true));
    assert_eq!(problem(&mut ui), None);
    ui.click("site-add");

    assert!(!ui.has("site-add"));
    assert_eq!(ui.find(("grip", 3usize)).label(), Some("調整「github.com」的順序"));
    assert_eq!(ui.find("add-site").focused(), Some(true));
    assert_eq!(ui.saved()[0].items[3], Item::path("github.com", "https://github.com"));
    let content = std::fs::read_to_string(&ui.bench.files.groups).unwrap();
    assert_eq!(content.matches(r#""https://github.com""#).count(), 1, "{content}");
    // 沒選圖片：向網站要過一次圖示，要不到也不提示。
    assert_eq!(*ui.calls.fetched.borrow(), ["https://github.com"]);
    assert_eq!((ui.last_icon(), ui.notice()), (None, None));
}

#[gpui_kit::test]
fn typed_site_name_is_kept_and_enter_adds(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_site(" HTTP://www.Example.com/a?b=c ");
    ui.click("site-name");
    ui.input(" 範例 ");
    ui.press("enter");
    assert!(!ui.has("site-add"));
    assert_eq!(ui.saved()[0].items[3], Item::path("範例", "HTTP://www.Example.com/a?b=c"));
    // 名稱留空時用主機名稱，去掉開頭的 www.。
    ui.type_site("https://www.github.com/x");
    ui.press("enter");
    assert_eq!(ui.saved()[0].items[4], Item::path("github.com", "https://www.github.com/x"));
}

#[gpui_kit::test]
fn cancelled_site_box_adds_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_site("github.com");
    ui.press("escape");
    assert!(!ui.has("site-add"));
    assert_eq!(ui.find("add-site").focused(), Some(true));
    ui.type_site("github.com");
    ui.click("site-cancel");
    assert!(!ui.has("site-add"));
    // 選到的群組變了就關掉。
    ui.type_site("github.com");
    let view = ui.view.clone();
    ui.act(|window, cx| view.update(cx, |view, cx| view.show_group(Some("dev"), window, cx)));
    ui.settle();
    assert!(ui.has("site-add"));
    ui.act(|window, cx| view.update(cx, |view, cx| view.show_group(Some("chat"), window, cx)));
    ui.settle();
    assert!(!ui.has("site-add"));
    assert_eq!(ui.shown_group_name(), "通訊");
    let counts: Vec<_> = ui.saved().iter().map(|group| group.items.len()).collect();
    assert_eq!(counts, [3, 1, 0]);
    assert_eq!(*ui.calls.fetched.borrow(), [""; 0]);
}

#[gpui_kit::test]
fn same_site_twice_says_it_is_already_in_the_group(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.type_site("github.com");
    ui.click("site-add");
    assert_eq!(ui.notice(), None);
    ui.type_site("https://github.com");
    ui.click("site-add");
    assert_eq!(ui.notice(), Some("這些已經在群組裡了。".to_string()));
    assert_eq!(ui.items(), ["甲", "乙", "丙", "github.com"]);
    // 沒有加進去的就不抓圖示。
    assert_eq!(*ui.calls.fetched.borrow(), ["https://github.com"]);
}

#[gpui_kit::test]
fn site_is_listed_before_its_icon_arrives(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let answer = ui.hold_site_icon();
    ui.type_site("github.com");
    ui.click("site-add");
    // 圖示還沒回來：那一列已經在，可以改名，也存好了。
    assert_eq!(ui.find(("grip", 3usize)).label(), Some("調整「github.com」的順序"));
    assert_eq!(ui.saved()[0].items[3], Item::path("github.com", "https://github.com"));
    assert_eq!(*ui.calls.fetched.borrow(), ["https://github.com"]);

    let file = ui.red_picture("抓到的.ico");
    answer.send(Some(file.clone())).unwrap();
    ui.settle();
    let icon = ui.last_icon().expect("抓到的圖示要換上");
    assert_eq!(ui.saved()[0].items[3].icon, Some(icon.clone()));
    assert_eq!(names_in(&ui.bench.home.0.file("custom-icons")), [icon]);
    assert!(!file.exists());
    assert_eq!(ui.notice(), None);
}

#[gpui_kit::test]
fn site_icon_that_takes_over_ten_seconds_is_not_used(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let (late, in_time) = (ui.hold_site_icon(), ui.hold_site_icon());
    ui.type_site("github.com");
    ui.click("site-add");
    ui.bench.advance(10_000);
    let file = ui.red_picture("太晚.ico");
    late.send(Some(file.clone())).unwrap();
    ui.settle();
    assert_eq!((ui.last_icon(), ui.notice(), file.exists()), (None, None, false));
    assert_eq!(names_in(&ui.bench.home.0.file("custom-icons")), [""; 0]);
    assert_eq!(ui.items(), ["甲", "乙", "丙", "github.com"]);
    // 差一點的還來得及。
    ui.type_site("example.com");
    ui.click("site-add");
    ui.bench.advance(9_900);
    let file = ui.red_picture("剛好.ico");
    in_time.send(Some(file)).unwrap();
    ui.settle();
    assert!(ui.last_icon().is_some());
}

#[gpui_kit::test]
fn chosen_picture_is_used_for_the_site_without_going_online(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let (first, second) = (ui.red_picture("第一張.png"), ui.red_picture("第二張.png"));
    ui.calls.chosen.borrow_mut().extend([vec![first], vec![second.clone()]]);
    ui.type_site("github.com");
    ui.click("site-icon");
    assert_eq!(ui.find("site-icon-file").value(), Some("第一張.png"));
    ui.click("site-icon-remove");
    assert!(!ui.has("site-icon-file"));
    ui.click("site-icon");
    assert_eq!(ui.find("site-icon-file").value(), Some("第二張.png"));
    assert_eq!(*ui.calls.asked.borrow(), [Choose::Image, Choose::Image]);
    ui.click("site-add");

    let icon = ui.last_icon().expect("選的圖片要換上");
    assert_eq!(ui.saved()[0].items[3], Item { icon: Some(icon.clone()), ..Item::path("github.com", "https://github.com") });
    assert_eq!(names_in(&ui.bench.home.0.file("custom-icons")), [icon]);
    // 完全不連線，選的圖片也還在原地。
    assert_eq!(*ui.calls.fetched.borrow(), [""; 0]);
    assert!(second.exists());
    assert_eq!(ui.notice(), None);
}

/// 項目指到暫存資料夾裡真的檔案，存在檢查也用真的：「開發」有甲、乙，「通訊」有丁，檔案都在。回傳甲、乙的檔案。
fn ui_with_real_files(cx: &mut TestAppContext) -> (Ui, PathBuf, PathBuf) {
    let mut files = Vec::new();
    let ui = Ui::with(cx, None, false, |bench, calls| {
        calls.checks_presence.set(true);
        files = ["a.exe", "b.exe", "d.exe"].map(|name| bench.home.0.file(name)).to_vec();
        files.iter().for_each(|file| std::fs::write(file, "").unwrap());
        let path = |at: usize| files[at].to_str().unwrap().replace('\\', "\\\\");
        let groups = format!(
            r#"{{ "groups": [
              {{ "id": "dev", "name": "開發", "items": [ {{ "name": "甲", "path": "{}" }}, {{ "name": "乙", "path": "{}" }} ] }},
              {{ "id": "chat", "name": "通訊", "items": [ {{ "name": "丁", "path": "{}" }} ] }} ] }}"#,
            path(0),
            path(1),
            path(2)
        );
        std::fs::write(&bench.files.groups, groups).unwrap();
    });
    (ui, files[0].clone(), files[1].clone())
}

#[gpui_kit::test]
fn missing_items_are_marked_until_the_file_is_back(cx: &mut TestAppContext) {
    let (mut ui, a, _) = ui_with_real_files(cx);
    assert!(!ui.has(("missing", 0usize)) && !ui.has(("relocate", 0usize)) && !ui.has(("group-missing", 0usize)));
    assert_eq!(ui.find(("group", 0usize)).description(), Some("2 個 App"));

    std::fs::remove_file(&a).unwrap();
    ui.come_back();
    let mark = ui.find(("missing", 0usize));
    assert_eq!(mark.value(), Some("找不到"));
    assert_eq!(mark.description(), Some(format!("原本的位置：{}", a.to_str().unwrap()).as_str()));
    assert_eq!(ui.find(("relocate", 0usize)).label(), Some("重新指定「甲」的位置"));
    assert!(!ui.has(("missing", 1usize)) && !ui.has(("relocate", 1usize)));
    // 左邊的清單只有那一組有標記。
    assert_eq!(ui.find(("group-missing", 0usize)).value(), Some("有找不到的項目"));
    assert_eq!(ui.find(("group", 0usize)).description(), Some("2 個 App, 有找不到的項目"));
    assert!(!ui.has(("group-missing", 1usize)));
    assert_eq!(ui.find(("group", 1usize)).description(), Some("1 個 App"));

    std::fs::write(&a, "").unwrap();
    ui.come_back();
    assert!(!ui.has(("missing", 0usize)) && !ui.has(("relocate", 0usize)) && !ui.has(("group-missing", 0usize)));
    assert_eq!(ui.find(("group", 0usize)).description(), Some("2 個 App"));
    assert_eq!(ui.notice(), None);
}

/// 項目回來後，圖示與能不能用系統管理員身分啟動都重新查一次；其他項目不重新載入。
#[gpui_kit::test]
fn item_that_is_back_gets_its_icon_again_only_once(cx: &mut TestAppContext) {
    let (mut ui, a, _) = ui_with_real_files(cx);
    let group = GroupDocument::load(&ui.bench.files.groups).groups()[0].clone();
    let icons = ui.see(|view, _| view.icons.clone());
    // 甲、乙各載入好過哪些圖；留著每一張，才能用是不是同一張來數載入幾次。
    let loaded: Rc<RefCell<[Vec<Arc<RenderImage>>; 2]>> = Rc::default();
    let record = {
        let loaded = loaded.clone();
        move |icons: Entity<Icons>, cx: &mut App| {
            let pictures = icons.update(cx, |icons, cx| icons.pictures(&group, cx));
            for (seen, picture) in loaded.borrow_mut().iter_mut().zip(&pictures[1..]) {
                if let Some(picture) = picture.as_ref().filter(|picture| !seen.iter().any(|one| Arc::ptr_eq(one, picture))) {
                    seen.push(picture.clone());
                }
            }
        }
    };
    ui.bench.cx.update(|cx| {
        record(icons.clone(), cx);
        cx.observe(&icons, record).detach();
    });
    let times = || loaded.borrow().each_ref().map(Vec::len);
    let shields = |ui: &mut Ui| [0usize, 1].map(|at| ui.has(("admin", at)));
    wait_for(&mut ui, "原本的圖示", |ui| times() == [1, 1] && shields(ui) == [true, true]);

    std::fs::remove_file(&a).unwrap();
    ui.come_back();
    assert!(ui.has(("missing", 0usize)));
    assert_eq!((times(), shields(&mut ui)), ([1, 1], [true, true]));

    // 換成同名的資料夾：在，但是不能用系統管理員身分啟動，看得出有沒有重新判斷。
    std::fs::create_dir(&a).unwrap();
    ui.come_back();
    assert!(!ui.has(("missing", 0usize)));
    wait_for(&mut ui, "甲重新載入的圖示", |_| times() == [2, 1]);
    assert_eq!(shields(&mut ui), [false, true]);

    // 一直都在，之後再檢查也不重新載入。
    for _ in 0..3 {
        ui.come_back();
        std::thread::sleep(Duration::from_millis(50));
    }
    ui.settle();
    assert_eq!((times(), shields(&mut ui)), ([2, 1], [false, true]));
}

#[gpui_kit::test]
fn missing_item_can_be_pointed_at_another_file(cx: &mut TestAppContext) {
    let (mut ui, a, b) = ui_with_real_files(cx);
    std::fs::remove_file(&a).unwrap();
    ui.come_back();
    let new = ui.bench.home.0.file("新的.exe");
    std::fs::write(&new, "").unwrap();
    // 群組裡已經有的不能選。
    ui.calls.chosen.borrow_mut().extend([vec![b.clone()], vec![new.clone()]]);
    ui.click(("relocate", 0usize));
    assert_eq!(ui.notice(), Some("這些已經在群組裡了。".to_string()));
    assert_eq!(ui.saved()[0].items[0], Item::path("甲", a.to_str().unwrap()));
    assert!(ui.has(("missing", 0usize)));

    ui.click(("relocate", 0usize));
    let items = ui.saved()[0].items.clone();
    assert_eq!(items, [Item::path("甲", new.to_str().unwrap()), Item::path("乙", b.to_str().unwrap())]);
    assert!(!ui.has(("missing", 0usize)) && !ui.has(("relocate", 0usize)) && !ui.has(("group-missing", 0usize)));
    assert_eq!(*ui.calls.asked.borrow(), [Choose::Target, Choose::Target]);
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
    ui.wheel_to(("feel", 2));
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

/// 外觀頁由上到下的每一個選項。
const LOOK_OPTIONS: [(&str, usize); 11] = [
    ("layout", 0),
    ("layout", 1),
    ("style", 0),
    ("style", 1),
    ("style", 2),
    ("feel", 0),
    ("feel", 1),
    ("feel", 2),
    ("theme", 0),
    ("theme", 1),
    ("theme", 2),
];

fn holds(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    // 位置會對齊像素，容許半個像素的誤差。
    let slack = px(0.5);
    inner.left() >= outer.left() - slack && inner.right() <= outer.right() + slack && inner.top() >= outer.top() - slack && inner.bottom() <= outer.bottom() + slack
}

impl Ui {
    /// 用滾輪把外觀頁的選項捲進畫面，已經整個看得到就不動。
    fn wheel_to(&mut self, option: (&'static str, usize)) {
        self.wheel_in("options-area", option);
    }

    /// 用滾輪把 area 裡的元件捲進畫面，已經整個看得到就不動。
    fn wheel_in(&mut self, area_id: &'static str, target: impl Into<ElementId>) {
        let (area, target) = (self.bounds(area_id), self.bounds(target));
        let up = (area.top() - target.top()).max(px(0.));
        let down = (target.bottom() - area.bottom()).max(px(0.));
        self.act(|window, cx| window.scroll(area_id, ScrollDelta::Pixels(point(px(0.), up - down)), cx));
        self.settle();
    }

    fn is_in_view(&mut self, option: (&'static str, usize)) -> bool {
        let (area, target) = (self.bounds("options-area"), self.bounds(option));
        holds(area, target)
    }

    fn focused_option(&mut self) -> Option<(&'static str, usize)> {
        LOOK_OPTIONS.into_iter().find(|option| self.find(*option).focused() == Some(true))
    }
}

#[gpui_kit::test]
fn choosing_the_grid_saves_only_the_layout_and_updates_the_preview(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    let checked = |ui: &mut Ui| [0usize, 1].map(|at| ui.find(("layout", at)).checked());
    assert_eq!((checked(&mut ui), ui.preview().unwrap().1.layout), ([Some(true), Some(false)], LayoutKind::Arc));
    assert_eq!([0usize, 1].map(|at| ui.find(("layout", at)).label().map(str::to_string)), [Some("弧形".to_string()), Some("格狀".to_string())]);
    ui.click(("layout", 1usize));
    assert_eq!(std::fs::read_to_string(&ui.bench.files.settings).unwrap(), "{ \"layout\": \"grid\" }\n");
    assert_eq!((checked(&mut ui), ui.preview().unwrap().1.layout), ([Some(false), Some(true)], LayoutKind::Grid));
    // 只有兩項，往哪個方向都是到另一項。
    for (key, layout) in [("down", LayoutKind::Arc), ("down", LayoutKind::Grid), ("up", LayoutKind::Arc), ("up", LayoutKind::Grid), ("right", LayoutKind::Arc), ("left", LayoutKind::Grid)] {
        ui.press(key);
        assert_eq!((ui.settings(), ui.preview().unwrap().1.layout), (Settings { layout, ..Default::default() }, layout), "{key}");
    }
    assert_eq!(ui.focused_option(), Some(("layout", 1)));
}

#[gpui_kit::test]
fn arrow_keys_go_around_the_three_options_of_the_other_fields(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    for field in ["style", "feel", "theme"] {
        ui.wheel_to((field, 0));
        ui.click((field, 0usize));
        let mut went = Vec::new();
        for key in ["down", "down", "down", "up"] {
            ui.press(key);
            went.push(ui.focused_option().unwrap());
        }
        assert_eq!(went, [(field, 1), (field, 2), (field, 0), (field, 2)]);
        assert_eq!(ui.find((field, 2usize)).checked(), Some(true));
    }
}

#[gpui_kit::test]
fn layout_changed_elsewhere_is_shown(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    std::fs::write(&ui.bench.files.settings, r#"{ "layout": "grid" }"#).unwrap();
    let view = ui.view.clone();
    ui.bench.until_in_time("預覽換成格狀", |cx| {
        view.read(cx).look_page.read(cx).preview.read(cx).shown().is_some_and(|(_, look, _)| look.layout == LayoutKind::Grid)
    });
    ui.settle();
    assert_eq!([0usize, 1].map(|at| ui.find(("layout", at)).checked()), [Some(false), Some(true)]);
}

#[gpui_kit::test]
fn layout_that_cannot_be_saved_goes_back(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::Look);
    let held = hold(&ui.bench.files.settings);
    ui.click(("layout", 1usize));
    let notice = ui.notice().unwrap_or_default();
    assert!(notice.starts_with(&Texts::current().not_saved("")), "{notice}");
    assert_eq!([0usize, 1].map(|at| ui.find(("layout", at)).checked()), [Some(true), Some(false)]);
    assert_eq!(ui.preview().unwrap().1.layout, LayoutKind::Arc);
    drop(held);
}

#[gpui_kit::test]
fn long_german_look_options_can_all_be_scrolled_to(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.use_language(Language::De);
    ui.go_to(Page::Look);
    let whole = Bounds::new(point(px(0.), px(0.)), ui.act(|window, _| window.viewport_size()));
    assert_eq!((f32::from(whole.size.width), f32::from(whole.size.height)), (900., 640.));
    let area = ui.bounds("options-area");
    for id in ["options-area", "preview", "play-again"] {
        let bounds = ui.bounds(id);
        assert!(f32::from(bounds.size.height) > 0. && holds(whole, bounds), "{id} {bounds:?} 超出視窗");
    }
    assert!(area.right() <= ui.bounds("preview").left(), "選項和預覽疊在一起");
    for pair in LOOK_OPTIONS.windows(2) {
        let (above, below) = (ui.bounds(pair[0]), ui.bounds(pair[1]));
        assert!(above.bottom() <= below.top(), "{:?} {above:?} 沒有在 {:?} {below:?} 的上面", pair[0], pair[1]);
    }
    for option in LOOK_OPTIONS {
        ui.wheel_to(option);
        let bounds = ui.bounds(option);
        assert!(holds(area, bounds), "{option:?} {bounds:?} 捲不進 {area:?}");
        for text in ["title", "hint"] {
            let inside = ui.act(|window, _| window.within(option).find(text).bounds());
            assert!(f32::from(inside.size.height) > 0. && holds(bounds, inside), "{option:?} 的 {text} {inside:?} 超出選項 {bounds:?}");
        }
    }
}

#[gpui_kit::test]
fn focused_look_option_is_scrolled_into_view(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.use_language(Language::De);
    ui.go_to(Page::Look);
    assert!(!ui.is_in_view(("theme", 0)), "主題一開始就看得到，測不出會不會捲動");
    ui.act(|window, cx| window.blur(cx));
    ui.press("tab");
    // 第一個是左邊的分頁，之後每一欄停一次。
    for expected in [("layout", 0), ("style", 0), ("feel", 1), ("theme", 0)] {
        ui.press("tab");
        assert_eq!(ui.focused_option(), Some(expected));
        assert!(ui.is_in_view(expected), "Tab 到 {expected:?}，但是沒有捲進畫面");
    }
    // 捲走之後用方向鍵移到同一欄的另一項。
    for (key, expected) in [("up", ("theme", 2)), ("down", ("theme", 0))] {
        ui.wheel_to(("layout", 0));
        assert!(!ui.is_in_view(expected), "{expected:?} 沒有捲走");
        ui.press(key);
        assert_eq!(ui.focused_option(), Some(expected));
        assert!(ui.is_in_view(expected), "方向鍵移到 {expected:?}，但是沒有捲進畫面");
    }
    // 往回走也一樣。
    for expected in [("feel", 1), ("style", 0), ("layout", 0)] {
        ui.press("shift-tab");
        assert_eq!(ui.focused_option(), Some(expected));
        assert!(ui.is_in_view(expected), "Shift+Tab 到 {expected:?}，但是沒有捲進畫面");
    }
    // 用滑鼠點只露出一部分的選項時不捲動，不然放開時指著的就不是它了。
    ui.wheel_to(("layout", 0));
    let area = ui.bounds("options-area");
    let cut = LOOK_OPTIONS.into_iter().find(|option| {
        let bounds = ui.bounds(*option);
        bounds.top() < area.bottom() && bounds.bottom() > area.bottom()
    });
    let cut = cut.expect("沒有只露出一部分的選項");
    let before = ui.bounds(cut);
    ui.click_at(point(before.center().x, (before.top() + area.bottom()) / 2.));
    assert_eq!((ui.focused_option(), ui.find(cut).checked()), (Some(cut), Some(true)));
    assert_eq!(ui.bounds(cut), before);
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
    // 用別的資料夾執行時不能改啟動項目。
    assert_eq!(ui.find("auto-start").disabled(), Some(true));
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

/// 一般頁「切換到已開的視窗」下面依序的四個開關。
const POP_SWITCHES: [&str; 4] = ["collapse-on-leave", "show-names", "show-dots", "show-hint"];

impl Ui {
    /// 把一般頁的元件捲進畫面再點。
    fn click_general(&mut self, id: &'static str) {
        self.wheel_in("general-area", id);
        self.click(id);
    }

    /// 把關於頁的元件捲進畫面再點。
    fn click_about(&mut self, id: &'static str) {
        self.wheel_in("about-area", id);
        self.click(id);
    }

    fn pop_switches(&mut self) -> [Option<bool>; 4] {
        POP_SWITCHES.map(|id| self.find(id).checked())
    }

    /// 等提示自己消失。
    fn let_notice_go(&mut self) {
        self.bench.advance(7100);
        self.settle();
        assert_eq!(self.notice(), None);
    }
}

#[gpui_kit::test]
fn four_display_switches_come_after_switching_windows_and_show_the_settings(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| {
        std::fs::write(&bench.files.settings, r#"{ "collapseOnLeave": "on", "showDots": "off" }"#).unwrap();
    });
    ui.go_to(Page::General);
    assert_eq!(ui.pop_switches(), [Some(true), Some(true), Some(false), Some(true)]);
    let names = POP_SWITCHES.map(|id| ui.find(id).label().unwrap_or_default().to_string());
    assert_eq!(names, ["滑鼠離開後自動收合", "顯示 App 名稱", "顯示執行中的小點", "顯示開新視窗的提示"]);
    let [a, b, c, d] = POP_SWITCHES;
    ui.goes_down_in_order(&["switch-windows", a, b, c, d, "open-shortcuts"]);
    // 別處改了也會跟著變。
    std::fs::write(&ui.bench.files.settings, r#"{ "showNames": "off", "showHint": "off" }"#).unwrap();
    let look = ui.see(|view, _| view.look.clone());
    ui.bench.until_in_time("讀到新的設定", |cx| look.read(cx).current().show_hint == Show::Off);
    ui.settle();
    assert_eq!(ui.pop_switches(), [Some(false), Some(false), Some(true), Some(false)]);
}

#[gpui_kit::test]
fn each_display_switch_saves_only_its_own_field(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| {
        std::fs::write(&bench.files.settings, r#"{ "theme": "dark", "other": 1 }"#).unwrap();
    });
    ui.go_to(Page::General);
    let usual = [Some(false), Some(true), Some(true), Some(true)];
    assert_eq!(ui.pop_switches(), usual);
    let mut expected = String::from(r#"{ "theme": "dark", "other": 1"#);
    let mut shown = usual;
    for (at, field) in [r#""collapseOnLeave": "on""#, r#""showNames": "off""#, r#""showDots": "off""#, r#""showHint": "off""#].into_iter().enumerate() {
        ui.click_general(POP_SWITCHES[at]);
        expected = format!("{expected}, {field}");
        shown[at] = shown[at].map(|on| !on);
        assert_eq!(std::fs::read_to_string(&ui.bench.files.settings).unwrap(), format!("{expected} }}\n"));
        assert_eq!(ui.pop_switches(), shown);
    }
    for id in POP_SWITCHES {
        ui.click_general(id);
    }
    assert_eq!(ui.settings(), Settings { theme: Theme::Dark, ..Default::default() });
    assert_eq!((ui.pop_switches(), ui.notice()), (usual, None));
}

#[gpui_kit::test]
fn display_switch_that_cannot_be_saved_goes_back(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::General);
    for id in POP_SWITCHES {
        let held = hold(&ui.bench.files.settings);
        ui.click_general(id);
        let notice = ui.notice().unwrap_or_default();
        assert!(notice.starts_with(&Texts::current().not_saved("")), "{id}：{notice}");
        assert_eq!(ui.pop_switches(), [Some(false), Some(true), Some(true), Some(true)], "{id}");
        drop(held);
        ui.let_notice_go();
    }
}

#[gpui_kit::test]
fn display_options_do_not_play_the_preview_again(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let preview = ui.see(|view, cx| view.look_page.read(cx).preview.clone());
    // 重播時預覽一定會通知要重畫。
    let redone = Rc::new(Cell::new(0));
    let count = redone.clone();
    ui.bench.cx.update(|cx| cx.observe(&preview, move |_, _| count.set(count.get() + 1)).detach());
    ui.go_to(Page::Look);
    ui.bench.until_in_time("預覽載入圖示", |_| redone.get() > 0);
    // 進到這一頁時播的那一次先播完。
    let started = std::time::Instant::now();
    loop {
        let before = redone.get();
        ui.bench.advance(50);
        ui.settle();
        if redone.get() == before {
            break;
        }
        assert!(started.elapsed().as_secs() < 20, "預覽一直沒有播完");
    }
    let look = ui.see(|view, _| view.look.clone());
    let save = |ui: &mut Ui, change: settings::Change| {
        ui.act(|_, cx| look.update(cx, |look, cx| look.save(change, cx)).unwrap());
        ui.settle();
    };
    let before = redone.get();
    for change in [
        settings::Change::CollapseOnLeave(CollapseOnLeave::On),
        settings::Change::ShowNames(Show::Off),
        settings::Change::ShowDots(Show::Off),
        settings::Change::ShowHint(Show::Off),
    ] {
        save(&mut ui, change);
        assert_eq!(redone.get(), before, "{change:?}");
    }
    let changed = Settings { collapse_on_leave: CollapseOnLeave::On, show_names: Show::Off, show_dots: Show::Off, show_hint: Show::Off, ..Default::default() };
    assert_eq!((ui.settings(), ui.preview().unwrap().1), (changed, Settings::default()));
    // 換風格就會重播，表示上面真的量得到。
    save(&mut ui, settings::Change::Style(Style::Fan));
    assert!(redone.get() > before);
}

/// 關於頁由上到下的控制項。
const ABOUT_CONTROLS: [&str; 7] = ["update", "auto-update", "open-log", "copy-diagnostics", "report-problem", "project-page", "license"];

/// 德文的這一頁，每一列都有，每顆按鈕都能按。
fn german(cx: &mut TestAppContext, page: Page) -> Ui {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    std::fs::write(ui.bench.home.0.file("error.log"), "2026-01-02 03:04:05 壞了\n\n").unwrap();
    ui.use_language(Language::De);
    ui.go_to(page);
    ui
}

#[gpui_kit::test]
fn long_german_general_rows_can_all_be_scrolled_to(cx: &mut TestAppContext) {
    let mut ui = german(cx, Page::General);
    let whole = Bounds::new(point(px(0.), px(0.)), ui.act(|window, _| window.viewport_size()));
    assert_eq!((f32::from(whole.size.width), f32::from(whole.size.height)), (900., 640.));
    let area = ui.bounds("general-area");
    assert!(f32::from(area.size.height) > 0. && holds(whole, area), "{area:?} 超出視窗");
    let texts = Texts(Language::De);
    let names = [texts.collapse_on_leave(), texts.show_names(), texts.show_dots(), texts.show_hint()];
    for (id, name) in POP_SWITCHES.into_iter().zip(names) {
        assert_eq!(ui.find(id).label(), Some(name.as_str()));
        let row_id = gpui_kit::SharedString::from(format!("row-{name}"));
        ui.wheel_in("general-area", row_id.clone());
        let (row, control) = (ui.bounds(row_id.clone()), ui.bounds(id));
        assert!(holds(area, row), "{id} 的列 {row:?} 捲不進 {area:?}");
        assert!(f32::from(control.size.width) > 0. && holds(row, control) && holds(whole, control), "{id} {control:?} 超出 {row:?}");
        for text in ["title".into(), gpui_kit::SharedString::from(format!("hint-{name}"))] {
            let inside = ui.act(|window, _| window.within(row_id.clone()).find(text.clone()).bounds());
            assert!(f32::from(inside.size.height) > 0. && holds(row, inside), "{id} 的 {text} {inside:?} 超出 {row:?}");
            assert!(inside.right() <= control.left(), "{id} 的 {text} {inside:?} 和開關 {control:?} 疊在一起");
        }
    }
    for id in ["export-backup", "import-backup"] {
        ui.wheel_in("general-area", id);
        let bounds = ui.bounds(id);
        assert!(f32::from(bounds.size.height) > 0. && holds(area, bounds), "{id} {bounds:?} 捲不進 {area:?}");
    }
}

#[gpui_kit::test]
fn focused_general_control_is_scrolled_into_view(cx: &mut TestAppContext) {
    let mut ui = german(cx, Page::General);
    let area = ui.bounds("general-area");
    for id in ["show-hint", "import-backup"] {
        let bounds = ui.bounds(id);
        assert!(!holds(area, bounds), "{id} 一開始就看得到，測不出會不會捲動");
    }
    ui.act(|window, cx| window.blur(cx));
    // 左邊的分頁與語言；開機自動啟動在測試裡不能改，會跳過。
    ui.press("tab");
    ui.press("tab");
    let order: Vec<_> = ["switch-windows"].into_iter().chain(POP_SWITCHES).chain(["open-shortcuts", "open-groups", "export-backup", "import-backup"]).collect();
    let mut check = |key: &str, id: &'static str| {
        ui.press(key);
        assert_eq!(ui.find(id).focused(), Some(true), "{key} 沒有到 {id}");
        let bounds = ui.bounds(id);
        assert!(holds(area, bounds), "{key} 到 {id}，但是 {bounds:?} 沒有捲進 {area:?}");
    };
    for id in &order {
        check("tab", id);
    }
    for id in order.iter().rev().skip(1) {
        check("shift-tab", id);
    }
}

/* ---------- 關於頁與導覽 ---------- */

impl Ui {
    fn resize(&mut self, width: f32, height: f32) {
        VisualTestContext::from_window(self.window, &self.bench.cx).simulate_resize(size(px(width), px(height)));
        self.settle();
        let now = self.act(|window, _| window.viewport_size());
        assert_eq!((f32::from(now.width), f32::from(now.height)), (width, height));
    }

    /// 左側導覽目前選的是哪一項，以及焦點在哪一項。
    fn nav_state(&mut self) -> (Vec<usize>, Vec<usize>) {
        let items: Vec<_> = (0..4usize).map(|at| self.find(("page", at))).collect();
        let which = |is: fn(&ElementSnapshot) -> bool| (0..4).filter(|at| is(&items[*at])).collect();
        (which(|item| item.selected() == Some(true)), which(|item| item.focused() == Some(true)))
    }
}

#[gpui_kit::test]
fn about_is_at_the_bottom_of_the_navigation(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    for (width, height) in [(900., 640.), (720., 520.)] {
        ui.resize(width, height);
        let names = [0usize, 1, 2, 3].map(|at| ui.find(("page", at)).label().map(str::to_string));
        assert_eq!(names, ["群組", "外觀", "一般", "關於"].map(|name| Some(name.to_string())));
        assert!(!ui.has(("page", 4usize)));
        let whole = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
        let [groups, look, general, about] = [0usize, 1, 2, 3].map(|at| ui.bounds(("page", at)));
        let note = ui.bounds("right-away");
        assert_eq!(ui.text("right-away").as_deref(), Some("變更會立即生效"));
        for inside in [groups, look, general, about, note] {
            assert!(f32::from(inside.size.height) > 0. && holds(whole, inside), "{inside:?} 超出 {whole:?}");
        }
        assert!(groups.bottom() <= look.top() && look.bottom() <= general.top());
        assert!(about.bottom() <= note.top() && f32::from(note.top() - about.bottom()) <= 20., "{about:?} 不在 {note:?} 的正上方");
        assert!(f32::from(about.top() - general.bottom()) >= 100., "{about:?} 和 {general:?} 之間沒有空白");
    }
}

#[gpui_kit::test]
fn keys_move_between_general_and_about(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.click(("page", 2usize));
    assert_eq!((ui.nav_state(), ui.has("about-area")), ((vec![2], vec![2]), false));
    for (key, at) in [("down", 3), ("down", 3), ("up", 2), ("end", 3), ("home", 0), ("end", 3)] {
        ui.press(key);
        assert_eq!(ui.nav_state(), (vec![at], vec![at]), "{key}");
        let shown = ["detail", "options-area", "general-area", "about-area"].map(|id| ui.has(id));
        assert_eq!(shown, [0, 1, 2, 3].map(|page| page == at), "{key}");
    }
    assert_eq!(ui.find(("page", 3usize)).label(), Some("關於"));
}

#[gpui_kit::test]
fn assistive_technology_reads_about_as_the_last_of_four_pages(cx: &mut TestAppContext) {
    use taskbarpop_core::json::{self, Value};
    let mut ui = Ui::new(cx, Some(GROUPS));
    VisualTestContext::from_window(ui.window, &ui.bench.cx).simulate_accessibility_activation();
    ui.settle();
    let tree = ui.act(|window, _| window.debug_a11y_tree_json()).expect("沒有輔助工具讀的內容");
    let tree = json::parse(&tree).unwrap();
    let Some(Value::Object(nodes)) = tree.get("nodes") else { panic!("{tree:?}") };
    let number = |node: &Value, name: &str| match node.get(name) {
        Some(Value::Number(number)) => number.parse::<usize>().ok(),
        _ => None,
    };
    let found = |role: &str, label: &str| {
        let mut nodes = nodes.iter().filter_map(|(_, node)| node.get("aria"));
        nodes.find(|node| node.get("role").and_then(Value::as_str) == Some(role) && node.get("label").and_then(Value::as_str) == Some(label))
    };
    // 位置從 0 算起，AccessKit 交給 Windows 時才加一；共幾項則取自清單。
    for (at, name) in ["群組", "外觀", "一般", "關於"].into_iter().enumerate() {
        let item = found("ListBoxOption", name).unwrap_or_else(|| panic!("讀不到「{name}」"));
        assert_eq!(number(item, "position_in_set"), Some(at), "{name}");
    }
    assert_eq!(number(found("ListBox", "頁面").expect("讀不到清單"), "size_of_set"), Some(4));
}

#[gpui_kit::test]
fn general_and_about_each_have_their_own_rows(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    ui.go_to(Page::General);
    for id in ABOUT_CONTROLS {
        assert!(!ui.has(id), "一般頁還有 {id}");
    }
    let row = |name: &str| ElementId::from(gpui_kit::SharedString::from(format!("row-{name}")));
    let order = [
        "startup-section".into(),
        row("語言（Language）"),
        row("開機時自動啟動"),
        "open-group-section".into(),
        row("切換到已開的視窗"),
        row("滑鼠離開後自動收合"),
        row("顯示 App 名稱"),
        row("顯示執行中的小點"),
        row("顯示開新視窗的提示"),
        "files-section".into(),
        row("群組捷徑"),
        row("設定檔"),
        row("備份與搬移"),
    ];
    let bounds = order.map(|id| ui.bounds(id));
    for pair in bounds.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "{pair:?}");
    }
    let titles = ["startup-section", "open-group-section", "files-section"].map(|id| ui.find(id).label().unwrap_or_default().to_string());
    assert_eq!(titles, ["啟動與語言", "展開群組", "檔案與備份"]);

    ui.go_to(Page::About);
    assert_eq!(ui.text("version"), Some(format!("版本 {}", taskbarpop_core::version::CURRENT)));
    ui.goes_down_in_order(&["version", "auto-update", "open-log", "project-page"]);
    ui.goes_down_in_order(&["update", "auto-update", "report-problem", "license"]);
    let project = ui.bounds(row("專案與授權"));
    assert!(holds(project, ui.bounds("project-page")) && holds(project, ui.bounds("license")));
    for id in ["switch-windows", "auto-start", "open-shortcuts", "open-groups", "export-backup", "import-backup"] {
        assert!(!ui.has(id), "關於頁有 {id}");
    }
}

#[gpui_kit::test]
fn project_links_open_only_when_pressed(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::About);
    assert_eq!((ui.calls.opened.borrow().len(), ui.calls.sent.borrow().len(), ui.calls.fetched.borrow().len()), (0, 0, 0));
    ui.click_about("project-page");
    let project = Open::Page("GitHub 專案頁".into(), "https://github.com/evanz1215/TaskbarPop".into());
    assert_eq!(*ui.calls.opened.borrow(), [project.clone()]);
    ui.click_about("license");
    let license = Open::Page("授權條款".into(), "https://github.com/evanz1215/TaskbarPop/blob/main/LICENSE".into());
    assert_eq!(*ui.calls.opened.borrow(), [project, license]);
    // 打不開時說原因。
    *ui.calls.open_problem.borrow_mut() = Some("打不開".into());
    ui.click_about("project-page");
    assert_eq!(ui.notice().as_deref(), Some("打不開"));
}

#[gpui_kit::test]
fn about_page_without_updates_shows_only_the_version(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    std::fs::write(ui.bench.home.0.file("error.log"), "2026-01-02 03:04:05 壞了\n\n").unwrap();
    ui.go_to(Page::About);
    assert_eq!(ui.text("version"), Some(format!("版本 {}", taskbarpop_core::version::CURRENT)));
    for id in ["update", "update-status", "auto-update"] {
        assert!(!ui.has(id), "{id}");
    }
    ui.goes_down_in_order(&["version", "open-log", "project-page"]);
    for id in ["open-log", "report-problem", "project-page", "license"] {
        ui.click_about(id);
    }
    let page = |name: &str, address: &str| Open::Page(name.into(), address.into());
    let expected = [
        Open::ErrorLog,
        page("回報問題", diagnostics::REPORT_PAGE),
        page("GitHub 專案頁", diagnostics::PROJECT_PAGE),
        page("授權條款", diagnostics::LICENSE_PAGE),
    ];
    assert_eq!(*ui.calls.opened.borrow(), expected);
    ui.click_about("copy-diagnostics");
    assert_eq!(ui.notice().as_deref(), Some("已複製"));
}

#[gpui_kit::test]
fn diagnostics_follow_auto_start_changed_on_the_general_page(cx: &mut TestAppContext) {
    let key = TestKey::new();
    let mut ui = Ui::with(cx, Some(GROUPS), false, |_, calls| *calls.auto_start_key.borrow_mut() = Some(key.0.clone()));
    let copied = |ui: &mut Ui| {
        ui.go_to(Page::About);
        ui.click_about("copy-diagnostics");
        let text = ui.bench.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        text.lines().find(|line| line.starts_with("Auto start: ")).map(str::to_string)
    };
    assert_eq!(copied(&mut ui).as_deref(), Some("Auto start: off"));
    // 測試裡的開關不能按，所以直接改它會改的登錄值。
    registry::write_text(HKEY_CURRENT_USER, &format!(r"{}\Run", key.0), VALUE_NAME, "x").unwrap();
    ui.go_to(Page::General);
    assert_eq!(ui.find("auto-start").checked(), Some(true));
    assert_eq!(copied(&mut ui).as_deref(), Some("Auto start: on"));
    registry::delete(HKEY_CURRENT_USER, &format!(r"{}\Run", key.0), VALUE_NAME).unwrap();
    ui.go_to(Page::General);
    assert_eq!(ui.find("auto-start").checked(), Some(false));
    assert_eq!(copied(&mut ui).as_deref(), Some("Auto start: off"));
}

#[gpui_kit::test]
fn long_german_about_controls_are_reached_and_scrolled_into_view(cx: &mut TestAppContext) {
    let mut ui = german(cx, Page::About);
    for (width, height) in [(900., 640.), (720., 520.)] {
        ui.resize(width, height);
        let (whole, area) = (Bounds::new(point(px(0.), px(0.)), size(px(width), px(height))), ui.bounds("about-area"));
        assert!(f32::from(area.size.height) > 0. && holds(whole, area), "{area:?} 超出視窗");
        for id in ABOUT_CONTROLS {
            ui.wheel_in("about-area", id);
            let bounds = ui.bounds(id);
            assert!(f32::from(bounds.size.height) > 0. && holds(area, bounds), "{id} {bounds:?} 捲不進 {area:?}");
        }
        ui.act(|window, cx| window.blur(cx));
        // 左邊的分頁。
        ui.press("tab");
        let back = ABOUT_CONTROLS.into_iter().rev().skip(1).map(|id| ("shift-tab", id));
        for (key, id) in ABOUT_CONTROLS.into_iter().map(|id| ("tab", id)).chain(back) {
            ui.press(key);
            assert_eq!(ui.find(id).focused(), Some(true), "{key} 沒有到 {id}");
            let bounds = ui.bounds(id);
            assert!(holds(area, bounds), "{key} 到 {id}，但是 {bounds:?} 沒有捲進 {area:?}");
        }
    }
}

/* ---------- 九種語言的排版 ---------- */

/// 一個字的寬度是字級的幾倍：全形字是整個字，其他的取比 Segoe UI 的平均寬一點的值。
fn em(character: char) -> f32 {
    // 韓文、中日文與全形標點。
    if matches!(character, '\u{1100}'..='\u{11FF}' | '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FF60}') { 1. } else { 0.6 }
}

/// 測試內建的假字型把每個字都當成半形，量不出中日韓文的換行；這個分開算，也不受電腦上有哪些字型影響。
struct WideText;

impl PlatformTextSystem for WideText {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui_kit::Result<()> {
        NoopTextSystem.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        NoopTextSystem.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> gpui_kit::Result<FontId> {
        NoopTextSystem.font_id(descriptor)
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        NoopTextSystem.font_metrics(font)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> gpui_kit::Result<Bounds<f32>> {
        NoopTextSystem.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> gpui_kit::Result<Size<f32>> {
        let units = self.font_metrics(font).units_per_em as f32;
        Ok(size(char::from_u32(glyph.0).map_or(0., em) * units, 0.))
    }

    fn glyph_for_char(&self, _: FontId, character: char) -> Option<GlyphId> {
        Some(GlyphId(character as u32))
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> gpui_kit::Result<Bounds<DevicePixels>> {
        NoopTextSystem.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(&self, params: &RenderGlyphParams, bounds: Bounds<DevicePixels>) -> gpui_kit::Result<(Size<DevicePixels>, Vec<u8>)> {
        NoopTextSystem.rasterize_glyph(params, bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let mut line = NoopTextSystem.layout_line(text, font_size, runs);
        let mut at = px(0.);
        let glyphs: Vec<_> = text
            .char_indices()
            .map(|(index, character)| {
                let glyph = ShapedGlyph { id: GlyphId(character as u32), position: point(at, px(0.)), index, is_emoji: false };
                at += font_size * em(character);
                glyph
            })
            .collect();
        if let Some(run) = line.runs.first_mut() {
            run.glyphs = glyphs.into_iter().collect();
        }
        line.width = at;
        line
    }

    fn recommended_rendering_mode(&self, font: FontId, font_size: Pixels) -> TextRenderingMode {
        NoopTextSystem.recommended_rendering_mode(font, font_size)
    }
}

/// 最長的一個單字有多寬；中日文的字與字之間都可以換行。
fn longest_word(text: &str, font_size: f32) -> f32 {
    let words = text.split(|c: char| c.is_whitespace() || c == '-' || em(c) == 1.);
    words.map(|word| word.chars().map(em).sum::<f32>() * font_size).fold(0., f32::max)
}

fn overlap(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let slack = px(0.5);
    a.left() + slack < b.right() && b.left() + slack < a.right() && a.top() + slack < b.bottom() && b.top() + slack < a.bottom()
}

/// 用分得出全形字的字型開視窗，每一列都有、每顆按鈕都能按；做完後關掉。
fn with_wide_text(cx: &mut TestAppContext, test: impl FnOnce(&mut Ui)) {
    let mut cx = TestAppContext::build_with_text_system(cx.dispatcher.clone(), None, Arc::new(WideText));
    let mut ui = Ui::with(&mut cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    std::fs::write(ui.bench.home.0.file("error.log"), "2026-01-02 03:04:05 壞了\n\n").unwrap();
    test(&mut ui);
    drop(ui);
    cx.quit();
}

impl Ui {
    /// 把一列捲進畫面，再看文字與控制項都在列裡、沒有疊在一起，單字和按鈕上的字也放得下。
    /// texts 是每段文字的識別碼、內容與字級。
    fn row_fits(&mut self, area_id: &'static str, row_id: &ElementId, texts: &[(ElementId, String, f32)], controls: &[ElementId]) {
        self.wheel_in(area_id, row_id.clone());
        let what = format!("{:?} 的 {row_id:?}", Texts::current().0);
        let (area, row) = (self.bounds(area_id), self.bounds(row_id.clone()));
        assert!(f32::from(row.size.height) > 0. && holds(area, row), "{what} {row:?} 捲不進 {area:?}");
        let mut seen: Vec<(ElementId, Bounds<Pixels>)> = Vec::new();
        for (id, text, font_size) in texts {
            let bounds = self.act(|window, _| window.within(row_id.clone()).find(id.clone()).bounds());
            let word = longest_word(text, *font_size);
            assert!(f32::from(bounds.size.width) + 0.5 >= word, "{what}：{bounds:?} 放不下「{text}」最長的單字，要 {word}");
            seen.push((id.clone(), bounds));
        }
        for id in controls {
            let control = self.find(id.clone());
            let (bounds, label) = (control.bounds(), control.label().unwrap_or_default().to_string());
            if control.role() == Some(gpui_kit::Role::Button) {
                let width: f32 = label.chars().map(em).sum::<f32>() * 14.;
                assert!(f32::from(bounds.size.width) + 0.5 >= width, "{what}：{bounds:?} 放不下「{label}」，要 {width}");
            }
            seen.push((id.clone(), bounds));
        }
        for (at, (id, bounds)) in seen.iter().enumerate() {
            assert!(f32::from(bounds.size.height) > 0. && holds(row, *bounds), "{what}：{id:?} {bounds:?} 超出 {row:?}");
            for (other, beside) in &seen[at + 1..] {
                assert!(!overlap(*bounds, *beside), "{what}：{id:?} {bounds:?} 和 {other:?} {beside:?} 疊在一起");
            }
        }
    }

    /// 用 style::row 排的一列，右邊整塊控制項也不能疊到文字。
    fn setting_row_fits(&mut self, area_id: &'static str, title: String, hint: Option<String>, controls: &[ElementId]) {
        let row_id = ElementId::from(SharedString::from(format!("row-{title}")));
        let hint = hint.map(|hint| (ElementId::from(SharedString::from(format!("hint-{title}"))), hint, 12.));
        let texts: Vec<_> = [(ElementId::from("title"), title, 14.)].into_iter().chain(hint).collect();
        self.row_fits(area_id, &row_id, &texts, controls);
        let inside = |ui: &mut Self, id: ElementId| ui.act(|window, _| window.within(row_id.clone()).find(id).bounds());
        let whole = inside(self, "control".into());
        assert!(holds(self.bounds(row_id.clone()), whole), "{row_id:?} 的控制項 {whole:?} 超出");
        for (id, text, _) in &texts {
            let bounds = inside(self, id.clone());
            assert!(!overlap(bounds, whole), "{row_id:?} 的「{text}」{bounds:?} 和控制項 {whole:?} 疊在一起");
        }
        for id in controls {
            assert!(holds(whole, self.bounds(id.clone())), "{row_id:?} 的 {id:?} 超出 {whole:?}");
        }
    }

    fn version_row_fits(&mut self, state: &taskbarpop_update::state::State) {
        let texts = Texts::current();
        let look = crate::update_look::UpdateLook::of(state, true, texts);
        assert_eq!(self.text("update-status"), Some(look.status.clone()));
        assert_eq!(self.find("update").label(), Some(look.button.as_str()));
        let version = texts.version_label(taskbarpop_core::version::CURRENT);
        let shown = [("version".into(), version, 14.), ("update-status".into(), look.status, 12.)];
        let link = look.link.map(|_| ElementId::from("update-link"));
        let controls: Vec<_> = link.into_iter().chain([ElementId::from("update")]).collect();
        self.row_fits("about-area", &"version-row".into(), &shown, &controls);
    }
}

#[gpui_kit::test]
fn navigation_and_general_rows_fit_the_smallest_window_in_every_language(cx: &mut TestAppContext) {
    with_wide_text(cx, |ui| {
        ui.resize(720., 520.);
        ui.go_to(Page::General);
        let whole = Bounds::new(point(px(0.), px(0.)), size(px(720.), px(520.)));
        for language in Language::ALL {
            ui.use_language(language);
            let t = Texts(language);
            assert_eq!(Texts::current(), t);
            let note = ui.bounds("right-away");
            assert!(holds(whole, note) && f32::from(note.size.width) >= longest_word(&t.changes_apply_right_away(), 12.), "{language:?} {note:?}");
            let mut above = px(0.);
            for (at, name) in [t.groups_page(), t.appearance_page(), t.general_page(), t.about_page()].into_iter().enumerate() {
                let item = ui.bounds(("page", at));
                let text = ui.act(|window, _| window.within(("page", at)).find("name").bounds());
                let width = name.chars().map(em).sum::<f32>() * 14.;
                assert!(holds(whole, item) && item.top() >= above && item.bottom() <= note.top(), "{language:?}「{name}」{item:?}");
                // 一行高 21，換行就不只了。
                let one_line = f32::from(text.size.height) <= 21.5 && f32::from(text.size.width) + 0.5 >= width;
                assert!(one_line && holds(item, text), "{language:?}「{name}」{text:?} 放不進 {item:?}");
                above = item.bottom();
            }
            let area = ui.bounds("general-area");
            assert!(holds(whole, area), "{language:?} {area:?}");
            let titles = [("startup-section", t.startup_section()), ("open-group-section", t.open_group_section()), ("files-section", t.files_section())];
            for (id, title) in titles {
                ui.wheel_in("general-area", id);
                let bounds = ui.bounds(id);
                assert_eq!(ui.find(id).label(), Some(title.as_str()));
                assert!(f32::from(bounds.size.height) > 0. && holds(area, bounds), "{language:?}「{title}」{bounds:?} 捲不進 {area:?}");
            }
            let language_box = ui.act(|window, _| window.find_by_label(&t.language_label()).bounds());
            let rows: [(String, String, &[&'static str]); 10] = [
                (t.language_label(), t.language_hint(), &[]),
                (t.auto_start(), t.auto_start_hint(), &["auto-start"]),
                (t.switch_to_open_windows(), t.switch_to_open_windows_hint(), &["switch-windows"]),
                (t.collapse_on_leave(), t.collapse_on_leave_hint(), &["collapse-on-leave"]),
                (t.show_names(), t.show_names_hint(), &["show-names"]),
                (t.show_dots(), t.show_dots_hint(), &["show-dots"]),
                (t.show_hint(), t.show_hint_hint(), &["show-hint"]),
                (t.group_shortcuts(), t.group_shortcuts_hint(), &["open-shortcuts"]),
                (t.settings_file(), t.settings_file_hint(), &["open-groups"]),
                (t.backup(), t.backup_hint(), &["export-backup", "import-backup"]),
            ];
            assert_eq!(f32::from(language_box.size.width), 190., "{language:?}");
            for (title, hint, controls) in rows {
                let controls: Vec<_> = controls.iter().map(|id| ElementId::from(*id)).collect();
                ui.setting_row_fits("general-area", title, Some(hint), &controls);
            }
        }
    });
}

#[gpui_kit::test]
fn about_rows_fit_the_smallest_window_in_every_language(cx: &mut TestAppContext) {
    use taskbarpop_update::{manifest::Manifest, state::{State, Status}};
    with_wide_text(cx, |ui| {
        ui.resize(720., 520.);
        let path = ui.bench.files.update_state.clone().unwrap();
        for status in [Status::None, Status::UpToDate, Status::Ready, Status::DownloadFailed, Status::InstallFailed] {
            let manifest = Manifest { version: "12.34.56".into(), size: 2_000_000, sha256: "a".repeat(64), signature: "AAAA".into() };
            let state = State { status, last_checked: Some(0), manifest: Some(manifest), ..Default::default() };
            state.write(&path, true).unwrap();
            ui.go_to(Page::General);
            ui.go_to(Page::About);
            for language in Language::ALL {
                ui.use_language(language);
                let t = Texts(language);
                assert_eq!(Texts::current(), t);
                ui.version_row_fits(&state);
                // 其他列和更新的狀態無關，看一次就好。
                if status != Status::None {
                    continue;
                }
                ui.setting_row_fits("about-area", t.auto_update(), Some(t.auto_update_hint()), &["auto-update".into()]);
                let reports = ["open-log", "copy-diagnostics", "report-problem"].map(ElementId::from);
                ui.setting_row_fits("about-area", t.problem_reports(), Some(t.problem_reports_hint()), &reports);
                ui.setting_row_fits("about-area", t.project_and_license(), None, &["project-page", "license"].map(ElementId::from));
            }
        }
    });
}

#[gpui_kit::test]
fn chinese_about_page_needs_no_scrolling_in_the_usual_window(cx: &mut TestAppContext) {
    with_wide_text(cx, |ui| {
        ui.resize(900., 640.);
        ui.go_to(Page::About);
        let area = ui.bounds("about-area");
        let rows = ["version-row", "row-自動更新", "row-問題回報", "row-專案與授權"];
        for id in rows.into_iter().chain(ABOUT_CONTROLS) {
            let bounds = ui.bounds(SharedString::from(id));
            assert!(f32::from(bounds.size.height) > 0. && holds(area, bounds), "{id} {bounds:?} 不捲動就看不到，{area:?}");
        }
        // 往下捲也不會動，表示下面沒有別的東西。
        let before = ui.bounds("row-專案與授權");
        ui.act(|window, cx| window.scroll("about-area", ScrollDelta::Pixels(point(px(0.), px(-500.))), cx));
        ui.settle();
        assert_eq!(ui.bounds("row-專案與授權"), before);
    });
}

#[gpui_kit::test]
fn assistive_technology_reads_the_section_titles_as_headings(cx: &mut TestAppContext) {
    use taskbarpop_core::json::{self, Value};
    let mut ui = Ui::new(cx, Some(GROUPS));
    ui.go_to(Page::General);
    VisualTestContext::from_window(ui.window, &ui.bench.cx).simulate_accessibility_activation();
    ui.settle();
    let tree = ui.act(|window, _| window.debug_a11y_tree_json()).expect("沒有輔助工具讀的內容");
    let tree = json::parse(&tree).unwrap();
    let Some(Value::Object(nodes)) = tree.get("nodes") else { panic!("{tree:?}") };
    let headings = nodes.iter().filter_map(|(_, node)| node.get("aria")).filter(|node| node.get("role").and_then(Value::as_str) == Some("Heading"));
    let mut read: Vec<_> = headings
        .map(|node| {
            let level = match node.get("level") {
                Some(Value::Number(level)) => level.parse::<usize>().ok(),
                _ => None,
            };
            (level, node.get("label").and_then(Value::as_str).unwrap_or_default().to_string())
        })
        .collect();
    read.sort();
    let mut expected = [(1, "一般"), (2, "啟動與語言"), (2, "展開群組"), (2, "檔案與備份")].map(|(level, name)| (Some(level), name.to_string()));
    expected.sort();
    assert_eq!(read, expected);
}

#[gpui_kit::test]
fn update_button_waits_and_reports_no_answer(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, calls| {
        bench.files.update_state = Some(bench.home.0.file("update.json"));
        calls.answers.borrow_mut().push_back(Task::ready(false));
    });
    ui.go_to(Page::About);
    ui.click_about("update");
    assert_eq!(*ui.calls.sent.borrow(), [Request::CheckUpdate]);
    assert_eq!(ui.notice(), Some(Texts::current().background_not_responding()));
    let (sender, receiver) = futures::channel::oneshot::channel::<bool>();
    let waiting = ui.bench.cx.update(|cx| cx.background_spawn(async move { receiver.await.unwrap_or(false) }));
    ui.calls.answers.borrow_mut().push_back(waiting);
    ui.act(|window, cx| window.press("tab", cx));
    ui.click_about("update");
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
    ui.go_to(Page::About);
    assert_eq!(ui.find("auto-update").checked(), Some(true));
    ui.click_about("auto-update");
    assert_eq!(std::fs::read_to_string(&ui.bench.files.settings).unwrap(), "{ \"theme\": \"dark\", \"other\": 1, \"autoUpdate\": \"off\" }\n");
    ui.click_about("auto-update");
    assert_eq!(ui.settings(), Settings { theme: Theme::Dark, ..Default::default() });
}

#[gpui_kit::test]
fn update_state_is_followed_and_stays_while_the_file_cannot_be_read(cx: &mut TestAppContext) {
    use taskbarpop_update::{manifest::Manifest, state::{State, Status}};
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    ui.go_to(Page::About);
    let path = ui.bench.files.update_state.clone().unwrap();
    let write = |minor: i32| {
        let manifest = Manifest { version: format!("9.{minor}.0"), size: 2_000_000, sha256: "a".repeat(64), signature: "AAAA".into() };
        let state = State { status: Status::Available, last_checked: Some(0), manifest: Some(manifest), ..Default::default() };
        state.write(&path, true).unwrap();
    };
    let shown = |ui: &mut Ui| ui.find("update-status").value().unwrap_or_default().to_string();
    let wait = |ui: &mut Ui, minor: i32| {
        let started = std::time::Instant::now();
        while shown(ui) != Texts::current().update_available(&format!("9.{minor}.0")) {
            assert!(started.elapsed().as_secs() < 20, "{minor}：{}", shown(ui));
            std::thread::sleep(std::time::Duration::from_millis(5));
            ui.bench.advance(5);
        }
    };
    for minor in 1..=10 {
        write(minor);
    }
    wait(&mut ui, 10);
    let held = hold(&path);
    ui.bench.advance(300);
    assert_eq!(shown(&mut ui), Texts::current().update_available("9.10.0"));
    drop(held);
    write(20);
    wait(&mut ui, 20);
}

#[gpui_kit::test]
fn problem_reports_open_the_log_copy_diagnostics_and_open_the_issue_page(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let log = ui.bench.home.0.file("error.log");
    // 開視窗時可能已經寫過記錄，先拿掉才知道按鈕是照檔案在不在決定的。
    let _ = std::fs::remove_file(&log);
    *ui.calls.system.borrow_mut() = System {
        windows: "Windows 11 24H2 (build 26100.4061)".into(),
        screens: vec![Screen { width: 2560, height: 1440, scale: 150 }, Screen { width: 1920, height: 1080, scale: 100 }],
        error_log: LogSummary { entries: 2, last: Some("2026-01-02 03:04:05".into()) },
    };
    ui.go_to(Page::About);
    let texts = Texts::current();
    let labels = ui.labels();
    for text in ["打開記錄檔", "複製診斷資訊", "回報問題"] {
        assert!(labels.contains(&text.to_string()), "沒有「{text}」：{labels:?}");
    }
    // 列的標題不是控制項，從說明的識別碼看得出它是「問題回報」這一列。
    assert_eq!(texts.problem_reports(), "問題回報");
    let hint = gpui_kit::SharedString::from("hint-問題回報");
    assert_eq!(ui.find(hint).value().map(str::to_string), Some(texts.problem_reports_hint()));
    assert_eq!(ui.find("open-log").label(), Some("打開記錄檔"));
    assert_eq!(ui.find("copy-diagnostics").label(), Some("複製診斷資訊"));
    assert_eq!(ui.find("report-problem").label(), Some("回報問題"));

    // 沒有記錄檔時不能按，按了也不會打開任何東西。
    assert_eq!(ui.find("open-log").disabled(), Some(true));
    ui.click_about("open-log");
    assert_eq!(*ui.calls.opened.borrow(), []);
    std::fs::write(&log, "2026-01-02 03:04:05 讀不到 C:\\Users\\someone\n\n").unwrap();
    ui.go_to(Page::Look);
    ui.go_to(Page::About);
    assert_ne!(ui.find("open-log").disabled(), Some(true));
    ui.click_about("open-log");
    assert_eq!(*ui.calls.opened.borrow(), [Open::ErrorLog]);

    assert_eq!(ui.bench.cx.read_from_clipboard().and_then(|item| item.text()), None);
    assert_eq!(ui.notice(), None);
    ui.click_about("copy-diagnostics");
    assert_eq!(ui.calls.described.get(), 1);
    assert_eq!(ui.notice(), Some("已複製".to_string()));
    // 朗讀用的那一份（測試工具量不到它本身）不占版面：占了的話提示框會被它往右擠，不在正中間。
    let (bar, whole) = (ui.find("notice-bar").bounds(), ui.act(|window, _| window.viewport_size()));
    let off = f32::from(bar.center().x - whole.width / 2.).abs();
    assert!(off <= 1., "提示框偏離中間 {off}px：{bar:?}，視窗 {whole:?}");
    let expected = format!(
        "TaskbarPop {}\n\
         Windows: Windows 11 24H2 (build 26100.4061)\n\
         Language: zh-Hant (setting: system)\n\
         Screens: 2\n\
         \x20 1: 2560x1440, 150%\n\
         \x20 2: 1920x1080, 100%\n\
         Pinning: asks Windows\n\
         Groups: 3\n\
         \x20 1: 3 items\n\
         \x20 2: 1 item\n\
         \x20 3: 0 items\n\
         Layout: arc\n\
         Style: circle\n\
         Feel: soft\n\
         Theme: system\n\
         Close on leave: off\n\
         Names: on\n\
         Dots: on\n\
         Hint: on\n\
         Auto start: off\n\
         Auto update: not available\n\
         error.log: 2 entries, last 2026-01-02 03:04:05\n",
        taskbarpop_core::version::CURRENT
    );
    let copied = ui.bench.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, Some(expected));
    // 群組與項目的名稱、路徑都不在裡面。
    for private in ["開發", "通訊", "甲", "丁", "D:\\x"] {
        assert!(!copied.as_deref().unwrap().contains(private), "{private}");
    }

    // 提示框在下面中間，會蓋住捲到底的按鈕。
    ui.let_notice_go();
    ui.click_about("report-problem");
    assert_eq!(diagnostics::REPORT_PAGE, "https://github.com/evanz1215/TaskbarPop/issues/new");
    let page = Open::Page("回報問題".into(), "https://github.com/evanz1215/TaskbarPop/issues/new".into());
    assert_eq!(*ui.calls.opened.borrow(), [Open::ErrorLog, page]);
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
        has(&mut ui, texts.collapse_on_leave());
        has(&mut ui, texts.show_names());
        has(&mut ui, texts.show_dots());
        has(&mut ui, texts.show_hint());
        has(&mut ui, texts.export_backup());
        has(&mut ui, texts.import_backup());
        has(&mut ui, texts.startup_section());
        has(&mut ui, texts.open_group_section());
        has(&mut ui, texts.files_section());
        ui.go_to(Page::About);
        has(&mut ui, texts.about_page());
        has(&mut ui, texts.check_for_updates());
        has(&mut ui, texts.auto_update());
        has(&mut ui, texts.open_log_file());
        has(&mut ui, texts.copy_diagnostics());
        has(&mut ui, texts.report_problem());
        has(&mut ui, texts.project_page());
        has(&mut ui, texts.license());
        assert!(ui.has(gpui_kit::SharedString::from(format!("row-{}", texts.project_and_license()))), "{language:?}");
        ui.go_to(Page::Look);
        has(&mut ui, texts.layout_arc());
        has(&mut ui, texts.layout_grid());
        has(&mut ui, texts.style_circle());
        has(&mut ui, texts.play_again());
        ui.go_to(Page::Groups);
        has(&mut ui, texts.new_group());
        has(&mut ui, texts.display_name());
        has(&mut ui, texts.add_site());
        ui.open_box();
        has(&mut ui, texts.hotkey_for("開發"));
        has(&mut ui, texts.hotkey_enable());
        has(&mut ui, texts.finish());
        ui.click("hotkey-done");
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
    assert_eq!(order.len(), 25, "{order:?}");
    assert_eq!(order[..4], ["群組", "開發", "新增群組", "更換群組圖示"]);
    // 第五個是名稱欄。
    assert_eq!(order[5..10], ["刪除群組", "顯示在工作列", "快捷鍵", "調整「甲」的順序", "更換「甲」的圖示"]);
    assert_eq!(order[22..], ["加入 App", "瀏覽檔案…", "加入網站…"]);
    ui.go_to(Page::Look);
    assert_eq!(tab_order(&mut ui), ["外觀", "弧形", "圓形底", "絲滑微彈", "跟隨系統", "再播一次"]);
    ui.go_to(Page::General);
    let order = [
        "一般",
        "語言（Language）",
        "切換到已開的視窗",
        "滑鼠離開後自動收合",
        "顯示 App 名稱",
        "顯示執行中的小點",
        "顯示開新視窗的提示",
        "打開資料夾",
        "打開 groups.json",
        "匯出…",
        "匯入…",
    ];
    assert_eq!(tab_order(&mut ui), order);
    // 有記錄檔時「打開記錄檔」才能按。
    std::fs::write(ui.bench.home.0.file("error.log"), "2026-01-02 03:04:05 壞了\n\n").unwrap();
    ui.go_to(Page::About);
    let order = ["關於", "檢查更新", "自動更新", "打開記錄檔", "複製診斷資訊", "回報問題", "GitHub 專案頁", "授權條款"];
    assert_eq!(tab_order(&mut ui), order);
    drop(ui);
    let mut ui = welcome(cx, browsers());
    assert_eq!(tab_order(&mut ui), ["Google Chrome", "下一步", "瀏覽器"]);
}

#[gpui_kit::test]
fn tab_reaches_the_hotkey_button_and_stays_inside_its_box(cx: &mut TestAppContext) {
    // 有快捷鍵、自動啟動關著：彈窗裡有清除鈕與「前往設定」。
    let mut ui = Ui::new(cx, Some(HOTKEY_GROUPS));
    ui.act(|window, cx| window.blur(cx));
    let order = tab_order(&mut ui);
    assert_eq!(order[5..9], ["刪除群組", "顯示在工作列", "快捷鍵", "調整「甲」的順序"], "{order:?}");
    ui.open_box();
    // 焦點一開始在「啟用快捷鍵」，所以從下一個算起，最後繞回它。
    assert_eq!(tab_order(&mut ui), ["快捷鍵", "清除", "前往設定", "完成", "啟用快捷鍵"]);
    // 焦點經過欄位不會開始錄製。
    assert_eq!(ui.recordings().len(), 0);
    ui.press("escape");
    assert_eq!((ui.has("hotkey-box"), ui.find("hotkey-button").focused()), (false, Some(true)));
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

#[gpui_kit::test]
fn closing_before_the_shortcuts_are_done_is_logged_and_they_are_made_next_time(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some(GROUPS));
    let (files, pending) = (ui.bench.files.clone(), ui.bench.home.0.file("shortcuts.pending"));
    let held = taskbarpop_shell::rebuild_lock::Held::wait(&files.groups, Duration::from_secs(5)).unwrap();
    let (session, view) = (ui.see(|view, _| view.session.clone()), ui.view.clone());
    ui.act(|_, cx| session.update(cx, |session, cx| session.rename_group("改名", cx)));
    assert!(ui.act(|_, cx| view.update(cx, |view, cx| view.close(false, cx))));
    assert!(pending.exists());
    assert_eq!(ui.bench.error_log().matches("\n\n").count(), 1, "{}", ui.bench.error_log());
    // 真的程式這時已經結束；這裡的執行緒還在等，讓它等到逾時才放開。
    ui.bench.built(&session);
    drop(held);
    assert!(pending.exists() && names_in(&files.shortcuts).is_empty());

    let again = ui.bench.open();
    ui.bench.built(&again);
    assert!(names_in(&files.shortcuts).contains(&"改名.lnk".to_string()), "{:?}", names_in(&files.shortcuts));
    assert!(files.icons.join("dev.ico").exists() && !pending.exists());
}

/* ---------- 匯出與匯入 ---------- */

const IMPORTED: &str = r#"{"groups":[{"id":"dev","name":"匯入的","items":[{"name":"X","path":"D:\\x\\x.exe","admin":true},{"appId":"y"}]},{"id":"new","items":[]}]}"#;
const LIGHT: &str = r#","settings":{"theme":"light"}"#;

impl Ui {
    /// 在一般頁按「匯入…」並選這個內容的檔案。
    fn choose_import(&mut self, content: &[u8]) {
        let path = self.bench.home.0.file("我的備份.json");
        std::fs::write(&path, content).unwrap();
        self.calls.chosen.borrow_mut().push_back(vec![path]);
        self.go_to(Page::General);
        self.click_general("import-backup");
    }

    /// groups.json 與 settings.json 的內容。
    fn both_files(&self) -> (Vec<u8>, Vec<u8>) {
        (std::fs::read(&self.bench.files.groups).unwrap(), std::fs::read(&self.bench.files.settings).unwrap())
    }
}

fn ui_with_settings(cx: &mut TestAppContext) -> Ui {
    Ui::with(cx, Some(GROUPS), false, |bench, _| std::fs::write(&bench.files.settings, r#"{"theme":"dark"}"#).unwrap())
}

#[gpui_kit::test]
fn exported_file_can_be_imported_again(cx: &mut TestAppContext) {
    let profile = std::env::var("USERPROFILE").unwrap();
    let mine = format!(r"{profile}\a.exe").replace('\\', r"\\");
    let groups = format!(r#"{{"groups":[{{"id":"dev","icon":"a.png","items":[{{"name":"甲","path":"{mine}","note":1}}]}}]}}"#);
    let mut ui = Ui::with(cx, Some(&groups), false, |bench, _| {
        std::fs::write(&bench.files.settings, r#"{"theme":"dark","autoUpdate":"off"}"#).unwrap();
        std::fs::create_dir_all(bench.home.0.file("custom-icons")).unwrap();
        std::fs::write(bench.home.0.file("custom-icons").join("a.png"), red_png()).unwrap();
    });
    let path = ui.bench.home.0.file("匯出.json");
    ui.go_to(Page::General);
    // 取消時什麼都不做。
    ui.click_general("export-backup");
    assert_eq!(ui.notice(), None);
    ui.calls.save_to.borrow_mut().push_back(path.clone());
    ui.click_general("export-backup");
    assert_eq!(ui.notice().as_deref(), Some("已經匯出到「匯出.json」。"));
    assert_eq!(*ui.calls.save_names.borrow(), vec![backup_file::file_name(); 2]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(r#""path": "%USERPROFILE%\\a.exe""#) && !text.contains("autoUpdate"), "{text}");
    let backup = backup_file::parse(text.as_bytes()).unwrap();
    assert_eq!(backup.icons, [("a.png".to_string(), red_png())]);
    assert!(backup.settings.contains(&settings::Change::Theme(Theme::Dark)));

    let held = hold(&path);
    ui.calls.save_to.borrow_mut().push_back(path.clone());
    ui.let_notice_go();
    ui.click_general("export-backup");
    drop(held);
    assert_eq!(ui.notice(), Some(Texts::current().not_exported(&Texts::current().file_in_use())));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

#[gpui_kit::test]
fn import_is_confirmed_first_and_cancelling_changes_nothing(cx: &mut TestAppContext) {
    let mut ui = ui_with_settings(cx);
    let before = ui.both_files();
    for cancel in ["button", "escape"] {
        ui.choose_import(backup_text(IMPORTED, LIGHT).as_bytes());
        assert_eq!(ui.calls.asked.borrow().last(), Some(&Choose::Backup));
        assert_eq!(ui.text("import-title").as_deref(), Some("匯入「我的備份.json」"));
        assert_eq!(ui.text("import-replaces").as_deref(), Some("現在的 3 個群組和外觀等設定都會被取代。"));
        assert_eq!(ui.text("import-contains").as_deref(), Some("檔案裡有 2 個群組。"));
        assert_eq!([0usize, 1].map(|at| ui.text(("import-group", at)).unwrap()), ["匯入的", "new"]);
        assert_eq!([0usize, 1].map(|at| ui.text(("import-items", at)).unwrap()), ["2 個 App", "0 個 App"]);
        assert_eq!(ui.text("import-pin-note"), Some(Texts::current().import_pin_note()));
        assert_eq!((ui.find("import-keep-admin").checked(), ui.find("import-cancel").focused()), (Some(false), Some(true)));
        assert_eq!(tab_order(&mut ui), ["匯入", "保留 1 個項目的「永遠以系統管理員身分執行」", "取消"]);
        if cancel == "button" { ui.click("import-cancel") } else { ui.press("escape") }
        assert_eq!((ui.has("import-box"), ui.find("import-backup").focused()), (false, Some(true)), "{cancel}");
        assert!(ui.both_files() == before && ui.notice().is_none(), "{cancel}");
        assert!(!ui.bench.home.0.file("backups").exists());
    }
}

#[gpui_kit::test]
fn confirmed_import_is_applied_and_its_notice_stays_for_thirty_seconds(cx: &mut TestAppContext) {
    let mut ui = ui_with_settings(cx);
    let before = ui.both_files();
    ui.choose_import(backup_text(IMPORTED, LIGHT).as_bytes());
    ui.click("import-now");
    assert_eq!((ui.has("import-box"), ui.find("import-backup").focused()), (false, Some(true)));
    assert_eq!(ui.notice().as_deref(), Some("已經匯入。舊的設定在 backups 資料夾裡。"));
    let saved = ui.saved();
    assert_eq!(saved.iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["匯入的", "new"]);
    assert!(saved.iter().flat_map(|group| &group.items).all(|item| !item.admin));
    // 畫面用的設定也馬上跟著換。
    assert_eq!((ui.settings().theme, ui.see(|view, cx| view.look.read(cx).current().theme)), (Theme::Light, Theme::Light));
    assert!(backups_of(&ui.bench.home, "groups").contains(&GROUPS.to_string()));
    assert_eq!(backups_of(&ui.bench.home, "settings"), [r#"{"theme":"dark"}"#]);
    ui.bench.advance(29_000);
    ui.settle();
    assert!(ui.notice().is_some());
    ui.click("notice-button");
    assert_eq!(ui.notice(), None);
    assert_eq!(ui.saved().iter().map(|group| group.name.clone()).collect::<Vec<_>>(), ["開發", "通訊", "空的"]);
    assert_eq!((ui.settings().theme, before.1), (Theme::Dark, br#"{"theme":"dark"}"#.to_vec()));

    ui.choose_import(backup_text(IMPORTED, "").as_bytes());
    ui.click("import-now");
    ui.bench.advance(29_000);
    assert!(ui.notice().is_some());
    ui.bench.advance(1_100);
    assert_eq!(ui.notice(), None);
}

#[gpui_kit::test]
fn icons_put_back_by_an_import_are_shown_without_reopening(cx: &mut TestAppContext) {
    const WITH_ICONS: &str = r#"{"groups":[{"id":"dev","name":"開發","icon":"g.png","items":[
        {"name":"甲","path":"D:\\x\\a.exe","icon":"i.png"},{"name":"乙","path":"D:\\x\\b.exe"}]}]}"#;
    // 48×48 的正中央，順序是 BGRA。
    let is_red = |picture: &Option<Arc<RenderImage>>| {
        let at = (24 * 48 + 24) * 4;
        picture.as_ref().is_some_and(|picture| picture.as_bytes(0).unwrap()[at..at + 4] == [0, 0, 255, 255])
    };
    // 群組沒有存成時圖示已經寫入了，也要換上。
    for saved in [true, false] {
        let mut ui = Ui::new(cx, Some(WITH_ICONS));
        let group = GroupDocument::load(&ui.bench.files.groups).groups()[0].clone();
        let icons = ui.see(|view, _| view.icons.clone());
        let pictures = |cx: &mut App| icons.update(cx, |icons, cx| icons.pictures(&group, cx));
        ui.bench.until("原本的圖示", |cx| pictures(cx)[1..].iter().all(Option::is_some));
        let before = ui.bench.cx.update(pictures);
        assert_eq!([before[0].is_none(), is_red(&before[1])], [true, false]);

        let text = if saved { WITH_ICONS.to_string() } else { WITH_ICONS.replace("開發", "別的") };
        let groups = backup_file::parse(backup_text(&text, "").as_bytes()).unwrap().groups;
        let files = ["g.png", "i.png"].map(|name| (name.to_string(), red_png()));
        ui.choose_import(&backup_file::build(groups, &Settings::default(), &files, ""));
        let held = (!saved).then(|| hold(&ui.bench.files.groups));
        ui.click("import-now");
        drop(held);
        let texts = Texts::current();
        assert_eq!(ui.notice(), Some(if saved { texts.imported() } else { texts.not_imported(&texts.file_in_use()) }));
        assert_eq!(names_in(&ui.bench.home.0.file("custom-icons")), ["g.png", "i.png"]);
        ui.bench.until("匯入的圖示", |cx| pictures(cx)[..2].iter().all(is_red));
        let after = ui.bench.cx.update(pictures);
        assert!(Arc::ptr_eq(before[2].as_ref().unwrap(), after[2].as_ref().unwrap()), "沒有自訂圖示的不重新載入");
    }
}

#[gpui_kit::test]
fn preview_shows_the_icons_put_back_by_an_import(cx: &mut TestAppContext) {
    const RED: u32 = 0xFFFF0000;
    const WITH_ICONS: &str = r#"{"groups":[{"id":"dev","name":"開發","icon":"g.png","items":[{"name":"甲","path":"D:\\x\\a.exe","icon":"i.png"}]}]}"#;
    let mut ui = Ui::new(cx, Some(WITH_ICONS));
    let (look_page, preview) = ui.see(|view, cx| (view.look_page.clone(), view.look_page.read(cx).preview.clone()));
    let is_usual = |cx: &mut App| {
        let (own, icons) = preview.read(cx).centers();
        own.is_none() && icons.len() == 1 && icons[0] != RED
    };
    ui.go_to(Page::Look);
    ui.bench.until("原本的預覽", is_usual);

    let groups = backup_file::parse(backup_text(WITH_ICONS, "").as_bytes()).unwrap().groups;
    let files = ["g.png", "i.png"].map(|name| (name.to_string(), red_png()));
    ui.choose_import(&backup_file::build(groups, &Settings::default(), &files, ""));
    ui.click("import-now");
    assert_eq!(ui.notice(), Some(Texts::current().imported()));
    ui.go_to(Page::Look);
    ui.bench.until("匯入的圖示", |cx| preview.read(cx).centers() == (Some(RED), vec![RED]));

    // 這一頁正開著時，不用離開再回來。
    std::fs::remove_dir_all(ui.bench.home.0.file("custom-icons")).unwrap();
    ui.act(|_, cx| look_page.update(cx, |page, cx| page.forget_custom(cx)));
    ui.bench.until("馬上重新載入", is_usual);
}

#[gpui_kit::test]
fn administrator_is_kept_only_when_ticked_and_asked_only_when_needed(cx: &mut TestAppContext) {
    let mut ui = ui_with_settings(cx);
    ui.choose_import(backup_text(IMPORTED, "").as_bytes());
    ui.click("import-keep-admin");
    assert_eq!(ui.find("import-keep-admin").checked(), Some(true));
    ui.click("import-now");
    assert_eq!(ui.saved()[0].items.iter().map(|item| item.admin).collect::<Vec<_>>(), [true, false]);
    ui.click("notice-button");
    ui.choose_import(backup_text(&IMPORTED.replace("true", "false"), "").as_bytes());
    assert_eq!((ui.has("import-box"), ui.has("import-keep-admin")), (true, false));
}

#[gpui_kit::test]
fn files_that_cannot_be_imported_change_nothing_and_say_why(cx: &mut TestAppContext) {
    let mut ui = ui_with_settings(cx);
    let before = ui.both_files();
    let good = backup_text(IMPORTED, LIGHT);
    let groups = |groups: &str| backup_text(groups, LIGHT);
    let texts = Texts::current();
    let wrong = |reason: String| texts.backup_groups_wrong(&reason);
    let check = |ui: &mut Ui, reason: String| {
        assert_eq!(ui.notice(), Some(texts.not_imported(&reason)));
        assert!(!ui.has("import-box") && ui.both_files() == before, "{reason}");
        ui.let_notice_go();
    };
    for (content, reason) in [
        ("不是 JSON".to_string(), texts.not_a_backup()),
        (GROUPS.into(), texts.not_a_backup()),
        (good.replace("taskbarpop-backup", "other"), texts.not_a_backup()),
        (good.replace(r#""version":1"#, r#""version":2"#), texts.newer_backup()),
        (groups(r#"{"groups":[{"id":"a","items":[]},{"id":"a","items":[]}]}"#), wrong(texts.duplicate_group_id("a"))),
        (groups(r#"{"groups":[],"x":1,"X":2}"#), wrong(texts.duplicate_property("X"))),
        (groups(r#"{"groups":[],"x":"\ud800"}"#), wrong(texts.incomplete_escape())),
        (groups("{}"), wrong(texts.no_groups_list())),
    ] {
        ui.choose_import(content.as_bytes());
        check(&mut ui, reason);
    }

    // 只有大小，沒有真的寫滿。
    let large = ui.bench.home.0.file("large.json");
    std::fs::File::create(&large).unwrap().set_len(backup_file::MAX_BYTES as u64 + 1).unwrap();
    ui.calls.chosen.borrow_mut().push_back(vec![large]);
    ui.click_general("import-backup");
    check(&mut ui, "檔案超過 64 MB。".into());

    let busy = ui.bench.home.0.file("busy.json");
    let held = hold(&busy);
    ui.calls.chosen.borrow_mut().push_back(vec![busy]);
    ui.click_general("import-backup");
    check(&mut ui, texts.file_in_use());
    drop(held);
}

#[gpui_kit::test]
fn backup_row_comes_after_everything_else(cx: &mut TestAppContext) {
    let mut ui = Ui::with(cx, Some(GROUPS), false, |bench, _| bench.files.update_state = Some(bench.home.0.file("update.json")));
    ui.go_to(Page::General);
    let row = gpui_kit::SharedString::from("row-備份與搬移");
    let (export, import, groups) = (ui.bounds("export-backup"), ui.bounds("import-backup"), ui.bounds("open-groups"));
    assert!(holds(ui.bounds(row.clone()), export) && holds(ui.bounds(row), import));
    ui.goes_down_in_order(&["show-hint", "open-shortcuts", "open-groups", "export-backup"]);
    assert!(export.top() > groups.bottom() && import.left() > export.right());
    assert_eq!([ui.find("export-backup"), ui.find("import-backup")].map(|button| button.label().unwrap().to_string()), ["匯出…", "匯入…"]);
}

#[gpui_kit::test]
fn nothing_can_be_exported_or_imported_while_the_file_has_errors(cx: &mut TestAppContext) {
    let mut ui = Ui::new(cx, Some("{"));
    ui.go_to(Page::General);
    for id in ["export-backup", "import-backup"] {
        assert_eq!(ui.find(id).disabled(), Some(true), "{id}");
        ui.click_general(id);
    }
    assert_eq!((ui.calls.asked.borrow().len(), ui.calls.save_names.borrow().len()), (0, 0));
    std::fs::write(&ui.bench.files.groups, GROUPS).unwrap();
    ui.come_back();
    assert_ne!(ui.find("import-backup").disabled(), Some(true));
}

#[gpui_kit::test]
fn long_import_box_fits_in_the_window(cx: &mut TestAppContext) {
    let mut ui = ui_with_settings(cx);
    ui.use_language(Language::De);
    let groups: Vec<_> = (0..30).map(|at| format!(r#"{{"id":"g{at}","name":"{}","items":[{{"appId":"a","admin":true}}]}}"#, "很長的名稱".repeat(8))).collect();
    ui.choose_import(backup_text(&format!(r#"{{"groups":[{}]}}"#, groups.join(",")), "").as_bytes());
    let (whole, panel) = (Bounds::new(point(px(0.), px(0.)), ui.act(|window, _| window.viewport_size())), ui.bounds("import-box"));
    // 最小的視窗高 520，彈窗上下各留 12。
    assert!(holds(whole, panel) && f32::from(panel.size.height) <= 496., "{panel:?}");
    for id in ["import-title", "import-keep-admin", "import-cancel", "import-now"] {
        let inside = ui.bounds(id);
        assert!(f32::from(inside.size.height) > 0. && holds(panel, inside), "{id} {inside:?} 超出 {panel:?}");
    }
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
