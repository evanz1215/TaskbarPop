//! 第一次打開時的三個步驟：選 App、放到工作列、開機自動啟動。蓋在設定視窗上。

use std::rc::Rc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, FocusTrapElement};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::safe_file;
use taskbarpop_core::suggestions::{self, Suggestion};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::{self, AutoStart};
use taskbarpop_shell::error_log;

use crate::general_page::switch;
use crate::icons::{Icons, app_picture, group_tile};
use crate::outside::{Open, Outside};
use crate::picker::overlay;
use crate::session::{Created, Event, Notice, Session};
use crate::style::{self, Colors};

const STEPS: i32 = 3;

/// 三步都做完，或是改成直接到群組頁；裡面是結束之後才要顯示的提示。
pub struct Finished(pub Option<Notice>);

/// 第 1 步的一個類別。有勾選任何一個 App 就是有勾選，所以不會有空的群組。
struct Category {
    group: Group,
    checked: Vec<bool>,
    focus: FocusHandle,
    apps_focus: Vec<FocusHandle>,
    /// 按 Tab 會停在哪個 App。
    current: usize,
}

impl Category {
    fn is_checked(&self) -> bool {
        self.checked.contains(&true)
    }

    /// 只有勾選的 App。
    fn chosen(&self) -> Group {
        let items = self.group.items.iter().zip(&self.checked).filter(|(_, checked)| **checked).map(|(item, _)| item.clone());
        Group { items: items.collect(), ..self.group.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinStage {
    Checking,
    NotPinned,
    Waiting,
    Pinned,
}

impl PinStage {
    fn text(self) -> String {
        let texts = Texts::current();
        match self {
            Self::Checking => texts.checking_taskbar(),
            Self::NotPinned => String::new(),
            Self::Waiting => texts.waiting_for_windows(),
            Self::Pinned => texts.on_taskbar(),
        }
    }
}

/// 第 2 步的一個群組。
pub struct Entry {
    pub group: Group,
    pub stage: PinStage,
    focus: FocusHandle,
}

pub struct Welcome {
    session: Entity<Session>,
    icons: Entity<Icons>,
    outside: Outside,
    auto_start: AutoStart,
    is_foreground: Rc<dyn Fn(&App) -> bool>,
    pub step: i32,
    /// 已安裝的 App；還在讀時是 None。
    installed: Option<Vec<Item>>,
    categories: Vec<Category>,
    /// 類別的名稱是用哪個語言寫的。
    named_in: Texts,
    pub entries: Vec<Entry>,
    /// 有一組在等 Windows 確認，同時只能有一個請求。
    waiting: bool,
    auto_start_on: bool,
    pub problem: String,
    problem_offers_folder: bool,
    /// 輔助工具要唸的步驟與標題，以及狀態。
    announced: String,
    heading: FocusHandle,
    next: FocusHandle,
    trap: FocusHandle,
    /// 焦點還沒放到這一步開始的位置；視窗不在前景時先留著，回到前景才放。
    focus_due: bool,
}

impl EventEmitter<Finished> for Welcome {}

impl Welcome {
    pub fn new(
        session: Entity<Session>, icons: Entity<Icons>, outside: Outside, auto_start: AutoStart, is_foreground: Rc<dyn Fn(&App) -> bool>,
        window: &mut Window, cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&session, |page, _, event, cx| {
            if let Event::PinnedLate(id) = event
                && let Some(entry) = page.entries.iter_mut().find(|entry| entry.group.id == *id)
            {
                entry.stage = PinStage::Pinned;
                page.announce(PinStage::Pinned.text(), cx);
            }
        })
        .detach();
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        let listed = (outside.list_apps)(cx);
        cx.spawn_in(window, async move |this, cx| {
            let apps = listed.await;
            let _ = this.update_in(cx, |page, window, cx| page.show(apps, window, cx));
        })
        .detach();
        let mut page = Self {
            session,
            icons,
            outside,
            auto_start,
            is_foreground,
            step: 1,
            installed: None,
            categories: Vec::new(),
            named_in: Texts::current(),
            entries: Vec::new(),
            waiting: false,
            // 用別的資料夾執行時不能改，開關就不能顯示成打開。
            auto_start_on: auto_start::can_change(),
            problem: String::new(),
            problem_offers_folder: false,
            announced: String::new(),
            heading: cx.focus_handle(),
            next: cx.focus_handle(),
            trap: cx.focus_handle(),
            focus_due: false,
        };
        page.go_to(1, window, cx);
        page
    }

    fn show(&mut self, installed: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        let new = |Suggestion { group, chosen }| Category {
            checked: vec![chosen; group.items.len()],
            focus: cx.focus_handle().tab_stop(true),
            apps_focus: group.items.iter().map(|_| cx.focus_handle()).collect(),
            current: 0,
            group,
        };
        self.categories = suggestions::suggest(&installed, Texts::current()).into_iter().map(new).collect();
        self.installed = Some(installed);
        // 焦點還在標題，表示使用者沒有自己移走。
        self.focus_due |= self.heading.is_focused(window);
        self.focus_if_due(window, cx);
        cx.notify();
    }

    /// 在目前的步驟說明哪裡沒有成功，按下一個按鈕時才消失。
    pub fn show_problem(&mut self, text: String, offers_folder: bool, cx: &mut Context<Self>) {
        (self.problem, self.problem_offers_folder) = (text, offers_folder);
        cx.notify();
    }

    fn announce(&mut self, text: String, cx: &mut Context<Self>) {
        self.announced = text;
        cx.notify();
    }

    /// 視窗到前景時呼叫：焦點放到這一步開始的位置，已經在操作時留在原處。
    pub fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_due && self.trap.contains_focused(window, cx) {
            return;
        }
        self.focus_due = false;
        // 清單還沒讀好時按鈕不能按，先放在標題。
        let target = match self.categories.first() {
            _ if self.installed.is_none() => &self.heading,
            Some(first) if self.step == 1 => &first.focus,
            _ => &self.next,
        };
        target.focus(window, cx);
        // 焦點不在標題，所以另外請輔助工具讀第幾步與標題。
        let texts = Texts::current();
        self.announce(format!("{} {}", texts.step_of(self.step, STEPS), self.title(texts)), cx);
    }

    /// 視窗拿到焦點時呼叫；這一步已經放過焦點就不動。
    pub fn focus_if_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_due && (self.is_foreground)(cx) {
            self.take_focus(window, cx);
        }
    }

