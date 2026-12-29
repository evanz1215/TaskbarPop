//! 指定群組快捷鍵的面板，蓋在設定視窗上：勾選 Ctrl、Alt、Shift，再從下拉選單選按鍵。

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{ActiveTheme, Disableable, FocusTrapElement, IndexPath};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::Group;
use taskbarpop_core::hotkey::{Hotkey, Key};
use taskbarpop_core::texts::Texts;

use crate::picker::overlay;
use crate::session::{Event, Session};
use crate::style::{self, Colors};

/// 輔助鍵的名稱和存進 groups.json、顯示在群組頁的寫法相同，每種語言都一樣。
const CTRL: &str = "Ctrl";
const ALT: &str = "Alt";
const SHIFT: &str = "Shift";

/// 面板關閉了；取消時是 None。
pub struct HotkeyClosed(pub Option<Hotkey>);

/// 選的組合為什麼不能用。
#[derive(Clone, Debug, PartialEq, Eq)]
enum Problem {
    /// 還沒選按鍵，不用說明。
    NoKey,
    NeedsTwoModifiers,
    AltF4,
    NeedsCtrlOrAlt,
    /// 這個名稱的群組已經用了。
    UsedBy(String),
}

/// 勾選的輔助鍵加上按鍵能不能當快捷鍵。和別的群組重複由面板另外看。
fn combine(ctrl: bool, alt: bool, shift: bool, key: Option<Key>) -> Result<Hotkey, Problem> {
    let Some(key) = key else { return Err(Problem::NoKey) };
    Hotkey::new(ctrl, alt, shift, key).ok_or(match key {
        Key::Character(_) => Problem::NeedsTwoModifiers,
        Key::Function(4) if alt && !ctrl && !shift => Problem::AltF4,
        Key::Function(_) => Problem::NeedsCtrlOrAlt,
    })
}

pub struct HotkeyBox {
    group: Group,
    session: Entity<Session>,
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// 按鍵的下拉選單，項目照 Key::all() 的順序。
    pub keys: Entity<SelectState<Vec<SharedString>>>,
    focus: FocusHandle,
}

impl EventEmitter<HotkeyClosed> for HotkeyBox {}

impl HotkeyBox {
    /// current 是這個群組現在的快捷鍵，打開時先照它勾好、選好。
    pub fn new(group: Group, current: Option<Hotkey>, session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names: Vec<SharedString> = Key::all().iter().map(|key| key.to_string().into()).collect();
        let chosen = current.and_then(|hotkey| Key::all().iter().position(|key| *key == hotkey.key()));
        let keys = cx.new(|cx| SelectState::new(names, None, window, cx));
        keys.update(cx, |keys, cx| {
            if let Some(at) = chosen {
                keys.set_selected_index(Some(IndexPath::default().row(at)), window, cx);
            }
            keys.focus(window, cx);
        });
        // 選了別的按鍵，說明與「儲存」要跟著變。
        cx.observe(&keys, |_, _, cx| cx.notify()).detach();
        // 檔案在別處改過時，別的群組用的快捷鍵可能變了。
        cx.subscribe(&session, |_, _, _: &Event, cx| cx.notify()).detach();
        let on = |pick: fn(&Hotkey) -> bool| current.as_ref().is_some_and(pick);
        Self { group, session, ctrl: on(Hotkey::ctrl), alt: on(Hotkey::alt), shift: on(Hotkey::shift), keys, focus: cx.focus_handle() }
    }

    pub fn group_id(&self) -> &str {
        &self.group.id
    }

    fn key(&self, cx: &App) -> Option<Key> {
        let name = self.keys.read(cx).selected_value()?.clone();
        Key::all().into_iter().find(|key| key.to_string() == *name)
    }

