//! 列出工作列上的視窗，並查出群組裡的項目用什麼認出它的視窗。只讀取，不改變任何視窗。

use std::ffi::c_void;
use std::path::Path;

use taskbarpop_core::config::{Item, Target};
use taskbarpop_core::paths;
use taskbarpop_core::window_match::{self, AppIdentity, CLOAKED_BY_SHELL, OpenWindow, Traits};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, interface};

use crate::com::take_text;
use crate::shortcuts::{self, APP_USER_MODEL_ID, text_of};
use crate::target::{self, has_extension};

const LINK_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
const LINK_ARGUMENTS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436F2667_14E2_4FEB_B30A_146C53B5B674), pid: 100 };
/// 商店 App 的種類：1 是一般的商店 App，2 是包成商店 App 的桌面程式；其他的都不是商店 App。
const HOST_ENVIRONMENT: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL_ID.fmtid, pid: 14 };
const STORE_APP: u32 = 1;
const PACKAGED_DESKTOP_APP: u32 = 2;

const APPLICATION_RESOLVER: GUID = GUID::from_u128(0x660B90C8_73A9_4B58_8CAE_355B7F55341B);

/// 工作列自己用來分組的元件。不是正式的 API，以後的 Windows 可能沒有。
#[interface("DE25675A-72DE-44B4-9373-05170450C140")]
unsafe trait IApplicationResolver: IUnknown {
    unsafe fn id_for_shortcut(&self, item: *mut c_void, id: *mut PWSTR) -> HRESULT;
    unsafe fn id_for_shortcut_object(&self) -> HRESULT;
    unsafe fn id_for_window(
        &self, window: HWND, id: *mut PWSTR, pinning_prevented: *mut i32, is_explicit: *mut i32, is_embedded: *mut i32,
    ) -> HRESULT;
}

/// 建立、使用與丟掉都要在同一個 STA 執行緒。
pub struct OpenWindows {
    resolver: Option<IApplicationResolver>,
    desktops: Option<IVirtualDesktopManager>,
}

impl OpenWindows {
    /// use_taskbar_rules 是 false 時只用正式的 API，和工作列的判斷方式不能用時相同。
    pub fn new(use_taskbar_rules: bool) -> Self {
        unsafe {
            Self {
                resolver: use_taskbar_rules
                    .then(|| CoCreateInstance(&APPLICATION_RESOLVER, None, CLSCTX_ALL).ok())
                    .flatten(),
                desktops: CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok(),
            }
        }
    }

