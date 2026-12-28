//! 加入 App 的面板，蓋在設定視窗上。

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{ActiveTheme, FocusTrapElement};
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::texts::Texts;

use crate::icons::{Icons, app_picture};
use crate::pick_list::PickList;
use crate::style::{self, Colors, small};

/// 面板關閉了；照勾選的順序，取消時是空的。
pub struct Picked(pub Vec<Item>);

pub struct Picker {
    group: Group,
    icons: Entity<Icons>,
    search: Entity<InputState>,
    list: PickList,
    /// 還在讀已安裝的 App。
    loading: bool,
    rows: Vec<usize>,
    scroll: UniformListScrollHandle,
    /// 鍵盤在清單的第幾列；整份清單只有一個 Tab 停駐點。
    current: usize,
    list_focus: FocusHandle,
    focus: FocusHandle,
}

impl EventEmitter<Picked> for Picker {}

impl Picker {
    pub fn new(group: Group, icons: Entity<Icons>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        search.update(cx, |search, cx| search.focus(window, cx));
        cx.subscribe(&search, |picker, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                picker.scroll.scroll_to_item(0, ScrollStrategy::Top);
                picker.find(cx);
            }
        })
        .detach();
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        // 清單讀進來之前先顯示還可以加幾個。
        let list = PickList::new(Vec::new(), &group);
        Self { group, icons, search, list, loading: true, rows: Vec::new(), scroll: UniformListScrollHandle::new(), current: 0, list_focus: cx.focus_handle().tab_stop(true), focus: cx.focus_handle() }
    }

    pub fn group_id(&self) -> &str {
        &self.group.id
    }

    /// 已安裝的 App 讀好了；group 是現在的內容。
    pub fn show(&mut self, apps: Vec<Item>, group: &Group, cx: &mut Context<Self>) {
        (self.list, self.loading) = (PickList::new(apps, group), false);
        self.find(cx);
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        self.rows = self.list.search(&self.search.read(cx).value());
        self.current = 0;
        cx.notify();
    }

    fn on_list_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        const PAGE: usize = 8;
        let Some(last) = self.rows.len().checked_sub(1) else { return };
        let to = match event.keystroke.key.as_str() {
            "up" => self.current.saturating_sub(1),
            "down" => (self.current + 1).min(last),
            "pageup" => self.current.saturating_sub(PAGE),
            "pagedown" => (self.current + PAGE).min(last),
            "home" => 0,
            "end" => last,
            "space" => {
                let row = self.rows[self.current];
                if self.list.can_change(row) && !event.is_held {
                    self.list.check(row, !self.list.is_checked(row));
                }
                self.current
            }
            _ => return,
        };
        cx.stop_propagation();
        self.current = to;
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn row(&self, at: usize, is_current: bool, cx: &mut Context<Self>) -> AnyElement {
        let row = self.rows[at];
        let (app, added, can_change) = (self.list.app(row), self.list.is_added(row), self.list.can_change(row));
        let status = added.then(|| Texts::current().added());
        let label = status.as_ref().map_or(app.name.clone(), |status| format!("{}, {status}", app.name));
        div()
            .h(px(38.))
            .w_full()
            .flex()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(if is_current { Colors::of(cx).text } else { transparent_black() })
            .child(
                Checkbox::new(("app", row))
                    .tab_stop(false)
                    .w_full()
                    .items_center()
                    .checked(self.list.is_checked(row))
                    .disabled(!can_change)
                    .accessibility_label(label)
                    .on_change(cx.listener(move |picker, on, window, cx| {
                        picker.list.check(row, *on);
                        picker.current = at;
                        picker.list_focus.focus(window, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .pl(px(4.))
                            .child(app_picture(&self.icons, app, cx).when(!can_change, |this| this.opacity(0.5)))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).line_height(px(20.)).child(app.name.clone()))
                            .children(status.map(|status| small(status, cx))),
                    ),
            )
            .into_any_element()
    }

    fn close(&mut self, apps: Vec<Item>, cx: &mut Context<Self>) {
        cx.emit(Picked(apps));
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        self.search.update(cx, |search, cx| search.set_placeholder(texts.search_apps(), window, cx));
        let heading = texts.add_apps_to(&self.group.name);
        let apps = if self.rows.is_empty() && !self.loading {
            let text = div().text_center().text_color(cx.theme().muted_foreground).child(style::readable("not-found", texts.app_not_found()));
            div().p(px(20.)).h(px(340.)).flex_shrink_1().flex().items_center().justify_center().child(text).into_any_element()
        } else {
            // 有上百個 App，只做看得見的列；圖示也因此只載入看得見的。
            let render = cx.processor(|picker: &mut Self, range: std::ops::Range<usize>, window, cx| {
                let has_focus = picker.list_focus.is_focused(window) && window.last_input_was_keyboard();
                range.map(|at| picker.row(at, has_focus && at == picker.current, cx)).collect::<Vec<_>>()
            });
            let list = uniform_list("apps", self.rows.len(), render).track_scroll(&self.scroll).size_full();
            let list = div()
                .id("app-list")
                .test_support()
                .role(Role::List)
                .aria_label(texts.add_apps())
                .track_focus(&self.list_focus)
                .size_full()
                .on_key_down(cx.listener(Self::on_list_key))
                .child(list);
            let area = div().relative().h(px(340.)).flex_shrink_1().min_h_0().pl(px(16.)).pr(px(8.)).child(list);
            area.vertical_scrollbar(&self.scroll).into_any_element()
        };
        let footer = div()
            .border_t_1()
            .border_color(colors.divider)
            .px(px(16.))
            .py(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().child(style::small_readable("note", self.list.note(), cx)))
            .child(Button::new("cancel").outline().label(texts.cancel()).on_click(cx.listener(|picker, _, _, cx| picker.close(Vec::new(), cx))))
            .child(
                Button::new("add")
                    .primary()
                    .label(self.list.add_text())
                    .disabled(!self.list.can_add())
                    .on_click(cx.listener(|picker, _, _, cx| picker.close(picker.list.chosen(), cx))),
            );
        let panel = style::floating(cx)
            .id("picker")
            .role(Role::Dialog)
            .aria_label(texts.add_apps())
            .occlude()
            .w(px(440.))
            .max_h(px(500.))
            .m(px(12.))
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(|picker, event: &KeyDownEvent, _, cx| {
                // 注音選字時，Esc 是取消選字。
                if event.keystroke.key == "escape" && !picker.search.read(cx).is_composing() {
                    cx.stop_propagation();
                    picker.close(Vec::new(), cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|picker, _, _, cx| picker.close(Vec::new(), cx)))
            .child(
                div()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(10.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).mb(px(8.)).child(style::readable("picker-title", heading).truncate()))
                    .child(Input::new(&self.search).aria_label(texts.search_apps())),
            )
            .child(apps)
            .child(footer);
        overlay(cx).child(panel).focus_trap("picker-trap", &self.focus)
    }
}

/// 把後面變暗，也擋住滑鼠。
pub fn overlay(_: &App) -> Stateful<Div> {
    div().id("overlay").absolute().inset_0().occlude().flex().items_center().justify_center().bg(black().opacity(0.4))
}
