//! 群組頁：左邊選群組，右邊改名稱與 App。資料與存檔都在 Session。

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::{Group, Item, Target};
use taskbarpop_core::document::{HotkeyResult, MAX_GROUP_NAME_LENGTH};
use taskbarpop_core::hotkey::Hotkey;
use taskbarpop_core::layout::MAX_ITEMS;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::AutoStart;
use taskbarpop_shell::error_log;
use taskbarpop_shell::taskbar::PinState;

use crate::hotkey_recorder::{Modifiers as HeldModifiers, Refusal, Report};
use crate::icons::{Icons, app_picture, group_tile};
use crate::key_hook::Stop;
use crate::name_box::{NameBox, NameEvent};
use crate::outside::{Choose, Open, Outside};
use crate::row_drag;
use crate::session::{Event, Notice, Session};
use crate::style::{self, Colors, glyph, glyph_text, icon_button, small};
use crate::window_handle;

const ROW_HEIGHT: f32 = 42.;
const SCROLL_EDGE: f32 = 24.;
const SCROLL_STEP: f32 = 16.;
/// 三角形裡有驚嘆號。
const WARNING: char = '\u{E7BA}';
/// 輔助鍵的名稱和存進 groups.json 的寫法相同，每種語言都一樣。
const MODIFIER_NAMES: [&str; 3] = ["Ctrl", "Alt", "Shift"];

pub enum PageEvent {
    /// 按了「加入 App」。
    PickRequested,
    /// 按了「加入網站」。
    SiteRequested,
    /// 按了自動啟動提示後面的「前往設定」；開關在一般頁。
    GeneralRequested,
    Noticed(Notice),
}

/// 一次錄製快捷鍵，從按下欄位到攔截拆掉為止。丟掉它就不再收結果，攔截也馬上拆掉。
struct Recording {
    /// 第幾次；收到的結果不是這一次的就不理。
    number: usize,
    /// 還在等使用者按快捷鍵。錄到之後是 false，這時只是在等按鍵放開。
    waiting: bool,
    /// 現在按著的輔助鍵。
    held: HeldModifiers,
    _reports: Task<()>,
    _stop: Stop,
}

/// 快捷鍵欄位下方要說的話。
enum HotkeyNote {
    /// 按到的組合不能用，或存檔時才發現別的群組剛用了同一組。
    Refused(Refusal),
    /// 錄製啟動不了。
    CannotRecord,
}

/// 右欄的一個 App；重畫時照目標沿用，焦點與正在輸入的名稱才會留著。
struct Row {
    item: Item,
    name: Entity<NameBox>,
    grip: FocusHandle,
    remove: FocusHandle,
}

/// 拖曳中的那一列。
#[derive(Clone)]
struct DraggedRow(usize);

impl Render for DraggedRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // 位置由插入線表示，滑鼠旁邊不用再畫東西。
        Empty
    }
}

pub struct GroupsPage {
    session: Entity<Session>,
    icons: Entity<Icons>,
    outside: Outside,
    pub group_name: Entity<NameBox>,
    group_focus: HashMap<String, FocusHandle>,
    shown_group: Option<String>,
    rows: Vec<Row>,
    add_app: FocusHandle,
    add_site: FocusHandle,
    item_scroll: ScrollHandle,
    /// 拖曳中：從第幾列、要放到哪個空隙。
    pub drag: Option<(usize, usize)>,
    pointer: Point<Pixels>,
    drag_scroll: Option<Task<()>>,
    /// 有檔案拖到右欄上方。
    pub drop_hint: bool,
    /// 上面蓋著面板，不能把檔案放進來。
    pub is_covered: bool,
    browsing: Rc<Cell<bool>>,
    auto_start: AutoStart,
    /// 「開機時自動啟動」開著；常駐程式沒在執行時快捷鍵沒有作用，關著就要提醒。
    auto_start_on: bool,
    /// 快捷鍵欄位的焦點。
    hotkey_focus: FocusHandle,
    recording: Option<Recording>,
    /// 到現在開始過幾次錄製。
    recordings: usize,
    hotkey_note: Option<HotkeyNote>,
}

impl EventEmitter<PageEvent> for GroupsPage {}

impl GroupsPage {
    pub fn new(
        session: Entity<Session>, icons: Entity<Icons>, outside: Outside, auto_start: AutoStart, window: &mut Window, cx: &mut Context<Self>,
    ) -> Self {
        let group_name = cx.new(|cx| NameBox::new("", false, window, cx).max_length(MAX_GROUP_NAME_LENGTH));
        cx.subscribe_in(&group_name, window, Self::on_group_name).detach();
        cx.subscribe_in(&session, window, |page, _, event, window, cx| match event {
            Event::Changed => page.redraw(window, cx),
            Event::IconsChanged => page.sync_items(cx),
            _ => cx.notify(),
        })
        .detach();
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        // 找不到的項目由 Session 記著，怎麼檢查則和其他對外的事一樣由 outside 決定。
        let check = outside.check_presence.clone();
        session.update(cx, |session, cx| session.use_presence_check(check, cx));
        // 快捷鍵變了要通知常駐程式，怎麼送也由 outside 決定。
        let send = outside.send.clone();
        session.update(cx, |session, _| session.use_resident(send));
        let hotkey_focus = cx.focus_handle().tab_stop(true);
        // 錄製時整台電腦的按鍵都被攔著，焦點離開欄位或視窗不在最上層就不能再攔。
        cx.on_blur(&hotkey_focus, window, |page, _, cx| page.stop_recording(cx)).detach();
        cx.observe_window_activation(window, |page, window, cx| {
            if !window.is_window_active() {
                page.stop_recording(cx);
            }
        })
        .detach();
        let mut page = Self {
            session,
            icons,
            outside,
            group_name,
            group_focus: HashMap::new(),
            shown_group: None,
            rows: Vec::new(),
            add_app: cx.focus_handle(),
            add_site: cx.focus_handle(),
            item_scroll: ScrollHandle::new(),
            drag: None,
            pointer: Point::default(),
            drag_scroll: None,
            drop_hint: false,
            is_covered: false,
            browsing: Rc::default(),
            auto_start,
            auto_start_on: false,
            hotkey_focus,
            recording: None,
            recordings: 0,
            hotkey_note: None,
        };
        page.redraw(window, cx);
        page.refresh_auto_start(cx);
        page
    }

