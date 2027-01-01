//! 關於頁：版本與檢查更新、自動更新、問題回報，以及專案與授權的連結。

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::settings::{AutoUpdate, Change};
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{paths, safe_file, version};
use taskbarpop_shell::auto_start::AutoStart;
use taskbarpop_shell::error_log;
use taskbarpop_update::state::{State, Status};

use crate::diagnostics::{self, Facts, Pinning, System};
use crate::files::Files;
use crate::look_settings::{LookChanged, LookSettings};
use crate::outside::{Open, Outside};
use crate::session::{Event, Notice, Session};
use crate::style::{self, switch};
use crate::update_look::UpdateLook;
use crate::watch::Watch;

pub struct AboutPage {
    session: Entity<Session>,
    files: Files,
    auto_start: AutoStart,
    look: Entity<LookSettings>,
    outside: Outside,
    /// 沒有更新功能時是 None。
    update_watch: Option<Watch>,
    update: State,
    /// 最近一次改變的狀態，輔助工具會唸；下載的百分比一直在變，不用每次都唸。
    announced: String,
    /// 正在等背景程式收下要求。
    sending: bool,
    update_button: FocusHandle,
    /// 按鈕停用時焦點在上面，可以再按時要放回來。
    focus_due: bool,
}

impl EventEmitter<Notice> for AboutPage {}

impl AboutPage {
    pub fn new(
        session: &Entity<Session>, files: Files, auto_start: AutoStart, look: Entity<LookSettings>, outside: Outside, cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(session, |page, _, event, cx| {
            if matches!(event, Event::Changed) {
                page.refresh(cx);
            }
        })
        .detach();
        cx.subscribe(&look, |page, _, _: &LookChanged, cx| page.refresh(cx)).detach();
        let this = cx.weak_entity();
        let refresh = move |cx: &mut App| {
            let _ = this.update(cx, |page: &mut Self, cx| page.refresh(cx));
        };
        let update_watch =
            files.update_state.as_ref().and_then(|path| Watch::file(path, cx, refresh).inspect_err(|error| error_log::write(error)).ok());
        let mut page = Self {
            session: session.clone(),
            files,
            auto_start,
            look,
            outside,
            update_watch,
            update: State::default(),
            announced: String::new(),
            sending: false,
            update_button: cx.focus_handle(),
            focus_due: false,
        };
        page.refresh(cx);
        page.announced.clear();
        page
    }

    /// 視窗關閉後不再更新。
    pub fn close(&mut self) {
        self.update_watch = None;
    }

