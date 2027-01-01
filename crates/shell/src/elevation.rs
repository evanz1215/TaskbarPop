//! 以系統管理員身分啟動時，請 Explorer 用一般身分重新啟動自己。
//! 常駐程式是系統管理員身分的話，一般身分的程式不能把要求交給它，從群組開的 App 也會變成系統管理員身分。

use std::fmt::Display;
use std::io;
use std::path::Path;

use taskbarpop_core::paths;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::*;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IServiceProvider};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL};
use windows_core::{BSTR, Interface};

use crate::com::to_io;
use crate::handle::Handle;
use crate::{error_log, instance, registry};

/// 程式用的身分。
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    /// 使用者的安全識別碼。
    pub user: String,
    pub elevated: bool,
}

/// 判斷與轉交要問 Windows 的事；測試換成假的。
pub trait System {
    /// 自己的身分。只有同一個使用者另外有一般身分時才算 elevated，UAC 關閉與內建的 Administrator 不算。
    fn own(&self) -> io::Result<Identity>;
    /// 沒有在執行時是 None。
    fn explorer(&self) -> io::Result<Option<Identity>>;
    /// 使用者把執行檔設成一律以系統管理員身分執行，轉交後又會是系統管理員身分。
    fn is_always_elevated(&self) -> bool;
    /// 請 Explorer 用這些參數啟動自己。
    fn start(&self, arguments: &[String]) -> io::Result<()>;

    fn has_custom_home(&self) -> bool {
        paths::has_custom_home()
    }

    fn log(&self, error: &dyn Display) {
        error_log::write(error);
    }
}

/// 已經交給一般身分的那一份時是 true，自己要馬上結束。要在開啟常駐程式的互斥鎖之前呼叫，新的那一份才不會被擋。
pub fn hand_over(system: &impl System, arguments: &[String]) -> bool {
    let result = should_hand_over(system).and_then(|should| if should { system.start(arguments).map(|()| true) } else { Ok(false) });
    result.unwrap_or_else(|error| {
        system.log(&format!("Cannot restart without administrator rights: {error}"));
        false
    })
}

fn should_hand_over(system: &impl System) -> io::Result<bool> {
    let own = system.own()?;
    // 指定的資料夾不會跟著轉交，新的那一份會動到真的資料。
    if !own.elevated || system.has_custom_home() || system.is_always_elevated() {
        return Ok(false);
    }
    // Explorer 也是系統管理員身分時，新的那一份還是一樣，會一直重新啟動；是別的使用者時，會開到那個人的群組。
    Ok(system.explorer()?.is_some_and(|explorer| !explorer.elevated && explorer.user == own.user))
}

/// 真的 Windows。要在 STA 執行緒使用。
pub struct Windows;

impl System for Windows {
    fn own(&self) -> io::Result<Identity> {
        let token = token_of(unsafe { GetCurrentProcess() })?;
        let kind: TOKEN_ELEVATION_TYPE = unsafe { information(&token, TokenElevationType) }?;
        Ok(Identity { user: instance::user_id()?, elevated: kind == TokenElevationTypeFull })
    }

    fn explorer(&self) -> io::Result<Option<Identity>> {
        let Some(process) = explorer_process() else { return Ok(None) };
        let process = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.map_err(to_io)?);
        let token = token_of(process.0)?;
        unsafe {
            // 識別碼接在 TOKEN_USER 後面，長度不固定但有上限，這樣一定放得下。
            let user: [u64; 32] = information(&token, TokenUser)?;
            let user = instance::sid_text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)?;
            let elevation: TOKEN_ELEVATION = information(&token, TokenElevation)?;
            Ok(Some(Identity { user, elevated: elevation.TokenIsElevated != 0 }))
        }
    }

    fn is_always_elevated(&self) -> bool {
        const LAYERS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
        let Ok(exe) = std::env::current_exe() else { return false };
        let layers = |root| registry::read_text(root, LAYERS, &exe.to_string_lossy()).ok().flatten();
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(layers).any(|layers| asks_for_administrator(&layers))
    }

    fn start(&self, arguments: &[String]) -> io::Result<()> {
        let (exe, folder) = (std::env::current_exe()?, std::env::current_dir()?);
        if let Some(explorer) = explorer_process() {
            // 使用者點的是這個程序，「可以拿到焦點」的資格要經過 Explorer 讓給新的那一份。不成時只是視窗不在最前面。
            let _ = unsafe { AllowSetForegroundWindow(explorer) };
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let show = VARIANT::from(SW_SHOWNORMAL.0);
        let (parameters, folder) = (VARIANT::from(command_line(arguments).as_str()), VARIANT::from(text(&folder).as_str()));
        unsafe { desktop_shell()?.ShellExecute(&BSTR::from(text(&exe)), &parameters, &folder, &VARIANT::default(), &show) }.map_err(to_io)
    }
}

