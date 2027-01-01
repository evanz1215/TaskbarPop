//! 設定視窗：左側導覽、目前的頁面、加入 App、加入網站、快捷鍵與匯入的面板，還有下方的提示。

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::backup_file::Backup;
use taskbarpop_core::config::Target;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::AutoStart;
use taskbarpop_shell::error_log;

use crate::about_page::AboutPage;
use crate::files::Files;
use crate::general_page::{GeneralPage, ImportRequested};
use crate::groups_page::{GroupsPage, PageEvent};
use crate::hotkey_box::{HotkeyBox, HotkeyBoxEvent};
use crate::icons::Icons;
use crate::import_box::{ImportBox, ImportBoxEvent};
use crate::look_page::LookPage;
use crate::look_settings::{LookChanged, LookSettings};
use crate::outside::{Open, Outside};
use crate::picker::{Picked, Picker};
use crate::session::{Event, Notice, Session, Undo, WriteIcons};
use crate::site_box::{Site, SiteBox, SiteClosed};
use crate::site_icon;
use crate::style::{self, Colors, glyph};
use crate::taskbar::Taskbar;
use crate::watch::Watch;
use crate::welcome::{Finished, Welcome};
use crate::window_handle;
use crate::worker::Worker;

const NOTICE_TIME: Duration = Duration::from_secs(7);
/// 要照著說明到別的視窗操作，或是匯入後要先看過結果才知道要不要復原。
const LONG_NOTICE_TIME: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Groups,
    Look,
    General,
    About,
}

const PAGES: [Page; 4] = [Page::Groups, Page::Look, Page::General, Page::About];

/// 會看的登錄機碼，都在 HKEY_CURRENT_USER；測試時換成暫時的。
#[derive(Clone)]
pub struct Keys {
    /// 釘選與取消釘選時 Windows 會改它。只當成該重查的訊號，不讀內容。
    pub taskband: String,
    /// Windows 記錄深淺色的機碼。
    pub theme: String,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            taskband: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband".into(),
            theme: taskbarpop_shell::appearance::PERSONALIZE_KEY.into(),
        }
    }
}

pub struct Setup {
    pub files: Files,
    pub taskbar: Rc<dyn Taskbar>,
    pub auto_start: AutoStart,
    pub keys: Keys,
    pub outside: Outside,
    pub shell: Worker,
    /// 沒有指定時問 Windows。
    pub is_foreground: Option<Rc<dyn Fn(&App) -> bool>>,
    /// 沒有參數啟動：還沒有 groups.json 就先顯示歡迎畫面，否則啟動背景程式。
    pub first_run: bool,
}

pub struct SettingsWindow {
    pub session: Entity<Session>,
    pub look: Entity<LookSettings>,
    pub icons: Entity<Icons>,
    outside: Outside,
    page: Page,
    nav_focus: [FocusHandle; PAGES.len()],
    pub groups_page: Entity<GroupsPage>,
    pub look_page: Entity<LookPage>,
    general_page: Entity<GeneralPage>,
    about_page: Entity<AboutPage>,
    pub welcome: Option<Entity<Welcome>>,
    is_foreground: Rc<dyn Fn(&App) -> bool>,
    picker: Option<Entity<Picker>>,
    site_box: Option<Entity<SiteBox>>,
    /// 加入網站的面板正在選圖片。
    site_browsing: Rc<Cell<bool>>,
    pub hotkey_box: Option<Entity<HotkeyBox>>,
    import_box: Option<Entity<ImportBox>>,
    auto_start: AutoStart,
    /// 「開機時自動啟動」開著沒有；沒開時快捷鍵的彈窗要提醒。
    auto_start_on: bool,
    pub notice: Option<Notice>,
    notice_timer: Option<Task<()>>,
    watches: Vec<Watch>,
    texts: Texts,
    /// 視窗在 Windows 裡的代號，測試時沒有。
    handle: Option<isize>,
}

