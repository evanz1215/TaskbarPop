//! 把 App、檔案、捷徑或資料夾加進群組。

use std::path::Path;

use taskbarpop_core::config::Item;
use taskbarpop_core::document::{AddResult, GroupDocument};
use taskbarpop_core::layout::MAX_ITEMS;
use taskbarpop_core::texts::Texts;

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
    use taskbarpop_core::testing::TempFolder;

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
}
