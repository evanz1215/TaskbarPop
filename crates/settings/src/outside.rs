//! 設定視窗對外做的事：選檔案、打開程式與資料夾、列出 App、和背景程式說話。測試時全部換掉。

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::channel::mpsc::UnboundedReceiver;
use futures::channel::oneshot;
use gpui_kit::{App, AppContext, Task, Window};
use taskbarpop_core::backup_file::{self, Backup, BackupError};
use taskbarpop_core::config::{Item, Target};
use taskbarpop_core::hotkey::Hotkey;
use taskbarpop_core::json::Value;
use taskbarpop_core::request::Request;
use taskbarpop_core::safe_file;
use taskbarpop_core::settings::Settings;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::com::{Sta, take_text, to_io};
use taskbarpop_shell::presence::{self, Presence};
use taskbarpop_shell::{app_catalog, custom_icons, error_log};
use taskbarpop_update::web::WinHttp;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows_core::{HSTRING, PCWSTR, w};

use crate::diagnostics::System;
use crate::files::Files;
use crate::hotkey_recorder::Report;
use crate::key_hook::{KeyHook, Stop};
use crate::session::WriteIcons;
use crate::worker::Worker;
use crate::{open_target, site_icon, update_look, window_handle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    /// 要加入群組的檔案，可以選好幾個。
    Files,
    /// 圖示要用的一個圖片或程式。
    Image,
    /// 找不到的項目要改用的一個檔案。
    Target,
    /// 要匯入的檔案。
    Backup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    GroupsFile,
    ShortcutsFolder,
    /// error.log。
    ErrorLog,
    /// 連結的文字與網址。
    Page(String, String),
}

type Later<T> = Task<T>;

const BACKUP_PATTERN: PCWSTR = w!("*.json");

#[derive(Clone)]
pub struct Outside {
    /// 取消時是空的。
    pub choose: Rc<dyn Fn(Choose, &Window, &App) -> Later<Vec<PathBuf>>>,
    /// 選匯出檔要存在哪裡，參數是預設的檔名；取消時是 None。
    pub choose_save: Rc<dyn Fn(String, &Window, &App) -> Later<Option<PathBuf>>>,
    /// 把群組、設定與用到的自訂圖示寫成匯出檔。沒有寫成時是原因。
    pub write_backup: Rc<dyn Fn(PathBuf, Value, Settings, &App) -> Later<Option<Result<(), String>>>>,
    /// 讀並檢查匯入檔。不能匯入時是原因。
    pub read_backup: Rc<dyn Fn(PathBuf, &App) -> Later<Option<Result<Backup, String>>>>,
    pub write_icons: WriteIcons,
    /// 成功時是 None，否則是要告訴使用者的話。
    pub open: Rc<dyn Fn(Open, &App) -> Later<Option<String>>>,
    /// 把要求交給背景程式，結果是有沒有送到。
    pub send: Rc<dyn Fn(Request, &App) -> Later<bool>>,
    /// 讀不到時是空的：仍然可以瀏覽檔案或自己建立群組。
    pub list_apps: Rc<dyn Fn(&App) -> Later<Vec<Item>>>,
    pub start_background: Rc<dyn Fn()>,
    /// 向網站要它的圖示，參數是網站的網址。結果是存成的暫存檔，拿到的人用完要刪掉；抓不到時是 None。
    pub fetch_site_icon: Rc<dyn Fn(String, &App) -> Later<Option<PathBuf>>>,
    /// 檢查這些目標還在不在，結果照同樣的順序。
    pub check_presence: Rc<dyn Fn(Vec<Target>, &App) -> Later<Vec<Presence>>>,
    /// 診斷資訊裡要向 Windows 與磁碟問的部分。
    pub describe_system: Rc<dyn Fn(&App) -> Later<System>>,
    /// 開始錄製快捷鍵，參數是別的群組已經有效使用的快捷鍵與群組的名稱。錄製期間整台電腦的按鍵都被攔下，
    /// 結果一個個從通道送來，到 Cancelled、Stopped 或 Failed 為止；把手丟掉就馬上停止。
    pub record_hotkey: Rc<dyn Fn(Vec<(Hotkey, String)>) -> (UnboundedReceiver<Report>, Stop)>,
}

