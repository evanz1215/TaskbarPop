//! 視窗屬於哪個 App、要切換到哪一個。規則寫在這裡，實際的視窗由執行檔那邊列出。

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

fn same(a: &Option<String>, b: &Option<String>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if !a.is_empty() && same_text(a, b))
}
