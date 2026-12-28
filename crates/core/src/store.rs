//! 記住讀過的 groups.json，檔案有變才重新讀取。

use std::path::PathBuf;
use std::time::SystemTime;

use crate::config::{Config, Source};
use crate::texts::Texts;

pub struct GroupStore {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    source: Source,
    /// 裡面的錯誤是讀檔當時的語言，要顯示時用 take_errors 或 not_found。
    pub config: Config,
    has_unshown_errors: bool,
}

impl GroupStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path, stamp: None, source: Source::Text(String::new()), config: Config::default(), has_unshown_errors: false }
    }

    /// 回傳有沒有重新讀取。
    pub fn refresh(&mut self) -> bool {
        let stamp = std::fs::metadata(&self.path).ok().and_then(|file| Some((file.modified().ok()?, file.len())));
        if stamp.is_some() && stamp == self.stamp {
            return false;
        }
        self.source = Source::read(&self.path);
        self.config = self.source.parse();
        self.has_unshown_errors = !self.config.errors.is_empty();
        // 有錯而且一個群組都沒讀到時，可能只是編輯器剛好鎖住檔案，下次再讀一遍。
        let usable = self.config.errors.is_empty() || !self.config.groups.is_empty() || !self.config.empty_groups.is_empty();
        self.stamp = stamp.filter(|_| usable);
        true
    }

    /// 還沒顯示過的錯誤，用現在的語言。同一份設定檔只會拿到一次，換了語言也一樣。
    pub fn take_errors(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.has_unshown_errors) {
            return None;
        }
        Texts::reload();
        Some(self.source.parse().errors.join("\n"))
    }

    /// 找不到群組時的訊息，連同設定檔的錯誤一起說明，所以也算顯示過了。
    pub fn not_found(&mut self, group: &str) -> String {
        self.has_unshown_errors = false;
        let mut lines = vec![Texts::reload().group_not_found(group)];
        lines.extend(self.source.parse().errors);
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn reads_again_only_when_the_file_changed_and_shows_errors_once() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let mut store = GroupStore::new(path.clone());
        std::fs::write(&path, r#"{"groups":[{"id":"a","items":[{"appId":"x"}]},{"id":"B"}]}"#).unwrap();
        assert!(store.refresh());
        assert!(!store.refresh());
        assert_eq!(store.config.groups.len(), 1);
        assert!(store.take_errors().unwrap().contains("「B」"));
        assert_eq!(store.take_errors(), None);

        std::fs::write(&path, "{").unwrap();
        assert!(store.refresh());
        assert!(store.refresh(), "a file without any usable group is read again");
        assert_eq!(store.not_found("zz").lines().count(), 2);
        assert_eq!(store.take_errors(), None);
    }

    #[test]
    fn file_with_only_empty_groups_is_not_read_again_but_a_missing_one_is() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let mut store = GroupStore::new(path.clone());
        assert!(store.refresh() && store.refresh());
        std::fs::write(&path, r#"{"groups":[{"id":"a","items":[]}]}"#).unwrap();
        assert!(store.refresh() && !store.refresh());
    }
}