    fn go_to(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        (self.step, self.focus_due) = (step, true);
        self.show_problem(String::new(), false, cx);
        self.focus_if_due(window, cx);
    }

    fn title(&self, texts: Texts) -> String {
        match self.step {
            1 => texts.choose_apps_title(),
            2 => texts.put_on_taskbar_title(),
            _ => texts.auto_start(),
        }
    }

    fn hint(&self, texts: Texts, cx: &App) -> Option<String> {
        let session = self.session.read(cx);
        match self.step {
            // 說明在講下面的類別，沒有類別時就不顯示。
            1 => (!self.categories.is_empty()).then(|| texts.choose_apps_hint()),
            2 if !session.can_put_on_taskbar() => Some(texts.pin_from_folder_hint()),
            2 if session.pins_directly() => Some(texts.put_on_taskbar_directly_hint()),
            2 => Some(texts.put_on_taskbar_hint()),
            _ => Some(texts.auto_start_hint()),
        }
    }

    fn on_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step {
            1 => self.create_groups(window, cx),
            2 => self.go_to(3, window, cx),
            _ => self.save_auto_start(cx),
        }
    }

    fn create_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Vec<_> = self.categories.iter().filter(|c| c.is_checked()).map(Category::chosen).collect();
        let created = self.session.update(cx, |session, cx| session.create(&chosen, cx));
        if let Created::Failed(reason) = created {
            self.show_problem(Texts::current().not_saved(&reason), false, cx);
            return;
        }
        (self.outside.start_background)();
        // 剛好在別處建立了檔案時，裡面的群組不是這裡選的。
        if created != Created::Saved || chosen.is_empty() {
            cx.emit(Finished(None));
            return;
        }
        if self.session.read(cx).can_put_on_taskbar() {
            self.entries = chosen.into_iter().map(|group| Entry { group, stage: PinStage::Checking, focus: cx.focus_handle() }).collect();
            for at in 0..self.entries.len() {
                self.check_taskbar(at, cx);
            }
        }
        self.go_to(2, window, cx);
    }

    fn check_taskbar(&self, at: usize, cx: &mut Context<Self>) {
        let id = self.entries[at].group.id.clone();
        let search = self.session.update(cx, |session, cx| session.is_pinned(&id, cx));
        cx.spawn(async move |this, cx| {
            let pinned = search.await;
            let _ = this.update(cx, |page, cx| {
                page.entries[at].stage = if pinned { PinStage::Pinned } else { PinStage::NotPinned };
                cx.notify();
            });
        })
        .detach();
    }

    fn put(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.entries[at].stage != PinStage::NotPinned {
            return;
        }
        // 按鈕接著會停用，焦點就不在這裡了。
        let had_focus = self.entries[at].focus.is_focused(window);
        self.show_problem(String::new(), false, cx);
        (self.waiting, self.entries[at].stage) = (true, PinStage::Waiting);
        self.announce(PinStage::Waiting.text(), cx);
        let group = self.entries[at].group.clone();
        let request = self.session.update(cx, |session, cx| session.request_pin_for(&group, |texts| texts.not_answered_yet(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let pinned = request.await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.waiting = false;
                // 之前沒有等到的請求可能剛好在這時成功了。
                let done = pinned || page.entries[at].stage == PinStage::Pinned;
                page.entries[at].stage = if done { PinStage::Pinned } else { PinStage::NotPinned };
                page.announce(page.entries[at].stage.text(), cx);
                let moved = window.focused(cx).is_some_and(|focused| focused != page.entries[at].focus && focused != page.trap);
                if had_focus && page.step == 2 && !moved {
                    if done { &page.heading } else { &page.entries[at].focus }.focus(window, cx);
                }
            });
        })
        .detach();
    }

    /// keeps_problem：說明裡寫了打開之後要做的事，所以要留著。
    fn open_folder(&mut self, keeps_problem: bool, cx: &mut Context<Self>) {
        if !keeps_problem {
            self.show_problem(String::new(), false, cx);
        }
        let opened = (self.outside.open)(Open::ShortcutsFolder, cx);
        cx.spawn(async move |this, cx| {
            if let Some(problem) = opened.await {
                let _ = this.update(cx, |page, cx| page.show_problem(problem, false, cx));
            }
        })
        .detach();
    }

    fn save_auto_start(&mut self, cx: &mut Context<Self>) {
        let mut problem = None;
        if auto_start::can_change() {
            let saved = if self.auto_start_on { self.auto_start.turn_on() } else { self.auto_start.turn_off() };
            // 在一般頁可以再改，所以不用留在這裡。
            if let Err(error) = saved {
                problem = Some(Notice::new(Texts::current().not_saved(&safe_file::reason(&error))));
                error_log::write(error);
            }
        }
        cx.emit(Finished(problem));
    }

    /// 換語言時只換名稱，勾選不變；同樣的 App 會得到同樣的類別與順序。
    fn rename(&mut self) {
        if std::mem::replace(&mut self.named_in, Texts::current()) == Texts::current() {
            return;
        }
        let named = suggestions::suggest(self.installed.as_deref().unwrap_or_default(), Texts::current());
        for (category, suggestion) in self.categories.iter_mut().zip(named) {
            category.group.name = suggestion.group.name;
        }
    }

    /* ---------- 畫面 ---------- */

    fn on_app_key(&mut self, category: usize, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let apps = &self.categories[category].apps_focus;
        let to = match event.keystroke.key.as_str() {
            "left" => at.checked_sub(1),
            "right" => Some(at + 1),
            "up" => at.checked_sub(2),
            "down" => Some(at + 2),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to.filter(|to| *to < apps.len()) {
            apps[to].focus(window, cx);
            self.categories[category].current = to;
            cx.notify();
        }
    }

    fn category(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let category = &self.categories[index];
        let name = category.group.name.clone();
        let whole = style::check_box(("category", index), name.clone(), category.is_checked(), &category.focus, cx);
        let toggle = cx.listener(move |page: &mut Self, _: &(), _, cx| {
            let category = &mut page.categories[index];
            let on = !category.is_checked();
            category.checked.fill(on);
            cx.notify();
        });
        let whole = style::on_press(whole, toggle)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()));
        let apps: Vec<_> = (0..category.group.items.len())
            .map(|at| {
                let item = &category.group.items[at];
                let picture = app_picture(&self.icons, item, cx);
                let name = div().flex_1().min_w_0().truncate().child(item.name.clone());
                let full_name = item.name.clone();
                let toggle = cx.listener(move |page: &mut Self, _: &(), _, cx| {
                    let category = &mut page.categories[index];
                    category.checked[at] = !category.checked[at];
                    category.current = at;
                    cx.notify();
                });
                let focus = &category.apps_focus[at].clone().tab_stop(at == category.current);
                let checkbox = style::check_box(("app", index * 100 + at), item.name.clone(), category.checked[at], focus, cx);
                style::on_press(checkbox, toggle)
                    // App 很多，所以按 Tab 只停一次，裡面用方向鍵移動。
                    .tooltip(move |window, cx| Tooltip::new(full_name.clone()).build(window, cx))
                    .w(relative(0.5))
                    .h(px(38.))
                    .on_key_down(cx.listener(move |page, event, window, cx| page.on_app_key(index, at, event, window, cx)))
                    .child(picture)
                    .child(name)
            })
            .collect();
        let list = div().id(("apps", index)).role(Role::Group).aria_label(name).ml(px(28.)).flex().flex_wrap().children(apps);
        style::card(cx).rounded(px(6.)).mb(px(8.)).px(px(12.)).py(px(6.)).child(div().flex().py(px(4.)).child(whole)).child(list)
    }

    fn choose_step(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.categories.is_empty() {
            let texts = Texts::current();
            let text = if self.installed.is_none() { texts.looking_for_apps() } else { texts.nothing_to_suggest() };
            let text = div().text_center().text_color(cx.theme().muted_foreground).child(style::readable("no-apps", text));
            return div().size_full().flex().items_center().justify_center().p(px(20.)).child(text).into_any_element();
        }
        let list: Vec<_> = (0..self.categories.len()).map(|at| self.category(at, cx)).collect();
        div().id("categories").size_full().px(px(20.)).children(list).overflow_y_scrollbar().into_any_element()
    }

    fn entry(&self, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (entry, texts) = (&self.entries[at], Texts::current());
        let status = entry.stage.text();
        let button = (entry.stage != PinStage::Pinned).then(|| {
            // 每一組的按鈕文字相同，輔助工具用名稱分辨是哪一組。
            Button::new(("put", at))
                .outline()
                .track_focus(&entry.focus)
                .label(texts.put_on_taskbar())
                .accessibility_label(format!("{}, {}", texts.put_on_taskbar(), entry.group.name))
                .disabled(self.waiting || entry.stage != PinStage::NotPinned)
                .on_click(cx.listener(move |page, _, window, cx| page.put(at, window, cx)))
        });
        style::card(cx)
            .rounded(px(6.))
            .mb(px(6.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(group_tile(&self.icons, &entry.group, cx))
            .child(div().flex_1().min_w_0().min_h(px(34.)).flex().items_center().font_weight(FontWeight::SEMIBOLD).child(style::readable(("name", at), entry.group.name.clone())))
            .child(style::small_readable(("status", at), status, cx))
            .children(button)
    }

    fn taskbar_step(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.session.read(cx).can_put_on_taskbar() {
            let button = Button::new("open-folder")
                .outline()
                .label(Texts::current().open_folder())
                .on_click(cx.listener(|page, _, _, cx| page.open_folder(false, cx)));
            return div().flex().px(px(20.)).py(px(4.)).child(button).into_any_element();
        }
        let list: Vec<_> = (0..self.entries.len()).map(|at| self.entry(at, cx)).collect();
        div().id("entries").size_full().px(px(20.)).children(list).overflow_y_scrollbar().into_any_element()
    }

    fn auto_start_step(&self, cx: &mut Context<Self>) -> AnyElement {
        let name = Texts::current().auto_start();
        let (toggle, side) = switch("welcome-auto-start", name.clone(), self.auto_start_on, cx);
        let toggle = toggle.disabled(!auto_start::can_change()).on_change(cx.listener(|page, on, _, cx| {
            page.auto_start_on = *on;
            cx.notify();
        }));
        let card = style::card(cx).rounded(px(6.)).mx(px(20.)).px(px(16.)).py(px(14.)).flex().items_center().gap(px(14.));
        card.child(div().flex_1().min_w_0().child(name)).child(side.child(toggle)).into_any_element()
    }
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rename();
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let title = self.title(texts);
        let heading = div()
            .id("welcome-title")
            .test_support()
            .role(Role::Heading)
            .aria_level(1)
            .aria_label(title.clone())
            .track_focus(&self.heading)
            .mt(px(2.))
            .text_size(px(20.))
            .line_height(px(28.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title);
        let live = LiveRegion::new("welcome-live", self.announced.clone()).absolute().size(px(1.)).overflow_hidden().opacity(0.);
        let top = div()
            .relative()
            .px(px(20.))
            .pt(px(16.))
            .pb(px(12.))
            .child(style::small_readable("step", texts.step_of(self.step, STEPS), cx))
            .child(heading)
            .children(self.hint(texts, cx).map(|hint| style::readable("welcome-hint", hint).mt(px(6.))))
            .child(live);
        let step = match self.step {
            1 => self.choose_step(cx),
            2 => self.taskbar_step(cx),
            _ => self.auto_start_step(cx),
        };
        let next = match self.step {
            1 if self.installed.is_none() || self.categories.iter().any(Category::is_checked) => texts.next(),
            1 => texts.make_own_groups(),
            2 => texts.next(),
            _ => texts.finish(),
        };
        let folder = self.problem_offers_folder.then(|| {
            Button::new("problem-folder")
                .outline()
                .label(texts.open_folder())
                .on_click(cx.listener(|page, _, _, cx| page.open_folder(true, cx)))
        });
        let footer = div()
            .border_t_1()
            .border_color(colors.divider)
            .mt(px(8.))
            .px(px(20.))
            .py(px(12.))
            .flex()
            .items_end()
            .gap(px(12.))
            .child(div().flex_1().min_w_0().child(LiveRegion::new("problem", self.problem.clone()).assertive()))
            .children(folder)
            .child(
                Button::new("next")
                    .primary()
                    .track_focus(&self.next)
                    .label(next)
                    .disabled(self.installed.is_none())
                    .on_click(cx.listener(|page, _, window, cx| page.on_next(window, cx))),
            );
        let panel = style::floating(cx)
            .id("welcome")
            .role(Role::Dialog)
            .aria_label(texts.settings_title())
            .w_full()
            .max_w(px(680.))
            .h_full()
            .max_h(px(560.))
            .flex()
            .flex_col()
            // 換步驟後焦點就在主要按鈕，所以按著不放時自動重複的按鍵不能算，放開再按才算。
            .capture_key_down(|event: &KeyDownEvent, _, cx| {
                if event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                }
            })
            .child(top)
            .child(div().flex_1().min_h_0().child(step))
            .child(footer);
        overlay(cx).p(px(12.)).child(panel).focus_trap("welcome-trap", &self.trap)
    }
}
