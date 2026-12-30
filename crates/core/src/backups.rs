//! 把設定檔的原始位元組存到同一層的 backups 資料夾。

use std::io;
use std::path::{Path, PathBuf};

use crate::safe_file;

/// 第一次改動前的樣子，已經有的永不覆寫。
pub fn save_original(file: &Path, content: &[u8]) -> io::Result<()> {
    let path = folder_for(file).join(format!("{}-original.json", stem(file)));
    if path.exists() { Ok(()) } else { safe_file::write_new(&path, content) }
}

/// stamp 的格式是 yyyyMMdd-HHmmss；keep 是連同這一份最多留幾份，None 表示不刪舊的。
pub fn save_dated(file: &Path, content: &[u8], stamp: &str, keep: Option<usize>) -> io::Result<()> {
    let folder = folder_for(file);
    let name = stem(file);
    let mut older = dated(&folder, &name);
    // 接著最大的號碼往下編，不補前面的空號：補了會被當成最舊的刪掉。
    let number = older.iter().filter(|b| b.stamp == stamp).map(|b| b.number).max().unwrap_or(0) + 1;
    let new = if number == 1 { format!("{name}-{stamp}.json") } else { format!("{name}-{stamp}-{number}.json") };
    safe_file::write_new(&folder.join(new), content)?;

    if let Some(keep) = keep {
        older.sort_by(|a, b| (&b.stamp, b.number).cmp(&(&a.stamp, a.number)));
        for backup in older.iter().skip(keep - 1) {
            // 新的備份已經存好了，舊的刪不掉不影響存檔。
            let _ = std::fs::remove_file(&backup.path);
        }
    }
    Ok(())
}

/// 常駐程式拖曳存檔時共用：同一天只備份第一次，但檔案在那之後被別處改過就再備份一次。
#[derive(Default)]
pub struct DayBackup(Option<(String, Vec<u8>)>);

impl DayBackup {
    /// 今天已經備份過，而且 content 就是上次自己備份或寫入的內容。
    pub(crate) fn covers(&self, stamp: &str, content: &[u8]) -> bool {
        self.0.as_ref().is_some_and(|(day, last)| day == day_of(stamp) && last == content)
    }

    pub(crate) fn remember(&mut self, stamp: &str, content: &[u8]) {
        self.0 = Some((day_of(stamp).into(), content.into()));
    }
}

fn day_of(stamp: &str) -> &str {
    stamp.split('-').next().unwrap_or(stamp)
}

struct Backup {
    path: PathBuf,
    stamp: String,
    number: u32,
}

fn folder_for(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new("")).join("backups")
}

fn stem(file: &Path) -> String {
    file.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn dated(folder: &Path, name: &str) -> Vec<Backup> {
    let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
    files
        .flatten()
        .filter_map(|file| {
            let file_name = file.file_name().into_string().ok()?;
            let rest = file_name.strip_prefix(name)?.strip_prefix('-')?.strip_suffix(".json")?;
            let (stamp, number) = (rest.get(..15)?, &rest[15..]);
            let is_stamp = stamp.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() });
            let number = match number.strip_prefix('-') {
                None if number.is_empty() => 1,
                Some(digits) if (1..=6).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) => {
                    digits.parse().ok()?
                }
                _ => return None,
            };
            is_stamp.then(|| Backup { path: file.path(), stamp: stamp.to_string(), number })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    fn names(temp: &TempFolder) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(temp.file("backups"))
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn original_is_never_overwritten() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        save_original(&file, b"1").unwrap();
        save_original(&file, b"2").unwrap();
        assert_eq!(names(&temp), ["groups-original.json"]);
        assert_eq!(std::fs::read(temp.file("backups/groups-original.json")).unwrap(), b"1");
    }

    #[test]
    fn same_second_gets_the_next_number_and_only_the_newest_are_kept() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        for (i, stamp) in ["20260101-000000", "20260102-000000", "20260102-000000", "20260102-000000"].iter().enumerate() {
            save_dated(&file, &[b'0' + i as u8], stamp, Some(3)).unwrap();
        }
        assert_eq!(
            names(&temp),
            ["groups-20260102-000000-2.json", "groups-20260102-000000-3.json", "groups-20260102-000000.json"]
        );
    }

    #[test]
    fn other_files_are_left_alone() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        for name in ["groups-x.json", "groups-20260101-00000a.json", "settings-20260101-000000.json", "groups-中文中文中文.json"] {
            safe_file::write(&temp.file(&format!("backups/{name}")), b"").unwrap();
        }
        save_dated(&file, b"", "20260102-000000", Some(1)).unwrap();
        assert_eq!(names(&temp).len(), 5);
    }
}