impl Outside {
    pub fn real(files: &Files, shell: Worker) -> Self {
        Self::with_apps(files, shell, app_catalog::list)
    }

    /// list 是列出 App 的方法。_shell 是取圖示的執行緒，這裡的事都不排在它上面。
    fn with_apps(files: &Files, _shell: Worker, list: fn() -> io::Result<Vec<Item>>) -> Self {
        let (for_open, for_send, for_start) = (files.clone(), files.clone(), files.clone());
        let key_hook = KeyHook::default();
        Self {
            choose: Rc::new(|what, window, cx| {
                let owner = window_handle::of(window).map(|window| window.0 as isize);
                in_sta_thread(cx, move || ask(what, owner))
            }),
            choose_save: Rc::new(|name, window, cx| {
                let owner = window_handle::of(window).map(|window| window.0 as isize);
                in_sta_thread(cx, move || or_cancelled(show_save_dialog(&name, owner).map(Some)))
            }),
            write_backup: Rc::new(|path, groups, settings, cx| in_sta_thread(cx, move || Some(write_backup(&path, groups, &settings)))),
            read_backup: Rc::new(|path, cx| in_sta_thread(cx, move || Some(read_backup(&path)))),
            write_icons: Rc::new(|icons, cx| in_sta_thread(cx, move || write_icons(&icons))),
            open: Rc::new(move |what, cx| {
                let files = for_open.clone();
                in_sta_thread(cx, move || match what {
                    Open::GroupsFile => open_target::groups_file(&files),
                    Open::ShortcutsFolder => open_target::shortcuts_folder(&files),
                    Open::ErrorLog => open_target::error_log(),
                    Open::Page(name, address) => open_target::page(&name, &address),
                })
            }),
            send: Rc::new(move |request, cx| {
                let exe = for_send.exe.clone();
                in_sta_thread(cx, move || update_look::send_to_resident(&request, &exe))
            }),
            // 取圖示可能卡在離線的網路位置，所以不排在它後面。
            list_apps: Rc::new(move |cx| {
                in_sta_thread(cx, move || {
                    list().unwrap_or_else(|error| {
                        error_log::write(error);
                        Vec::new()
                    })
                })
            }),
            start_background: Rc::new(move || {
                if let Err(error) = update_look::start_background(&for_start.exe) {
                    error_log::write(error);
                }
            }),
            // 和更新功能用同一種連線：不帶 cookie，轉址由 site_icon 自己決定跟不跟。
            fetch_site_icon: Rc::new(|address, cx| in_sta_thread(cx, move || site_icon::fetch_to_file(&WinHttp, &address))),
            // 磁碟剛喚醒時會等一下，所以用自己的執行緒，不占用取圖示的那一個。
            check_presence: Rc::new(|targets, cx| in_sta_thread(cx, move || presence::check_all(&targets))),
            // 記錄檔可能很大，不在畫面的執行緒讀。
            describe_system: Rc::new(|cx| in_sta_thread(cx, System::read)),
            // 攔截要在自己的執行緒上，畫面忙的時候按鍵才不會卡住。
            record_hotkey: Rc::new(move |taken| key_hook.record(taken)),
        }
    }
}

/// 會等很久或會處理視窗訊息，所以不能在畫面的執行緒做。
fn in_sta_thread<T: Default + Send + 'static>(cx: &App, work: impl FnOnce() -> T + Send + 'static) -> Task<T> {
    let (sender, receiver) = oneshot::channel();
    std::thread::spawn(move || {
        let _sta = Sta::enter();
        let _ = sender.send(work());
    });
    cx.background_spawn(async move { receiver.await.unwrap_or_default() })
}

fn logged(error: io::Error) -> String {
    let reason = safe_file::reason(&error);
    error_log::write(error);
    reason
}

fn too_large() -> String {
    Texts::current().backup_too_large((backup_file::MAX_BYTES / 1024 / 1024) as i32)
}

pub fn write_backup(path: &Path, groups: Value, settings: &Settings) -> Result<(), String> {
    let icons = custom_icons::read(backup_file::icon_names(&groups));
    let content = backup_file::build(groups, settings, &icons, &std::env::var("USERPROFILE").unwrap_or_default());
    // 太大的檔案之後匯入不了。
    if content.len() > backup_file::MAX_BYTES {
        return Err(too_large());
    }
    safe_file::retry_while_busy(|| safe_file::write(path, &content)).map_err(logged)
}