    /// 會出現在工作列上的視窗，由前到後。
    pub fn list(&self) -> Vec<OpenWindow> {
        unsafe extern "system" fn collect(window: HWND, all: LPARAM) -> BOOL {
            unsafe { (*(all.0 as *mut Vec<HWND>)).push(window) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut all as isize)) };
        all.into_iter()
            .filter(|&window| unsafe { IsWindowVisible(window) }.as_bool() && window_match::is_on_taskbar(self.traits(window)))
            .map(|window| self.describe(window))
            .collect()
    }

    /// 項目不存在或讀不到時，查不到的部分是 None，並標示 not_found；可能只是暫時的。
    pub fn identity(&self, item: &Item) -> AppIdentity {
        let Some(name) = target::shell_name(item) else { return AppIdentity::default() };
        if let Target::AppId(id) = &item.target {
            let id = Some(with_real_path(id));
            return match shell_item(&name) {
                Some(found) => AppIdentity {
                    id,
                    target: text(&found, &LINK_TARGET),
                    has_arguments: text(&found, &LINK_ARGUMENTS).is_some(),
                    is_store_app: matches!(host_environment(&found), STORE_APP | PACKAGED_DESKTOP_APP),
                    ..Default::default()
                },
                None => AppIdentity { id, not_found: true, ..Default::default() },
            };
        }
        if target::is_url_item(item) || Path::new(&name).is_dir() {
            return AppIdentity::default();
        }
        if has_extension(&name, "exe") {
            return AppIdentity { target: Some(name), is_path: true, ..Default::default() };
        }
        if has_extension(&name, "lnk") { self.identity_of_shortcut(&name) } else { AppIdentity::default() }
    }

    fn identity_of_shortcut(&self, path: &str) -> AppIdentity {
        // 檔案不見了、內容壞掉或網路連不上，都先當作沒開。
        let Ok(shortcut) = shortcuts::read(Path::new(path)) else {
            return AppIdentity { not_found: true, ..Default::default() };
        };
        let target = paths::expand_variables(&shortcut.target);
        if !has_extension(&target, "exe") || Path::new(&target).is_dir() {
            return AppIdentity::default();
        }
        let id = self.resolver.as_ref().zip(shell_item(path)).and_then(|(resolver, item)| {
            let mut id = PWSTR::null();
            unsafe { resolver.id_for_shortcut(item.as_raw(), &mut id) }.is_ok().then(|| take_text(id)).flatten()
        });
        AppIdentity {
            id: id.or(shortcut.app_id).map(|id| with_real_path(&id)),
            target: Some(target),
            has_arguments: !shortcut.arguments.trim().is_empty(),
            is_path: true,
            ..Default::default()
        }
    }

    fn traits(&self, window: HWND) -> Traits {
        let style = extended_style(window);
        let mut cloak = 0u32;
        let read = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloak).cast(), 4) };
        let cloak = if read.is_ok() { cloak } else { 0 };
        let has = |flag: WINDOW_EX_STYLE| style.0 & flag.0 != 0;
        Traits {
            visible: unsafe { IsWindowVisible(window) }.as_bool(),
            forced: has(WS_EX_APPWINDOW),
            tool: has(WS_EX_TOOLWINDOW),
            no_activate: has(WS_EX_NOACTIVATE),
            has_owner: unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()),
            cloak,
            has_desktop: cloak == CLOAKED_BY_SHELL && self.has_desktop(window),
        }
    }

    fn has_desktop(&self, window: HWND) -> bool {
        let found = self.desktops.as_ref().and_then(|d| unsafe { d.GetWindowDesktopId(window) }.ok());
        found.is_some_and(|desktop| desktop != GUID::zeroed())
    }

    fn describe(&self, window: HWND) -> OpenWindow {
        let (exe, package_id) = process_of(window);
        let by_taskbar = self.resolver.as_ref().and_then(|resolver| {
            let mut id = PWSTR::null();
            let (mut a, mut b, mut c) = (0, 0, 0);
            unsafe { resolver.id_for_window(window, &mut id, &mut a, &mut b, &mut c) }.is_ok().then(|| take_text(id)).flatten()
        });
        OpenWindow {
            handle: window.0 as isize,
            id: by_taskbar.filter(|id| !id.is_empty()).or_else(|| own_id(window)).or(package_id).map(|id| with_real_path(&id)),
            exe,
            topmost: extended_style(window).0 & WS_EX_TOPMOST.0 != 0,
            minimized: unsafe { IsIconic(window) }.as_bool(),
            title: title_of(window),
        }
    }
}

/// 標題列上的文字，沒有或讀不到時是空的。不問視窗本身，沒有回應的 App 不會讓查詢卡住。
fn title_of(window: HWND) -> String {
    let mut buffer = [0u16; 512];
    let length = unsafe { InternalGetWindowText(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.clamp(0, buffer.len() as i32) as usize])
}

/// 能不能用系統管理員身分啟動，和開始功能表有沒有「以系統管理員身分執行」相同。
/// 不問右鍵選單本身：那會載入別的程式的外掛，又慢又可能出錯。要在 STA 執行緒呼叫。
pub fn can_run_as_admin(item: &Item) -> bool {
    let Some(name) = target::shell_name(item) else { return false };
    let by_id = matches!(item.target, Target::AppId(_));
    if !by_id && !has_extension(&name, "lnk") {
        return is_program(&name) && !Path::new(&name).is_dir();
    }
    let Some(found) = shell_item(&name) else { return false };
    match host_environment(&found) {
        STORE_APP => false,
        PACKAGED_DESKTOP_APP => true,
        _ => text(&found, &LINK_TARGET).is_some_and(|target| is_program(&target)),
    }
}

