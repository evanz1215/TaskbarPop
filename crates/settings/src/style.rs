//! 設定視窗的顏色與共用的小元件，照 Windows 11 的樣式。

use std::rc::Rc;
use std::sync::OnceLock;

use gpui_kit::base::{ObservedElement, TestSupportExt};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::settings::Theme as Choice;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::appearance;
use windows::Win32::Foundation::HWND;

use crate::window_handle;

/// 工作列上的群組圖示固定用這個底色，深淺色都一樣。
pub const TILE: u32 = 0x2C2C2C;
const LIGHT_BACKGROUND: u32 = 0xF3F3F3;
const DARK_BACKGROUND: u32 = 0x202020;

/// 測試時可以用識別碼找到的元件；平常就是原本的元件。
pub type Observed = ObservedElement<Stateful<Div>>;

#[derive(Clone, Copy)]
pub struct Colors {
    pub background: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub card: Hsla,
    pub card_border: Hsla,
    pub divider: Hsla,
    /// 滑鼠移上去時的底色。
    pub hover: Hsla,
    /// 蓋在其他內容上的面板，不能透明。
    pub panel: Hsla,
    pub panel_border: Hsla,
}

fn color(value: u32) -> Hsla {
    rgba(value).into()
}

/// 強調色配上底色要看得清楚，所以深色時調亮、淺色時調暗。
fn accent(argb: u32, dark: bool) -> Hsla {
    let mut color: Hsla = rgb(argb & 0xFF_FFFF).into();
    color.l = if dark { color.l.max(0.62) } else { color.l.min(0.40) };
    color
}

impl Colors {
    pub fn of(cx: &App) -> Self {
        let theme = cx.theme();
        let pick = |light, dark| color(if theme.is_dark() { dark } else { light });
        Self {
            background: theme.background,
            text: theme.foreground,
            secondary: theme.muted_foreground,
            accent: theme.primary,
            on_accent: theme.primary_foreground,
            card: pick(0xFFFFFFB3, 0xFFFFFF0D),
            card_border: theme.border,
            divider: pick(0x0000000F, 0xFFFFFF15),
            hover: pick(0x0000000A, 0xFFFFFF0F),
            panel: theme.popover,
            panel_border: pick(0x75757566, 0x75757566),
        }
    }
}

/// 照使用者選的主題與 Windows 的強調色設定所有元件的顏色。window 是設定視窗的代號，測試時沒有。
pub fn apply(choice: Choice, window: Option<isize>, cx: &mut App) {
    GLYPH_FAMILY.get_or_init(|| glyph_family(&cx.text_system().all_font_names()));
    let dark = appearance::is_dark_window(choice);
    if let Some(window) = window {
        window_handle::color_title_bar(HWND(window as _), dark, if dark { DARK_BACKGROUND } else { LIGHT_BACKGROUND });
    }
    let accent = accent(appearance::theme(choice).accent, dark);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |theme| {
        let pick = |light, dark_value| color(if dark { dark_value } else { light });
        let c = &mut theme.colors;
        c.background = pick(LIGHT_BACKGROUND << 8 | 0xFF, DARK_BACKGROUND << 8 | 0xFF);
        c.foreground = pick(0x000000E4, 0xFFFFFFFF);
        c.muted_foreground = pick(0x0000009E, 0xFFFFFFC5);
        c.border = pick(0x00000019, 0xFFFFFF19);
        c.input = pick(0x00000040, 0xFFFFFF40);
        c.popover = pick(0xFFFFFFFF, 0x2C2C2CFF);
        c.popover_foreground = c.foreground;
        c.primary = accent;
        c.primary_hover = accent.opacity(0.9);
        c.primary_active = accent.opacity(0.8);
        c.primary_foreground = pick(0xFFFFFFFF, 0x000000FF);
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.button = pick(0xFFFFFFB3, 0xFFFFFF0F);
        c.button_foreground = c.foreground;
        c.button_hover = pick(0xF9F9F980, 0xFFFFFF15);
        c.button_active = pick(0xF9F9F94D, 0xFFFFFF08);
        c.accent = pick(0x0000000A, 0xFFFFFF0F);
        c.accent_foreground = c.foreground;
        c.ring = accent;
        c.link = accent;
        c.link_hover = accent;
        c.link_active = accent;
        c.switch = pick(0x00000072, 0xFFFFFF60);
        c.switch_thumb = pick(0xFFFFFFFF, 0xFFFFFFFF);
        c.selection = accent.opacity(0.35);
        c.caret = c.foreground;
        theme.radius = px(4.);
        theme.radius_lg = px(8.);
        theme.font_family = Texts::current().0.font().unwrap_or(".SystemUIFont").into();
    });
    cx.refresh_windows();
}

