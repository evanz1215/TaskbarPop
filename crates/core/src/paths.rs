//! 使用者資料夾裡的檔案位置。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::win;

pub const HOME_VARIABLE: &str = "TASKBARPOP_HOME";
pub const TRAY_VARIABLE: &str = "TASKBARPOP_TRAY";
pub const TRACE_VARIABLE: &str = "TASKBARPOP_TRACE";

/// 開發中的版本用自己的資料夾，才不會碰到正在使用的 1.3.0。
pub const HOME_NAME: &str = if cfg!(feature = "official") { ".taskbarpop" } else { ".taskbarpop-rs" };

/// 這個程式在 Windows 裡的名字：開始功能表的資料夾、開機啟動項目與識別碼的開頭。
pub const PROGRAM: &str = if cfg!(feature = "official") { "TaskbarPop" } else { "TaskbarPop-rs" };

fn custom_home() -> Option<String> {
    std::env::var(HOME_VARIABLE).ok().filter(|value| !value.trim().is_empty())
}

pub fn has_custom_home() -> bool {
    custom_home().is_some()
}

pub fn home() -> PathBuf {
    custom_home().map_or_else(default_home, |custom| absolute(Path::new(&custom)))
}

fn default_home() -> PathBuf {
    static PROFILE: OnceLock<PathBuf> = OnceLock::new();
    PROFILE.get_or_init(|| win::user_profile().unwrap_or_else(|| std::env::var_os("USERPROFILE").unwrap_or_default().into())).join(HOME_NAME)
}

/// 用路徑判斷而不是看有沒有設定環境變數，因為它也可能指向預設的位置。
pub fn is_default_home() -> bool {
    same_path(&home(), &default_home())
}

pub fn groups_file() -> PathBuf {
    home().join("groups.json")
}
/// 群組存好了、捷徑還沒重建完的記號，和 groups.json 放在一起；讀寫在 shell 的 rebuild_lock。
pub fn pending_file(groups: &Path) -> PathBuf {
    groups.with_file_name("shortcuts.pending")
}
pub fn settings_file() -> PathBuf {
    home().join("settings.json")
}
pub fn shortcuts_folder() -> PathBuf {
    home().join("shortcuts")
}
pub fn icons_folder() -> PathBuf {
    home().join("icons")
}
/// 使用者自己選的圖示，groups.json 裡只寫檔名。
pub fn custom_icons_folder() -> PathBuf {
    home().join("custom-icons")
}
pub fn app_folder() -> PathBuf {
    home().join("app")
}
/// 安裝檔在換掉 app 之前留的一份舊程式；它存在就代表上一次安裝沒有完成。
pub fn old_app_folder() -> PathBuf {
    home().join("app-old")
}
pub fn updates_folder() -> PathBuf {
    home().join("updates")
}
pub fn error_log_file() -> PathBuf {
    home().join("error.log")
}
pub fn trace_file() -> PathBuf {
    home().join("trace.log")
}
/// 常駐程式註冊不成的快捷鍵；格式見 hotkey。
pub fn hotkeys_file() -> PathBuf {
    home().join("hotkeys.json")
}

/// 用別的資料夾執行時不放右下角圖示，測試才不會動到使用者的工作列；檢查腳本用環境變數要求照放。
pub fn shows_tray_icon() -> bool {
    is_default_home() || std::env::var(TRAY_VARIABLE).is_ok_and(|value| value == "1")
}

/// 完整路徑，也會處理 .. 與 /；檔案不需要存在。
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// 不分大小寫，也不管結尾的斜線。
pub fn same_path(a: &Path, b: &Path) -> bool {
    let clean = |path: &Path| absolute(path).to_string_lossy().trim_end_matches('\\').to_string();
    crate::json::same_text(&clean(a), &clean(b))
}

/// 展開 %NAME%；沒有這個變數時照原樣留著，和 Windows 相同。
pub fn expand_variables(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest[1..].find('%').map(|end| end + 1) else { break };
        match Some(&rest[1..end]).filter(|name| !name.is_empty() && !name.contains(['=', '\0'])).and_then(|n| std::env::var(n).ok()) {
            Some(value) => {
                out.push_str(&value);
                rest = &rest[end + 1..];
            }
            None => {
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_variables_are_expanded_and_others_stay() {
        let root = std::env::var("SystemRoot").unwrap();
        for (text, expected) in [
            ("%SystemRoot%\\x", format!("{root}\\x")),
            ("%NoSuchThing%systemroot%", format!("%NoSuchThing{root}")),
            ("100% a", "100% a".into()),
            ("%%", "%%".into()),
        ] {
            assert_eq!(expand_variables(text), expected);
        }
    }

    #[test]
    fn paths_compare_without_case_or_trailing_slash() {
        assert!(same_path(Path::new("C:\\A\\b\\"), Path::new("c:/a/x/../B")));
        assert!(!same_path(Path::new("C:\\A"), Path::new("C:\\AB")));
    }
}