// 捷徑的目標也可能是網址，https://example.com 的結尾看起來就像 .com 程式。
fn is_program(path: &str) -> bool {
    !target::is_url(path) && ["exe", "com", "bat", "cmd", "msc"].iter().any(|e| has_extension(path, e))
}

/// 識別碼是路徑時，Windows 會把 Program Files 這類資料夾寫成 {GUID}，換成實際路徑才能和啟動目標比對。
/// 不是這種寫法，或不認得的 GUID，原樣傳回。
fn with_real_path(id: &str) -> String {
    let real = id.split_once('\\').and_then(|(folder, rest)| {
        let inner = folder.strip_prefix('{')?.strip_suffix('}')?;
        let guid = GUID::try_from(inner).ok()?;
        Some(format!(r"{}\{rest}", crate::folders::known(&guid)?.display()))
    });
    real.unwrap_or_else(|| id.to_string())
}

fn extended_style(window: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32)
}

/// Shell 找不到這個名稱時是 None。
fn shell_item(name: &str) -> Option<IShellItem2> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) }.ok()
}

/// 查不到時是 0。
fn host_environment(item: &IShellItem2) -> u32 {
    unsafe { item.GetUInt32(&HOST_ENVIRONMENT) }.unwrap_or(0)
}

fn text(item: &IShellItem2, key: &PROPERTYKEY) -> Option<String> {
    unsafe { item.GetString(key) }.ok().and_then(take_text).filter(|text| !text.trim().is_empty())
}

/// 執行檔與套件的識別碼。
fn process_of(window: HWND) -> (Option<String>, Option<String>) {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { return (None, None) };
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let exe = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size)
            .ok()
            .map(|_| String::from_utf16_lossy(&buffer[..size as usize]));
        let mut size = buffer.len() as u32;
        let package = GetApplicationUserModelId(process, &mut size, Some(PWSTR(buffer.as_mut_ptr())));
        let package = package.is_ok().then(|| crate::com::text_in(&buffer[..size as usize]));
        let _ = CloseHandle(process);
        (exe, package)
    }
}

/// App 替視窗設定的識別碼。
fn own_id(window: HWND) -> Option<String> {
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window) }.ok()?;
    text_of(&unsafe { store.GetValue(&APP_USER_MODEL_ID) }.ok()?)
}

