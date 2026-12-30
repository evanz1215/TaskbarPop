//! 一般頁：語言、開機時自動啟動、切換到已開的視窗、展開後的收合與顯示、打開捷徑資料夾與設定檔、更新、問題回報，以及匯出與匯入。

use std::io;
use std::path::Path;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, IndexPath};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::backup_file::{self, Backup};
use taskbarpop_core::language::{Language, LanguageChoice};
use taskbarpop_core::settings::{AutoUpdate, Change, CollapseOnLeave, Settings, Show, WhenRunning};
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{paths, safe_file, version};
use taskbarpop_shell::auto_start::{self, AutoStart};
use taskbarpop_shell::error_log;
use taskbarpop_update::state::{State, Status};

use crate::diagnostics::{self, Facts, Pinning, System};
use crate::files::Files;
use crate::look_settings::{LookChanged, LookSettings};
use crate::outside::{Choose, Open, Outside};
use crate::session::{Event, Notice, Session};
use crate::style;
use crate::update_look::UpdateLook;
use crate::watch::Watch;

/// 選好的匯入檔可以用，要請使用者確認。
pub struct ImportRequested {
    pub file: String,
    pub backup: Backup,
}

pub struct GeneralPage {
    session: Entity<Session>,
    files: Files,
    auto_start: AutoStart,
    look: Entity<LookSettings>,
    outside: Outside,
    languages: Entity<SelectState<Vec<SharedString>>>,
    /// 選單目前的項目是用哪個語言寫的。
    named_in: Texts,
    auto_start_on: bool,
    watches: Vec<Watch>,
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
    /// 正在選匯出或匯入的檔案，或正在讀寫它。
    choosing_backup: bool,
    import_button: FocusHandle,
}

impl EventEmitter<Notice> for GeneralPage {}
impl EventEmitter<ImportRequested> for GeneralPage {}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// 語言本身的名稱不翻譯，只有「跟隨系統」會跟著語言換。
fn language_names() -> Vec<SharedString> {
    let own = Language::ALL.iter().map(|language| Texts(*language).own_name());
    std::iter::once(Texts::current().use_system_setting()).chain(own).map(Into::into).collect()
}

fn language_at(at: usize) -> LanguageChoice {
    at.checked_sub(1).map_or(LanguageChoice::System, |at| LanguageChoice::Set(Language::ALL[at]))
}