fn token_of(process: HANDLE) -> io::Result<Handle> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.map_err(to_io)?;
    Ok(Handle(token))
}

/// T 要是 class 的內容，而且全部是 0 時也是有效的值。
unsafe fn information<T>(token: &Handle, class: TOKEN_INFORMATION_CLASS) -> io::Result<T> {
    unsafe {
        let mut value: T = std::mem::zeroed();
        let mut size = 0;
        GetTokenInformation(token.0, class, Some((&raw mut value).cast()), size_of::<T>() as u32, &mut size).map_err(to_io)?;
        Ok(value)
    }
}

/// 桌面所屬的程序。
fn explorer_process() -> Option<u32> {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut process)) };
    Some(process).filter(|&process| process != 0)
}

/// 在 Explorer 裡執行的那個元件，所以由它啟動的程式和 Explorer 是同樣的身分。
fn desktop_shell() -> io::Result<IShellDispatch2> {
    let find = || unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (desktop, nothing, mut window) = (VARIANT::from(CSIDL_DESKTOP as i32), VARIANT::default(), 0);
        let desktop = windows.FindWindowSW(&desktop, &nothing, SWC_DESKTOP, &mut window, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view: windows::Win32::System::Com::IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        view.cast::<IShellFolderViewDual>()?.Application()?.cast()
    };
    find().map_err(to_io)
}

fn asks_for_administrator(layers: &str) -> bool {
    layers.split_whitespace().any(|layer| layer.eq_ignore_ascii_case("RUNASADMIN"))
}

/// 新的程式拆開後會得到一樣的參數。
fn command_line(arguments: &[String]) -> String {
    arguments.iter().map(|argument| quoted(argument)).collect::<Vec<_>>().join(" ")
}

fn quoted(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.into();
    }
    let (mut out, mut backslashes) = (String::from("\""), 0);
    for c in argument.chars() {
        // 引號前的反斜線要加倍，引號自己前面再加一個。
        if c == '"' {
            out.push_str(&"\\".repeat(backslashes + 1));
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        out.push(c);
    }
    out + &"\\".repeat(backslashes) + "\""
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::testing::TestHome;

    /// 可以轉交，但是啟動不了。
    struct Failing;

    impl System for Failing {
        fn own(&self) -> io::Result<Identity> {
            Ok(Identity { user: "S-1-5-21-1".into(), elevated: true })
        }
        fn explorer(&self) -> io::Result<Option<Identity>> {
            Ok(Some(Identity { user: "S-1-5-21-1".into(), elevated: false }))
        }
        fn is_always_elevated(&self) -> bool {
            false
        }
        fn start(&self, _: &[String]) -> io::Result<()> {
            Err(io::Error::other("測試的原因"))
        }
        fn has_custom_home(&self) -> bool {
            false
        }
    }

    #[test]
    fn failure_is_written_to_the_error_log() {
        let _home = TestHome::new();
        assert!(!hand_over(&Failing, &["--background".into()]));
        let log = std::fs::read_to_string(paths::error_log_file()).unwrap();
        // 前面是時間。
        assert_eq!(&log[19..], " Cannot restart without administrator rights: 測試的原因\n\n");
    }

    #[test]
    fn custom_home_is_read_from_the_environment() {
        let _home = TestHome::new();
        assert!(Windows.has_custom_home());
    }

    #[test]
    fn arguments_stay_the_same_after_being_split() {
        for (arguments, expected) in [
            (&[][..], ""),
            (&["--group", "dev"], "--group dev"),
            (&["--group", "a b"], "--group \"a b\""),
            (&["", r"a\b"], r#""" a\b"#),
            (&[r#"a"b"#, r#"a\"b"#, r"a b\"], r#""a\"b" "a\\\"b" "a b\\""#),
        ] {
            let arguments: Vec<String> = arguments.iter().map(|argument| argument.to_string()).collect();
            assert_eq!(command_line(&arguments), expected);
        }
    }

    #[test]
    fn administrator_setting_is_recognized() {
        assert!(asks_for_administrator("~ RUNASADMIN") && asks_for_administrator("~ HIGHDPIAWARE RunAsAdmin"));
        assert!(!asks_for_administrator("~ HIGHDPIAWARE") && !asks_for_administrator(""));
    }

    /// 只查詢，不啟動任何程式。
    #[test]
    fn explorer_can_be_asked() {
        assert_eq!(Windows.own().unwrap().user, instance::user_id().unwrap());
        // 沒有桌面的電腦沒有 Explorer。
        if let Some(explorer) = Windows.explorer().unwrap() {
            assert!(explorer.user.starts_with("S-1-5-"), "{}", explorer.user);
            in_sta(|| desktop_shell().map(|_| ())).unwrap();
        }
    }
}
