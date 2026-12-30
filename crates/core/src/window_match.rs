//! 視窗屬於哪個 App、要切換到哪一個。規則寫在這裡，實際的視窗由執行檔那邊列出。

use std::path::Path;

use crate::json::same_text;

/// Windows 隱藏的視窗：在別的虛擬桌面，或 App 已經關掉。
pub const CLOAKED_BY_SHELL: u32 = 2;

/// 工作列上的一個視窗。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenWindow {
    pub handle: isize,
    /// 工作列分組用的識別碼；None 是工作列的判斷方式不能用，視窗自己也沒有設定。
    pub id: Option<String>,
    /// 執行檔的完整路徑，查不到時是 None。
    pub exe: Option<String>,
    pub topmost: bool,
    pub minimized: bool,
    /// 標題列上的文字，沒有時是空的。
    pub title: String,
}

/// 清單上的一個視窗：選了要切換到哪一個，以及給人看的標題。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub handle: isize,
    pub title: String,
}

/// 群組裡的項目用什麼認出它的視窗；檔案、資料夾與網址兩個都是 None，對不到任何視窗。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppIdentity {
    pub id: Option<String>,
    /// 啟動目標的完整路徑。
    pub target: Option<String>,
    /// 啟動目標帶參數，同一個執行檔可能是好幾個不同的項目。
    pub has_arguments: bool,
    /// 項目是用路徑加入的，不是 appId。
    pub is_path: bool,
    /// 這次沒查到，例如網路上的捷徑暫時連不上，之後要再查。
    pub not_found: bool,
    pub can_run_as_admin: bool,
    /// 從商店安裝的 App，包括包成商店 App 的桌面程式。
    pub is_store_app: bool,
}

/// 怎麼把檔案交給 App 開啟。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opener {
    /// 執行檔的完整路徑，檔案的路徑當參數。
    Program(String),
    /// 商店 App 的識別碼。
    Store(String),
}

impl AppIdentity {
    /// 不是 App 的（文件、資料夾、網址、帶參數的捷徑、.msc 之類）是 None；還沒查到的也是。
    pub fn opener(&self) -> Option<Opener> {
        if self.is_store_app {
            return self.id.clone().map(Opener::Store);
        }
        // 網址的結尾也可能是 .exe，但不是完整路徑。
        let is_program = |target: &&String| {
            let path = Path::new(target);
            path.is_absolute() && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        };
        self.target.as_ref().filter(|_| !self.has_arguments).filter(is_program).cloned().map(Opener::Program)
    }
}

/// 決定視窗會不會出現在工作列上的條件。
#[derive(Clone, Copy, Debug, Default)]
pub struct Traits {
    pub visible: bool,
    /// App 自己要求放上工作列，不管下面三項。
    pub forced: bool,
    pub tool: bool,
    pub no_activate: bool,
    pub has_owner: bool,
    /// DWMWA_CLOAKED：0 是沒有隱藏，1 是 App 自己隱藏，2 是 Windows 隱藏。
    pub cloak: u32,
    /// 有虛擬桌面編號。
    pub has_desktop: bool,
}

pub fn is_on_taskbar(window: Traits) -> bool {
    window.visible
        && (window.forced || !(window.tool || window.no_activate || window.has_owner))
        // 已經關掉的 App 留下的視窗沒有虛擬桌面編號。
        && (window.cloak == 0 || (window.cloak == CLOAKED_BY_SHELL && window.has_desktop))
}

pub fn belongs(window: &OpenWindow, app: &AppIdentity) -> bool {
    if same(&window.id, &app.id) {
        return true;
    }
    if app.has_arguments {
        return false;
    }
    if same(&window.id, &app.target) {
        return true;
    }
    // appId 項目有識別碼可比時不看執行檔，否則 Edge 的網頁 App 會被當成 Edge。
    (app.is_path || window.id.is_none()) && same(&window.exe, &app.target)
}

