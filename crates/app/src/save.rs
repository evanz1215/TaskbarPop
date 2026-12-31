//! 在展開的群組裡改的設定。

use std::path::Path;

use taskbarpop_core::backups::DayBackup;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::document::{AddResult, GroupDocument, SaveResult};
use taskbarpop_core::layout::MAX_ITEMS;
use taskbarpop_core::settings::{self, Change, Style};
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{dropped, paths, safe_file};
use taskbarpop_shell::error_log;
use taskbarpop_shell::shortcuts::ShortcutContent;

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

/// 拖曳存成的結果。
#[derive(Debug, PartialEq)]
pub struct Saved {
    /// 群組的新內容。
    pub group: Group,
    /// 要告訴使用者的話，例如有幾個放不下。
    pub message: Option<String>,
    /// 存檔之前所有群組的內容，決定要不要重建捷徑。
    pub before: ShortcutContent,
}

/// 把檔案依序加到群組最後面。shown 是畫面上的內容，和檔案裡的不同就不寫。沒有存成時回傳要顯示的訊息。
pub fn add(
    file: &Path, shown: &Group, paths: &[String], backup: &mut DayBackup, log: impl Fn(&std::io::Error),
) -> Result<Saved, String> {
    let items: Vec<Item> = paths.iter().map(|path| dropped::to_item(path)).collect();
    change(file, shown, backup, log, |document| Ok(dropped::add(document, &shown.id, &items)))
}

/// 把群組的第 from 個項目移到第 to 個，其他和 add 相同。
pub fn reorder(
    file: &Path, shown: &Group, from: usize, to: usize, backup: &mut DayBackup, log: impl Fn(&std::io::Error),
) -> Result<Saved, String> {
    change(file, shown, backup, log, |document| {
        document.move_item(&shown.id, from, to);
        Ok(None)
    })
}

/// 把群組的第 index 個項目搬到群組 to 的最後面，兩組在同一次存檔裡改；其他和 add 相同。
pub fn move_to(
    file: &Path, shown: &Group, index: usize, to: &str, backup: &mut DayBackup, log: impl Fn(&std::io::Error),
) -> Result<Saved, String> {
    change(file, shown, backup, log, |document| {
        let name = document.group(to).map(|group| group.name).unwrap_or_default();
        let texts = Texts::current();
        // 拖曳途中那一組可能在別處改過，所以存檔前再看一次。
        match document.move_to_group(&shown.id, index, to) {
            AddResult::Added => Ok(None),
            AddResult::AlreadyThere => Err(texts.already_in_that_group(&name)),
            AddResult::Full => Err(texts.group_is_full(MAX_ITEMS as i32)),
            AddResult::NoGroup => Err(texts.changed_elsewhere()),
        }
    })
}

