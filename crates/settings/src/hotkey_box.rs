//! 群組快捷鍵的彈窗，蓋在設定視窗上：啟用的勾選框、錄製用的欄位與清除鈕，以及不能用的原因與常駐程式那一邊的狀況。
//! 改動都馬上存檔，「完成」只是關閉。

use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, FocusTrapElement, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::document::HotkeyResult;
use taskbarpop_core::hotkey::Hotkey;
use taskbarpop_core::texts::Texts;

use crate::hotkey_recorder::{Modifiers as HeldModifiers, Refusal, Report};
use crate::key_hook::Stop;
use crate::outside::Outside;
use crate::picker::overlay;
use crate::session::Session;
use crate::style::{self, Colors, glyph, icon_button};
use crate::window_handle;

/// 輔助鍵的名稱和存進 groups.json 的寫法相同，每種語言都一樣。
const MODIFIER_NAMES: [&str; 3] = ["Ctrl", "Alt", "Shift"];
/// 按著不放時，第一次重複最晚這麼久之後會來；Windows 能設的最長是一秒。
const FIRST_REPEAT: Duration = Duration::from_millis(1200);

pub enum HotkeyBoxEvent {
    /// 按了「完成」或 Esc。
    Closed,
    /// 按了自動啟動提示後面的「前往設定」；開關在一般頁。
    GeneralRequested,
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

/// 欄位下方要說的話。
enum HotkeyNote {
    /// 按到的組合不能用，或存檔、啟用時才發現別的群組用了同一組。
    Refused(Refusal),
    /// 錄製啟動不了。
    CannotRecord,
}

pub struct HotkeyBox {
    session: Entity<Session>,
    outside: Outside,
    /// 群組的 id；選到別的群組時由視窗關閉彈窗。
    group: String,
    /// 「開機時自動啟動」開著；常駐程式沒在執行時快捷鍵沒有作用，關著就要提醒。
    auto_start_on: bool,
    enable_focus: FocusHandle,
    field_focus: FocusHandle,
    trap: FocusHandle,
    recording: Option<Recording>,
    /// 到現在開始過幾次錄製。
    recordings: usize,
    note: Option<HotkeyNote>,
    /// 錄製剛被取消，Esc 可能還按著。
    cancelled: Option<Instant>,
    _watching: [Subscription; 3],
}

impl EventEmitter<HotkeyBoxEvent> for HotkeyBox {}

impl HotkeyBox {
    pub fn new(session: Entity<Session>, outside: Outside, group: String, auto_start_on: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (enable_focus, field_focus) = (cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true));
        let watching = [
            cx.subscribe(&session, |_, _, _, cx| cx.notify()),
            // 錄製時整台電腦的按鍵都被攔著，焦點離開欄位或視窗不在最上層就不能再攔。
            cx.on_blur(&field_focus, window, |this, _, cx| this.stop_recording(cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.stop_recording(cx);
                }
            }),
        ];
        // 不放在欄位上，打開彈窗才不會像是已經開始錄製。
        enable_focus.focus(window, cx);
        Self {
            session,
            outside,
            group,
            auto_start_on,
            enable_focus,
            field_focus,
            trap: cx.focus_handle(),
            recording: None,
            recordings: 0,
            note: None,
            cancelled: None,
            _watching: watching,
        }
    }

    pub fn group_id(&self) -> &str {
        &self.group
    }

    /// 自動啟動的狀態重讀過了。
    pub fn show_auto_start(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.auto_start_on {
            self.auto_start_on = on;
            cx.notify();
        }
    }

    /* ---------- 錄製 ---------- */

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

    /// 開始錄製這個群組的快捷鍵。之後整台電腦的按鍵都由 outside 的錄製收走，結果一個個送回來。
    /// 滑鼠、鍵盤與輔助工具都從這裡開始；視窗在背景時（輔助工具按得到）不開始，不然會攔走別的程式的按鍵。
    fn start_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Self::window_is_active(window) {
            return;
        }
        // 同一時間只能有一個攔截：上一次的可能錄到了還在等按鍵放開，要先停掉它。
        self.recording = None;
        (self.note, self.cancelled) = (None, None);
        // 焦點要在欄位上，離開時才知道要結束。
        self.field_focus.focus(window, cx);
        self.recordings += 1;
        let number = self.recordings;
        let taken = self.session.read(cx).hotkeys_of_others(&self.group);
        let (mut reports, stop) = (self.outside.record_hotkey)(taken);
        let task = cx.spawn(async move |this, cx| {
            while let Some(report) = reports.next().await {
                let more = this.update(cx, |this, cx| this.on_report(number, report, cx));
                if !more.unwrap_or(false) {
                    return;
                }
            }
            // 沒有說結束就不再送了，例如收按鍵的執行緒出了錯；當成已經停止。
            let _ = this.update(cx, |this, cx| this.on_report(number, Report::Stopped, cx));
        });
        self.recording = Some(Recording { number, waiting: true, held: HeldModifiers::default(), _reports: task, _stop: stop });
        cx.notify();
    }

    /// 錄製送來一個結果；回傳之後還會不會有別的。
    fn on_report(&mut self, number: usize, report: Report, cx: &mut Context<Self>) -> bool {
        let Some(recording) = self.recording.as_mut().filter(|recording| recording.number == number) else { return false };
        cx.notify();
        match report {
            Report::Held(held) => recording.held = held,
            // 留在錄製狀態，使用者可以直接再按一次。
            Report::Refused(refusal) => self.note = Some(HotkeyNote::Refused(refusal)),
            Report::Recorded(hotkey) => {
                // 攔截會留到按鍵都放開，所以這一次還沒完，只是不再等按鍵。
                recording.waiting = false;
                // 錄到的組合馬上存檔並啟用。規則放行之後檔案可能在別處改過、剛好被別的群組用了；那時不改。
                let result = self.session.update(cx, |session, cx| session.set_hotkey(&self.group, Some(hotkey), cx));
                self.show_result(result, cx);
            }
            Report::Cancelled | Report::Stopped => {
                // 還沒錄到就結束了，回到原本的樣子；已經錄到的話，存檔時的說明要留著。
                if recording.waiting {
                    self.note = None;
                }
                if report == Report::Cancelled {
                    self.cancelled = Some(Instant::now());
                }
                self.recording = None;
                return false;
            }
            Report::Failed => {
                self.recording = None;
                self.note = Some(HotkeyNote::CannotRecord);
                return false;
            }
        }
        true
    }

    /// 別的群組已經用了同一組而沒有改成時，原因寫在欄位下方；改成了就不留說明。
    fn show_result(&mut self, result: HotkeyResult, cx: &mut Context<Self>) {
        self.note = match result {
            HotkeyResult::UsedBy(owner) => {
                let name = self.session.read(cx).groups().iter().find(|g| g.id == owner).map(|g| g.name.clone());
                Some(HotkeyNote::Refused(Refusal::UsedBy(name.unwrap_or(owner))))
            }
            HotkeyResult::Changed | HotkeyResult::NoGroup => None,
        };
        cx.notify();
    }

    /// 馬上結束錄製、拆掉攔截，不等按鍵放開；沒在錄製時什麼都不做。焦點離開欄位、在欄位以外按下滑鼠、
    /// 視窗不在最上層、關閉彈窗或視窗，或錄製中再按一次欄位時呼叫。
    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else { return };
        // 還沒錄到就結束，回到原本的樣子；已經錄到的只是不再等按鍵放開，存檔時的說明要留著。
        if recording.waiting {
            self.note = None;
        }
        cx.notify();
    }

    /* ---------- 其他操作 ---------- */

    /// 按了「啟用快捷鍵」。存著的組合不變；啟用時別的群組已經用了同一組就維持沒勾。
    fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        let result = self.session.update(cx, |session, cx| {
            let on = !session.is_hotkey_enabled(&self.group);
            session.set_hotkey_enabled(&self.group, on, cx)
        });
        self.show_result(result, cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = self.session.update(cx, |session, cx| session.set_hotkey(&self.group, None, cx));
        self.show_result(result, cx);
        // 清除後這顆按鈕就不在了，焦點交給欄位；只是移過去，不開始錄製。
        self.field_focus.focus(window, cx);
    }

    /// 錄製中只取消錄製，否則關閉彈窗。錄製時按鍵都被攔截收走，到不了這裡；攔截還沒裝好的那一瞬間才會。
    fn on_escape(&mut self, is_held: bool, cx: &mut Context<Self>) {
        // 取消錄製的那個 Esc 還按著時不關閉。Windows 沒看過被攔下的那一次按下，第一次重複不會標成重複，所以看離取消多久。
        let is_first_repeat = self.cancelled.take().is_some_and(|at| at.elapsed() < FIRST_REPEAT);
        if self.is_recording() {
            self.stop_recording(cx);
        } else if !is_held && !is_first_repeat {
            cx.emit(HotkeyBoxEvent::Closed);
        }
    }

    /* ---------- 畫面 ---------- */

    /// 停用時欄位變淡，但是仍然可以按；錄製中一律看得清楚。
    pub fn field_opacity(&self, cx: &App) -> f32 {
        if self.is_recording() || self.session.read(cx).is_hotkey_enabled(&self.group) { 1. } else { 0.5 }
    }

    /// 平常顯示存著的組合，按一下（或按 Enter、空白鍵）開始錄製。
    fn field(&self, hotkey: Option<Hotkey>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
        let toggle = Rc::new(cx.listener(|this: &mut Self, _: &(), window, cx| this.toggle_recording(window, cx)));
        let by_tool = toggle.clone();
        div()
            .id("hotkey-field")
            .test_support()
            .role(Role::Button)
            .aria_label(texts.hotkey())
            .aria_value(value)
            .when(is_recording, |field| field.aria_description(texts.hotkey_esc_cancels()))
            .track_focus(&self.field_focus)
            .flex_1()
            .min_w_0()
            .min_h(px(34.))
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
            .opacity(self.field_opacity(cx))
            .cursor_pointer()
            // 錄製中外框一直是強調色，不換成焦點框。
            .when(!is_recording, |field| field.hover(move |style| style.bg(colors.hover)).focus_visible(move |style| style.border_color(colors.text)))
            // 按下就算，不等放開：用 Enter 開始時，放開 Enter 不能又當成按了一次。
            .on_mouse_down(MouseButton::Left, move |_, window, cx| toggle(&(), window, cx))
            .on_a11y_action(accesskit::Action::Click, move |_, window, cx| by_tool(&(), window, cx))
            // 不能取得焦點的空白處也算，那裡按了焦點不會動。
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let is_press = matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.keystroke.modifiers.modified();
                // 按著不放的重複不算，錄製結束時還按著才不會又開始一次。
                if is_press && !event.is_held && !this.is_recording() {
                    cx.stop_propagation();
                    this.start_recording(window, cx);
                }
            }))
            .children(caps)
            .children(prompt)
            .children(escape)
            .children(empty)
    }

    /// 欄位下方的說明，一句一行。
    fn notes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let session = self.session.read(cx);
        let (unavailable, unreached) = (session.hotkey_is_unavailable(&self.group), session.hotkeys_unreached());
        // 存著的組合和別的群組重複而無效；錄製中不說，才不會像是在說剛按的那一組。
        let taken = session.hotkey_taken_by(&self.group).filter(|_| !self.is_recording());
        // 常駐程式沒在執行時快捷鍵沒有作用。
        let needs_auto_start = session.hotkey(&self.group).is_some() && !self.auto_start_on;
        let danger = cx.theme().danger;
        let warning = |id: &'static str, text: String| style::readable(id, text).text_size(px(12.)).line_height(px(18.)).text_color(danger);
        let refused = match &self.note {
            Some(HotkeyNote::Refused(refusal)) => Some(match refusal {
                Refusal::NeedsTwoModifiers => texts.hotkey_needs_two_modifiers(),
                Refusal::NeedsCtrlOrAlt => texts.hotkey_needs_ctrl_or_alt(),
                Refusal::AltF4 => texts.hotkey_alt_f4(),
                Refusal::UnsupportedKey => texts.hotkey_only_these_keys(),
                Refusal::WinKey => texts.hotkey_no_win(),
                Refusal::UsedBy(owner) => texts.hotkey_used_by(owner),
            }),
            Some(HotkeyNote::CannotRecord) => Some(texts.hotkey_cannot_record()),
            None => taken.map(|owner| texts.hotkey_used_by(&owner)),
        };
        let auto_start = needs_auto_start.then(|| {
            let open = Button::new("hotkey-open-general")
                .outline()
                .small()
                .flex_none()
                .label(texts.hotkey_open_general())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(HotkeyBoxEvent::GeneralRequested)));
            // 按鈕放在文字下面：彈窗不寬，放在右邊的話文字會擠成很多行。
            let note = style::small_readable("hotkey-auto-start", texts.hotkey_needs_auto_start(), cx);
            div().flex().flex_col().items_start().gap(px(6.)).child(note).child(open)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(refused.map(|text| warning("hotkey-refused", text)))
            .children(unavailable.then(|| warning("hotkey-unavailable", texts.hotkey_unavailable())))
            .children(unreached.then(|| style::small_readable("hotkey-unreached", texts.hotkey_not_sent(), cx)))
            .children(auto_start)
    }
}

