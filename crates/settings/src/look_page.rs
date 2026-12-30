//! 外觀頁：選布局、風格、動畫手感與主題，選了就存，並在旁邊播給使用者看。

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::language::LanguageChoice;
use taskbarpop_core::safe_file;
use taskbarpop_core::settings::{Change, Feel, LayoutKind, Settings, Style, Theme, WhenRunning};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::error_log;

use crate::look_settings::{LookChanged, LookSettings};
use crate::preview::{self, Preview};
use crate::session::{Event, Notice, Session};
use crate::style::{self, Colors, glyph_text, small};
use crate::worker::Worker;

/// 一欄選項：給輔助工具的編號、標題、每一項的標題與說明。
type Field = (&'static str, String, Vec<(String, String)>);

pub struct LookPage {
    session: Entity<Session>,
    look: Entity<LookSettings>,
    pub preview: Entity<Preview>,
    shown: Settings,
    /// 每一欄選項的焦點，順序和 fields 相同。
    focus: [Vec<FocusHandle>; 4],
    /// 上次重畫時焦點在哪一欄的哪一項，移動了才捲。
    focused: Option<(usize, usize)>,
    scroll: ScrollHandle,
    visible: bool,
    saving: bool,
}

impl EventEmitter<Notice> for LookPage {}

/// 只有這一頁會用到的設定；換語言、改了點開著的 App 時要做什麼或展開後的顯示選項都不會變，預覽才不會重畫或重播。
fn only_look(settings: Settings) -> Settings {
    Settings {
        language: LanguageChoice::System,
        when_running: WhenRunning::Switch,
        auto_update: Default::default(),
        collapse_on_leave: Default::default(),
        show_names: Default::default(),
        show_dots: Default::default(),
        show_hint: Default::default(),
        ..settings
    }
}

impl LookPage {
    pub fn new(session: Entity<Session>, look: Entity<LookSettings>, shell: Worker, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&session, |page, _, event, cx| {
            if matches!(event, Event::Changed | Event::IconsChanged) {
                page.refresh(cx);
            }
        })
        .detach();
        cx.subscribe(&look, |page, _, _: &LookChanged, cx| {
            // 自己存檔時由 save 處理，預覽才不會重播兩次。
            let now = only_look(page.look.read(cx).current());
            if !page.saving && now != page.shown {
                page.shown = now;
                page.show_preview(true, cx);
            }
        })
        .detach();
        let shown = only_look(look.read(cx).current());
        let counts = [LayoutKind::ALL.len(), Style::ALL.len(), Feel::ALL.len(), Theme::ALL.len()];
        let focus = counts.map(|count| (0..count).map(|_| cx.focus_handle()).collect());
        Self { session, look, preview: cx.new(|_| Preview::new(shell)), shown, focus, focused: None, scroll: ScrollHandle::new(), visible: false, saving: false }
    }

    /// 切換到這一頁時呼叫，預覽會播一次。
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.saving = true;
        self.look.update(cx, |look, cx| look.reload(cx));
        self.visible = true;
        self.finish_saving(cx);
    }

    pub fn leave(&mut self) {
        self.visible = false;
    }

    /// 群組或系統的深淺色可能變了；都沒變就不動。
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.show_preview(false, cx);
    }

    /// 自訂圖示的檔案可能剛放回來；這一頁正開著時馬上重新載入，不重播。
    pub fn forget_custom(&mut self, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, _| preview.forget_custom());
        self.refresh(cx);
    }

    fn save(&mut self, change: Change, cx: &mut Context<Self>) {
        self.saving = true;
        if let Err(error) = self.look.update(cx, |look, cx| look.save(change, cx)) {
            cx.emit(Notice::new(Texts::current().not_saved(&safe_file::reason(&error))));
            error_log::write(error);
        }
        self.finish_saving(cx);
    }

    /// 沒存成時回到檔案的內容；其他欄可能剛在別處改過，也一起更新。設定變動的通知在這次更新之後才會送到。
    fn finish_saving(&mut self, cx: &mut Context<Self>) {
        self.saving = false;
        self.shown = only_look(self.look.read(cx).current());
        self.show_preview(true, cx);
    }

    fn show_preview(&mut self, play: bool, cx: &mut Context<Self>) {
        cx.notify();
        if !self.visible {
            return;
        }
        let session = self.session.read(cx);
        let group = session.selected().filter(|g| !g.items.is_empty()).or_else(|| session.groups().iter().find(|g| !g.items.is_empty()));
        let (group, settings) = (group.cloned(), self.shown);
        self.preview.update(cx, |preview, cx| preview.show(group, settings, play, cx));
    }

    fn choose(&mut self, field: usize, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus[field][at].focus(window, cx);
        if self.chosen(field) != at {
            let change = match field {
                0 => Change::Layout(LayoutKind::ALL[at]),
                1 => Change::Style(Style::ALL[at]),
                2 => Change::Feel(Feel::ALL[at]),
                _ => Change::Theme(Theme::ALL[at]),
            };
            self.save(change, cx);
        }
    }

    /// 用鍵盤把焦點移到別的選項時，把那一欄捲進畫面；一般的元件拿到焦點時不會自己捲。
    /// 用滑鼠點的不捲，不然放開時指著的已經不是按下的那一項。
    fn reveal_focused(&mut self, window: &Window) {
        let mut fields = self.focus.iter().enumerate();
        let focused = fields.find_map(|(field, options)| Some((field, options.iter().position(|focus| focus.is_focused(window))?)));
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        if let Some((field, _)) = focused.filter(|_| window.last_input_was_keyboard()) {
            self.scroll.scroll_to_item(field);
        }
    }

    fn chosen(&self, field: usize) -> usize {
        let at = match field {
            0 => LayoutKind::ALL.iter().position(|v| *v == self.shown.layout),
            1 => Style::ALL.iter().position(|v| *v == self.shown.style),
            2 => Feel::ALL.iter().position(|v| *v == self.shown.feel),
            _ => Theme::ALL.iter().position(|v| *v == self.shown.theme),
        };
        at.unwrap_or(0)
    }

    fn fields(texts: Texts) -> [Field; 4] {
        [
            (
                "layout",
                texts.layout(),
                vec![(texts.layout_arc(), texts.layout_arc_hint()), (texts.layout_grid(), texts.layout_grid_hint())],
            ),
            (
                "style",
                texts.style(),
                vec![
                    (texts.style_circle(), texts.style_circle_hint()),
                    (texts.style_fan(), texts.style_fan_hint()),
                    (texts.style_bare(), texts.style_bare_hint()),
                ],
            ),
            (
                "feel",
                texts.feel(),
                vec![
                    (texts.feel_smooth(), texts.feel_smooth_hint()),
                    (texts.feel_soft(), texts.feel_soft_hint()),
                    (texts.feel_bouncy(), texts.feel_bouncy_hint()),
                ],
            ),
            (
                "theme",
                texts.theme(),
                vec![
                    (texts.use_system_setting(), texts.theme_system_hint()),
                    (texts.theme_light(), texts.theme_light_hint()),
                    (texts.theme_dark(), texts.theme_dark_hint()),
                ],
            ),
        ]
    }

    fn option(&self, field: usize, id: &'static str, at: usize, (title, hint): (String, String), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (colors, checked, count) = (Colors::of(cx), self.chosen(field) == at, self.focus[field].len());
        let dot = div()
            .flex_none()
            .size(px(16.))
            .mt(px(2.))
            .rounded_full()
            .border_1()
            .border_color(if checked { colors.accent } else { colors.secondary })
            .when(checked, |this| {
                this.bg(colors.accent).flex().items_center().justify_center().child(div().size(px(8.)).rounded_full().bg(colors.on_accent))
            });
        style::on_press(div().id((id, at)).test_support(), cx.listener(move |page, _, window, cx| page.choose(field, at, window, cx)))
            .role(Role::RadioButton)
            .aria_label(title.clone())
            .aria_description(hint.clone())
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .track_focus(&self.focus[field][at].clone().tab_stop(checked))
            .flex()
            .gap(px(10.))
            .px(px(12.))
            .py(px(9.))
            .mb(px(6.))
            .rounded(px(6.))
            .bg(colors.card)
            .border_1()
            .border_color(if checked { colors.accent } else { colors.card_border })
            .hover(move |style| style.bg(colors.hover))
            .focus_visible(move |style| style.border_color(colors.text))
            .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
                // 單選的習慣是方向鍵到底後繞回另一端。
                let to = match event.keystroke.key.as_str() {
                    "up" | "left" => (at + count - 1) % count,
                    "down" | "right" => (at + 1) % count,
                    _ => return,
                };
                cx.stop_propagation();
                page.choose(field, to, window, cx);
            }))
            .child(dot)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().id("title").test_support().child(title))
                    .child(div().id("hint").test_support().child(small(hint, cx))),
            )
    }
}