/// 重新載入，確認群組和畫面上的相同，用 edit 改了再存；edit 回傳要告訴使用者的話，Err 是不存的原因。
fn change(
    file: &Path, shown: &Group, backup: &mut DayBackup, log: impl Fn(&std::io::Error),
    edit: impl FnOnce(&mut GroupDocument) -> Result<Option<String>, String>,
) -> Result<Saved, String> {
    let mut document = GroupDocument::load(file);
    let texts = Texts::reload();
    if let Some(error) = &document.read_error {
        log(error);
    }
    if let Some(error) = document.errors.first() {
        return Err(texts.not_saved(error));
    }
    let groups = document.groups();
    if !groups.contains(shown) {
        return Err(texts.changed_elsewhere());
    }
    let message = edit(&mut document)?;
    match document.save_dragged(backup) {
        SaveResult::Saved | SaveResult::Unchanged => {
            let group = document.group(&shown.id).unwrap_or_else(|| shown.clone());
            Ok(Saved { group, message, before: ShortcutContent::of(groups.iter()) })
        }
        SaveResult::Failed { reason, error } => {
            log(&error);
            Err(texts.not_saved(&reason))
        }
        SaveResult::ChangedElsewhere | SaveResult::Locked => Err(texts.changed_elsewhere()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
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

    /// dev 有 count 個 App；other 是另一組，手寫的內容要原樣留著。
    fn file_with(temp: &TempFolder, count: usize) -> (std::path::PathBuf, Group) {
        let items: Vec<String> = (0..count).map(|i| format!(r#"{{ "name": "{i}", "appId": "A{i}", "note": 1.0 }}"#)).collect();
        let other = r#"{ "id": "other", "items": [{ "appId": "B" }], "mine": [1, 2.0] }"#;
        let file = temp.file("groups.json");
        std::fs::write(&file, format!(r#"{{ "groups": [{{ "id": "dev", "name": "開發", "items": [{}] }}, {other}] }}"#, items.join(","))).unwrap();
        let shown = GroupDocument::load(&file).group("dev").unwrap();
        (file, shown)
    }

    fn no_log(error: &std::io::Error) {
        panic!("{error}");
    }

    #[test]
    fn dropped_files_are_added_at_the_end_in_order() {
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 2);
        let paths = [r"D:\x\甲.txt", r"D:\x\乙.b.lnk"].map(String::from);
        let added = add(&file, &shown, &paths, &mut DayBackup::default(), no_log).unwrap();
        let expected = [&shown.items[..], &[Item::path("甲", &paths[0]), Item::path("乙.b", &paths[1])]].concat();
        assert_eq!((&added.group.items, &added.message), (&expected, &None));
        let document = GroupDocument::load(&file);
        assert_eq!(document.group("dev"), Some(added.group));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("2.0") && text.contains(r#""mine""#) && text.matches("1.0").count() == 2, "{text}");
    }

    #[test]
    fn only_as_many_as_fit_are_added_and_the_rest_is_reported() {
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 11);
        let paths = ["甲", "乙", "丙"].map(|name| format!(r"D:\x\{name}.txt"));
        let added = add(&file, &shown, &paths, &mut DayBackup::default(), no_log).unwrap();
        assert_eq!((added.group.items.len(), added.group.items[11].name.as_str()), (12, "甲"));
        assert_eq!(added.message, Some(Texts::current().not_all_added(12, 2)));
    }

    #[test]
    fn group_changed_elsewhere_or_a_broken_file_is_not_written() {
        let (moved, broken) = (r#""items": [{ "name": "1", "appId": "A1", "note": 1.0 },{ "name": "0", "appId": "A0", "note": 1.0 }]"#, "{");
        let original = r#""items": [{ "name": "0", "appId": "A0", "note": 1.0 },{ "name": "1", "appId": "A1", "note": 1.0 }]"#;
        let longer = original.replace("}]", r#"}, { "appId": "C" }]"#);
        for (from, to) in [
            (original, moved),
            (original, &longer),
            ("開發", "改名"),
            (r#""name": "0""#, r#""name": "零""#),
            (r#""id": "dev""#, r#""id": "gone""#),
        ] {
            let temp = TempFolder::new();
            let (file, shown) = file_with(&temp, 2);
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains(from), "{from}");
            let changed = text.replacen(from, to, 1);
            std::fs::write(&file, &changed).unwrap();
            for result in [
                add(&file, &shown, &[r"D:\x\甲.txt".into()], &mut DayBackup::default(), no_log),
                reorder(&file, &shown, 0, 1, &mut DayBackup::default(), no_log),
            ] {
                assert_eq!(result, Err("設定檔在別處改過，已重新載入，剛才的改動沒有存。".into()), "{to}");
            }
            assert_eq!(std::fs::read_to_string(&file).unwrap(), changed);
            assert!(!temp.file("backups").exists());
        }
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 2);
        std::fs::write(&file, broken).unwrap();
        let error = GroupDocument::load(&file).errors[0].clone();
        for result in [
            add(&file, &shown, &[r"D:\x\甲.txt".into()], &mut DayBackup::default(), no_log),
            reorder(&file, &shown, 0, 1, &mut DayBackup::default(), no_log),
        ] {
            assert_eq!(result, Err(Texts::current().not_saved(&error)));
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
    }

    #[test]
    fn reordering_moves_the_whole_item_and_leaves_the_other_group() {
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 5);
        let ids = |group: &Group| group.items.iter().map(|item| item.name.clone()).collect::<Vec<_>>();
        let mut backup = DayBackup::default();
        let before = std::fs::read(&file).unwrap();
        // 位置沒變就不寫，也不備份。
        let same = reorder(&file, &shown, 3, 3, &mut backup, no_log).unwrap();
        assert_eq!((same.group, std::fs::read(&file).unwrap()), (shown.clone(), before));
        assert!(!temp.file("backups").exists());

        let saved = reorder(&file, &shown, 0, 2, &mut backup, no_log).unwrap();
        assert_eq!((ids(&saved.group), &saved.message), (["1", "2", "0", "3", "4"].map(String::from).to_vec(), &None));
        assert_eq!(saved.before, ShortcutContent::of(GroupDocument::load(&temp.file("backups/groups-original.json")).groups().iter()));
        assert_eq!(GroupDocument::load(&file).group("dev"), Some(saved.group.clone()));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(r#""mine""#) && text.contains("2.0") && text.matches("1.0").count() == 5, "{text}");
        // 畫面上還是舊的順序時不寫。
        let result = reorder(&file, &shown, 0, 2, &mut backup, no_log);
        assert_eq!(result, Err("設定檔在別處改過，已重新載入，剛才的改動沒有存。".into()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn moving_to_another_group_changes_both_in_one_save() {
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 2);
        let (mut backup, original) = (DayBackup::default(), std::fs::read(&file).unwrap());
        let before = ShortcutContent::of(GroupDocument::load(&file).groups().iter());
        let saved = move_to(&file, &shown, 0, "other", &mut backup, no_log).unwrap();
        assert_eq!((&saved.group.items[..], &saved.message, &saved.before), (&shown.items[1..], &None, &before));
        let document = GroupDocument::load(&file);
        assert_eq!(document.group("dev"), Some(saved.group.clone()));
        assert_eq!(document.group("other").unwrap().items, [Item::app("B", "B"), shown.items[0].clone()]);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.matches("1.0").count() == 2 && text.contains(r#""mine""#) && text.contains("2.0"), "{text}");
        assert_eq!(std::fs::read(temp.file("backups/groups-original.json")).unwrap(), original);

        // 搬走最後一個：群組留在檔案裡，沒有項目。
        let saved = move_to(&file, &saved.group, 0, "other", &mut backup, no_log).unwrap();
        assert_eq!((saved.group.id.as_str(), saved.group.items.len()), ("dev", 0));
        let ids: Vec<(String, usize)> = GroupDocument::load(&file).groups().into_iter().map(|group| (group.id, group.items.len())).collect();
        assert_eq!(ids, [("dev".to_string(), 0), ("other".to_string(), 3)]);
    }

    #[test]
    fn moving_is_refused_without_writing_when_the_other_group_cannot_take_it() {
        let full: Vec<String> = (0..12).map(|i| format!(r#"{{ "appId": "n{i}" }}"#)).collect();
        for (items, to, expected) in [
            (r#"{ "appId": "a0" }"#, "other", "「other」裡已經有了"),
            (&full.join(","), "other", "已經放滿 12 個"),
            (r#"{ "appId": "B" }"#, "gone", "設定檔在別處改過，已重新載入，剛才的改動沒有存。"),
        ] {
            let temp = TempFolder::new();
            let (file, shown) = file_with(&temp, 2);
            let text = std::fs::read_to_string(&file).unwrap().replace(r#"{ "appId": "B" }"#, items);
            std::fs::write(&file, &text).unwrap();
            assert_eq!(move_to(&file, &shown, 0, to, &mut DayBackup::default(), no_log), Err(expected.into()));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
            assert!(!temp.file("backups").exists());
            // 畫面上的已經是舊的，也不寫。
            let old = Group { name: "舊的".into(), ..shown };
            let result = move_to(&file, &old, 0, "other", &mut DayBackup::default(), no_log);
            assert_eq!(result, Err("設定檔在別處改過，已重新載入，剛才的改動沒有存。".into()));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[test]
    fn nothing_is_written_when_the_backup_that_is_due_fails() {
        let temp = TempFolder::new();
        let (file, shown) = file_with(&temp, 2);
        let original = std::fs::read(&file).unwrap();
        std::fs::write(temp.file("backups"), "占用名稱").unwrap();
        let (logged, mut backup) = (Cell::new(0), DayBackup::default());
        let paths = [r"D:\x\甲.txt".to_string()];
        let text = add(&file, &shown, &paths, &mut backup, |_| logged.set(logged.get() + 1)).unwrap_err();
        assert!(text.contains("備份失敗"), "{text}");
        assert_eq!((logged.get(), std::fs::read(&file).unwrap()), (1, original.clone()));
        // 資料夾好了就能存，備份和拖曳之前逐位元組相同。
        std::fs::remove_file(temp.file("backups")).unwrap();
        add(&file, &shown, &paths, &mut backup, no_log).unwrap();
        let backups = std::fs::read_dir(temp.file("backups")).unwrap().map(|file| std::fs::read(file.unwrap().path()).unwrap());
        assert!(backups.collect::<Vec<_>>().iter().all(|content| *content == original));
    }

    /// 從放開滑鼠到可以換成新順序的時間：重新載入、備份、寫檔加寫記號。量的是最慢的情形，每次都要留一份備份。
    /// 會受電腦快慢影響，所以平常不跑：
    /// cargo test -p taskbarpop-app dragging_is_saved_quickly -- --ignored --nocapture
    #[test]
    #[ignore = "量時間用"]
    fn dragging_is_saved_quickly() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        let items = |group: usize| {
            let item = |i: usize| format!(r#"{{ "name": "App {i}", "path": "C:\\Program Files\\Vendor {group}\\app{i}.exe" }}"#);
            (0..MAX_ITEMS).map(item).collect::<Vec<_>>().join(",")
        };
        let groups = (0..10).map(|i| format!(r#"{{ "id": "g{i}", "name": "群組 {i}", "items": [{}] }}"#, items(i)));
        std::fs::write(&file, format!(r#"{{ "groups": [{}] }}"#, groups.collect::<Vec<_>>().join(","))).unwrap();
        let mut shown = GroupDocument::load(&file).group("g0").unwrap();
        let mut times: Vec<_> = (0..20)
            .map(|_| {
                let started = std::time::Instant::now();
                shown = reorder(&file, &shown, 0, MAX_ITEMS - 1, &mut DayBackup::default(), no_log).unwrap().group;
                taskbarpop_shell::rebuild_lock::mark(&file).unwrap();
                started.elapsed()
            })
            .collect();
        times.sort();
        let median = (times[9] + times[10]) / 2;
        println!("拖曳存檔加記號 20 次：中位數 {median:?}，最快 {:?}，最慢 {:?}", times[0], times[19]);
        assert!(median <= std::time::Duration::from_millis(50), "{median:?}");
    }
}