pub fn read_backup(path: &Path) -> Result<Backup, String> {
    // 先看大小，才不會把很大的檔案整個讀進來。
    if std::fs::metadata(path).map_err(logged)?.len() > backup_file::MAX_BYTES as u64 {
        return Err(too_large());
    }
    let content = safe_file::retry_while_busy(|| std::fs::read(path)).map_err(logged)?;
    let texts = Texts::current();
    backup_file::parse(&content).map_err(|error| match error {
        BackupError::TooLarge => too_large(),
        BackupError::NotJson | BackupError::WrongFormat => texts.not_a_backup(),
        BackupError::NewerVersion => texts.newer_backup(),
        BackupError::Groups(errors) => texts.backup_groups_wrong(errors.first().map_or("", String::as_str)),
    })
}

/// 不能用的圖示只寫進記錄檔，其他的照常。要在 STA 執行緒呼叫。
pub fn write_icons(icons: &[(String, Vec<u8>)]) {
    for (name, content) in icons {
        if let Err(error) = custom_icons::restore(name, content) {
            error_log::write(format!("{name}：{error}"));
        }
    }
}

fn ask(what: Choose, owner: Option<isize>) -> Vec<PathBuf> {
    or_cancelled(show_dialog(what, owner))
}

fn or_cancelled<T: Default>(chosen: windows_core::Result<T>) -> T {
    chosen.unwrap_or_else(|error| {
        // 按了取消。
        if error.code().0 as u32 != 0x8007_04C7 {
            error_log::write(to_io(error));
        }
        T::default()
    })
}

/// 檔案已經存在時，對話框會先問要不要取代。
fn show_save_dialog(name: &str, owner: Option<isize>) -> windows_core::Result<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_NOCHANGEDIR)?;
        let kind = HSTRING::from(Texts::current().settings_title());
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: BACKUP_PATTERN }])?;
        dialog.SetDefaultExtension(w!("json"))?;
        dialog.SetFileName(&HSTRING::from(name))?;
        dialog.Show(owner.map(|window| HWND(window as _)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        Ok(PathBuf::from(take_text(path).unwrap_or_default()))
    }
}

fn show_dialog(what: Choose, owner: Option<isize>) -> windows_core::Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        // 選到捷徑時要用捷徑本身，和拖進來一樣。
        let mut options = dialog.GetOptions()? | FOS_NODEREFERENCELINKS | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR;
        if what == Choose::Files {
            options |= FOS_ALLOWMULTISELECT;
        }
        dialog.SetOptions(options)?;
        let (name, patterns) = (HSTRING::from(Texts::current().images_and_programs()), HSTRING::from(custom_icons::PATTERNS));
        if what == Choose::Image {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(patterns.as_ptr()) }])?;
        }
        let kind = HSTRING::from(Texts::current().settings_title());
        if what == Choose::Backup {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: BACKUP_PATTERN }])?;
        }
        dialog.Show(owner.map(|window| HWND(window as _)))?;
        let chosen = dialog.GetResults()?;
        (0..chosen.GetCount()?)
            .map(|at| {
                let path = chosen.GetItemAt(at)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                Ok(PathBuf::from(take_text(path).unwrap_or_default()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;
    use crate::testing::Bench;

    #[gpui_kit::test]
    fn apps_are_listed_while_the_icon_thread_is_stuck(cx: &mut TestAppContext) {
        let mut bench = Bench::new(cx, None);
        let shell = Worker::start("卡住的圖示");
        let (release, stuck) = std::sync::mpsc::channel::<()>();
        let _icon = shell.run(move || stuck.recv());
        let outside = Outside::with_apps(&bench.files, shell, || Ok(vec![Item::app("甲", "a")]));

        let found = Rc::new(RefCell::new(None));
        let listed = found.clone();
        bench.cx.update(|cx| {
            let apps = (outside.list_apps)(cx);
            cx.spawn(async move |_| *listed.borrow_mut() = Some(apps.await)).detach();
        });
        bench.until("App 清單", |_| found.borrow().is_some());
        assert_eq!(found.take(), Some(vec![Item::app("甲", "a")]));
        drop(release);
    }
}