/// Windows 11 的圖示字型。
const FLUENT_ICONS: &str = "Segoe Fluent Icons";
/// Windows 10 就有的圖示字型；這裡用到的圖示在兩種字型的編號相同。
const MDL2_ASSETS: &str = "Segoe MDL2 Assets";

/// 這台電腦要用的圖示字型，第一次套用樣式時選好，之後都用同一個。
static GLYPH_FAMILY: OnceLock<&'static str> = OnceLock::new();

/// 從電腦上有的字型裡選圖示字型。Windows 10 沒有新的那一種，直接用舊的當主要字型，不靠備用字型。
fn glyph_family<S: AsRef<str>>(installed: &[S]) -> &'static str {
    if installed.iter().any(|name| name.as_ref().eq_ignore_ascii_case(FLUENT_ICONS)) { FLUENT_ICONS } else { MDL2_ASSETS }
}

/// Windows 的圖示字型畫的小圖示。
pub fn glyph(symbol: char) -> Div {
    div().flex_none().text_size(px(16.)).line_height(px(16.)).font(glyph_font()).child(symbol.to_string())
}

/// 還沒選過（樣式還沒套用）時用每一版 Windows 都有的那一種。
fn glyph_font() -> Font {
    font(GLYPH_FAMILY.get().copied().unwrap_or(MDL2_ASSETS))
}

/// 輔助工具也讀得到的文字；只寫 `child(文字)` 的它們看不見。這種元件的名稱取自 value，不是 label。
pub fn readable(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Observed {
    let text = text.into();
    div().id(id).test_support().role(Role::Label).aria_value(text.clone()).child(text)
}

pub fn small_readable(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> Observed {
    let text = text.into();
    div().id(id).test_support().role(Role::Label).aria_value(text.clone()).child(small(text, cx))
}

pub fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(18.)).text_color(cx.theme().muted_foreground).child(text.into())
}

