//! 把 App、檔案、捷徑或資料夾加進群組；設定視窗與展開的群組共用。

use std::path::Path;

use crate::config::{Item, Target};
use crate::document::{AddResult, GroupDocument};
use crate::json::same_text;
use crate::layout::MAX_ITEMS;
use crate::paths::expand_variables;
use crate::texts::Texts;

/// 拖著的東西在這裡放開會怎樣。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// 至少有一個加得進去。
    Add,
    /// 不是實際的檔案，例如文字或網頁上的圖片。
    NoFiles,
    /// 全部都已經在群組裡。
    AlreadyThere,
    Full,
}

/// 還沒放開時先看會怎樣，不讀檔。items 是群組現在的項目。
pub fn offer(items: &[Item], paths: &[String]) -> Offer {
    let is_there = |path: &String| {
        let path = expand_variables(path);
        items.iter().any(|item| matches!(&item.target, Target::Path(there) if same_text(there, &path)))
    };
    if paths.is_empty() {
        Offer::NoFiles
    } else if paths.iter().all(is_there) {
        Offer::AlreadyThere
    } else if items.len() >= MAX_ITEMS {
        Offer::Full
    } else {
        Offer::Add
    }
}

/// 名稱用不含副檔名的檔名；資料夾用整個名稱。
pub fn to_item(path: &str) -> Item {
    let full = if path.ends_with(":\\") { path } else { path.trim_end_matches(['\\', '/']) };
    let file = full.rsplit(['\\', '/']).next().unwrap_or_default();
    let stem = if Path::new(full).is_dir() { file } else { file.rsplit_once('.').map_or(file, |(stem, _)| stem) };
    // .gitignore 去掉副檔名就沒有了；磁碟機的根目錄沒有檔名。
    let name = [stem, file, full].into_iter().find(|name| !name.is_empty()).unwrap_or(path);
    Item::path(name, path)
}

/// 照順序加到放滿為止，還沒存檔。回傳要告訴使用者的話。
pub fn add(document: &mut GroupDocument, group: &str, items: &[Item]) -> Option<String> {
    let results: Vec<_> = items.iter().map(|item| document.add_item(group, item)).collect();
    let left = results.iter().filter(|&&r| r == AddResult::Full).count();
    if left > 0 {
        return Some(not_added(left));
    }
    let all_there = !results.is_empty() && results.iter().all(|&r| r == AddResult::AlreadyThere);
    all_there.then(|| Texts::current().already_in_group())
}

pub fn not_added(count: usize) -> String {
    Texts::current().not_all_added(MAX_ITEMS as i32, count as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn names_come_from_the_file() {
        let temp = TempFolder::new();
        std::fs::create_dir(temp.file("資料夾 1.2")).unwrap();
        let folder = temp.file("資料夾 1.2").to_str().unwrap().to_string();
        for (path, name) in [
            (r"D:\x\記事本.exe", "記事本"),
            (r"D:\x\a.b.lnk", "a.b"),
            (r"D:\x\.gitignore", ".gitignore"),
            (r"D:\x\沒有副檔名", "沒有副檔名"),
            (r"C:\", r"C:\"),
            (&folder, "資料夾 1.2"),
            (&format!("{folder}\\"), "資料夾 1.2"),
        ] {
            assert_eq!(to_item(path), Item::path(name, path));
        }
    }

    #[test]
    fn offer_tells_what_dropping_would_do() {
        let file = |i: usize| format!(r"D:\x\{i}.txt");
        let items = |count: usize| (0..count).map(|i| Item::path("x", &file(i))).collect::<Vec<_>>();
        for (count, paths, expected) in [
            (2, vec![], Offer::NoFiles),
            (12, vec![], Offer::NoFiles),
            (0, vec![file(0)], Offer::Add),
            (2, vec![file(0), file(2)], Offer::Add),
            (2, vec![file(1).to_uppercase(), file(0)], Offer::AlreadyThere),
            (11, vec![file(20), file(21), file(22)], Offer::Add),
            (12, vec![file(20)], Offer::Full),
            (12, vec![file(3), file(20)], Offer::Full),
            (12, vec![file(3)], Offer::AlreadyThere),
        ] {
            assert_eq!(offer(&items(count), &paths), expected, "{count} {paths:?}");
        }
        assert_eq!(offer(&[Item::app("x", r"D:\x\0.txt")], &[file(0)]), Offer::Add);
    }
}