impl SettingsWindow {
    pub fn new(setup: Setup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = window_handle::of(window).map(|window| window.0 as isize);
        let is_foreground = setup.is_foreground.unwrap_or_else(|| {
            Rc::new(move |_| handle.is_some_and(|window| window_handle::is_foreground(windows::Win32::Foundation::HWND(window as _))))
        });
        let look = cx.new(|cx| LookSettings::new(setup.files.settings.clone(), cx));
        let settings = look.read(cx).current();
        Texts::use_language(settings.language);
        style::apply(settings.theme, handle, cx);
        let session = cx.new(|_| Session::new(setup.files.clone(), setup.taskbar, is_foreground.clone()));
        let icons = cx.new(|_| Icons::new(setup.shell.clone()));
        cx.subscribe_in(&session, window, Self::on_session).detach();
        cx.subscribe_in(&look, window, Self::on_look_changed).detach();
        cx.observe_window_activation(window, Self::on_activation).detach();
        // Windows 的深淺色改變時，畫面元件會自己改標題列，要換回使用者選的。
        cx.observe_window_appearance(window, |this, _, cx| style::apply(this.look.read(cx).current().theme, this.handle, cx)).detach();
        let look_page = cx.new(|cx| LookPage::new(session.clone(), look.clone(), setup.shell.clone(), cx));
        let watches = Self::watch_registry(&setup.keys, &session, &look, &look_page, handle, cx);
        session.update(cx, |session, cx| session.open(cx));
        let outside = setup.outside.clone();
        let groups_page = cx.new(|cx| GroupsPage::new(session.clone(), icons.clone(), outside, window, cx));
        cx.subscribe_in(&groups_page, window, |this, _, event, window, cx| match event {
            PageEvent::PickRequested => this.open_picker(window, cx),
            PageEvent::SiteRequested => this.open_site_box(window, cx),
            PageEvent::HotkeyRequested => this.open_hotkey_box(window, cx),
            PageEvent::Noticed(notice) => this.show_notice(notice.clone(), cx),
        })
        .detach();
        let general_page = cx.new(|cx| {
            GeneralPage::new(&session, setup.files.clone(), setup.auto_start.clone(), look.clone(), setup.outside.clone(), window, cx)
        });
        let about_page =
            cx.new(|cx| AboutPage::new(&session, setup.files.clone(), setup.auto_start.clone(), look.clone(), setup.outside.clone(), cx));
        cx.subscribe(&look_page, |this, _, notice: &Notice, cx| this.show_notice(notice.clone(), cx)).detach();
        cx.subscribe(&general_page, |this, _, notice: &Notice, cx| this.show_notice(notice.clone(), cx)).detach();
        cx.subscribe(&about_page, |this, _, notice: &Notice, cx| this.show_notice(notice.clone(), cx)).detach();
        cx.subscribe_in(&general_page, window, |this, _, ImportRequested { file, backup }, window, cx| {
            this.open_import_box(file.clone(), backup.clone(), window, cx);
        })
        .detach();
        window.set_window_title(&Texts::current().settings_title());
        let mut this = Self {
            session,
            look,
            icons,
            outside: setup.outside,
            page: Page::Groups,
            nav_focus: std::array::from_fn(|_| cx.focus_handle()),
            groups_page,
            look_page,
            general_page,
            about_page,
            welcome: None,
            is_foreground,
            picker: None,
            site_box: None,
            site_browsing: Rc::default(),
            hotkey_box: None,
            import_box: None,
            auto_start: setup.auto_start,
            auto_start_on: false,
            notice: None,
            notice_timer: None,
            watches,
            texts: Texts::current(),
            handle,
        };
        this.refresh_auto_start(cx);
        if setup.first_run {
            // 決定要不要歡迎畫面之後，別處可能剛好建立了檔案。
            if setup.files.groups.exists() {
                (this.outside.start_background)();
            } else {
                this.open_welcome(window, cx);
            }
        }
        this
    }

