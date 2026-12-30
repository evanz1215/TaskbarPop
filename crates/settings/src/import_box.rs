//! 匯入前的確認彈窗，蓋在設定視窗上：檔案裡有哪些群組、會換掉多少，以及要不要保留系統管理員的設定。按下匯入才會動手。

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, FocusTrapElement};
use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::backup_file::Backup;
use taskbarpop_core::json::Value;
use taskbarpop_core::texts::Texts;

use crate::picker::overlay;
use crate::session::Session;
use crate::style::{self, Colors};

const ROW_HEIGHT: f32 = 24.;
/// 超過這麼多個群組時清單可以捲動，最小的視窗才放得下整個彈窗。
const ROWS_SHOWN: usize = 6;

pub enum ImportBoxEvent {
    /// 按了「取消」或 Esc。
    Cancelled,
    /// 按了「匯入」；內容用 start 拿。
    Confirmed,
}

pub struct ImportBox {
    session: Entity<Session>,
    /// 匯入檔的檔名。
    file: String,
    backup: Backup,
    keep_admin: bool,
    /// 已經開始匯入，不能再取消。
    importing: bool,
    admin_focus: FocusHandle,
    cancel_focus: FocusHandle,
    trap: FocusHandle,
    _watching: Subscription,
}

impl EventEmitter<ImportBoxEvent> for ImportBox {}

impl ImportBox {
    pub fn new(session: Entity<Session>, file: String, backup: Backup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 現在有幾個群組可能在別處改了。
        let watching = cx.subscribe(&session, |_, _, _, cx| cx.notify());
        let cancel_focus = cx.focus_handle();
        // 會換掉所有內容，所以不放在「匯入」上。
        cancel_focus.focus(window, cx);
        Self {
            session,
            file,
            backup,
            keep_admin: false,
            importing: false,
            admin_focus: cx.focus_handle().tab_stop(true),
            cancel_focus,
            trap: cx.focus_handle(),
            _watching: watching,
        }
    }

    pub fn is_importing(&self) -> bool {
        self.importing
    }

    /// 開始匯入：拿走要匯入的內容，以及要不要保留系統管理員的設定。
    pub fn start(&mut self, cx: &mut Context<Self>) -> (Backup, bool) {
        self.importing = true;
        cx.notify();
        let backup = Backup {
            groups: std::mem::replace(&mut self.backup.groups, Value::Null),
            settings: std::mem::take(&mut self.backup.settings),
            icons: std::mem::take(&mut self.backup.icons),
            // 做完之前彈窗還要顯示。
            admin_items: self.backup.admin_items,
            summary: self.backup.summary.clone(),
        };
        (backup, self.keep_admin)
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.importing {
            cx.emit(ImportBoxEvent::Cancelled);
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if !self.importing {
            cx.emit(ImportBoxEvent::Confirmed);
        }
    }

    fn switch_admin(&mut self, cx: &mut Context<Self>) {
        if !self.importing {
            self.keep_admin = !self.keep_admin;
            cx.notify();
        }
    }

    /// 每個群組一列：名稱與項目數。
    fn groups(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let texts = Texts::current();
        let rows: Vec<_> = self.backup.summary.iter().enumerate().map(|(at, group)| {
            let name = style::readable(("import-group", at), group.name.clone()).flex_1().min_w_0().truncate();
            let items = style::small_readable(("import-items", at), texts.app_count(group.items as i32), cx).flex_none();
            div().h(px(ROW_HEIGHT)).pr(px(12.)).flex().items_center().gap(px(12.)).child(name).child(items)
        }).collect();
        let height = px(ROW_HEIGHT * rows.len().min(ROWS_SHOWN) as f32);
        (!rows.is_empty()).then(|| {
            let list = div().w_full().children(rows);
            div().h(height).child(div().id("import-groups").size_full().child(list).overflow_y_scrollbar())
        })
    }
}

impl Render for ImportBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (texts, colors) = (Texts::current(), Colors::of(cx));
        let heading = texts.import_title(&self.file);
        let now = self.session.read(cx).groups().len() as i32;
        let admin = (self.backup.admin_items > 0).then(|| {
            let text = texts.import_keep_admin(self.backup.admin_items as i32);
            let keep = style::check_box("import-keep-admin", text.clone(), self.keep_admin, &self.admin_focus, cx).child(div().min_w_0().child(text));
            // 勾選框只有文字那麼寬，旁邊的空白不算按到它。
            div().flex().child(style::on_press(keep, cx.listener(|this, _, _, cx| this.switch_admin(cx))).min_w_0())
        });
        let footer = div()
            .border_t_1()
            .border_color(colors.divider)
            .px(px(16.))
            .py(px(12.))
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("import-cancel")
                    .outline()
                    .label(texts.cancel())
                    .disabled(self.importing)
                    .track_focus(&self.cancel_focus)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child(
                Button::new("import-now")
                    .primary()
                    .label(texts.import_now())
                    .disabled(self.importing)
                    .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
            );
        let panel = style::floating(cx)
            .id("import-box")
            .test_support()
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .w(px(440.))
            .m(px(12.))
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(style::readable("import-title", heading).truncate()))
                    .child(style::readable("import-replaces", texts.import_replaces(now)))
                    .child(style::readable("import-contains", texts.import_contains(self.backup.summary.len() as i32)))
                    .children(self.groups(cx))
                    .child(style::small_readable("import-pin-note", texts.import_pin_note(), cx))
                    .children(admin),
            )
            .child(footer);
        // 按變暗的背景時焦點會到最外層，所以 Esc 在這一層收。
        overlay(cx)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !event.is_held {
                        this.cancel(cx);
                    }
                }
            }))
            .child(panel)
            .focus_trap("import-trap", &self.trap)
    }
}