/// 展開後的一個選項：識別碼、名稱、說明、現在開著嗎，以及切換後要存的那一欄。
type PopOption = (&'static str, String, String, bool, fn(bool) -> Change);

fn show(on: bool) -> Show {
    if on { Show::On } else { Show::Off }
}

fn pop_options(texts: Texts, settings: Settings) -> [PopOption; 4] {
    [
        (
            "collapse-on-leave",
            texts.collapse_on_leave(),
            texts.collapse_on_leave_hint(),
            settings.collapse_on_leave == CollapseOnLeave::On,
            |on| Change::CollapseOnLeave(if on { CollapseOnLeave::On } else { CollapseOnLeave::Off }),
        ),
        ("show-names", texts.show_names(), texts.show_names_hint(), settings.show_names == Show::On, |on| Change::ShowNames(show(on))),
        ("show-dots", texts.show_dots(), texts.show_dots_hint(), settings.show_dots == Show::On, |on| Change::ShowDots(show(on))),
        ("show-hint", texts.show_hint(), texts.show_hint_hint(), settings.show_hint == Show::On, |on| Change::ShowHint(show(on))),
    ]
}

impl GeneralPage {
    pub fn new(
        session: &Entity<Session>, files: Files, auto_start: AutoStart, look: Entity<LookSettings>, outside: Outside, window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let languages = cx.new(|cx| SelectState::new(language_names(), None, window, cx));
        cx.subscribe_in(&languages, window, |page, languages, _: &SelectEvent<Vec<SharedString>>, window, cx| {
            if let Some(at) = languages.read(cx).selected_index(cx) {
                page.save(Change::Language(language_at(at.row)), cx);
            }
            page.show_language(window, cx);
        })
        .detach();
        cx.subscribe(session, |page, _, event, cx| {
            if matches!(event, Event::Changed) {
                page.refresh(cx);
            }
        })
        .detach();
        cx.subscribe_in(&look, window, |page, _, _: &LookChanged, window, cx| {
            page.show_language(window, cx);
            page.refresh(cx);
        })
        .detach();
        let this = cx.weak_entity();
        let refresh = move |cx: &mut App| {
            let _ = this.update(cx, |page: &mut Self, cx| page.refresh(cx));
        };
        let logged = |watch: io::Result<Watch>| watch.inspect_err(|error| error_log::write(error)).ok();
        let update_watch = files.update_state.as_ref().and_then(|path| logged(Watch::file(path, cx, refresh.clone())));
        // 在 Windows 設定或工作管理員裡也能改。
        let watches = [&auto_start.run_key, &auto_start.approved_key].map(|key| logged(Watch::registry(key, cx, refresh.clone())));
        let mut page = Self {
            session: session.clone(),
            files,
            auto_start,
            look,
            outside,
            languages,
            named_in: Texts::current(),
            auto_start_on: false,
            watches: watches.into_iter().flatten().collect(),
            update_watch,
            update: State::default(),
            announced: String::new(),
            sending: false,
            update_button: cx.focus_handle(),
            focus_due: false,
            choosing_backup: false,
            import_button: cx.focus_handle(),
        };
        page.show_language(window, cx);
        page.refresh(cx);
        page.announced.clear();
        page
    }

    /// 視窗關閉後不再更新。
    pub fn close(&mut self) {
        self.watches.clear();
        self.update_watch = None;
    }

    fn show_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.look.read(cx).current().language;
        let at = (0..=Language::ALL.len()).find(|at| language_at(*at) == chosen).unwrap_or(0);
        let renamed = std::mem::replace(&mut self.named_in, Texts::current()) != Texts::current();
        self.languages.update(cx, |languages, cx| {
            if renamed {
                languages.set_items(language_names(), window, cx);
            }
            languages.set_selected_index(Some(IndexPath::default().row(at)), window, cx);
        });
    }

    /// 照目前的登錄與檔案更新。
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.auto_start_on = self.auto_start.is_on().unwrap_or_else(|error| {
            error_log::write(error);
            false
        });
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

    fn save(&mut self, change: Change, cx: &mut Context<Self>) {
        let saved = self.look.update(cx, |look, cx| look.save(change, cx));
        self.report_unsaved(saved, cx);
    }

    fn switch_auto_start(&mut self, on: bool, cx: &mut Context<Self>) {
        let saved = if on { self.auto_start.turn_on() } else { self.auto_start.turn_off() };
        self.report_unsaved(saved, cx);
        // 沒有寫成時，開關要回到實際的狀態。
        self.refresh(cx);
    }

    fn report_unsaved(&self, saved: io::Result<()>, cx: &mut Context<Self>) {
        if let Err(error) = saved {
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
        diagnostics::text(&Facts {
            version: version::CURRENT,
            language: Texts::current().0,
            settings: self.look.read(cx).current(),
            pinning,
            groups: session.groups(),
            auto_start: self.auto_start_on,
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

    /// 選檔案的對話框可能還開著。
    pub fn is_browsing(&self) -> bool {
        self.choosing_backup
    }

    /// 匯入的彈窗關閉後呼叫。
    pub fn focus_after_importing(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.import_button.focus(window, cx);
    }

    fn backup_done(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        self.choosing_backup = false;
        if let Some(text) = notice {
            cx.emit(Notice::new(text));
        }
        cx.notify();
    }

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.choosing_backup, true) {
            return;
        }
        let chosen = (self.outside.choose_save)(backup_file::file_name(), window, cx);
        cx.spawn(async move |this, cx| {
            let Some(path) = chosen.await else {
                let _ = this.update(cx, |page, cx| page.backup_done(None, cx));
                return;
            };
            // 選檔案時內容可能又改了，所以現在才取。
            let writing = this.update(cx, |page, cx| {
                let groups = page.session.read(cx).to_export()?;
                Some((page.outside.write_backup)(path.clone(), groups, page.look.read(cx).current(), cx))
            });
            let Ok(writing) = writing else { return };
            let written = match writing {
                Some(writing) => writing.await.unwrap_or_else(|| Err(String::new())),
                None => Err(Texts::current().groups_file_has_errors()),
            };
            let texts = Texts::current();
            let text = written.map_or_else(|reason| texts.not_exported(&reason), |_| texts.exported(&name_of(&path)));
            let _ = this.update(cx, |page, cx| page.backup_done(Some(text), cx));
        })
        .detach();
    }

    /// 只選檔案並檢查；內容可以用時請視窗打開確認的彈窗。
    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.choosing_backup, true) {
            return;
        }
        let chosen = (self.outside.choose)(Choose::Backup, window, cx);
        cx.spawn(async move |this, cx| {
            let Some(path) = chosen.await.into_iter().next() else {
                let _ = this.update(cx, |page, cx| page.backup_done(None, cx));
                return;
            };
            let Ok(reading) = this.update(cx, |page, cx| (page.outside.read_backup)(path.clone(), cx)) else { return };
            let read = reading.await.unwrap_or_else(|| Err(String::new()));
            let _ = this.update(cx, |page, cx| match read {
                Ok(backup) => {
                    page.backup_done(None, cx);
                    cx.emit(ImportRequested { file: name_of(&path), backup });
                }
                Err(reason) => page.backup_done(Some(Texts::current().not_imported(&reason)), cx),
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

    fn row(&self, title: String, hint: Option<String>, control: impl IntoElement, cx: &App) -> style::Observed {
        let id = SharedString::from(format!("row-{title}"));
        // 標題是右邊控制項的名稱，已經讀得到。
        let hint = hint.map(|hint| style::small_readable(SharedString::from(format!("hint-{title}")), hint, cx));
        let text = div().flex_1().min_w_0().child(div().id("title").test_support().child(title)).children(hint);
        style::card(cx).rounded(px(6.)).mb(px(6.)).px(px(16.)).py(px(14.)).flex().items_center().gap(px(14.)).child(text).child(div().flex_none().child(control)).id(id).test_support()
    }

    /// 按鈕有三顆，放不下一行時會換行，所以放在說明的下面。
    fn report_row(&self, cx: &mut Context<Self>) -> Div {
        let texts = Texts::current();
        let title = texts.problem_reports();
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
        let report = Button::new("report-problem").outline().label(texts.report_problem()).on_click(cx.listener(|page, _, _, cx| {
            page.open(Open::Page(Texts::current().report_problem(), diagnostics::REPORT_PAGE.into()), cx);
        }));
        let buttons = div().flex().flex_wrap().gap(px(8.)).child(log).child(copy).child(report);
        let text = div().min_w_0().child(title).child(hint);
        style::card(cx).rounded(px(6.)).mb(px(6.)).px(px(16.)).py(px(14.)).flex().flex_col().gap(px(10.)).child(text).child(buttons)
    }

    /// 這一列是一般頁的最後一列，既有的按鈕才不會被擠到畫面外。
    fn backup_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let disabled = !self.session.read(cx).errors().is_empty();
        let export = Button::new("export-backup")
            .outline()
            .label(texts.export_backup())
            .disabled(disabled)
            .on_click(cx.listener(|page, _, window, cx| page.export(window, cx)));
        let import = Button::new("import-backup")
            .outline()
            .label(texts.import_backup())
            .disabled(disabled)
            .track_focus(&self.import_button)
            .on_click(cx.listener(|page, _, window, cx| page.import(window, cx)));
        self.row(texts.backup(), Some(texts.backup_hint()), div().flex().gap(px(8.)).child(export).child(import), cx).mb(px(0.))
    }

    fn update_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (texts, look) = (Texts::current(), self.update_look(cx));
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
            .child(style::small_readable("update-status", look.status, cx))
            .children(link);
        let live = LiveRegion::new("update-live", self.announced.clone()).absolute().size(px(1.)).overflow_hidden().opacity(0.);
        let text = div().relative().flex_1().min_w_0().child(style::readable("version", texts.version_label(version::CURRENT))).child(status).child(live);
        style::card(cx).rounded(px(6.)).px(px(16.)).py(px(14.)).flex().items_center().gap(px(14.)).child(text).child(button)
    }
}

/// 左邊有「開啟／關閉」文字的開關。
pub fn switch(id: &'static str, name: String, on: bool, cx: &App) -> (Switch, Div) {
    let texts = Texts::current();
    let state = div().text_color(cx.theme().foreground).child(if on { texts.on() } else { texts.off() });
    (Switch::new(id).accessibility_label(name).checked(on), div().flex().flex_none().items_center().gap(px(10.)).child(state))
}

impl Render for GeneralPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, settings) = (Texts::current(), self.look.read(cx).current());
        let language = Select::new(&self.languages).accessibility_label(texts.language_label()).w(px(190.));
        let (auto_switch, auto_box) = switch("auto-start", texts.auto_start(), self.auto_start_on, cx);
        // 用別的資料夾執行時不能改。
        let auto_switch = auto_switch.disabled(!auto_start::can_change()).on_change(cx.listener(|page, on, _, cx| page.switch_auto_start(*on, cx)));
        let (windows_switch, windows_box) =
            switch("switch-windows", texts.switch_to_open_windows(), settings.when_running == WhenRunning::Switch, cx);
        let windows_switch = windows_switch.on_change(cx.listener(|page, on, _, cx| {
            page.save(Change::WhenRunning(if *on { WhenRunning::Switch } else { WhenRunning::Launch }), cx);
        }));
        let options = pop_options(texts, settings).map(|(id, name, hint, on, change)| {
            let (option_switch, option_box) = switch(id, name.clone(), on, cx);
            let option_switch = option_switch.on_change(cx.listener(move |page, on, _, cx| page.save(change(*on), cx)));
            self.row(name, Some(hint), option_box.child(option_switch), cx)
        });
        let shortcuts = Button::new("open-shortcuts")
            .outline()
            .label(texts.open_folder())
            .on_click(cx.listener(|page, _, _, cx| page.open(Open::ShortcutsFolder, cx)));
        let groups = Button::new("open-groups")
            .outline()
            .label(texts.open_groups_file())
            .disabled(!self.files.groups.exists())
            .on_click(cx.listener(|page, _, _, cx| page.open(Open::GroupsFile, cx)));
        let update = self.files.update_state.is_some().then(|| {
            let (update_switch, update_box) = switch("auto-update", texts.auto_update(), settings.auto_update == AutoUpdate::On, cx);
            let update_switch = update_switch.on_change(cx.listener(|page, on, _, cx| {
                page.save(Change::AutoUpdate(if *on { AutoUpdate::On } else { AutoUpdate::Off }), cx);
            }));
            let auto = self.row(texts.auto_update(), Some(texts.auto_update_hint()), update_box.child(update_switch), cx);
            // 更新那一列自己沒有下邊距，和後面的「問題回報」隔開。
            div().mb(px(6.)).child(auto).child(self.update_row(window, cx))
        });
        let rows = div()
            .w_full()
            .child(self.row(texts.language_label(), Some(texts.language_hint()), language, cx))
            .child(self.row(texts.auto_start(), Some(texts.auto_start_hint()), auto_box.child(auto_switch), cx))
            .child(self.row(
                texts.switch_to_open_windows(),
                Some(texts.switch_to_open_windows_hint()),
                windows_box.child(windows_switch),
                cx,
            ))
            .children(options)
            .child(self.row(texts.group_shortcuts(), Some(texts.group_shortcuts_hint()), shortcuts, cx))
            .child(self.row(texts.settings_file(), Some(texts.settings_file_hint()), groups, cx))
            .children(update)
            .child(self.report_row(cx))
            .child(self.backup_row(cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(style::page_title(texts.general_page()))
            .child(
                div()
                    .id("general-area")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("general").size_full().child(rows).overflow_y_scrollbar()),
            )
    }
}