    /// 要存的快捷鍵，或不能存的原因。
    fn checked(&self, cx: &App) -> Result<Hotkey, Problem> {
        let hotkey = combine(self.ctrl, self.alt, self.shift, self.key(cx))?;
        match self.session.read(cx).hotkey_owner(&self.group.id, hotkey) {
            Some(owner) => Err(Problem::UsedBy(owner)),
            None => Ok(hotkey),
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Ok(hotkey) = self.checked(cx) {
            cx.emit(HotkeyClosed(Some(hotkey)));
        }
    }
}

impl Render for HotkeyBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let checked = self.checked(cx);
        let problem = match &checked {
            Ok(_) | Err(Problem::NoKey) => None,
            Err(Problem::NeedsTwoModifiers) => Some(texts.hotkey_needs_two_modifiers()),
            Err(Problem::AltF4) => Some(texts.hotkey_alt_f4()),
            Err(Problem::NeedsCtrlOrAlt) => Some(texts.hotkey_needs_ctrl_or_alt()),
            Err(Problem::UsedBy(owner)) => Some(texts.hotkey_used_by(owner)),
        };
        let problem = problem.map(|problem| {
            style::readable("hotkey-problem", problem).mt(px(10.)).text_size(px(12.)).line_height(px(18.)).text_color(cx.theme().danger)
        });
        let modifier = |id: &'static str, name: &'static str, on: bool, set: fn(&mut Self, bool)| {
            Checkbox::new(id).label(name.to_string()).checked(on).on_change(cx.listener(move |hotkey_box, on: &bool, _, cx| {
                set(hotkey_box, *on);
                cx.notify();
            }))
        };
        let modifiers = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(16.))
            .gap_y(px(8.))
            .child(modifier("hotkey-ctrl", CTRL, self.ctrl, |hotkey_box, on| hotkey_box.ctrl = on))
            .child(modifier("hotkey-alt", ALT, self.alt, |hotkey_box, on| hotkey_box.alt = on))
            .child(modifier("hotkey-shift", SHIFT, self.shift, |hotkey_box, on| hotkey_box.shift = on));
        let key = div()
            .mt(px(14.))
            .child(div().mb(px(4.)).child(style::readable("hotkey-key-label", texts.hotkey_key())))
            .child(Select::new(&self.keys).id("hotkey-key").accessibility_label(texts.hotkey_key()).placeholder(texts.hotkey_key()).w(px(140.)));
        let footer = div()
            .border_t_1()
            .border_color(colors.divider)
            .px(px(16.))
            .py(px(12.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("hotkey-cancel").outline().label(texts.cancel()).on_click(cx.listener(|_, _, _, cx| cx.emit(HotkeyClosed(None)))))
            .child(
                Button::new("hotkey-save")
                    .primary()
                    .label(texts.save())
                    .disabled(checked.is_err())
                    .on_click(cx.listener(|hotkey_box, _, _, cx| hotkey_box.save(cx))),
            );
        let heading = texts.hotkey_for(&self.group.name);
        let panel = style::floating(cx)
            .id("hotkey-box")
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .w(px(380.))
            .m(px(12.))
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(HotkeyClosed(None));
                }
            }))
            .child(
                div()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(14.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).mb(px(12.)).child(style::readable("hotkey-title", heading).truncate()))
                    .child(modifiers)
                    .child(key)
                    .children(problem),
            )
            .child(footer);
        overlay(cx).child(panel).focus_trap("hotkey-trap", &self.focus)
    }
}

#[cfg(test)]
mod tests {
    // 不能整個 super 都引進來：畫面元件有自己的 test 屬性，會蓋掉內建的。
    use super::{Problem, combine};
    use taskbarpop_core::hotkey::{Hotkey, Key};

    #[test]
    fn each_refused_combination_has_its_own_reason() {
        let (c, f1, f4) = (Some(Key::Character('C')), Some(Key::Function(1)), Some(Key::Function(4)));
        assert_eq!(combine(true, true, false, None), Err(Problem::NoKey));
        assert_eq!(combine(true, false, false, c), Err(Problem::NeedsTwoModifiers));
        assert_eq!(combine(false, false, false, Some(Key::Character('1'))), Err(Problem::NeedsTwoModifiers));
        assert_eq!(combine(false, true, false, f4), Err(Problem::AltF4));
        assert_eq!(combine(false, false, false, f1), Err(Problem::NeedsCtrlOrAlt));
        assert_eq!(combine(false, false, true, f1), Err(Problem::NeedsCtrlOrAlt));
        assert_eq!(combine(false, false, false, f4), Err(Problem::NeedsCtrlOrAlt));
        let text = |made: Result<Hotkey, Problem>| made.map(|hotkey| hotkey.to_string());
        assert_eq!(text(combine(true, true, false, Some(Key::Character('1')))), Ok("Ctrl+Alt+1".to_string()));
        assert_eq!(text(combine(true, false, true, c)), Ok("Ctrl+Shift+C".to_string()));
        assert_eq!(text(combine(false, true, false, f1)), Ok("Alt+F1".to_string()));
        assert_eq!(text(combine(false, true, true, f4)), Ok("Alt+Shift+F4".to_string()));
    }
}
