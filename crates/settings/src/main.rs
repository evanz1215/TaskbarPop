#![windows_subsystem = "windows"]
//! 設定視窗，和常駐程式是不同的程式：它要載入的畫面元件很大，不能讓常駐程式也載入。

mod about_page;
mod diagnostics;
mod dropped_files;
mod files;
mod general_page;
mod groups_page;
mod hotkey_box;
mod hotkey_recorder;
mod icons;
mod import_box;
mod key_hook;
mod look_settings;
mod look_page;
mod name_box;
mod open_target;
mod outside;
mod pick_list;
mod picker;
mod pin_request;
mod preview;
mod row_drag;
mod session;
#[cfg(test)]
mod session_tests;
mod shortcut_updater;
mod site;
mod site_box;
mod site_icon;
mod style;
mod taskbar;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod ui_tests;
mod update_look;
mod watch;
mod welcome;
mod window;
mod window_handle;
mod worker;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc;
use gpui_kit::*;
use taskbarpop_core::request::Request;
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::auto_start::AutoStart;
use taskbarpop_shell::com::Sta;
use taskbarpop_shell::instance::{self, Mutex};
use taskbarpop_shell::pipe::{self, Listener};
use taskbarpop_shell::{error_log, shortcuts, update_files};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use crate::files::Files;
use crate::outside::Outside;
use crate::taskbar::{RealTaskbar, Taskbar};
use crate::window::{SettingsWindow, Setup};
use crate::worker::Worker;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// 錯誤訊息開著時，同一個錯誤可能一直發生，不要疊出一堆訊息。
static SHOWING_ERROR: AtomicBool = AtomicBool::new(false);
static OPENED: OnceLock<Instant> = OnceLock::new();

fn main() {
    // 畫面元件會自己初始化 OLE，兩者相容。
    let _sta = Sta::enter();
    std::panic::set_hook(Box::new(|panic| {
        if SHOWING_ERROR.swap(true, Ordering::SeqCst) {
            error_log::write(panic);
            return;
        }
        // 發生在畫面更新途中，訊息視窗要在別的執行緒開，才不會又回到畫面的程式。
        let text = panic.to_string();
        let _ = std::thread::spawn(move || error_log::write_and_show(text)).join();
        reopen();
    }));
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let first_run = arguments.first().is_some_and(|argument| argument == "--welcome");
    if let Err(error) = run(arguments.get(1).cloned(), first_run) {
        error_log::write_and_show(Texts::reload().cannot_open_settings(&error.to_string()));
        std::process::exit(1);
    }
}

/// 畫面元件出錯後不能繼續用，所以換一個新的程式，視窗才不會就這樣消失。剛打開就出錯的不再打開，免得一直重複。
fn reopen() {
    const LONG_ENOUGH: Duration = Duration::from_secs(10);
    if OPENED.get().is_some_and(|opened| opened.elapsed() > LONG_ENOUGH)
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = std::process::Command::new(exe).arg("--settings").spawn();
    }
    // 直接結束：出錯的當下可能還占用著鎖，不能再執行別的清理。
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 1) };
}

fn run(group: Option<String>, first_run: bool) -> std::io::Result<()> {
    let names = instance::settings()?;
    let mutex = match Mutex::open(&names.mutex) {
        // 已經開著的那一份是系統管理員身分，要請使用者先結束它。
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            error_log::write_and_show(Texts::reload().running_as_administrator());
            return Ok(());
        }
        mutex => mutex?,
    };
    // 同時打開兩次時，把要求交給先開的那一份；它也可能正好在結束，所以兩邊輪流試。
    let waiting = Instant::now();
    while !mutex.try_own() {
        if pipe::send(&names.pipe, &Request::Settings(group.clone())).is_some() {
            return Ok(());
        }
        if waiting.elapsed() > ANSWER_TIMEOUT {
            return Err(std::io::Error::other(Texts::reload().settings_not_responding()));
        }
    }
    // 安裝檔正在換檔案時直接結束，才不會占用它們。
    if update_files::is_replacing_files() {
        return Ok(());
    }
    // 從捷徑或從群組打開時，工作列都要當成同一個程式。
    let (files, taskbar) = (Files::for_current_user()?, Rc::new(RealTaskbar::new()));
    taskbar.use_app_id(&shortcuts::settings_app_id())?;
    let (sender, requests) = mpsc::unbounded();
    let listener = Listener::start(&names.pipe, move |request| {
        let _ = sender.unbounded_send(request);
    })?;
    let listener = Cell::new(Some(listener));
    let _ = OPENED.set(Instant::now());
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::LastWindowClosed);
        open(files, taskbar, group, first_run, requests, listener, cx);
    });
    drop(mutex);
    Ok(())
}

fn open(
    files: Files, taskbar: Rc<dyn Taskbar>, group: Option<String>, first_run: bool, mut requests: mpsc::UnboundedReceiver<Request>,
    listener: Cell<Option<Listener>>, cx: &mut App,
) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(900.), px(640.)), cx)),
        window_min_size: Some(size(px(720.), px(520.))),
        titlebar: Some(TitlebarOptions { title: Some(Texts::reload().settings_title().into()), ..Default::default() }),
        app_id: Some(shortcuts::settings_app_id()),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            let shell = Worker::start("TaskbarPop 圖示");
            let setup = Setup {
                taskbar,
                auto_start: AutoStart::for_current_user(&files.exe),
                keys: Default::default(),
                outside: Outside::real(&files, shell.clone()),
                files,
                shell,
                is_foreground: None,
                first_run,
            };
            SettingsWindow::new(setup, window, cx)
        })
    });
    cx.spawn(async move |cx| {
        let (window, view) = match opened.await {
            Ok(opened) => opened,
            Err(error) => {
                // 視窗沒有開成功就不會有東西可以關，要自己結束。
                error_log::write_and_show(error);
                std::process::exit(1);
            }
        };
        let _ = window.update(cx, |_, window, cx| {
            let closing = view.clone();
            window.on_window_should_close(cx, move |_, cx| {
                let closes = closing.update(cx, |view, cx| view.close(false, cx));
                // 視窗一關就不再接收，這時再開一次的人會等這裡結束，自己開新的視窗。
                if closes {
                    listener.take();
                }
                closes
            });
            view.update(cx, |view, cx| view.reveal(group.as_deref(), window, cx));
        });
        while let Some(request) = requests.next().await {
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| match request {
                    Request::Settings(group) => view.reveal(group.as_deref(), window, cx),
                    Request::Exit => {
                        // 和使用者按關閉走同一條路，還沒寫入的改動才會先存好。
                        view.close(true, cx);
                        // 訊息視窗或選檔案的對話框還開著時，要等使用者關掉它才會結束。
                        if SHOWING_ERROR.load(Ordering::SeqCst) || view.is_browsing(cx) {
                            std::process::exit(0);
                        }
                        cx.quit();
                    }
                    _ => {}
                });
            });
        }
    })
    .detach();
}
