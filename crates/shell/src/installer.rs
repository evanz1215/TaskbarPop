//! 準備與更新群組的捷徑。都要在 STA 執行緒呼叫，回傳程式的結束碼。

use std::io;
use std::path::Path;

use taskbarpop_core::config::Config;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{paths, safe_file, suggestions};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR};

use crate::shortcuts::{self, Places, Written};
use crate::{app_catalog, error_log, folders, rebuild_lock};

/// 準備 groups.json、圖示與捷徑。exe 是捷徑要指向的執行檔。
pub fn run(open_folder: bool, exe: &Path, show: impl FnOnce(&str)) -> io::Result<i32> {
    suggestions::write_if_missing(&paths::groups_file(), app_catalog::list)?;
    let Updated { config, written, problem } = update_shortcuts(exe)?;
    let mut messages = config.errors.clone();
    messages.extend(problem);
    if open_folder {
        let folder = HSTRING::from(paths::shortcuts_folder().as_os_str());
        unsafe { ShellExecuteW(None, PCWSTR::null(), &folder, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    }
    if config.errors.is_empty() && written.is_empty() && config.empty_groups.is_empty() {
        messages.push(Texts::current().no_groups_installed());
    }
    if !messages.is_empty() {
        show(&messages.join("\n"));
    }
    Ok(if config.errors.is_empty() { 0 } else { 1 })
}

/// 安裝檔複製完檔案後呼叫：更新已經有的群組的捷徑與圖示。還沒有 groups.json 時不產生任何檔案。
/// 安裝可能是安靜模式，所以不顯示訊息：失敗與 groups.json 寫錯的地方都寫進 error.log，結束碼一律是 0。
pub fn after_install(exe: &Path) -> i32 {
    if paths::groups_file().exists() {
        // 設定捷徑沒有更新時，update_shortcuts 已經寫進 error.log 了。
        match update_shortcuts(exe) {
            Ok(Updated { config, .. }) if config.errors.is_empty() => {}
            Ok(Updated { config, .. }) => error_log::write(config.errors.join("\n")),
            Err(error) => error_log::write(error),
        }
    }
    0
}

/// 安裝最後一頁勾選桌面捷徑時由安裝檔呼叫。不顯示訊息：失敗寫進 error.log，結束碼是 1。
pub fn add_to_desktop(exe: &Path) -> i32 {
    match shortcuts::write_desktop(&folders::desktop(), exe) {
        Ok(()) => 0,
        Err(error) => {
            error_log::write(error);
            1
        }
    }
}

struct Updated {
    config: Config,
    written: Written,
    /// 設定捷徑沒有更新時要告訴使用者的話。
    problem: Option<String>,
}

/// 照 groups.json 重建所有群組與設定視窗的捷徑；別的程式正在重建時等它做完。
fn update_shortcuts(exe: &Path) -> io::Result<Updated> {
    let places =
        Places { exe: exe.into(), shortcuts: paths::shortcuts_folder(), icons: paths::icons_folder(), start_menu: folders::start_menu() };
    let (config, written) =
        rebuild_lock::run(&paths::groups_file(), |turn| {
            let written = shortcuts::rebuild_groups(turn.config, &places, turn.patience, |_, _| Vec::new())?;
            Ok((turn.config.clone(), written))
        })?;
    // 不能算失敗：群組都做好了。
    let problem = shortcuts::write_settings(&places.shortcuts, exe).err().map(|error| {
        error_log::write(&error);
        Texts::current().shortcuts_not_updated(&safe_file::reason(&error))
    });
    app_catalog::refresh_icons();
    Ok(Updated { config, written, problem })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::testing::TestHome;
    use std::path::PathBuf;

    const GROUPS: &str = r#"{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer" } ] } ] }"#;

    fn exe(home: &TestHome) -> PathBuf {
        home.0.file("app").join("TaskbarPop.exe")
    }

    fn log() -> String {
        std::fs::read_to_string(paths::error_log_file()).unwrap_or_default()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn after_the_first_install_nothing_is_written() {
        let home = TestHome::new();
        assert_eq!(in_sta(|| after_install(&exe(&home))), 0);
        assert!(names(home.0.path()).is_empty());
    }

    #[test]
    fn after_an_update_the_shortcuts_are_made_again_and_errors_are_logged() {
        let home = TestHome::new();
        std::fs::write(paths::groups_file(), GROUPS).unwrap();
        in_sta(|| {
            assert_eq!(after_install(&exe(&home)), 0);
            assert_eq!(names(&paths::shortcuts_folder()), ["TaskbarPop 設定.lnk", "開發.lnk"]);
            assert_eq!(std::fs::read_to_string(paths::groups_file()).unwrap(), GROUPS);
            assert_eq!(log(), "");
            // 原本的群組寫錯了 id，另外多一個正確的。
            let item = r#"[ { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer" } ]"#;
            let broken = format!(
                r#"{{ "groups": [ {{ "id": "DEV", "name": "開發", "items": {item} }}, {{ "id": "chat", "name": "通訊", "items": {item} }} ] }}"#
            );
            std::fs::write(paths::groups_file(), broken).unwrap();
            assert_eq!(after_install(&exe(&home)), 0);
        });
        assert!(log().contains("第 1 個群組的 id「DEV」不能用，只能是小寫英數字和連字號，最多 32 個字。"));
        assert_eq!(names(&paths::shortcuts_folder()), ["TaskbarPop 設定.lnk", "通訊.lnk", "開發.lnk"]);
    }

    #[test]
    fn after_an_update_failures_are_only_logged() {
        let home = TestHome::new();
        std::fs::write(paths::groups_file(), GROUPS).unwrap();
        std::fs::write(paths::shortcuts_folder(), "這裡應該是資料夾").unwrap();
        assert_eq!(in_sta(|| after_install(&exe(&home))), 0);
        assert!(!log().is_empty());
        for file in [paths::shortcuts_folder(), paths::error_log_file()] {
            std::fs::remove_file(file).unwrap();
        }
        std::fs::create_dir(paths::shortcuts_folder()).unwrap();
        let taken = paths::shortcuts_folder().join("TaskbarPop 設定.lnk");
        std::fs::write(&taken, "mine").unwrap();
        assert_eq!(in_sta(|| after_install(&exe(&home))), 0);
        assert!(log().contains("已經有別的捷徑"));
        assert_eq!(std::fs::read(&taken).unwrap(), b"mine");
        assert_eq!(names(&paths::shortcuts_folder()), ["TaskbarPop 設定.lnk", "開發.lnk"]);
    }

    #[test]
    fn desktop_shortcut_opens_the_program_without_arguments() {
        let home = TestHome::new();
        let folder = home.0.file("desktop");
        let link = folder.join(format!("{}.lnk", paths::PROGRAM));
        in_sta(|| {
            // 別的位置的那一份會被換掉。
            assert_eq!(add_to_desktop(&home.0.file("other").join("TaskbarPop.exe")), 0);
            assert_eq!(add_to_desktop(&exe(&home)), 0);
            let found = shortcuts::read(&link).unwrap();
            assert_eq!((found.target.as_str(), found.arguments.as_str(), found.icon.as_str()), (exe(&home).to_str().unwrap(), "", ""));
            assert_eq!(found.app_id, Some(shortcuts::settings_app_id()));
            assert_eq!((names(home.0.path()), log()), (vec!["desktop".to_string()], String::new()));

            std::fs::write(&link, "mine").unwrap();
            assert_eq!(add_to_desktop(&exe(&home)), 1);
            assert!(log().contains("已經有別的捷徑，沒有覆寫。"));
            assert_eq!(std::fs::read(&link).unwrap(), b"mine");
        });
    }

    #[test]
    fn running_it_by_hand_reports_problems() {
        let home = TestHome::new();
        std::fs::write(paths::groups_file(), r#"{ "groups": [] }"#).unwrap();
        in_sta(|| {
            let mut shown = String::new();
            assert_eq!(run(false, &exe(&home), |text| shown = text.into()).unwrap(), 0);
            assert_eq!(shown, Texts::current().no_groups_installed());
            std::fs::write(paths::groups_file(), "x").unwrap();
            assert_eq!(run(false, &exe(&home), |_| {}).unwrap(), 1);
            std::fs::write(paths::groups_file(), GROUPS).unwrap();
            assert_eq!(run(false, &exe(&home), |text| panic!("{text}")).unwrap(), 0);
        });
    }
}
