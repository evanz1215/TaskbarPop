//! 加入網站的面板，蓋在設定視窗上：網址、名稱與圖示三欄，後兩欄可以不填。

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, FocusTrapElement};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::texts::Texts;

use crate::outside::{Choose, Outside};
use crate::picker::overlay;
use crate::site::{self, Problem};
use crate::style::{self, Colors, glyph, icon_button};

/// 要加入的網站。
pub struct Site {
    /// 名稱沒填時已經換成網站的名稱。
    pub item: Item,
    /// 使用者選的圖片；None 時之後試著抓網站的圖示。
    pub icon: Option<PathBuf>,
}

/// 面板關閉了；取消時是 None。
pub struct SiteClosed(pub Option<Site>);

pub struct SiteBox {
    group: Group,
    outside: Outside,
    address: Entity<InputState>,
    name: Entity<InputState>,
    icon: Option<PathBuf>,
    /// 正在選圖片；面板先關掉時對話框還開著，所以由視窗記著。
    browsing: Rc<Cell<bool>>,
    focus: FocusHandle,
}

impl EventEmitter<SiteClosed> for SiteBox {}

impl SiteBox {
    pub fn new(group: Group, outside: Outside, browsing: Rc<Cell<bool>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| InputState::new(window, cx));
        let name = cx.new(|cx| InputState::new(window, cx));
        address.update(cx, |address, cx| address.focus(window, cx));
        for input in [&address, &name] {
            cx.subscribe(input, |site_box: &mut Self, input, event, cx| match event {
                InputEvent::Change => cx.notify(),
                // 選字途中的 Enter 是確定選字。
                InputEvent::PressEnter { .. } if !input.read(cx).is_composing() => site_box.add(cx),
                _ => {}
            })
            .detach();
        }
        Self { group, outside, address, name, icon: None, browsing, focus: cx.focus_handle() }
    }

    pub fn group_id(&self) -> &str {
        &self.group.id
    }

    /// 要存的網址，或不能加入的原因。
    fn checked(&self, cx: &App) -> Result<String, Problem> {
        site::address(&self.address.read(cx).value())
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Ok(address) = self.checked(cx) else { return };
        let typed = self.name.read(cx).value();
        let name = if typed.trim().is_empty() { site::name(&address) } else { typed.trim().to_string() };
        cx.emit(SiteClosed(Some(Site { item: Item::path(&name, &address), icon: self.icon.clone() })));
    }

    fn choose_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.browsing.replace(true) {
            return;
        }
        let (chosen, browsing) = ((self.outside.choose)(Choose::Image, window, cx), self.browsing.clone());
        cx.spawn(async move |this, cx| {
            let files = chosen.await;
            browsing.set(false);
            let _ = this.update(cx, |site_box, cx| {
                if let Some(file) = files.into_iter().next() {
                    site_box.icon = Some(file);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SiteBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let checked = self.checked(cx);
        let problem = match checked {
            Ok(_) | Err(Problem::Empty) => None,
            Err(Problem::NotWeb) => Some(texts.site_not_web()),
            Err(Problem::Invalid) => Some(texts.site_address_invalid()),
            Err(Problem::TooLong) => Some(texts.site_address_too_long(site::MAX_LENGTH as i32)),
        };
        let label = |id: &'static str, text: String| div().mb(px(4.)).child(style::readable(id, text));
        let problem = problem.map(|problem| {
            style::readable("site-problem", problem).mt(px(4.)).text_size(px(12.)).line_height(px(18.)).text_color(cx.theme().danger)
        });
        let address = div()
            .child(label("site-address-label", texts.site_address()))
            .child(Input::new(&self.address).id("site-address").aria_label(texts.site_address()))
            .children(problem);
        let name = div()
            .mt(px(14.))
            .child(label("site-name-label", texts.site_name()))
            .child(Input::new(&self.name).id("site-name").aria_label(texts.site_name()))
            .child(div().mt(px(4.)).child(style::small_readable("site-name-hint", texts.site_name_hint(), cx)));
        let chosen = self.icon.as_ref().map(|file| file.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let remove = chosen.is_some().then(|| {
            icon_button("site-icon-remove", texts.remove_image(), texts.remove_image(), glyph('\u{E711}')).on_click(cx.listener(|site_box, _, _, cx| {
                site_box.icon = None;
                cx.notify();
            }))
        });
        let icon = div()
            .mt(px(14.))
            .child(label("site-icon-label", texts.site_icon()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("site-icon")
                            .outline()
                            .label(texts.choose_image())
                            .on_click(cx.listener(|site_box, _, window, cx| site_box.choose_icon(window, cx))),
                    )
                    .children(chosen.map(|file| div().flex_1().min_w_0().child(style::readable("site-icon-file", file).truncate())))
                    .children(remove),
            )
            .child(div().mt(px(4.)).child(style::small_readable("site-icon-hint", texts.site_icon_hint(), cx)));
        let footer = div()
            .border_t_1()
            .border_color(colors.divider)
            .px(px(16.))
            .py(px(12.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("site-cancel").outline().label(texts.cancel()).on_click(cx.listener(|_, _, _, cx| cx.emit(SiteClosed(None)))))
            .child(
                Button::new("site-add")
                    .primary()
                    .label(texts.add())
                    .disabled(checked.is_err())
                    .on_click(cx.listener(|site_box, _, _, cx| site_box.add(cx))),
            );
        let heading = texts.add_site_to(&self.group.name);
        let panel = style::floating(cx)
            .id("site-box")
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .w(px(440.))
            .m(px(12.))
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(|site_box, event: &KeyDownEvent, _, cx| {
                // 注音選字時，Esc 是取消選字。
                let composing = [&site_box.address, &site_box.name].iter().any(|input| input.read(cx).is_composing());
                if event.keystroke.key == "escape" && !composing {
                    cx.stop_propagation();
                    cx.emit(SiteClosed(None));
                }
            }))
            .child(
                div()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(14.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).mb(px(12.)).child(style::readable("site-title", heading).truncate()))
                    .child(address)
                    .child(name)
                    .child(icon),
            )
            .child(footer);
        overlay(cx).child(panel).focus_trap("site-trap", &self.focus)
    }
}
