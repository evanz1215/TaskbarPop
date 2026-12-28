//! 在展開的群組裡改的設定。

use taskbarpop_core::config::Item;
use taskbarpop_core::document::{GroupDocument, SaveResult};
use taskbarpop_core::settings::{self, Change, Style};
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{paths, safe_file};
use taskbarpop_shell::error_log;

/// 沒有存成時回傳要顯示的訊息。
pub fn style(style: Style) -> Result<(), String> {
    settings::save(&paths::settings_file(), Change::Style(style))
        .map_err(|error| Texts::reload().style_not_saved(&safe_file::reason(&error)))
}

/// 沒有存成時回傳要顯示的訊息。
pub fn admin(group: &str, item: &Item, admin: bool) -> Result<(), String> {
    // 展開之後設定檔可能改過，所以重新讀，也重新找位置。
    let mut document = GroupDocument::load(&paths::groups_file());
    let texts = Texts::reload();
    if let Some(error) = document.errors.first() {
        return Err(texts.not_saved(error));
    }
    // 手寫的設定檔可以有重複的 App：先找還需要改的，再找名稱也相同的。
    let items = document.group(group).map(|group| group.items).unwrap_or_default();
    let same = items.iter().enumerate().filter(|(_, found)| found.target == item.target);
    let index = same.min_by_key(|(_, found)| (found.admin == admin, found.name != item.name)).map(|(index, _)| index);
    if !index.is_some_and(|index| document.set_admin(group, index, admin)) {
        return Err(texts.changed_elsewhere());
    }
    match document.save() {
        SaveResult::Saved | SaveResult::Unchanged => Ok(()),
        SaveResult::Failed { reason, error } => {
            error_log::write(error);
            Err(texts.not_saved(&reason))
        }
        SaveResult::ChangedElsewhere | SaveResult::Locked => Err(texts.changed_elsewhere()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskbarpop_core::testing::TempFolder;

    // 這個程式裡只有這一個測試改環境變數。
    #[test]
    fn changes_are_written_to_the_files_as_they_are_now() {
        let temp = TempFolder::new();
        unsafe { std::env::set_var(paths::HOME_VARIABLE, temp.path()) };
        std::fs::write(paths::settings_file(), r#"{ "feel": "bouncy", "style": "circle", "note": [1, 2.0] }"#).unwrap();
        style(Style::Fan).unwrap();
        let text = std::fs::read_to_string(paths::settings_file()).unwrap();
        assert!(text.contains(r#""style": "fan""#) && text.contains(r#""feel": "bouncy""#) && text.contains("2.0"));

        let item = |name: &str| Item::app(name, "X");
        let groups = |a: &str| format!(r#"{{"groups":[{{"id":"dev","items":[{a}{{"name":"甲","appId":"X"}},{{"name":"乙","appId":"X"}}]}}]}}"#);
        let admins = || GroupDocument::load(&paths::groups_file()).group("dev").unwrap().items.iter().map(|i| i.admin).collect::<Vec<_>>();
        std::fs::write(paths::groups_file(), groups(r#"{"name":"丙","appId":"Y"},"#)).unwrap();
        admin("dev", &item("乙"), true).unwrap();
        assert_eq!(admins(), [false, false, true]);
        admin("dev", &item("乙"), true).unwrap();
        assert_eq!(admins(), [false, true, true]);
        admin("dev", &item("乙"), false).unwrap();
        assert_eq!(admins(), [false, true, false]);
        assert_eq!(admin("gone", &item("乙"), true), Err(Texts::current().changed_elsewhere()));
        assert_eq!(admin("dev", &Item::app("乙", "Z"), true), Err(Texts::current().changed_elsewhere()));
        std::fs::write(paths::groups_file(), "{").unwrap();
        assert!(admin("dev", &item("乙"), true).is_err());
        assert_eq!(std::fs::read(paths::groups_file()).unwrap(), b"{");
        unsafe { std::env::remove_var(paths::HOME_VARIABLE) };
    }
}