/// 畫面上的一段字，測試可以用識別碼找到。沒有角色，所以輔助工具不讀它：包著它的元件要把同樣的話放進自己的名稱、值或說明。
pub fn shown(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Observed {
    let text = text.into();
    div().id(id).test_support().aria_value(text.clone()).child(text)
}

/// 鍵盤上的一個鍵，例如 Ctrl；和 shown 一樣只給人看、給測試找。
pub fn keycap(id: impl Into<ElementId>, name: impl Into<SharedString>, cx: &App) -> Observed {
    let colors = Colors::of(cx);
    shown(id, name)
        .flex_none()
        .h(px(22.))
        .min_w(px(22.))
        .px(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_b_2()
        .border_color(colors.card_border)
        .bg(colors.hover)
        .text_size(px(12.))
        .line_height(px(16.))
}

pub fn page_title(text: String) -> impl IntoElement {
    div()
        .id("page-title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(text.clone())
        .text_size(px(24.))
        .line_height(px(32.))
        .font_weight(FontWeight::SEMIBOLD)
        .mb(px(12.))
        .child(text)
}

/// 頁面裡一段設定的小標題。
pub fn section_title(id: &'static str, text: String) -> Observed {
    div()
        .id(id)
        .test_support()
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(text.clone())
        .font_weight(FontWeight::SEMIBOLD)
        .mb(px(6.))
        .child(text)
}

/// 一列設定：左邊是名稱與說明，右邊是控制項。
pub fn row(title: String, hint: Option<String>, control: impl IntoElement, cx: &App) -> Observed {
    let id = SharedString::from(format!("row-{title}"));
    // 標題是右邊控制項的名稱，已經讀得到。
    let hint = hint.map(|hint| small_readable(SharedString::from(format!("hint-{title}")), hint, cx));
    let text = div().flex_1().min_w_0().child(div().id("title").test_support().child(title)).children(hint);
    let content = card(cx).rounded(px(6.)).mb(px(6.)).px(px(16.)).py(px(14.)).flex().items_center().gap(px(14.));
    content.child(text).child(div().id("control").test_support().flex_none().child(control)).id(id).test_support()
}

/// 左邊有「開啟／關閉」文字的開關。
pub fn switch(id: &'static str, name: String, on: bool, cx: &App) -> (Switch, Div) {
    let texts = Texts::current();
    let state = div().text_color(cx.theme().foreground).child(if on { texts.on() } else { texts.off() });
    (Switch::new(id).accessibility_label(name).checked(on), div().flex().flex_none().items_center().gap(px(10.)).child(state))
}

pub fn card(cx: &App) -> Div {
    let colors = Colors::of(cx);
    div().bg(colors.card).border_1().border_color(colors.card_border).rounded(px(8.))
}

pub fn floating(cx: &App) -> Div {
    let colors = Colors::of(cx);
    div().bg(colors.panel).border_1().border_color(colors.panel_border).rounded(px(8.)).shadow_lg()
}

/// 只有圖示、沒有底色的按鈕；label 是給輔助工具的名稱。
pub fn icon_button(id: impl Into<ElementId>, label: String, tooltip: String, content: impl IntoElement) -> Button {
    Button::new(id).ghost().w(px(32.)).h(px(32.)).p_0().accessibility_label(label).tooltip(tooltip).child(content)
}

/// 帶有圖示的文字按鈕。
pub fn glyph_text(symbol: char, text: String) -> impl IntoElement {
    div().flex().items_center().gap(px(8.)).child(glyph(symbol)).child(text)
}

/// 清單裡可以用上下鍵選的一項。焦點框和選取的樣子分開。
pub fn option(id: impl Into<ElementId>, label: String, at: usize, count: usize, selected: bool, focus: &FocusHandle, cx: &App) -> Observed {
    let colors = Colors::of(cx);
    div()
        .id(id)
        .test_support()
        .role(Role::ListBoxOption)
        .aria_label(label)
        .aria_selected(selected)
        .aria_position_in_set(at + 1)
        .aria_size_of_set(count)
        .track_focus(&focus.clone().tab_stop(selected))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(colors.text))
        .when(selected, |this| this.bg(colors.hover))
        .hover(move |style| style.bg(colors.hover))
}

/// 上下鍵、Home 與 End 要移到哪一項。
pub fn moved(key: &str, at: usize, count: usize) -> Option<usize> {
    let to = match key {
        "up" => at.saturating_sub(1),
        "down" => (at + 1).min(count.saturating_sub(1)),
        "home" => 0,
        "end" => count.saturating_sub(1),
        _ => return None,
    };
    Some(to)
}

/// 焦點由呼叫的人管理的勾選方塊，後面接著內容；內建的勾選方塊不能指定焦點。
/// 能不能用 Tab 到，由 focus 自己的 tab_stop 決定；元件上的 tab_stop 對指定了 focus 的不起作用。
pub fn check_box(id: impl Into<ElementId>, label: String, checked: bool, focus: &FocusHandle, cx: &App) -> Observed {
    let colors = Colors::of(cx);
    let mark = div()
        .flex_none()
        .size(px(18.))
        .rounded(px(4.))
        .border_1()
        .border_color(if checked { colors.accent } else { colors.secondary })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |this| this.bg(colors.accent).text_color(colors.on_accent).child(glyph('\u{E73E}').text_size(px(12.)).line_height(px(12.))));
    div()
        .id(id)
        .test_support()
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .track_focus(focus)
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(4.))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(colors.text))
        .child(mark)
}

/// 按下時要做的事。畫面元件處理輔助工具的「按下」時是模擬滑鼠點，捲到看不見的地方就點不到，所以另外直接處理。
pub fn on_press(element: Observed, press: impl Fn(&(), &mut Window, &mut App) + 'static) -> Observed {
    let press = Rc::new(press);
    let by_tool = press.clone();
    element
        .on_click(move |_, window, cx| press(&(), window, cx))
        .on_a11y_action(accesskit::Action::Click, move |_, window, cx| by_tool(&(), window, cx))
}

#[cfg(test)]
mod tests {
    use super::glyph_family;

    #[test]
    fn 有新的圖示字型就用新的() {
        assert_eq!(glyph_family(&["Segoe UI", "Segoe MDL2 Assets", "Segoe Fluent Icons"]), "Segoe Fluent Icons");
    }

    #[test]
    fn 只有舊的圖示字型就直接用舊的() {
        assert_eq!(glyph_family(&["Segoe UI", "Segoe MDL2 Assets", "Segoe UI Symbol"]), "Segoe MDL2 Assets");
    }

    #[test]
    fn 兩種圖示字型都沒有仍指定舊的() {
        assert_eq!(glyph_family(&["Segoe UI", "Arial"]), "Segoe MDL2 Assets");
        assert_eq!(glyph_family::<String>(&[]), "Segoe MDL2 Assets");
    }

    #[test]
    fn 字型名稱不分大小寫且要整個相同() {
        assert_eq!(glyph_family(&[String::from("segoe fluent icons")]), "Segoe Fluent Icons");
        assert_eq!(glyph_family(&["Segoe Fluent Icons Extra"]), "Segoe MDL2 Assets");
    }
}