/// 點 App 時要切換到的視窗；沒有開著時是 None。視窗由前到後，包含所有 App 的。
pub fn choose<'a>(front_to_back: &'a [OpenWindow], app: &AppIdentity) -> Option<&'a OpenWindow> {
    let mut own = front_to_back.iter().filter(|window| belongs(window, app));
    // 置頂的視窗永遠排在前面，不代表正在使用。
    let front = front_to_back.iter().find(|window| !window.topmost && !window.minimized);
    match front {
        // 已經在用這個 App，換到最久沒用的，連點才能輪流看完每個視窗。
        Some(front) if belongs(front, app) => own.rfind(|window| !std::ptr::eq(*window, front)).or(Some(front)),
        _ => own.next(),
    }
}

/// App 的全部視窗，由前到後，也就是最近用過的在前面。視窗包含所有 App 的。
pub fn all(front_to_back: &[OpenWindow], app: &AppIdentity) -> Vec<Listed> {
    let own = front_to_back.iter().filter(|window| belongs(window, app));
    own.map(|window| Listed { handle: window.handle, title: window.title.clone() }).collect()
}

fn same(a: &Option<String>, b: &Option<String>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if !a.is_empty() && same_text(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: Option<&str>, target: Option<&str>) -> AppIdentity {
        AppIdentity { id: id.map(Into::into), target: target.map(Into::into), ..Default::default() }
    }

    fn owns(app: &AppIdentity, id: Option<&str>, exe: Option<&str>) -> bool {
        belongs(&OpenWindow { id: id.map(Into::into), exe: exe.map(Into::into), ..Default::default() }, app)
    }

    #[test]
    fn windows_belong_by_id_then_target_then_executable() {
        const EXE: &str = r"C:\E\msedge.exe";
        let edge = app(Some("MSEdge"), Some(EXE));
        for (id, exe, expected) in [
            (Some("msedge"), Some(EXE), true),
            // Edge 的網頁 App 不是 Edge。
            (Some("MSEdge._crx_abc"), Some(EXE), false),
            (Some("Other"), Some(EXE), false),
            (Some(r"c:\e\MSEDGE.EXE"), Some(r"C:\E\other.exe"), true),
            (None, Some(r"c:\e\MSEDGE.exe"), true),
            (None, Some(r"C:\E\other.exe"), false),
        ] {
            assert_eq!(owns(&edge, id, exe), expected, "{id:?} {exe:?}");
        }
        let by_path = AppIdentity { is_path: true, ..app(None, Some(r"D:\P\PTTStar.exe")) };
        assert!(owns(&by_path, Some("PTTStar.AppID.NoVersion"), Some(r"d:\p\pttstar.EXE")));
    }

    #[test]
    fn only_programs_without_arguments_and_store_apps_open_files() {
        const EXE: &str = r"C:\P\App.EXE";
        let program = || Some(Opener::Program(EXE.into()));
        let store = |target: Option<&str>| AppIdentity { is_store_app: true, ..app(Some("Store!App"), target) };
        for (identity, expected) in [
            (AppIdentity { is_path: true, ..app(None, Some(EXE)) }, program()),
            (app(Some("App"), Some(EXE)), program()),
            (AppIdentity { has_arguments: true, ..app(Some("App"), Some(EXE)) }, None),
            // 有沒有執行檔路徑都用商店的方式開。
            (store(None), Some(Opener::Store("Store!App".into()))),
            (store(Some(EXE)), Some(Opener::Store("Store!App".into()))),
            (app(Some("App"), None), None),
            (app(Some("App"), Some(r"C:\W\services.msc")), None),
            (app(Some("App"), Some(r"C:\W\a.bat")), None),
            (app(Some("App"), Some(r"C:\W\a.chm")), None),
            (app(Some("App"), Some("https://example.com/a.exe")), None),
            (AppIdentity { not_found: true, ..app(Some("App"), None) }, None),
            (AppIdentity::default(), None),
        ] {
            assert_eq!(identity.opener(), expected, "{identity:?}");
        }
    }

    #[test]
    fn items_sharing_a_launcher_are_told_apart_only_by_id() {
        const EXE: &str = r"C:\H\launcher.exe";
        for is_path in [false, true] {
            let item = |id| AppIdentity { has_arguments: true, is_path, ..app(Some(id), Some(EXE)) };
            for id in [None, Some(EXE)] {
                assert!(!owns(&item("Game.1"), id, Some(EXE)));
            }
            assert!(owns(&item("Game.1"), Some("Game.1"), Some(EXE)));
            assert!(!owns(&item("Game.2"), Some("Game.1"), Some(EXE)));
        }
    }

    #[test]
    fn files_folders_and_urls_have_no_windows() {
        for (id, exe) in [(None, None), (Some(""), Some("")), (Some("Notepad"), Some(r"C:\W\notepad.exe"))] {
            assert!(!owns(&AppIdentity::default(), id, exe));
            assert!(!owns(&AppIdentity { is_path: true, ..app(Some(""), Some("")) }, id, exe));
        }
    }

    #[test]
    fn only_windows_shown_on_the_taskbar_count() {
        let normal = Traits { visible: true, ..Default::default() };
        for (cloak, has_desktop, expected) in
            [(0, false, true), (2, true, true), (2, false, false), (1, true, false), (3, true, false), (4, true, false)]
        {
            assert_eq!(is_on_taskbar(Traits { cloak, has_desktop, ..normal }), expected, "{cloak} {has_desktop}");
        }
        for hidden in [
            Traits { tool: true, ..normal },
            Traits { has_owner: true, ..normal },
            Traits { no_activate: true, ..normal },
            Traits { visible: false, ..normal },
            Traits { forced: true, visible: false, ..normal },
            Traits { forced: true, cloak: 2, ..normal },
        ] {
            assert!(!is_on_taskbar(hidden), "{hidden:?}");
        }
        assert!(is_on_taskbar(Traits { forced: true, has_owner: true, tool: true, no_activate: true, ..normal }));
    }

    // 視窗由前到後，用空格分開。第一個字母是 App；T 開頭是置頂視窗，TA 屬於 A，T1 屬於別的 App；後面加 - 是最小化。
    #[test]
    fn chosen_window() {
        for (front_to_back, wanted, expected) in [
            ("A1 B1 A2", "B", Some("B1")),
            ("A1 B1 A2", "A", Some("A2")),
            ("A1 A2 A3", "A", Some("A3")),
            ("B1 A1 A2", "A", Some("A1")),
            ("T1 A1 A2", "A", Some("A2")),
            ("TA B1 A1", "A", Some("TA")),
            ("TA A1 B1", "A", Some("TA")),
            ("A1- A2-", "A", Some("A1-")),
            ("A1- B1 A2", "A", Some("A1-")),
            ("A1 A2-", "A", Some("A2-")),
            ("A1", "A", Some("A1")),
            ("A1 B1", "A", Some("A1")),
            ("TA", "A", Some("TA")),
            ("B1 T1", "A", None),
            ("", "A", None),
        ] {
            let names: Vec<&str> = front_to_back.split_whitespace().collect();
            let windows: Vec<OpenWindow> = (0..)
                .zip(&names)
                .map(|(handle, name)| OpenWindow {
                    handle,
                    id: Some(if name.starts_with("TA") { "A" } else { &name[..1] }.into()),
                    exe: None,
                    topmost: name.starts_with('T'),
                    minimized: name.ends_with('-'),
                    title: String::new(),
                })
                .collect();
            let chosen = choose(&windows, &app(Some(wanted), None)).map(|window| names[window.handle as usize]);
            assert_eq!(chosen, expected, "{front_to_back} {wanted}");
        }
    }

    #[test]
    fn all_windows_of_an_app_are_listed_front_to_back() {
        let window = |handle, id: &str, title: &str| OpenWindow { handle, id: Some(id.into()), title: title.into(), ..Default::default() };
        let windows = [window(99, "B", "別的"), window(11, "A", "甲"), window(12, "A", "乙")];
        let listed = |handle, title: &str| Listed { handle, title: title.into() };
        assert_eq!(all(&windows, &app(Some("A"), None)), [listed(11, "甲"), listed(12, "乙")]);
        assert_eq!(all(&windows, &app(Some("B"), None)), [listed(99, "別的")]);
        assert_eq!(all(&windows, &app(Some("C"), None)), []);
        assert_eq!(all(&windows, &AppIdentity::default()), []);
    }
}
