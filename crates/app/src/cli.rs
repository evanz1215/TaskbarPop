//! 執行命令列的要求。常駐程式已經在執行時，這裡只送出要求就結束，所以先不碰畫面與設定。

use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command as Process;
use std::time::{Duration, Instant};

use taskbarpop_core::command_line::{self, Command};
use taskbarpop_core::paths;
use taskbarpop_core::request::{InstanceNames, Request};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::com::in_sta;
use taskbarpop_shell::instance::{self, Mutex};
use taskbarpop_shell::{error_log, installer, pipe, uninstaller, update_files};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::resident;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const SETTINGS_EXE: &str = "TaskbarPop.Settings.exe";
/// 設定視窗是由這個程式打開，不是使用者自己加的參數。
const WELCOME: &str = "--welcome";

pub fn run(arguments: &[String]) -> i32 {
    match execute(command_line::parse(arguments)) {
        Ok(code) => code,
        Err(error) => {
            error_log::write_and_show(error);
            1
        }
    }
}

fn execute(command: Command) -> io::Result<i32> {
    let exe = std::env::current_exe()?;
    match command {
        Command::Start => start(),
        Command::Group(id) => run_or_send(Request::Group { id, started: instance::process_started()? }),
        Command::Settings(group) => open_settings(group),
        Command::Background => stay_in_background(),
        Command::Exit => Ok(if exit_all()? { 0 } else { 1 }),
        Command::Install { open_folder } => in_sta(|| installer::run(open_folder, &exe, error_log::show)),
        Command::AfterInstall => Ok(in_sta(|| installer::after_install(&exe))),
        Command::DesktopShortcut => Ok(in_sta(|| installer::add_to_desktop(&exe))),
        Command::BeforeUninstall => Ok(in_sta(|| uninstaller::run(exit_all, &exe))),
        Command::Unknown => {
            error_log::show(&command_line::usage());
            Ok(2)
        }
    }
}

/// 還沒有 groups.json 時打開歡迎畫面，背景程式由它啟動；已經有的話，先啟動背景程式再打開設定視窗。
fn start() -> io::Result<i32> {
    if !paths::groups_file().exists() {
        start_program(settings_exe()?, &[WELCOME])?;
        return Ok(0);
    }
    // 點群組時也會啟動它，所以失敗時設定視窗照樣可以用。
    if let Err(error) = start_program(std::env::current_exe()?, &["--background"]) {
        error_log::write(error);
    }
    open_settings(None)
}

fn open_settings(group: Option<String>) -> io::Result<i32> {
    let names = instance::settings()?;
    // 已經開著就不用再啟動一個程式。
    if !instance::exists(&names.mutex) || pipe::send(&names.pipe, &Request::Settings(group.clone())).is_none() {
        start_settings(group.as_deref())?;
    }
    Ok(0)
}

fn settings_exe() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(SETTINGS_EXE))
}

/// 啟動設定視窗的程式，回傳它的程序 id。
pub fn start_settings(group: Option<&str>) -> io::Result<u32> {
    let arguments: Vec<&str> = std::iter::once("--settings").chain(group).collect();
    start_program(settings_exe()?, &arguments)
}

fn start_program(exe: PathBuf, arguments: &[&str]) -> io::Result<u32> {
    const NEW_GROUP_AND_DETACHED: u32 = 0x200 | 0x8;
    let process = Process::new(&exe).args(arguments).creation_flags(NEW_GROUP_AND_DETACHED).spawn()?.id();
    // 使用者點的是這個程序或它收到的要求，要把「可以拿到焦點」的資格讓給新的程式。
    let _ = unsafe { AllowSetForegroundWindow(process) };
    Ok(process)
}

/// 已經有一份在執行就把要求交給它，沒有就自己成為那一份。
fn run_or_send(request: Request) -> io::Result<i32> {
    let names = instance::resident()?;
    let mutex = open_mutex(&names)?;
    let waiting = Instant::now();
    // 那一份可能剛啟動還沒開始接收，也可能正好在結束，所以兩邊輪流試。
    while waiting.elapsed() < ANSWER_TIMEOUT {
        if mutex.try_own() {
            return become_resident(&names, &mutex, Some(request));
        }
        if pipe::send(&names.pipe, &request).is_some() {
            return Ok(0);
        }
    }
    Err(io::Error::other(Texts::current().background_not_responding()))
}

/// 已經有一份在執行時，新的這一份會自己結束。
fn stay_in_background() -> io::Result<i32> {
    let names = instance::resident()?;
    let mutex = open_mutex(&names)?;
    if mutex.try_own() { become_resident(&names, &mutex, None) } else { Ok(0) }
}

fn become_resident(names: &InstanceNames, mutex: &Mutex, first: Option<Request>) -> io::Result<i32> {
    // 安裝檔正在換檔案時直接結束，才不會占用它們；裝完會由安裝檔啟動背景程式。
    let result = if update_files::is_replacing_files() { Ok(()) } else { resident::run(names, first) };
    mutex.release();
    result.map(|_| 0)
}

/// 常駐程式先結束，才不會又打開設定視窗。其中一個沒有結束時，另一個照樣要結束，回傳 false。
fn exit_all() -> io::Result<bool> {
    let resident = exit(&instance::resident()?)?;
    let settings = exit(&instance::settings()?)?;
    Ok(resident && settings)
}

/// 等到程序真的結束才回來，安裝時才能覆寫執行檔。沒有在執行時也回 true。
fn exit(names: &InstanceNames) -> io::Result<bool> {
    let mutex = open_mutex(names)?;
    let waiting = Instant::now();
    while waiting.elapsed() < EXIT_TIMEOUT {
        if mutex.try_own() {
            mutex.release();
            return Ok(true);
        }
        if let Some(process) = pipe::send(&names.pipe, &Request::Exit) {
            return Ok(instance::wait_for_exit(process, EXIT_TIMEOUT));
        }
    }
    Ok(false)
}

fn open_mutex(names: &InstanceNames) -> io::Result<Mutex> {
    Mutex::open(&names.mutex).map_err(|error| match error.kind() {
        io::ErrorKind::PermissionDenied => io::Error::other(Texts::current().running_as_administrator()),
        _ => error,
    })
}