impl Render for HotkeyBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let session = self.session.read(cx);
        let name = session.groups().iter().find(|group| group.id == self.group).map(|group| group.name.clone()).unwrap_or_default();
        let (hotkey, enabled) = (session.stored_hotkey(&self.group), session.is_hotkey_enabled(&self.group));
        let heading = texts.hotkey_for(&name);
        let enable = style::check_box("hotkey-enable", texts.hotkey_enable(), enabled, &self.enable_focus, cx).child(texts.hotkey_enable());
        let enable = style::on_press(enable, cx.listener(|this, _, _, cx| this.toggle_enabled(cx)));
        let clear = (hotkey.is_some() && !self.is_recording()).then(|| {
            icon_button("hotkey-clear", texts.clear_hotkey(), texts.clear_hotkey(), glyph('\u{E711}'))
                .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx)))
        });
        let footer = div().border_t_1().border_color(colors.divider).px(px(16.)).py(px(12.)).flex().justify_end().child(
            Button::new("hotkey-done").primary().label(texts.finish()).on_click(cx.listener(|_, _, _, cx| cx.emit(HotkeyBoxEvent::Closed))),
        );
        let panel = style::floating(cx)
            .id("hotkey-box")
            .test_support()
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .w(px(380.))
            .m(px(12.))
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(style::readable("hotkey-title", heading).truncate()))
                    // 勾選框只有文字那麼寬，旁邊的空白不算按到它。
                    .child(div().flex().child(enable))
                    .child(div().flex().items_center().gap(px(4.)).child(self.field(hotkey, cx)).children(clear))
                    .child(self.notes(cx)),
            )
            .child(footer);
        // 按變暗的背景時焦點會到最外層，所以 Esc 在這一層收。
        overlay(cx)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.on_escape(event.is_held, cx);
                }
            }))
            .capture_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| {
                if event.keystroke.key == "escape" {
                    this.cancelled = None;
                }
            }))
            .child(panel)
            .focus_trap("hotkey-trap", &self.trap)
    }
}