impl Render for LookPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.reveal_focused(window);
        let texts = Texts::current();
        let fields = Self::fields(texts).into_iter().enumerate().map(|(field, (id, title, options))| {
            let options: Vec<_> = options.into_iter().enumerate().map(|(at, option)| self.option(field, id, at, option, cx)).collect();
            let heading = div().font_weight(FontWeight::SEMIBOLD).mb(px(6.)).child(title.clone());
            div().mb(px(14.)).child(heading).child(div().id(id).role(Role::RadioGroup).aria_label(title).children(options))
        });
        let fields: Vec<_> = fields.collect();
        // 每一欄都要直接放在捲動的元件裡，scroll_to_item 才找得到。
        let list = div().id("options").size_full().pr(px(12.)).overflow_y_scroll().track_scroll(&self.scroll).children(fields);
        let options = div().relative().flex_1().min_w(px(210.)).h_full().child(list).vertical_scrollbar(&self.scroll);
        let options = options.id("options-area").test_support();
        let again = Button::new("play-again")
            .outline()
            .mt(px(10.))
            .accessibility_label(texts.play_again())
            .child(glyph_text('\u{E768}', texts.play_again()))
            .on_click(cx.listener(|page, _, _, cx| page.show_preview(true, cx)));
        let side = div()
            .w(px(preview::WIDTH * preview::zoom(window)))
            .flex_none()
            .child(div().font_weight(FontWeight::SEMIBOLD).mb(px(6.)).child(texts.preview()))
            .child(div().id("preview").test_support().child(self.preview.clone()))
            .child(div().flex().child(again));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(style::page_title(texts.appearance_page()))
            .child(div().flex_1().min_h_0().flex().gap(px(16.)).child(options).child(side))
    }
}