    /// 正在選檔案，這時視窗不能操作。
    pub fn is_browsing(&self) -> bool {
        self.browsing.get()
    }

    /// 加入 App 的面板關閉後，焦點回到打開它的按鈕；按鈕已經停用時回到清單。
    pub fn focus_after_picking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.redraw(window, cx);
        if self.rows.len() < MAX_ITEMS {
            self.add_app.focus(window, cx);
        } else {
            self.focus_selected_group(window, cx);
        }
    }


    /// 重讀「開機時自動啟動」開著沒有；在一般頁、Windows 設定或工作管理員裡都能改。
    pub fn refresh_auto_start(&mut self, cx: &mut Context<Self>) {
        let on = self.auto_start.is_on().unwrap_or_else(|error| {
            error_log::write(error);
            false
        });
        if on != self.auto_start_on {
            self.auto_start_on = on;
            cx.notify();
        }
    }

    /// 加入網站的面板關閉後也一樣，回到打開它的按鈕。
    pub fn focus_after_adding_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.redraw(window, cx);
        if self.rows.len() < MAX_ITEMS {
            self.add_site.focus(window, cx);
        } else {
            self.focus_selected_group(window, cx);
        }
    }

    fn focus_selected_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.session.read(cx).selected_id().map(str::to_string);
        if let Some(focus) = selected.and_then(|id| self.group_focus.get(&id)) {
            focus.focus(window, cx);
        }
    }

    fn selected(&self, cx: &App) -> Option<Group> {
        self.session.read(cx).selected().cloned()
    }

    fn redraw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        let groups = self.session.read(cx).groups().clone();
        self.group_focus.retain(|id, _| groups.iter().any(|g| g.id == *id));
        for group in groups.iter() {
            self.group_focus.entry(group.id.clone()).or_insert_with(|| cx.focus_handle());
        }
        let group = self.selected(cx);
        let id = group.as_ref().map(|g| g.id.clone());
        let mut old = std::mem::take(&mut self.rows);
        if id != self.shown_group {
            old.clear();
            self.item_scroll.set_offset(Point::default());
            // 欄位換成另一個群組的了。
            self.stop_recording(cx);
            self.hotkey_note = None;
        }
        let items = group.as_ref().map(|g| g.items.clone()).unwrap_or_default();
        self.rows = items.into_iter().map(|item| self.row_for(item, &mut old, window, cx)).collect();
        if let Some(group) = group {
            // 名稱沒變就不碰，正在輸入時游標才不會跳走。
            let changed = self.shown_group != id || self.group_name.read(cx).edited_name(cx) != group.name;
            if changed {
                self.group_name.update(cx, |name, cx| name.show(&group.name, window, cx));
            }
        }
        self.shown_group = id;
        cx.notify();
    }

    fn row_for(&self, item: Item, old: &mut Vec<Row>, window: &mut Window, cx: &mut Context<Self>) -> Row {
        if let Some(at) = old.iter().position(|row| row.item.target == item.target) {
            let mut row = old.remove(at);
            if row.name.read(cx).edited_name(cx) != item.name {
                row.name.update(cx, |name, cx| name.show(&item.name, window, cx));
            }
            row.item = item;
            return row;
        }
        let name = cx.new(|cx| NameBox::new(&item.name, true, window, cx));
        cx.subscribe(&name, |page: &mut Self, name, event, cx| {
            // 被換掉的名稱欄可能還有通知沒處理，那時它已經不在清單裡。
            let Some(at) = page.rows.iter().position(|row| row.name == name) else { return };
            let (NameEvent::Typing(text) | NameEvent::Left { name: text, .. }) = event;
            page.session.update(cx, |session, cx| session.rename_item(at, text, cx));
            page.sync_items(cx);
        })
        .detach();
        Row { item, name, grip: cx.focus_handle().tab_stop(true), remove: cx.focus_handle() }
    }

    /// 只更新各列的內容，列本身不變。
    fn sync_items(&mut self, cx: &mut Context<Self>) {
        let items = self.selected(cx).map(|g| g.items).unwrap_or_default();
        for (row, item) in self.rows.iter_mut().zip(items) {
            row.item = item;
        }
        cx.notify();
    }

    fn on_group_name(&mut self, name_box: &Entity<NameBox>, event: &NameEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (NameEvent::Typing(name) | NameEvent::Left { name, .. }) = event;
        // 換群組時，欄位可能還留著上一組的通知。
        if self.session.read(cx).selected_id() != self.shown_group.as_deref() {
            return;
        }
        self.session.update(cx, |session, cx| session.rename_group(name, cx));
        cx.notify();
        let NameEvent::Left { changed, .. } = event else { return };
        let Some(saved) = self.selected(cx).map(|g| g.name) else { return };
        if saved != *name {
            // 太長的名稱沒有存，還原成目前存的名稱。
            name_box.update(cx, |name, cx| name.show(&saved, window, cx));
            self.report(Some(Texts::current().name_too_long(MAX_GROUP_NAME_LENGTH as i32)), cx);
        } else if *changed {
            self.session.update(cx, |session, cx| session.group_renamed(cx));
        }
    }

    fn report(&self, problem: Option<String>, cx: &mut Context<Self>) {
        if let Some(problem) = problem {
            cx.emit(PageEvent::Noticed(Notice::new(problem)));
        }
    }

    fn open(&self, what: Open, cx: &mut Context<Self>) {
        let opened = (self.outside.open)(what, cx);
        cx.spawn(async move |this, cx| {
            let problem = opened.await;
            let _ = this.update(cx, |page, cx| page.report(problem, cx));
        })
        .detach();
    }

    fn select_group(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.read(cx).selected_id() != Some(id) {
            self.session.update(cx, |session, cx| session.select(id, cx));
            self.redraw(window, cx);
        }
        self.focus_selected_group(window, cx);
    }

    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.add_group(cx));
        self.redraw(window, cx);
        self.group_name.update(cx, |name, cx| name.focus_and_select_all(window, cx));
    }

    fn remove_item(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.remove_item(at, cx));
        self.redraw(window, cx);
        match self.rows.get(at.min(self.rows.len().saturating_sub(1))) {
            Some(row) => row.remove.focus(window, cx),
            None => self.add_app.focus(window, cx),
        }
    }

    fn choose(&mut self, what: Choose, window: &mut Window, cx: &mut Context<Self>, done: impl FnOnce(&mut Session, Vec<std::path::PathBuf>, &mut Context<Session>) + 'static) {
        if self.browsing.replace(true) {
            return;
        }
        let chosen = (self.outside.choose)(what, window, cx);
        cx.spawn(async move |this, cx| {
            let files = chosen.await;
            let _ = this.update(cx, |page, cx| {
                page.browsing.set(false);
                if !files.is_empty() {
                    page.session.update(cx, |session, cx| done(session, files, cx));
                }
            });
        })
        .detach();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 對話框開著時，選到的群組可能因為別處改了檔案或再開一次設定視窗而改變。
        let Some(group) = self.selected(cx) else { return };
        self.choose(Choose::Files, window, cx, move |session, files, cx| {
            let files: Vec<_> = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
            session.add_files(&group, &files, cx);
        });
    }

    fn change_icon(&mut self, group: String, item: Option<Item>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(Choose::Image, window, cx, move |session, files, cx| session.change_icon(&group, item, at, &files[0], cx));
    }

    /// 請使用者選一個檔案，讓找不到的那一項改指到它。
    fn relocate(&mut self, group: String, item: Item, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(Choose::Target, window, cx, move |session, files, cx| session.relocate_item(&group, &item, at, &files[0], cx));
    }

    /* ---------- 錄製快捷鍵 ---------- */

    /// 正在等使用者按快捷鍵。
    fn is_recording(&self) -> bool {
        self.recording.as_ref().is_some_and(|recording| recording.waiting)
    }

    /// 按了欄位，用滑鼠或輔助工具的 Click 動作：沒在錄製就開始，正在錄製就結束。
    pub fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_recording() {
            self.stop_recording(cx);
        } else {
            self.start_recording(window, cx);
        }
    }

    /// 視窗是不是作用中。按一下背景的視窗時，滑鼠按下比 gpui 更新 is_window_active 還早到，只看它的話第一下會沒有反應，
    /// 所以直接問 Windows；測試的視窗沒有代號，才看 gpui 的。
    fn window_is_active(window: &Window) -> bool {
        window_handle::of(window).map_or_else(|| window.is_window_active(), window_handle::is_foreground)
    }

    /// 開始錄製選到的群組的快捷鍵。之後整台電腦的按鍵都由 outside 的錄製收走，結果一個個送回來。
    /// 滑鼠、鍵盤與輔助工具都從這裡開始；視窗在背景時（輔助工具按得到）不開始，不然會攔走別的程式的按鍵。
    fn start_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Self::window_is_active(window) {
            return;
        }
        let Some(group) = self.selected(cx).map(|group| group.id) else { return };
        // 同一時間只能有一個攔截：上一次的可能錄到了還在等按鍵放開，要先停掉它。
        self.recording = None;
        self.hotkey_note = None;
        // 焦點要在欄位上，離開時才知道要結束。
        self.hotkey_focus.focus(window, cx);
        self.recordings += 1;
        let number = self.recordings;
        let taken = self.session.read(cx).hotkeys_of_others(&group);
        let (mut reports, stop) = (self.outside.record_hotkey)(taken);
        let task = cx.spawn(async move |this, cx| {
            while let Some(report) = reports.next().await {
                let more = this.update(cx, |page, cx| page.on_report(number, &group, report, cx));
                if !more.unwrap_or(false) {
                    return;
                }
            }
            // 沒有說結束就不再送了，例如收按鍵的執行緒出了錯；當成已經停止。
            let _ = this.update(cx, |page, cx| page.on_report(number, &group, Report::Stopped, cx));
        });
        self.recording = Some(Recording { number, waiting: true, held: HeldModifiers::default(), _reports: task, _stop: stop });
        cx.notify();
    }

    /// 錄製送來一個結果；回傳之後還會不會有別的。
    fn on_report(&mut self, number: usize, group: &str, report: Report, cx: &mut Context<Self>) -> bool {
        let Some(recording) = self.recording.as_mut().filter(|recording| recording.number == number) else { return false };
        cx.notify();
        match report {
            Report::Held(held) => recording.held = held,
            // 留在錄製狀態，使用者可以直接再按一次。
            Report::Refused(refusal) => self.hotkey_note = Some(HotkeyNote::Refused(refusal)),
            Report::Recorded(hotkey) => {
                // 攔截會留到按鍵都放開，所以這一次還沒完，只是不再等按鍵。
                recording.waiting = false;
                self.save_recorded(group, hotkey, cx);
            }
            Report::Cancelled | Report::Stopped => {
                // 還沒錄到就結束了，回到原本的樣子；已經錄到的話，存檔時的說明要留著。
                if recording.waiting {
                    self.hotkey_note = None;
                }
                self.recording = None;
                return false;
            }
            Report::Failed => {
                self.recording = None;
                self.hotkey_note = Some(HotkeyNote::CannotRecord);
                return false;
            }
        }
        true
    }

    /// 錄到的組合馬上存檔。規則放行之後檔案可能在別處改過、剛好被別的群組用了；那時不改，原因寫在欄位下方。
    fn save_recorded(&mut self, group: &str, hotkey: Hotkey, cx: &mut Context<Self>) {
        let result = self.session.update(cx, |session, cx| session.set_hotkey(group, Some(hotkey), cx));
        self.hotkey_note = match result {
            HotkeyResult::UsedBy(owner) => {
                let name = self.session.read(cx).groups().iter().find(|g| g.id == owner).map(|g| g.name.clone());
                Some(HotkeyNote::Refused(Refusal::UsedBy(name.unwrap_or(owner))))
            }
            HotkeyResult::Changed | HotkeyResult::NoGroup => None,
        };
    }

    /// 馬上結束錄製、拆掉攔截，不等按鍵放開；沒在錄製時什麼都不做。焦點離開欄位、在欄位以外按下滑鼠、
    /// 視窗不在最上層、換群組、關視窗，或錄製中再按一次欄位時呼叫。
    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else { return };
        // 還沒錄到就結束，回到原本的樣子；已經錄到的只是不再等按鍵放開，存檔時的說明要留著。
        if recording.waiting {
            self.hotkey_note = None;
        }
        cx.notify();
    }

    /* ---------- 調整順序 ---------- */

    fn move_item(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.update(cx, |session, cx| session.move_item(from, to, cx)) {
            self.redraw(window, cx);
            self.item_scroll.scroll_to_item(to);
            self.rows[to].grip.focus(window, cx);
        }
    }

    fn on_grip_key(&mut self, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let to = match event.keystroke.key.as_str() {
            "up" => at.checked_sub(1),
            "down" => Some(at + 1),
            "escape" if self.drag.is_some() => {
                cx.stop_active_drag(window);
                self.cancel_drag(cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        // 到了頭尾也要攔下來，焦點才不會跑到別的控制項。
        cx.stop_propagation();
        if let (None, Some(to)) = (self.drag, to) {
            self.move_item(at, to, window, cx);
        }
    }

    fn on_dragging(&mut self, from: usize, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.pointer = pointer;
        self.show_drop_mark(from, cx);
        if self.drag_scroll.is_some() {
            return;
        }
        self.drag_scroll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let going = this.update(cx, |page, cx| page.scroll_while_dragging(cx));
                if !going.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn show_drop_mark(&mut self, from: usize, cx: &mut Context<Self>) {
        let y = self.pointer.y - self.item_scroll.bounds().top() - self.item_scroll.offset().y - px(6.);
        self.drag = Some((from, row_drag::gap_at(y.as_f32(), ROW_HEIGHT, self.rows.len())));
        cx.notify();
    }

    fn scroll_while_dragging(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((from, _)) = self.drag else { return false };
        // 拖到別的視窗才放開，或按了 Esc。
        if !cx.has_active_drag() {
            self.cancel_drag(cx);
            return false;
        }
        let (bounds, offset) = (self.item_scroll.bounds(), self.item_scroll.offset());
        let step = if self.pointer.y < bounds.top() + px(SCROLL_EDGE) {
            SCROLL_STEP
        } else if self.pointer.y > bounds.bottom() - px(SCROLL_EDGE) {
            -SCROLL_STEP
        } else {
            return true;
        };
        let y = (offset.y + px(step)).clamp(-self.item_scroll.max_offset().y.abs(), px(0.));
        self.item_scroll.set_offset(point(offset.x, y));
        self.show_drop_mark(from, cx);
        true
    }

    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.drag_scroll = None;
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /* ---------- 畫面 ---------- */

    fn icon_menu(&self, button: Button, group: &Group, item: Option<Item>, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = cx.weak_entity();
        let group_id = group.id.clone();
        let has_own = item.as_ref().map_or(&group.icon, |item| &item.icon).is_some();
        button.dropdown_menu(move |menu, _, _| {
            let texts = Texts::current();
            let (choose, restore) = ((page.clone(), group_id.clone(), item.clone()), (page.clone(), group_id.clone(), item.clone()));
            menu.item(PopupMenuItem::new(texts.choose_image()).on_click(move |_, window, cx| {
                let (page, group, item) = choose.clone();
                let _ = page.update(cx, |page, cx| page.change_icon(group, item, at, window, cx));
            }))
            .item(PopupMenuItem::new(texts.restore_icon()).disabled(!has_own).on_click(move |_, _, cx| {
                let (page, group, item) = restore.clone();
                let _ = page.update(cx, |page, cx| {
                    page.session.update(cx, |session, cx| session.restore_icon(&group, item.as_ref(), at, cx));
                });
            }))
        })
    }

    fn group_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let session = self.session.read(cx);
        let (groups, selected) = (session.groups().clone(), session.selected_id().map(str::to_string));
        let missing: Vec<bool> = groups.iter().map(|group| session.has_missing(group)).collect();
        let count = groups.len();
        // 資料變了到收到通知之間也可能重畫。
        let focus: Vec<_> = groups
            .iter()
            .map(|group| self.group_focus.entry(group.id.clone()).or_insert_with(|| cx.focus_handle()).clone())
            .collect();
        let rows: Vec<_> = groups
            .iter()
            .enumerate()
            .map(|(at, group)| {
                let is_selected = selected.as_deref() == Some(&group.id);
                let apps = if group.items.is_empty() { texts.no_apps() } else { texts.app_count(group.items.len() as i32) };
                let (id, groups) = (group.id.clone(), groups.clone());
                let colors = Colors::of(cx);
                let row = style::option(("group", at), group.name.clone(), at, count, is_selected, &focus[at], cx);
                let note = texts.has_missing_items();
                let description = if missing[at] { format!("{apps}, {note}") } else { apps.clone() };
                let mark = missing[at].then(|| {
                    let tip = note.clone();
                    div()
                        .id(("group-missing", at))
                        .test_support()
                        .role(Role::Label)
                        .aria_value(note)
                        .flex_none()
                        .text_color(cx.theme().danger)
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .child(glyph(WARNING))
                });
                style::on_press(row, cx.listener(move |page, _, window, cx| page.select_group(&id, window, cx)))
                    .aria_description(description)
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .mb(px(2.))
                    .rounded(px(6.))
                    .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
                        if let Some(to) = style::moved(&event.keystroke.key, at, groups.len()) {
                            cx.stop_propagation();
                            page.select_group(&groups[to].id, window, cx);
                        }
                    }))
                    .when(is_selected, |this| {
                        this.child(div().absolute().left_0().top(px(16.)).w(px(3.)).h(px(16.)).rounded(px(1.5)).bg(colors.accent))
                    })
                    .child(group_tile(&self.icons, group, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).line_height(px(21.)).truncate().child(group.name.clone()))
                            .child(small(apps, cx)),
                    )
                    .children(mark)
            })
            .collect();
        let list = div().id("groups").role(Role::ListBox).aria_label(texts.groups_page()).children(rows);
        let add = Button::new("new-group")
            .outline()
            .w_full()
            .mt(px(6.))
            .accessibility_label(texts.new_group())
            .child(glyph_text('\u{E710}', texts.new_group()))
            .on_click(cx.listener(|page, _, window, cx| page.add_group(window, cx)));
        div().w(px(200.)).h_full().flex_none().child(div().id("group-scroll").size_full().child(list).child(add).overflow_y_scrollbar())
    }

    fn header(&self, group: &Group, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let tile = group_tile(&self.icons, group, cx);
        let icon = icon_button("group-icon", texts.change_group_icon(), texts.change_icon(), tile).w(px(38.)).h(px(38.));
        let icon = self.icon_menu(icon, group, None, 0, cx);
        self.group_name.update(cx, |name, _| name.set_label(texts.group_name()));
        let session = self.session.read(cx);
        let (pinned, can_change) = (session.is_pinning() || session.pin() == PinState::Pinned, session.can_change_pin());
        let waits = session.is_pinning() && !session.pins_directly();
        let pin = session.can_request_pin().then(|| {
            let checkbox = Checkbox::new("pin").label(texts.show_on_taskbar()).checked(pinned).disabled(!can_change);
            let checkbox = if group.items.is_empty() { checkbox.tooltip(texts.add_an_app_first()) } else { checkbox };
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(12.))
                .child(checkbox.on_change(cx.listener(|page, on, _, cx| {
                    // 勾選只反映工作列的實際情況，沒有改成時會回到原本的樣子。
                    page.session.update(cx, |session, cx| if *on { session.request_pin(cx) } else { session.unpin(cx) });
                    cx.notify();
                })))
                .when(waits, |this| this.child(style::small_readable("waiting", texts.waiting_for_windows(), cx)))
        });
        let delete = icon_button("delete-group", texts.delete_group(), texts.delete_group(), glyph('\u{E74D}'))
            .on_click(cx.listener(|page, _, _, cx| page.session.update(cx, |session, cx| session.remove_group(cx))));
        let hotkey = self.hotkey_row(group, cx);
        let name = div().id("group-name-box").test_support().flex_1().min_w_0().child(self.group_name.clone());
        // 圖示是左邊唯一的東西，其餘每一列都從名稱欄的左緣開始；沒有標籤欄，所以不受各語言文字長短影響。
        let rows = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            // 和圖示一樣高，名稱欄才會對著圖示的中間。
            .child(div().h(px(38.)).flex().items_center().gap(px(8.)).child(name).child(delete))
            .children(pin)
            .child(hotkey);
        div()
            .border_b_1()
            .border_color(Colors::of(cx).divider)
            .pt(px(12.))
            .pb(px(12.))
            .pl(px(16.))
            .pr(px(12.))
            .flex()
            .items_start()
            .gap(px(8.))
            .child(icon)
            .child(rows)
    }

    /// 錄製快捷鍵的欄位：平常顯示目前的組合，按一下（或按 Enter、空白鍵）開始錄製。
    fn hotkey_field(&self, hotkey: Option<Hotkey>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let held = self.recording.as_ref().filter(|recording| recording.waiting).map(|recording| recording.held);
        let is_recording = held.is_some();
        // value 是給輔助工具的值，和畫面上說的相同；keys 是要畫成鍵帽的鍵。
        let (value, keys): (String, Vec<String>) = match (held, hotkey) {
            (Some(held), _) => {
                let down = MODIFIER_NAMES.iter().zip([held.ctrl, held.alt, held.shift]).filter(|(_, down)| *down);
                (texts.hotkey_press_keys(), down.map(|(name, _)| name.to_string()).collect())
            }
            (None, Some(hotkey)) => (hotkey.to_string(), hotkey.to_string().split('+').map(str::to_string).collect()),
            (None, None) => (texts.hotkey_click_to_set(), Vec::new()),
        };
        let caps: Vec<_> = keys.into_iter().enumerate().map(|(at, key)| style::keycap(("hotkey-cap", at), key, cx)).collect();
        let prompt = is_recording.then(|| style::shown("hotkey-prompt", texts.hotkey_press_keys()));
        let escape = is_recording.then(|| {
            style::shown("hotkey-escape", texts.hotkey_esc_cancels()).text_size(px(12.)).line_height(px(18.)).text_color(colors.secondary)
        });
        let empty = (!is_recording && hotkey.is_none()).then(|| style::shown("hotkey-empty", texts.hotkey_click_to_set()).text_color(colors.secondary));
        let toggle = Rc::new(cx.listener(|page: &mut Self, _: &(), window, cx| page.toggle_recording(window, cx)));
        let by_tool = toggle.clone();
        div()
            .id("hotkey-field")
            .test_support()
            .role(Role::Button)
            .aria_label(texts.hotkey())
            .aria_value(value)
            .when(is_recording, |field| field.aria_description(texts.hotkey_esc_cancels()))
            .track_focus(&self.hotkey_focus)
            .min_w(px(170.))
            .min_h(px(32.))
            .px(px(8.))
            .py(px(4.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(2.))
            .rounded(px(4.))
            .border_1()
            .border_color(if is_recording { colors.accent } else { cx.theme().input })
            .bg(colors.card)
            .cursor_pointer()
            // 錄製中外框一直是強調色，不換成焦點框。
            .when(!is_recording, |field| field.hover(move |style| style.bg(colors.hover)).focus_visible(move |style| style.border_color(colors.text)))
            // 按下就算，不等放開：用 Enter 開始時，放開 Enter 不能又當成按了一次。
            .on_mouse_down(MouseButton::Left, move |_, window, cx| toggle(&(), window, cx))
            .on_a11y_action(accesskit::Action::Click, move |_, window, cx| by_tool(&(), window, cx))
            // 不能取得焦點的空白處也算，那裡按了焦點不會動。
            .on_mouse_down_out(cx.listener(|page, _, _, cx| page.stop_recording(cx)))
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if page.is_recording() {
                    // 錄製時按鍵都被攔截收走，到不了這裡；攔截還沒裝好的那一瞬間才會。
                    if key == "escape" {
                        cx.stop_propagation();
                        page.stop_recording(cx);
                    }
                } else if matches!(key, "enter" | "space") && !event.is_held && !event.keystroke.modifiers.modified() {
                    // 按著不放的重複不算，錄製結束時還按著才不會又開始一次。
                    cx.stop_propagation();
                    page.start_recording(window, cx);
                }
            }))
            .children(caps)
            .children(prompt)
            .children(escape)
            .children(empty)
    }

    /// 快捷鍵的一列：標籤、錄製用的欄位與清除，下面一句一行是不能用的原因與常駐程式那一邊的狀況。
    fn hotkey_row(&self, group: &Group, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let session = self.session.read(cx);
        let hotkey = session.hotkey(&group.id);
        let (unavailable, unreached) = (session.hotkey_is_unavailable(&group.id), session.hotkeys_unreached());
        let field = self.hotkey_field(hotkey, cx);
        let clear = (hotkey.is_some() && !self.is_recording()).then(|| {
            let id = group.id.clone();
            icon_button("hotkey-clear", texts.clear_hotkey(), texts.clear_hotkey(), glyph('\u{E711}')).on_click(cx.listener(
                move |page, _, window, cx| {
                    page.session.update(cx, |session, cx| session.set_hotkey(&id, None, cx));
                    page.hotkey_note = None;
                    // 清除後這顆按鈕就不在了，焦點交給欄位；只是移過去，不開始錄製。
                    page.hotkey_focus.focus(window, cx);
                    cx.notify();
                },
            ))
        });
        let danger = cx.theme().danger;
        let warning = |id: &'static str, text: String| style::readable(id, text).text_size(px(12.)).line_height(px(18.)).text_color(danger);
        let refused = self.hotkey_note.as_ref().map(|note| {
            let text = match note {
                HotkeyNote::Refused(Refusal::NeedsTwoModifiers) => texts.hotkey_needs_two_modifiers(),
                HotkeyNote::Refused(Refusal::NeedsCtrlOrAlt) => texts.hotkey_needs_ctrl_or_alt(),
                HotkeyNote::Refused(Refusal::AltF4) => texts.hotkey_alt_f4(),
                HotkeyNote::Refused(Refusal::UnsupportedKey) => texts.hotkey_only_these_keys(),
                HotkeyNote::Refused(Refusal::WinKey) => texts.hotkey_no_win(),
                HotkeyNote::Refused(Refusal::UsedBy(owner)) => texts.hotkey_used_by(owner),
                HotkeyNote::CannotRecord => texts.hotkey_cannot_record(),
            };
            warning("hotkey-refused", text)
        });
        let unavailable = unavailable.then(|| warning("hotkey-unavailable", texts.hotkey_unavailable()));
        let unreached = unreached.then(|| style::small_readable("hotkey-unreached", texts.hotkey_not_sent(), cx));
        // 常駐程式沒在執行時快捷鍵沒有作用。
        let needs_auto_start = hotkey.is_some() && !self.auto_start_on;
        let auto_start = needs_auto_start.then(|| {
            let open = Button::new("hotkey-open-general")
                .outline()
                .small()
                .flex_none()
                .label(texts.hotkey_open_general())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::GeneralRequested)));
            // 放不下時文字自己換行，按鈕留在它的右邊。
            let note = style::small_readable("hotkey-auto-start", texts.hotkey_needs_auto_start(), cx).min_w_0();
            div().flex().items_center().gap(px(8.)).child(note).child(open)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(12.))
                    .gap_y(px(4.))
                    // 欄位給輔助工具的名稱和標籤相同，標籤不用再讀一次。
                    .child(style::shown("hotkey-label", texts.hotkey()).flex_none().text_color(cx.theme().muted_foreground))
                    .child(div().flex().items_center().gap(px(4.)).max_w_full().child(field).children(clear)),
            )
            .children(refused)
            .children(unavailable)
            .children(unreached)
            .children(auto_start)
    }

    fn item_row(&self, at: usize, group: &Group, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let row = &self.rows[at];
        let (item, colors) = (&row.item, Colors::of(cx));
        row.name.update(cx, |name, _| name.set_label(texts.display_name()));
        let grip = div()
            .id(("grip", at))
            .test_support()
            .role(Role::Button)
            .aria_label(texts.reorder(&item.name))
            .track_focus(&row.grip)
            .flex_none()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(colors.text))
            .cursor(CursorStyle::ResizeUpDown)
            .text_color(colors.secondary)
            .hover(move |style| style.bg(colors.hover).text_color(colors.text))
            .tooltip({
                let text = texts.drag_to_reorder();
                move |window, cx| Tooltip::new(text.clone()).build(window, cx)
            })
            .on_key_down(cx.listener(move |page, event, window, cx| page.on_grip_key(at, event, window, cx)))
            .on_drag(DraggedRow(at), |row, _, _, cx| cx.new(|_| row.clone()))
            .child(glyph('\u{E76F}'));
        let picture = app_picture(&self.icons, item, cx);
        let icon = icon_button(("icon", at), texts.change_icon_of(&item.name), texts.change_icon(), picture);
        let icon = self.icon_menu(icon, group, Some(item.clone()), at, cx);
        let shows_admin = item.admin || self.icons.update(cx, |icons, cx| icons.can_run_as_admin(item, cx));
        // 不支援的 App 也留空位，按鈕才會對齊。
        let admin = div().flex_none().size(px(32.)).ml(px(8.)).when(shows_admin, |this| {
            let on = item.admin;
            let button = icon_button(("admin", at), texts.always_run_app_as_admin(&item.name), texts.always_run_as_admin(), glyph('\u{EA18}'))
                .toggled(on)
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.session.update(cx, |session, cx| session.set_admin(at, !on, cx));
                    page.sync_items(cx);
                }));
            this.child(if on { button.primary() } else { button })
        });
        let is_missing = self.session.read(cx).is_missing(item);
        let missing = is_missing.then(|| {
            let (Target::AppId(place) | Target::Path(place)) = &item.target;
            let place = texts.original_location(place);
            let tip = place.clone();
            let mark = div()
                .id(("missing", at))
                .test_support()
                .role(Role::Label)
                .aria_value(texts.not_found())
                .aria_description(place)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .ml(px(8.))
                .text_size(px(12.))
                .text_color(cx.theme().danger)
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .child(glyph(WARNING))
                .child(texts.not_found());
            let (group_id, item) = (group.id.clone(), item.clone());
            let relocate = Button::new(("relocate", at))
                .outline()
                .flex_none()
                .ml(px(8.))
                .accessibility_label(texts.relocate_item(&item.name))
                .child(texts.relocate())
                .on_click(cx.listener(move |page, _, window, cx| page.relocate(group_id.clone(), item.clone(), at, window, cx)));
            div().flex_none().flex().items_center().child(mark).child(relocate)
        });
        let remove = icon_button(("remove", at), texts.remove(&item.name), texts.remove_from_group(), glyph('\u{E711}'))
            .track_focus(&row.remove)
            .on_click(cx.listener(move |page, _, window, cx| page.remove_item(at, window, cx)));
        div()
            .id(("item", at))
            .role(Role::ListItem)
            .aria_label(item.name.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .px(px(4.))
            .rounded(px(5.))
            .hover(move |style| style.bg(colors.hover))
            .when(self.drag.is_some_and(|(from, _)| from == at), |this| this.opacity(0.4))
            .child(grip)
            .child(div().mx(px(4.)).child(icon))
            .child(div().flex_1().min_w_0().child(row.name.clone()))
            .children(missing)
            .child(admin)
            .child(remove)
    }

    fn items(&self, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let texts = Texts::current();
        if self.rows.is_empty() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p(px(20.))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(style::readable("empty-hint", texts.empty_group_hint()))
                .child(style::readable("empty-note", texts.empty_group_note()))
                .into_any_element();
        }
        let rows: Vec<_> = (0..self.rows.len()).map(|at| self.item_row(at, group, cx)).collect();
        let mark = self.drag.map(|(_, gap)| {
            let y = (gap as f32 * ROW_HEIGHT - 1.).max(0.) + 6.;
            div().absolute().left(px(6.)).right(px(6.)).top(px(y)).h(px(2.)).bg(Colors::of(cx).accent)
        });
        let list = div().relative().p(px(6.)).child(div().id("items").role(Role::List).children(rows)).children(mark);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(div().id("item-scroll").size_full().overflow_y_scroll().track_scroll(&self.item_scroll).child(list))
            .vertical_scrollbar(&self.item_scroll)
            .into_any_element()
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let (count, max) = (self.rows.len(), MAX_ITEMS as i32);
        let full = count >= MAX_ITEMS;
        let note = if full { texts.group_is_full(max) } else { texts.count_of_max(count as i32, max) };
        div()
            .border_t_1()
            .border_color(Colors::of(cx).divider)
            .px(px(12.))
            .py(px(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("add-apps")
                    .primary()
                    .track_focus(&self.add_app)
                    .accessibility_label(texts.add_apps())
                    .child(glyph_text('\u{E710}', texts.add_apps()))
                    .disabled(full)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::PickRequested))),
            )
            .child(
                Button::new("browse")
                    .outline()
                    .label(texts.browse_files())
                    .disabled(full)
                    .on_click(cx.listener(|page, _, window, cx| page.browse(window, cx))),
            )
            .child(
                Button::new("add-site")
                    .outline()
                    .track_focus(&self.add_site)
                    .label(texts.add_site())
                    .disabled(full)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::SiteRequested))),
            )
            .child(div().ml_auto().child(style::small_readable("app-count", note, cx)))
    }

    fn detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let texts = Texts::current();
        let Some(group) = self.selected(cx) else {
            return style::card(cx)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(20.))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(style::readable("no-groups", texts.no_groups()))
                .into_any_element();
        };
        // 拖著檔案離開視窗後不會再有通知。
        self.drop_hint &= cx.has_active_drag();
        let colors = Colors::of(cx);
        let hint = self.drop_hint.then(|| {
            div()
                .absolute()
                .inset(px(6.))
                .rounded(px(6.))
                .border_2()
                .border_dashed()
                .border_color(colors.accent)
                .bg(colors.panel.opacity(0.94))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(16.))
                .child(texts.drop_to_add())
        });
        style::card(cx)
            .id("detail")
            .test_support()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .on_drag_move(cx.listener(|page, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                let inside = !page.is_covered && event.bounds.contains(&event.event.position);
                if page.drop_hint != inside {
                    page.drop_hint = inside;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|page, files: &ExternalPaths, _, cx| {
                page.drop_hint = false;
                let Some(group) = page.selected(cx) else { return };
                let files: Vec<_> = files.paths().iter().map(|file| file.to_string_lossy().into_owned()).collect();
                page.session.update(cx, |session, cx| session.add_files(&group, &files, cx));
            }))
            .child(self.header(&group, cx))
            .child(self.items(&group, cx))
            .child(self.footer(cx))
            .children(hint)
            .into_any_element()
    }

    fn problem(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let errors = self.session.read(cx).errors().to_vec();
        div()
            .flex()
            .flex_col()
            .items_start()
            .min_h_0()
            .child(style::readable("has-errors", texts.groups_file_has_errors()))
            .child(
                div().id("errors").role(Role::List).w_full().max_h(px(320.)).my(px(12.)).children(
                    errors.into_iter().enumerate().map(|(at, error)| {
                        div().id(("error", at)).role(Role::ListItem).aria_label(error.clone()).mb(px(4.)).child(error)
                    }),
                )
                .overflow_y_scrollbar(),
            )
            .child(
                Button::new("open-groups-file")
                    .outline()
                    .label(texts.open_groups_file())
                    .on_click(cx.listener(|page, _, _, cx| page.open(Open::GroupsFile, cx))),
            )
    }

    /// Windows 不支援由程式釘選時，請使用者自己從資料夾釘選。
    fn pin_info(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let session = self.session.read(cx);
        if session.can_request_pin() || !session.can_pin() {
            return None;
        }
        let (texts, name) = (Texts::current(), session.selected()?.name.clone());
        let card = style::card(cx).rounded(px(6.)).mb(px(12.)).flex().items_center();
        Some(
            card.child(div().flex_none().w(px(3.)).h(px(32.)).rounded(px(1.5)).bg(Colors::of(cx).accent))
                .child(div().flex_1().min_w_0().ml(px(11.)).mr(px(10.)).my(px(8.)).child(style::readable("shortcut-ready", texts.shortcut_ready(&name))))
                .child(
                    Button::new("open-shortcuts")
                        .outline()
                        .m(px(8.))
                        .label(texts.open_shortcuts_folder())
                        .on_click(cx.listener(|page, _, _, cx| page.open(Open::ShortcutsFolder, cx))),
                ),
        )
    }
}

impl Render for GroupsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_errors = !self.session.read(cx).errors().is_empty();
        let body = if has_errors {
            self.problem(cx).into_any_element()
        } else {
            let list = self.group_list(cx).into_any_element();
            div().flex_1().min_h_0().flex().gap(px(16.)).child(list).child(self.detail(cx)).into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            // 滑鼠可能已經離開清單，整頁都算。
            .on_drag_move(cx.listener(|page, event: &DragMoveEvent<DraggedRow>, window, cx| {
                let DraggedRow(from) = *event.drag(cx);
                page.on_dragging(from, event.event.position, window, cx);
            }))
            .on_drop(cx.listener(|page, &DraggedRow(from), window, cx| {
                let gap = page.drag.map_or(from, |(_, gap)| gap);
                page.cancel_drag(cx);
                page.move_item(from, row_drag::target(from, gap), window, cx);
            }))
            .child(style::page_title(Texts::current().groups_page()))
            .children(self.pin_info(cx))
            .child(body)
    }
}