    /// 照目前的檔案更新；記錄檔在不在是重畫時看的。
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_update();
        cx.notify();
    }

    /// 照背景程式寫的狀態更新；暫時讀不到時維持原樣，稍後再讀。
    fn refresh_update(&mut self) {
        let (Some(watch), Some(path)) = (&self.update_watch, &self.files.update_state) else { return };
        let (now, before) = (State::try_read(path), self.update.status);
        let readable = now.is_some();
        if let Some(now) = now {
            self.update = now.if_writer_is_gone();
        }
        // 安裝檔與寫狀態的程序結束時，狀態檔不一定會變。
        if !readable || self.update.status == Status::Installing {
            watch.try_again_later();
        }
        if before != self.update.status {
            self.announced = UpdateLook::of(&self.update, true, Texts::current()).status;
        }
    }

    fn update_look(&self, cx: &App) -> UpdateLook {
        UpdateLook::of(&self.update, self.look.read(cx).current().auto_update == AutoUpdate::On, Texts::current())
    }

    fn switch_auto_update(&mut self, on: bool, cx: &mut Context<Self>) {
        let change = Change::AutoUpdate(if on { AutoUpdate::On } else { AutoUpdate::Off });
        if let Err(error) = self.look.update(cx, |look, cx| look.save(change, cx)) {
            cx.emit(Notice::new(Texts::current().not_saved(&safe_file::reason(&error))));
            error_log::write(error);
        }
        cx.notify();
    }

    fn open(&self, what: Open, cx: &mut Context<Self>) {
        let opened = (self.outside.open)(what, cx);
        cx.spawn(async move |this, cx| {
            if let Some(problem) = opened.await {
                let _ = this.update(cx, |_, cx| cx.emit(Notice::new(problem)));
            }
        })
        .detach();
    }

    /// 現在的診斷資訊；system 是向 Windows 與磁碟問來的部分。
    fn diagnostics(&self, system: &System, cx: &App) -> String {
        let session = self.session.read(cx);
        let pinning = match (session.can_put_on_taskbar(), session.pins_directly()) {
            (false, _) => Pinning::Manual,
            (true, true) => Pinning::Direct,
            (true, false) => Pinning::Request,
        };
        // 開關在一般頁，Windows 設定裡也能改，所以每次都重讀。
        let auto_start = self.auto_start.is_on().unwrap_or_else(|error| {
            error_log::write(error);
            false
        });
        diagnostics::text(&Facts {
            version: version::CURRENT,
            language: Texts::current().0,
            settings: self.look.read(cx).current(),
            pinning,
            groups: session.groups(),
            auto_start,
            can_update: self.files.update_state.is_some(),
            system,
        })
    }

    fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let system = (self.outside.describe_system)(cx);
        cx.spawn(async move |this, cx| {
            let system = system.await;
            let _ = this.update(cx, |page, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(page.diagnostics(&system, cx)));
                cx.emit(Notice::new(Texts::current().diagnostics_copied()));
            });
        })
        .detach();
    }

    fn on_update(&mut self, cx: &mut Context<Self>) {
        let (false, Some(request)) = (self.sending, self.update_look(cx).request) else { return };
        self.sending = true;
        cx.notify();
        let sent = (self.outside.send)(request, cx);
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |page, cx| {
                page.sending = false;
                cx.notify();
                // 送到之後的結果由背景程式寫進狀態檔。
                if !sent {
                    cx.emit(Notice::new(Texts::current().background_not_responding()));
                }
            });
        })
        .detach();
    }

    /// 按鈕停用過又可以按了，就把焦點放回來；使用者已經移到別處時不動。
    fn keep_focus(&mut self, works: bool, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.update_button.is_focused(window);
        if !works {
            self.focus_due |= focused;
        }
        if !self.focus_due || focused && !works {
            return;
        }
        let elsewhere = window.focused(cx).is_some() && !focused;
        if works && !elsewhere {
            self.update_button.focus(window, cx);
        }
        if works || elsewhere {
            self.focus_due = false;
        }
    }

    /// 沒有更新功能時只有版本。
    fn version_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let texts = Texts::current();
        let card = style::card(cx).rounded(px(6.)).mb(px(6.)).px(px(16.)).py(px(14.)).flex().items_center().gap(px(14.));
        let text = div().relative().flex_1().min_w_0().child(style::readable("version", texts.version_label(version::CURRENT)));
        if self.files.update_state.is_none() {
            return card.child(text);
        }
        let look = self.update_look(cx);
        let works = !self.sending && look.request.is_some();
        self.keep_focus(works, window, cx);
        let button = Button::new("update")
            .outline()
            .label(look.button)
            .disabled(!works)
            .track_focus(&self.update_button)
            .on_click(cx.listener(|page, _, _, cx| page.on_update(cx)));
        let link = look.link.map(|(text, address)| {
            let what = Open::Page(text.clone(), address);
            Button::new("update-link").link().p_0().h(px(18.)).label(text).on_click(cx.listener(move |page, _, _, cx| page.open(what.clone(), cx)))
        });
        let status = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(8.))
            // 一行放不下時要換行，不能疊到右邊的按鈕。
            .child(style::small_readable("update-status", look.status, cx).min_w_0())
            .children(link);
        let live = LiveRegion::new("update-live", self.announced.clone()).absolute().size(px(1.)).overflow_hidden().opacity(0.);
        card.child(text.child(status).child(live)).child(button)
    }

    fn auto_update_row(&self, cx: &mut Context<Self>) -> style::Observed {
        let texts = Texts::current();
        let on = self.look.read(cx).current().auto_update == AutoUpdate::On;
        let (update_switch, update_box) = switch("auto-update", texts.auto_update(), on, cx);
        let update_switch = update_switch.on_change(cx.listener(|page, on, _, cx| page.switch_auto_update(*on, cx)));
        style::row(texts.auto_update(), Some(texts.auto_update_hint()), update_box.child(update_switch), cx)
    }

    /// 按鈕有三顆，放不下一行時會換行，所以放在說明的下面。
    fn report_row(&self, cx: &mut Context<Self>) -> style::Observed {
        let texts = Texts::current();
        let title = texts.problem_reports();
        let id = SharedString::from(format!("row-{title}"));
        let hint = style::small_readable(SharedString::from(format!("hint-{title}")), texts.problem_reports_hint(), cx);
        let log = Button::new("open-log")
            .outline()
            .label(texts.open_log_file())
            .disabled(!paths::error_log_file().exists())
            .on_click(cx.listener(|page, _, _, cx| page.open(Open::ErrorLog, cx)));
        let copy = Button::new("copy-diagnostics")
            .outline()
            .label(texts.copy_diagnostics())
            .on_click(cx.listener(|page, _, _, cx| page.copy_diagnostics(cx)));
        let report = self.link_button("report-problem", texts.report_problem(), diagnostics::REPORT_PAGE, cx);
        let buttons = div().id("control").test_support().flex().flex_wrap().gap(px(8.)).child(log).child(copy).child(report);
        let text = div().min_w_0().child(div().id("title").test_support().child(title)).child(hint);
        let card = style::card(cx).rounded(px(6.)).mb(px(6.)).px(px(16.)).py(px(14.)).flex().flex_col().gap(px(10.));
        card.child(text).child(buttons).id(id).test_support()
    }

    fn project_row(&self, cx: &mut Context<Self>) -> style::Observed {
        let texts = Texts::current();
        let project = self.link_button("project-page", texts.project_page(), diagnostics::PROJECT_PAGE, cx);
        let license = self.link_button("license", texts.license(), diagnostics::LICENSE_PAGE, cx);
        style::row(texts.project_and_license(), None, div().flex().gap(px(8.)).child(project).child(license), cx).mb(px(0.))
    }

    /// 按下才用預設的瀏覽器打開網頁。
    fn link_button(&self, id: &'static str, text: String, address: &'static str, cx: &mut Context<Self>) -> Button {
        let what = Open::Page(text.clone(), address.into());
        Button::new(id).outline().label(text).on_click(cx.listener(move |page, _, _, cx| page.open(what.clone(), cx)))
    }
}

impl Render for AboutPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = self.version_row(window, cx).id("version-row").test_support();
        let auto_update = self.files.update_state.is_some().then(|| self.auto_update_row(cx));
        let rows = div().w_full().child(version).children(auto_update).child(self.report_row(cx)).child(self.project_row(cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(style::page_title(Texts::current().about_page()))
            .child(
                div()
                    .id("about-area")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("about").size_full().child(rows).overflow_y_scrollbar()),
            )
    }
}