/// 這種副檔名有沒有指定用哪個程式開啟。extension 包含前面的點。
pub fn has_association(extension: &str) -> bool {
    let mut length = 0;
    // 沒有給緩衝區時，查得到會回 S_FALSE，查不到是負的錯誤碼。
    unsafe {
        AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_PROGID, &HSTRING::from(extension), PCWSTR::null(), None, &mut length)
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use taskbarpop_core::json::same_text;
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_core::window_match::Opener;
    use windows_core::w;

    const SYSTEM: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";

    fn system(name: &str) -> String {
        format!(r"{}\System32\{name}", std::env::var("SystemRoot").unwrap())
    }

    fn shortcut(path: &Path, target: &str, arguments: &str) -> Item {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetArguments(&HSTRING::from(arguments)).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(path.as_os_str()), true).unwrap();
        }
        Item::path("項目", path.to_str().unwrap())
    }

    #[test]
    fn items_are_recognized_by_path_target_or_id() {
        in_sta(|| {
            let temp = TempFolder::new();
            let windows = OpenWindows::new(true);
            let exe = windows.identity(&Item::path("a", "D:/P/PTTStar.exe"));
            assert_eq!(exe, AppIdentity { target: Some(r"D:\P\PTTStar.exe".into()), is_path: true, ..Default::default() });
            for (arguments, expected) in [("", false), ("a.txt", true)] {
                let found = windows.identity(&shortcut(&temp.file("a.lnk"), &system("notepad.exe"), arguments));
                assert!(same_text(found.target.as_deref().unwrap(), &system("notepad.exe")));
                assert_eq!((found.has_arguments, found.is_path), (expected, true));
            }
            // Windows 內建的捷徑：命令提示字元沒有參數，「Windows 工具」有。
            let cmd = windows.identity(&Item::app("命令提示字元", &format!(r"{SYSTEM}\cmd.exe")));
            assert!(same_text(cmd.id.as_deref().unwrap(), &system("cmd.exe")));
            assert!(same_text(cmd.target.as_deref().unwrap(), &system("cmd.exe")));
            assert!(!cmd.has_arguments && !cmd.is_path);
            assert!(windows.identity(&Item::app("Windows 工具", "Microsoft.Windows.AdministrativeTools")).has_arguments);
            let unknown = windows.identity(&Item::app("舊 App", "TaskbarPop.Tests.NoSuchApp"));
            assert_eq!(unknown, AppIdentity { id: Some("TaskbarPop.Tests.NoSuchApp".into()), not_found: true, ..Default::default() });
        });
    }

    #[test]
    fn shortcut_with_its_own_app_id_keeps_it() {
        in_sta(|| {
            let temp = TempFolder::new();
            shortcuts::write(&temp.file("開發.lnk"), "dev", Path::new(&system("notepad.exe")), Path::new("")).unwrap();
            for rules in [true, false] {
                let found = OpenWindows::new(rules).identity(&Item::path("a", temp.file("開發.lnk").to_str().unwrap()));
                assert_eq!(found.id, Some(shortcuts::app_id_for("dev")));
            }
        });
    }

    #[test]
    fn files_folders_and_urls_have_no_identity() {
        in_sta(|| {
            let temp = TempFolder::new();
            let windows = OpenWindows::new(true);
            std::fs::write(temp.file("README.md"), "").unwrap();
            std::fs::create_dir(temp.file("資料夾.exe")).unwrap();
            std::fs::write(temp.file("壞掉.lnk"), "not a shortcut").unwrap();
            let own = |name: &str| Item::path("a", temp.file(name).to_str().unwrap());
            for item in [
                own("README.md"),
                own("資料夾.exe"),
                Item::path("a", "https://example.com/a.exe"),
                shortcut(&temp.file("b.lnk"), temp.file("README.md").to_str().unwrap(), ""),
                shortcut(&temp.file("c.lnk"), temp.path().to_str().unwrap(), ""),
                Item::path("a", "C:\\X\\a\0b.exe"),
                Item::path("a", &format!(r"C:\X\{}.lnk", "a".repeat(40000))),
            ] {
                assert_eq!(windows.identity(&item), AppIdentity::default());
                assert!(!can_run_as_admin(&item));
            }
            for name in ["壞掉.lnk", "沒有.lnk"] {
                assert_eq!(windows.identity(&own(name)), AppIdentity { not_found: true, ..Default::default() });
            }
        });
    }

    #[test]
    fn only_programs_can_run_as_administrator() {
        in_sta(|| {
            let temp = TempFolder::new();
            for (item, expected) in [
                (Item::path("a", r"C:\X\a.exe"), true),
                (Item::path("a", r"C:\X\A.BAT"), true),
                (Item::path("a", r"C:\X\a.msc"), true),
                (Item::path("a", r"C:\X\a.txt"), false),
                (Item::path("a", r"C:\X\沒有.lnk"), false),
                (shortcut(&temp.file("a.lnk"), &system("notepad.exe"), "a.txt"), true),
                // 指到網頁的捷徑，就算網址看起來像程式。
                (shortcut(&temp.file("b.lnk"), "https://example.com", ""), false),
                (shortcut(&temp.file("c.lnk"), "https://example.com/a.exe", ""), false),
                (Item::app("a", &format!(r"{SYSTEM}\cmd.exe")), true),
                (Item::app("a", "Microsoft.Windows.Explorer"), false),
                (Item::app("a", "TaskbarPop.Tests.NoSuchApp"), false),
                // 設定是一般的商店 App；包成商店 App 的記事本沒有啟動目標，只能靠它的種類判斷。
                (Item::app("a", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"), false),
                // Windows Server 沒有這一個，查不到就不能用系統管理員身分執行。
                (Item::app("a", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"), !crate::testing::is_windows_server()),
            ] {
                assert_eq!(can_run_as_admin(&item), expected, "{item:?}");
            }
        });
    }

    #[test]
    fn only_apps_can_be_given_files() {
        in_sta(|| {
            let temp = TempFolder::new();
            let windows = OpenWindows::new(true);
            std::fs::write(temp.file("a.txt"), "").unwrap();
            std::fs::write(temp.file("a.msc"), "").unwrap();
            let own = |name: &str| Item::path("a", temp.file(name).to_str().unwrap());
            let opener = |item: &Item| match windows.identity(item).opener() {
                Some(Opener::Program(path)) => format!("程式 {}", path.to_lowercase()),
                Some(Opener::Store(id)) => format!("商店 {id}"),
                None => String::new(),
            };
            let notepad = format!("程式 {}", system("notepad.exe").to_lowercase());
            let cmd = format!("程式 {}", system("cmd.exe").to_lowercase());
            for (item, expected) in [
                (Item::path("a", &system("notepad.exe")), notepad.as_str()),
                (shortcut(&temp.file("b.lnk"), &system("notepad.exe"), ""), &notepad),
                (Item::app("a", &format!(r"{SYSTEM}\cmd.exe")), &cmd),
                (shortcut(&temp.file("c.lnk"), &system("notepad.exe"), "a.txt"), ""),
                (shortcut(&temp.file("d.lnk"), temp.file("a.msc").to_str().unwrap(), ""), ""),
                (Item::app("a", "Microsoft.Windows.AdministrativeTools"), ""),
                (own("a.txt"), ""),
                (own("a.msc"), ""),
                (Item::path("a", temp.path().to_str().unwrap()), ""),
                (Item::path("a", "https://example.com/a.exe"), ""),
                (Item::app("a", "TaskbarPop.Tests.NoSuchApp"), ""),
            ] {
                assert_eq!(opener(&item), expected, "{item:?}");
            }
            const SETTINGS: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
            assert_eq!(opener(&Item::app("設定", SETTINGS)), format!("商店 {SETTINGS}"));
            // Windows Server 沒有這一個。
            if !crate::testing::is_windows_server() {
                const NOTEPAD: &str = "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";
                assert_eq!(opener(&Item::app("記事本", NOTEPAD)), format!("商店 {NOTEPAD}"));
            }
        });
    }

    #[test]
    fn known_folder_in_an_id_becomes_its_real_path() {
        assert!(same_text(&with_real_path(&format!(r"{SYSTEM}\cmd.exe")), &system("cmd.exe")));
        for id in ["", "Chrome", r"C:\X\a.exe", r"{00000000-1111-2222-3333-444444444444}\a.exe", r"{not-a-guid}\a.exe", SYSTEM] {
            assert_eq!(with_real_path(id), id);
        }
    }

    struct Hidden(HWND);

    impl Hidden {
        fn new(style: WINDOW_STYLE, extended: WINDOW_EX_STYLE, owner: Option<HWND>) -> Self {
            Self::titled(PCWSTR::null(), style, extended, owner)
        }

        fn titled(title: PCWSTR, style: WINDOW_STYLE, extended: WINDOW_EX_STYLE, owner: Option<HWND>) -> Self {
            Self(unsafe { CreateWindowExW(extended, w!("STATIC"), title, style, 0, 0, 100, 100, owner, None, None, None) }.unwrap())
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn hidden_windows_are_described_but_not_listed() {
        in_sta(|| {
            let windows = OpenWindows::new(true);
            let none = WINDOW_EX_STYLE(0);
            let plain = Hidden::new(WS_POPUP, none, None);
            let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(plain.0) }.unwrap();
            unsafe { store.SetValue(&APP_USER_MODEL_ID, &shortcuts::text_value(&format!(r"{SYSTEM}\notepad.exe")).unwrap()) }.unwrap();
            for rules in [true, false] {
                let open = OpenWindows::new(rules).describe(plain.0);
                assert_eq!(open.exe.as_deref(), std::env::current_exe().unwrap().to_str());
                let belongs = |name: &str| window_match::belongs(&open, &windows.identity(&Item::path("a", &system(name))));
                assert!(belongs("notepad.exe") && !belongs("cmd.exe"));
            }
            let own = Hidden::new(WS_POPUP, none, None);
            assert!(windows.describe(own.0).id.is_some());
            assert_eq!(OpenWindows::new(false).describe(own.0).id, None);

            let topmost = Hidden::new(WS_POPUP, WS_EX_TOPMOST, None);
            let minimized = Hidden::new(WS_POPUP | WS_MINIMIZE, none, None);
            let state = |w: &Hidden| (windows.describe(w.0).topmost, windows.describe(w.0).minimized);
            assert_eq!((state(&topmost), state(&minimized)), ((true, false), (false, true)));

            let traits = |w: &Hidden| {
                let t = windows.traits(w.0);
                (t.visible, t.forced, t.tool, t.no_activate, t.has_owner)
            };
            assert_eq!(traits(&own), (false, false, false, false, false));
            assert_eq!(traits(&Hidden::new(WS_POPUP, WS_EX_APPWINDOW, None)), (false, true, false, false, false));
            assert_eq!(traits(&Hidden::new(WS_POPUP, WS_EX_TOOLWINDOW, None)), (false, false, true, false, false));
            assert_eq!(traits(&Hidden::new(WS_POPUP, WS_EX_NOACTIVATE, None)), (false, false, false, true, false));
            assert_eq!(traits(&Hidden::new(WS_POPUP, none, Some(own.0))), (false, false, false, false, true));
            assert!(windows.list().iter().all(|w| w.handle != own.0.0 as isize));
        });
    }

    #[test]
    fn windows_are_described_with_their_titles() {
        in_sta(|| {
            let windows = OpenWindows::new(true);
            let titled = Hidden::titled(w!("TaskbarPop 標題測試 &1"), WS_POPUP, WINDOW_EX_STYLE(0), None);
            assert_eq!(windows.describe(titled.0).title, "TaskbarPop 標題測試 &1");
            let untitled = Hidden::new(WS_POPUP, WINDOW_EX_STYLE(0), None);
            assert_eq!(windows.describe(untitled.0).title, "");
            // 比緩衝區長的標題只留前面，不會讀到別的東西。
            let text = HSTRING::from("長".repeat(600));
            let long = Hidden::titled(PCWSTR(text.as_ptr()), WS_POPUP, WINDOW_EX_STYLE(0), None);
            assert_eq!(windows.describe(long.0).title, "長".repeat(511));
        });
    }

    /// 人工確認用：印出目前工作列上每個視窗的類別與標題，看商店 App 的外框視窗有沒有標題。
    /// cargo test -p taskbarpop-shell --locked listed_window_titles -- --ignored --nocapture
    #[test]
    #[ignore = "只印出這台電腦目前的視窗，沒有可以比對的固定答案"]
    fn listed_window_titles() {
        in_sta(|| {
            for window in OpenWindows::new(true).list() {
                let mut class = [0u16; 256];
                let length = unsafe { GetClassNameW(HWND(window.handle as *mut _), &mut class) };
                println!("{:>10} {:<32} {:?}", window.handle, String::from_utf16_lossy(&class[..length.max(0) as usize]), window.title);
            }
        });
    }

    #[test]
    fn associations_are_known() {
        assert!(has_association(".txt") && !has_association(".taskbarpop-no-such"));
    }
}