    /* ---------- 歡迎畫面 ---------- */

    fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, icons, auto_start) = (self.session.clone(), self.icons.clone(), self.auto_start.clone());
        let welcome = cx.new(|cx| Welcome::new(session, icons, self.outside.clone(), auto_start, self.is_foreground.clone(), window, cx));
        cx.subscribe_in(&welcome, window, |this, _, Finished(notice), window, cx| {
            this.welcome = None;
            // 剛才可能釘選了，群組頁的勾選要照現在的情況。
            this.session.update(cx, |session, cx| session.check_pin(cx));
            this.general_page.update(cx, |page, cx| page.refresh(cx));
            this.refresh_auto_start(cx);
            if let Some(notice) = notice {
                this.show_notice(notice.clone(), cx);
            }
            if (this.is_foreground)(cx) {
                this.nav_focus[0].focus(window, cx);
            }
            cx.notify();
        })
        .detach();
        self.welcome = Some(welcome);
    }

    /// 視窗開在旁邊時，在工作列或 Windows 設定裡改的也要馬上出現。
    fn watch_registry(keys: &Keys, session: &Entity<Session>, look: &Entity<LookSettings>, look_page: &Entity<LookPage>, handle: Option<isize>, cx: &App) -> Vec<Watch> {
        let (session, look, look_page) = (session.downgrade(), look.downgrade(), look_page.downgrade());
        let taskband = Watch::registry(&keys.taskband, cx, move |cx| {
            let _ = session.update(cx, |session, cx| session.taskbar_changed(cx));
        });
        let theme = Watch::registry(&keys.theme, cx, move |cx| {
            if let Some(look) = look.upgrade() {
                style::apply(look.read(cx).current().theme, handle, cx);
            }
            let _ = look_page.update(cx, |page, cx| page.refresh(cx));
        });
        [taskband, theme].into_iter().filter_map(|watch| watch.inspect_err(|error| error_log::write(error)).ok()).collect()
    }

    /// 正在選檔案；這個對話框關掉之前，程式不會自己結束。
    pub fn is_browsing(&self, cx: &App) -> bool {
        self.groups_page.read(cx).is_browsing() || self.general_page.read(cx).is_browsing() || self.site_browsing.get()
    }

    /// 把視窗帶到最前面；有指定群組就選到那一組，沒有就維持原本的選擇。
    pub fn reveal(&mut self, group: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_group(group, window, cx);
        // 在畫面更新途中換前景，Windows 會馬上送來通知，所以等這次更新結束。
        let handle = self.handle;
        let this = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            window.activate_window();
            if let Some(handle) = handle {
                window_handle::bring_to_front(windows::Win32::Foundation::HWND(handle as _));
            }
            // Windows 可能不讓視窗到前景，那就等使用者切換過來。
            let _ = this.update(cx, |this: &mut Self, cx| {
                if let Some(welcome) = this.welcome.clone().filter(|_| (this.is_foreground)(cx)) {
                    welcome.update(cx, |welcome, cx| welcome.take_focus(window, cx));
                }
            });
        });
    }

    /// 不帶到前面。歡迎畫面開著時留在目前的步驟。
    pub fn show_group(&mut self, group: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = group.filter(|_| self.welcome.is_none()) else { return };
        // 可能是剛在別處加的群組，先看檔案有沒有變。
        self.session.update(cx, |session, cx| session.check_file(cx));
        if self.picker.as_ref().is_some_and(|picker| picker.read(cx).group_id() != group) {
            self.close_picker(cx);
        }
        if self.site_box.as_ref().is_some_and(|site_box| site_box.read(cx).group_id() != group) {
            self.close_site_box(cx);
        }
        if self.hotkey_box.as_ref().is_some_and(|hotkey_box| hotkey_box.read(cx).group_id() != group) {
            self.close_hotkey_box(cx);
        }
        // 已經在匯入的就等它做完。
        if self.import_box.as_ref().is_some_and(|import_box| !import_box.read(cx).is_importing()) {
            self.close_import_box(cx);
        }
        self.go_to(Page::Groups, window, cx);
        self.session.update(cx, |session, cx| session.select(group, cx));
    }

    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            if window.is_window_active() {
                session.check_file(cx);
                // 平常登錄變動時就會更新，這裡再查一次，以防沒有收到通知。
                session.check_pin(cx);
            } else {
                session.save_now(cx);
            }
        });
        if window.is_window_active() {
            self.general_page.update(cx, |page, cx| page.refresh(cx));
            self.about_page.update(cx, |page, cx| page.refresh(cx));
            self.refresh_auto_start(cx);
            self.look_page.update(cx, |page, cx| page.refresh(cx));
            if let Some(welcome) = self.welcome.clone() {
                welcome.update(cx, |welcome, cx| welcome.focus_if_due(window, cx));
            }
        }
        cx.notify();
    }

    /// 要關閉了：把還沒寫入的都存好，回傳能不能關。沒有存成時先留著，使用者才看得到提示；再按一次就會關閉。
    /// exiting 是收到結束要求，沒有存成也照樣關閉。
    pub fn close(&mut self, exiting: bool, cx: &mut Context<Self>) -> bool {
        // 錄製快捷鍵時整台電腦的按鍵都被攔著；關不關得成都先放開。
        if let Some(hotkey_box) = &self.hotkey_box {
            hotkey_box.update(cx, |hotkey_box, cx| hotkey_box.stop_recording(cx));
        }
        self.session.update(cx, |session, cx| session.finish_icon_changes(cx));
        if !self.session.update(cx, |session, cx| session.save_now(cx)) {
            if !exiting {
                return false;
            }
            error_log::write("結束前沒有存成");
        }
        self.close_hotkey_box(cx);
        if !self.session.read(cx).wait_for_shortcuts() {
            error_log::write("結束前捷徑沒有做完，下次啟動時會再做");
        }
        self.stop_watching(cx);
        true
    }

    /// 不再看檔案與登錄；關閉視窗時呼叫，測試在刪掉暫存資料夾之前也要呼叫。
    pub fn stop_watching(&mut self, cx: &mut Context<Self>) {
        self.watches.clear();
        self.session.update(cx, |session, _| session.close());
        self.look.update(cx, |look, _| look.close());
        self.general_page.update(cx, |page, _| page.close());
        self.about_page.update(cx, |page, _| page.close());
    }

    fn on_look_changed(&mut self, look: &Entity<LookSettings>, _: &LookChanged, window: &mut Window, cx: &mut Context<Self>) {
        let settings = look.read(cx).current();
        // 順序不能換：畫面與錯誤都從 Texts::current() 取文字，捷徑最後才處理。
        Texts::use_language(settings.language);
        style::apply(settings.theme, self.handle, cx);
        // 不能只看設定有沒有變：顯示錯誤訊息前也會重讀設定，語言可能已經先換了。
        if self.texts != Texts::current() {
            self.texts = Texts::current();
            window.set_window_title(&self.texts.settings_title());
            self.session.update(cx, |session, cx| session.language_changed(cx));
        }
    }

    fn on_session(&mut self, session: &Entity<Session>, event: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Noticed(notice) => self.show_notice(notice.clone(), cx),
            Event::SettingsWritten => self.look.update(cx, |look, cx| look.reload(cx)),
            Event::Returned(targets) => self.icons.update(cx, |icons, cx| icons.forget(targets, cx)),
            // 檔案在別處改過後，面板的群組可能不在了；設定檔有錯時也不能復原。
            Event::Changed => {
                let session = session.read(cx);
                let (selected, broken) = (session.selected().map(|g| g.id.clone()), !session.errors().is_empty());
                if self.picker.as_ref().is_some_and(|picker| selected.as_deref() != Some(picker.read(cx).group_id())) {
                    self.close_picker(cx);
                }
                if self.site_box.as_ref().is_some_and(|site_box| selected.as_deref() != Some(site_box.read(cx).group_id())) {
                    self.close_site_box(cx);
                }
                if self.hotkey_box.as_ref().is_some_and(|hotkey_box| selected.as_deref() != Some(hotkey_box.read(cx).group_id())) {
                    self.close_hotkey_box(cx);
                }
                if broken && self.notice.as_ref().is_some_and(|notice| notice.undo.is_some()) {
                    self.hide_notice(cx);
                }
            }
            _ => {}
        }
    }

    pub fn go_to(&mut self, page: Page, _: &mut Window, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.session.update(cx, |session, cx| session.save_now(cx));
        self.page = page;
        match page {
            Page::Look => self.look_page.update(cx, |page, cx| page.enter(cx)),
            Page::General => self.general_page.update(cx, |page, cx| page.refresh(cx)),
            Page::About => self.about_page.update(cx, |page, cx| page.refresh(cx)),
            Page::Groups => self.refresh_auto_start(cx),
        }
        if page != Page::Look {
            self.look_page.update(cx, |page, _| page.leave());
        }
        cx.notify();
    }

    /// 同時只開一個面板。
    fn has_panel(&self) -> bool {
        self.picker.is_some() || self.site_box.is_some() || self.hotkey_box.is_some() || self.import_box.is_some()
    }

    /* ---------- 加入 App 的面板 ---------- */

    fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (false, Some(group)) = (self.has_panel(), self.session.read(cx).selected().cloned()) else { return };
        let picker = cx.new(|cx| Picker::new(group, self.icons.clone(), window, cx));
        cx.subscribe_in(&picker, window, |this, _, Picked(apps), window, cx| {
            this.close_picker(cx);
            if !apps.is_empty() {
                this.session.update(cx, |session, cx| session.add_apps(apps, cx));
            }
            this.groups_page.update(cx, |page, cx| page.focus_after_picking(window, cx));
        })
        .detach();
        self.picker = Some(picker.clone());
        cx.notify();
        let apps = (self.outside.list_apps)(cx);
        cx.spawn(async move |this, cx| {
            let apps = apps.await;
            let _ = this.update(cx, |this, cx| {
                // 等待時檔案可能在別處改過，用現在的內容決定哪些已經加入。
                if this.picker.as_ref() == Some(&picker)
                    && let Some(group) = this.session.read(cx).selected().cloned()
                {
                    picker.update(cx, |picker, cx| picker.show(apps, &group, cx));
                }
            });
        })
        .detach();
    }

    fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        cx.notify();
    }

    /* ---------- 加入網站的面板 ---------- */

    fn open_site_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (false, Some(group)) = (self.has_panel(), self.session.read(cx).selected().cloned()) else { return };
        let (outside, browsing) = (self.outside.clone(), self.site_browsing.clone());
        let site_box = cx.new(|cx| SiteBox::new(group, outside, browsing, window, cx));
        cx.subscribe_in(&site_box, window, |this, site_box, SiteClosed(site), window, cx| {
            let group = site_box.read(cx).group_id().to_string();
            this.close_site_box(cx);
            if let Some(site) = site {
                this.add_site(&group, site, cx);
            }
            this.groups_page.update(cx, |page, cx| page.focus_after_adding_site(window, cx));
        })
        .detach();
        self.site_box = Some(site_box);
        cx.notify();
    }

    fn close_site_box(&mut self, cx: &mut Context<Self>) {
        self.site_box = None;
        cx.notify();
    }

    /// 先加入，圖示之後才換上：使用者選了圖片就用它，完全不連線；沒選就在背景向網站要，要不到或太慢就維持原樣，不提示。
    fn add_site(&mut self, group: &str, site: &Site, cx: &mut Context<Self>) {
        let Some((index, item)) = self.session.update(cx, |session, cx| session.add_site(group, &site.item, cx)) else { return };
        if let Some(file) = &site.icon {
            self.session.update(cx, |session, cx| session.change_icon(group, Some(item), index, file, cx));
            return;
        }
        let Target::Path(address) = &site.item.target else { return };
        let fetched = (self.outside.fetch_site_icon)(address.clone(), cx);
        let timer = cx.background_executor().timer(site_icon::TIME_LIMIT);
        let (session, group) = (self.session.downgrade(), group.to_string());
        let replacements = self.session.read(cx).replacements();
        cx.spawn(async move |_, cx| {
            let file = match futures::future::select(fetched, timer).await {
                futures::future::Either::Left((file, _)) => file,
                futures::future::Either::Right((_, fetched)) => {
                    // 不等了；之後才抓到的暫存檔沒有人用，要刪掉。
                    let late = cx.background_spawn(async move {
                        if let Some(file) = fetched.await {
                            let _ = std::fs::remove_file(file);
                        }
                    });
                    late.detach();
                    None
                }
            };
            let Some(file) = file else { return };
            // 等待時匯入過的話，那已經不是剛才加入的那一項。
            let used = session.update(cx, |session, cx| {
                let same = session.replacements() == replacements;
                if same {
                    session.use_site_icon(&group, item, index, &file, cx);
                }
                same
            });
            if !used.unwrap_or(false) {
                let _ = std::fs::remove_file(file);
            }
        })
        .detach();
    }

    /* ---------- 快捷鍵的面板 ---------- */

    fn open_hotkey_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (false, Some(group)) = (self.has_panel(), self.session.read(cx).selected().map(|g| g.id.clone())) else { return };
        let (session, outside, auto_start_on) = (self.session.clone(), self.outside.clone(), self.auto_start_on);
        let hotkey_box = cx.new(|cx| HotkeyBox::new(session, outside, group, auto_start_on, window, cx));
        cx.subscribe_in(&hotkey_box, window, |this, _, event, window, cx| {
            this.close_hotkey_box(cx);
            match event {
                HotkeyBoxEvent::Closed => this.groups_page.update(cx, |page, cx| page.focus_after_hotkey(window, cx)),
                HotkeyBoxEvent::GeneralRequested => {
                    this.go_to(Page::General, window, cx);
                    // 按下的按鈕跟著彈窗不見了，焦點交給側邊欄的「一般」。
                    this.nav_focus[2].focus(window, cx);
                }
            }
        })
        .detach();
        self.hotkey_box = Some(hotkey_box);
        cx.notify();
    }

    fn close_hotkey_box(&mut self, cx: &mut Context<Self>) {
        let Some(hotkey_box) = self.hotkey_box.take() else { return };
        // 畫面可能還留著它一下子，所以攔截要現在就拆。
        hotkey_box.update(cx, |hotkey_box, cx| hotkey_box.stop_recording(cx));
        cx.notify();
    }

    /* ---------- 匯入的面板 ---------- */

    fn open_import_box(&mut self, file: String, backup: Backup, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_panel() {
            return;
        }
        let session = self.session.clone();
        let import_box = cx.new(|cx| ImportBox::new(session, file, backup, window, cx));
        cx.subscribe_in(&import_box, window, |this, import_box, event, window, cx| match event {
            ImportBoxEvent::Cancelled => this.finish_importing(window, cx),
            ImportBoxEvent::Confirmed => {
                let (backup, keep_admin) = import_box.update(cx, |import_box, cx| import_box.start(cx));
                let (write, icons) = (this.outside.write_icons.clone(), this.icons.downgrade());
                let look_page = this.look_page.downgrade();
                // 寫完就忘掉，之後群組有沒有存成都一樣：檔名沒變的圖示才會重新載入。
                let write_icons: WriteIcons = Rc::new(move |content, cx| {
                    let (written, icons) = (write(content, cx), icons.clone());
                    let look_page = look_page.clone();
                    cx.spawn(async move |cx| {
                        written.await;
                        let _ = icons.update(cx, |icons, cx| icons.forget_custom(cx));
                        let _ = look_page.update(cx, |page, cx| page.forget_custom(cx));
                    })
                });
                let done = this.session.update(cx, |session, cx| session.import(backup, keep_admin, write_icons, cx));
                // 彈窗留到做完，這段時間才不會又改了別的。
                cx.spawn_in(window, async move |this, cx| {
                    done.await;
                    let _ = this.update_in(cx, |this, window, cx| this.finish_importing(window, cx));
                })
                .detach();
            }
        })
        .detach();
        self.import_box = Some(import_box);
        cx.notify();
    }

    fn close_import_box(&mut self, cx: &mut Context<Self>) {
        self.import_box = None;
        cx.notify();
    }

    fn finish_importing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_import_box(cx);
        match self.page {
            Page::General => self.general_page.update(cx, |page, cx| page.focus_after_importing(window, cx)),
            page => self.nav_focus[PAGES.iter().position(|one| *one == page).unwrap_or(0)].focus(window, cx),
        }
    }

    /// 重讀「開機時自動啟動」開著沒有；在一般頁、Windows 設定或工作管理員裡都能改。
    fn refresh_auto_start(&mut self, cx: &mut Context<Self>) {
        self.auto_start_on = self.auto_start.is_on().unwrap_or_else(|error| {
            error_log::write(error);
            false
        });
        if let Some(hotkey_box) = &self.hotkey_box {
            hotkey_box.update(cx, |hotkey_box, cx| hotkey_box.show_auto_start(self.auto_start_on, cx));
        }
    }

    /* ---------- 下方的提示 ---------- */

    pub fn show_notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        // 下方的提示會蓋住歡迎畫面的按鈕，所以由它自己顯示。
        if let Some(welcome) = &self.welcome {
            welcome.update(cx, |welcome, cx| welcome.show_problem(notice.text, notice.offers_folder, cx));
            return;
        }
        self.notice = Some(notice);
        self.restart_notice_timer(cx);
        cx.notify();
    }

    fn restart_notice_timer(&mut self, cx: &mut Context<Self>) {
        let long = self.notice.as_ref().is_some_and(|notice| notice.offers_folder || matches!(notice.undo, Some(Undo::Import(_))));
        let time = if long { LONG_NOTICE_TIME } else { NOTICE_TIME };
        self.notice_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| this.hide_notice(cx));
        }));
    }

    fn hide_notice(&mut self, cx: &mut Context<Self>) {
        (self.notice, self.notice_timer) = (None, None);
        cx.notify();
    }

    fn on_notice_button(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.notice.clone() else { return };
        if notice.offers_folder {
            // 說明裡寫了打開之後要做的事，所以留著，重新計時。
            self.restart_notice_timer(cx);
            let opened = (self.outside.open)(Open::ShortcutsFolder, cx);
            cx.spawn(async move |this, cx| {
                if let Some(problem) = opened.await {
                    let _ = this.update(cx, |this, cx| this.show_notice(Notice::new(problem), cx));
                }
            })
            .detach();
            return;
        }
        self.hide_notice(cx);
        if let Some(undo) = &notice.undo {
            self.session.update(cx, |session, cx| session.undo(undo, cx));
        }
    }

    fn notice_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        // 一直都在，內容改變時輔助工具才會唸。它自己也會把字畫出來，所以藏起來、不占版面，畫面上只留提示框那一份。
        let live = LiveRegion::new("notice", self.notice.as_ref().map(|n| n.text.clone()).unwrap_or_default())
            .absolute()
            .size(px(1.))
            .overflow_hidden()
            .opacity(0.);
        let bar = self.notice.as_ref().map(|notice| {
            let button = if notice.offers_folder {
                texts.open_folder()
            } else if notice.undo.is_some() {
                texts.undo()
            } else {
                texts.ok()
            };
            style::floating(cx)
                .rounded(px(7.))
                .occlude()
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(16.))
                .pr(px(8.))
                .py(px(8.))
                .child(div().min_w_0().child(notice.text.clone()))
                .child(Button::new("notice-button").outline().label(button).on_click(cx.listener(|this, _, _, cx| this.on_notice_button(cx))))
                // 識別碼只給測試量位置用。
                .id("notice-bar")
                .test_support()
        });
        div().absolute().bottom_0().left_0().right_0().p(px(16.)).flex().justify_center().child(live).children(bar)
    }

    fn nav(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = Texts::current();
        let items = PAGES.into_iter().enumerate().map(|(at, page)| {
            let (name, symbol) = match page {
                Page::Groups => (texts.groups_page(), '\u{E8A9}'),
                Page::Look => (texts.appearance_page(), '\u{E790}'),
                Page::General => (texts.general_page(), '\u{E713}'),
                Page::About => (texts.about_page(), '\u{E946}'),
            };
            let selected = self.page == page;
            let item = style::option(("page", at), name.clone(), at, PAGES.len(), selected, &self.nav_focus[at], cx);
            style::on_press(item, cx.listener(move |this, _, window, cx| this.go_to(page, window, cx)))
                // Windows 的輔助工具讀到的是這個數字加一。
                .aria_position_in_set(at)
                .relative()
                .flex_none()
                .h(px(38.))
                .mb(px(2.))
                .px(px(12.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .gap(px(12.))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if let Some(to) = style::moved(&event.keystroke.key, at, PAGES.len()) {
                        cx.stop_propagation();
                        this.go_to(PAGES[to], window, cx);
                        this.nav_focus[to].focus(window, cx);
                    }
                }))
                // 和其他頁分開，推到最下面。
                .when(page == Page::About, |this| this.mt_auto())
                .when(selected, |this| {
                    this.child(div().absolute().left_0().top(px(10.)).w(px(3.)).h(px(16.)).rounded(px(1.5)).bg(Colors::of(cx).accent))
                })
                .child(glyph(symbol))
                .child(style::shown("name", name))
        });
        // 共幾項要寫在清單上，輔助工具不看每一項自己的。
        let list = div().id("pages").role(Role::ListBox).aria_label(texts.pages()).aria_size_of_set(PAGES.len());
        let list = list.flex_1().flex().flex_col().children(items.collect::<Vec<_>>());
        div()
            .w(px(168.))
            .flex_none()
            .pt(px(4.))
            .px(px(8.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(list)
            .child(div().px(px(12.)).child(style::small_readable("right-away", texts.changes_apply_right_away(), cx)))
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::of(cx);
        let page = match self.page {
            Page::Groups => self.groups_page.clone().into_any_element(),
            Page::Look => self.look_page.clone().into_any_element(),
            Page::General => self.general_page.clone().into_any_element(),
            Page::About => self.about_page.clone().into_any_element(),
        };
        let is_covered = self.has_panel() || self.welcome.is_some();
        self.groups_page.update(cx, |page, _| page.is_covered = is_covered);
        // 上面蓋著面板時，輔助工具也不能讀到或按到後面的東西。
        let behind = div()
            .id("behind")
            .role(Role::Group)
            .size_full()
            .flex()
            .when(is_covered, |behind| behind.a11y_synthetic_children(|builder| builder.parent_node().set_hidden()))
            .child(self.nav(cx))
            .child(div().flex_1().min_w_0().h_full().pt(px(4.)).px(px(20.)).pb(px(20.)).child(page));
        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(px(14.))
            .line_height(px(21.))
            .child(behind)
            .children(self.picker.clone())
            .children(self.site_box.clone())
            .children(self.hotkey_box.clone())
            .children(self.import_box.clone())
            .children(self.welcome.clone())
            .child(self.notice_bar(cx))
    }
}
