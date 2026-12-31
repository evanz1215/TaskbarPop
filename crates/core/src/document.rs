//! 可以編輯的 groups.json：直接改原本的 JSON 內容，沒動到的部分原樣留著，只有註解與排版不保留。
//! 改動先留在記憶體，呼叫 save 才寫檔。別處改過檔案時，重新載入換一份新的。

use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{self, ADMIN_PROPERTY, Group, HOTKEY_OFF_PROPERTY, HOTKEY_PROPERTY, ICON_PROPERTY, Item, Target, trimmed_text};
use crate::hotkey::Hotkey;
use crate::json::{self, Value, folded, same_text};
use crate::layout::MAX_ITEMS;
use crate::paths::expand_variables;
use crate::texts::Texts;
use crate::backups::{self, DayBackup};
use crate::{safe_file, win};

/// 以字元計，和名稱欄相同。
pub const MAX_GROUP_NAME_LENGTH: usize = 40;

const BACKUPS_TO_KEEP: usize = 10;

#[derive(Debug)]
pub enum SaveResult {
    Saved,
    /// 沒有改動，所以沒有寫檔。
    Unchanged,
    /// 檔案在別處改過，沒有寫；要重新載入。
    ChangedElsewhere,
    /// 設定檔有錯，不能存。
    Locked,
    /// 原檔不變。error 是原始的錯誤，要寫進記錄檔。
    Failed { reason: String, error: io::Error },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddResult {
    Added,
    AlreadyThere,
    Full,
    NoGroup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetResult {
    Changed,
    /// 群組裡別的項目已經是這個 App 或路徑，沒有改。
    AlreadyThere,
    NoItem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyResult {
    Changed,
    /// 這個 id 的群組已經在用同一組，沒有改。
    UsedBy(String),
    NoGroup,
}

/// 復原用；content 是檔案裡原本的內容，包含不認得的屬性。
#[derive(Clone, Debug)]
pub struct RemovedGroup {
    /// 刪除前是第幾個。
    pub index: usize,
    content: Value,
}

/// 復原用。
#[derive(Clone, Debug)]
pub struct RemovedItem {
    pub group: String,
    index: usize,
    content: Value,
    /// 移除後群組裡還有幾個同樣的 App 或路徑；手寫的設定檔可能本來就有重複的。
    same: usize,
}

pub struct GroupDocument {
    path: PathBuf,
    root: Value,
    file_content: Option<Vec<u8>>,
    saved: String,
    backed_up: bool,
    /// 有任何一項時不能編輯也不能存檔，群組是空的。
    pub errors: Vec<String>,
    /// 讀不到檔案時的原始錯誤，要寫進記錄檔。
    pub read_error: Option<io::Error>,
}

impl GroupDocument {
    /// 檔案不存在時當成沒有群組，第一次存檔才建立。
    pub fn load(path: &Path) -> Self {
        match safe_file::read_or_none(path) {
            Ok(content) => Self::from_content(path, content),
            Err(error) => {
                let message = Texts::current().cannot_read_groups(&safe_file::reason(&error));
                Self { read_error: Some(error), ..Self::new(path, None, empty_root(), vec![message]) }
            }
        }
    }

    fn from_content(path: &Path, content: Option<Vec<u8>>) -> Self {
        let Some(bytes) = &content else { return Self::new(path, None, empty_root(), Vec::new()) };
        let (root, errors) = match std::str::from_utf8(bytes) {
            // 例如存成 Big5：照樣讀會變成亂碼，存檔就把原本的文字弄丟了。
            Err(_) => (empty_root(), vec![Texts::current().not_utf8()]),
            Ok(text) => {
                let text = text.trim_start_matches('\u{FEFF}');
                match json::parse_lenient(text) {
                    Err(_) => (empty_root(), config::parse(text).errors),
                    Ok(root) => {
                        let errors = check(&root);
                        (if errors.is_empty() { root } else { empty_root() }, errors)
                    }
                }
            }
        };
        Self::new(path, content, root, errors)
    }

    fn new(path: &Path, file_content: Option<Vec<u8>>, root: Value, errors: Vec<String>) -> Self {
        let saved = serialize(&root);
        Self { path: path.to_path_buf(), root, file_content, saved, backed_up: false, errors, read_error: None }
    }

    /// 照檔案的順序列出所有群組，還沒放 App 的也在內；名稱與項目和展開時看到的相同。
    pub fn groups(&self) -> Vec<Group> {
        let config = config::read_groups(&self.root);
        let mut groups: Vec<Group> = config.groups.into_iter().chain(config.empty_groups).collect();
        groups.sort_by_key(|group| self.index_of(&group.id));
        groups
    }

    pub fn group(&self, id: &str) -> Option<Group> {
        self.groups().into_iter().find(|group| group.id == id)
    }

    /// 檔案內容是不是和載入時或上次存檔寫入的相同；載入時讀不到檔案就回 false。
    pub fn is_up_to_date(&self, file_content: Option<&[u8]>) -> bool {
        self.read_error.is_none() && file_content == self.file_content.as_deref()
    }

    /// 整份內容，包含不認得的屬性與還沒存檔的改動；設定檔有錯時回 None，才不會把它當成沒有群組。
    pub fn to_export(&self) -> Option<Value> {
        self.errors.is_empty().then(|| self.root.clone())
    }

    /// 換掉整份內容並回傳原本的，下次存檔會重新備份現在的檔案。設定檔有錯，或 root 沒有通過 check 時回 None，不改任何東西。
    pub fn replace_all(&mut self, root: Value) -> Option<Value> {
        if !self.errors.is_empty() || !check(&root).is_empty() {
            return None;
        }
        self.backed_up = false;
        Some(std::mem::replace(&mut self.root, root))
    }

    /// 新增空的群組，回傳 id；名稱不能用或設定檔有錯時回 None。
    pub fn add_group(&mut self, name: &str) -> Option<String> {
        let name = clean_group_name(name).filter(|_| self.errors.is_empty())?.to_string();
        let id = loop {
            let random = std::hash::RandomState::new().build_hasher().finish() as u32;
            let id = format!("g-{random:08x}");
            if self.index_of(&id).is_none() {
                break id;
            }
        };
        let member = |name: &str, value| (Some(name.to_string()), value);
        self.list().push(Value::Object(vec![
            member("id", Value::text(&id)),
            member("name", Value::text(name)),
            member("items", Value::Array(Vec::new())),
        ]));
        Some(id)
    }

    /// 名稱是空的、太長或找不到群組時回 false，原本的名稱不變。
    pub fn rename_group(&mut self, id: &str, name: &str) -> bool {
        let (Some(name), Some(group)) = (clean_group_name(name), self.group(id)) else { return false };
        rename(self.node(id).unwrap(), &group.name, name);
        true
    }

    pub fn remove_group(&mut self, id: &str) -> Option<RemovedGroup> {
        let index = self.index_of(id)?;
        Some(RemovedGroup { index, content: self.list().remove(index) })
    }

    /// 放回原本的位置；同一個 id 已經存在或設定檔有錯時回 false。
    pub fn restore_group(&mut self, removed: &RemovedGroup) -> bool {
        let id = removed.content.get("id").and_then(Value::as_str).unwrap_or("");
        if !self.errors.is_empty() || self.index_of(id).is_some() {
            return false;
        }
        let list = self.list();
        list.insert(removed.index.min(list.len()), removed.content.clone());
        true
    }

    /// 加到群組最後面；AppId 或路徑和現有的項目相同就不加。
    pub fn add_item(&mut self, group: &str, item: &Item) -> AddResult {
        let Some(items) = self.items(group) else { return AddResult::NoGroup };
        let (app_id, path) = match &item.target {
            Target::AppId(id) => (Some(id.as_str()), None),
            Target::Path(path) => (None, Some(path.as_str())),
        };
        if count_same(items, app_id, path) > 0 {
            return AddResult::AlreadyThere;
        }
        if items.len() >= MAX_ITEMS {
            return AddResult::Full;
        }
        let (field, target) = if let Some(id) = app_id { ("appId", id) } else { ("path", path.unwrap()) };
        items.push(Value::Object(vec![
            (Some("name".into()), Value::text(&item.name)),
            (Some(field.into()), Value::text(target)),
        ]));
        AddResult::Added
    }

    /// 名稱是空的或找不到項目時回 false，原本的名稱不變。
    pub fn rename_item(&mut self, group: &str, index: usize, name: &str) -> bool {
        let name = name.trim();
        let Some(shown) = self.group(group).and_then(|g| Some(g.items.get(index)?.name.clone())) else { return false };
        if name.is_empty() {
            return false;
        }
        rename(self.item(group, index).unwrap(), &shown, name);
        true
    }

    /// 讓項目改指到別的 App 或路徑；位置、圖示與其他屬性都不變。
    /// 顯示的名稱原本取自舊的目標時把它寫下來，才不會跟著變。
    pub fn set_target(&mut self, group: &str, index: usize, target: &Target) -> SetResult {
        let Some(shown) = self.group(group).and_then(|g| Some(g.items.get(index)?.name.clone())) else { return SetResult::NoItem };
        let (field, other, text) = match target {
            Target::AppId(id) => ("appId", "path", id.as_str()),
            Target::Path(path) => ("path", "appId", path.as_str()),
        };
        let Some(items) = self.items(group).filter(|items| index < items.len()) else { return SetResult::NoItem };
        let (app_id, path) = if field == "appId" { (Some(text), None) } else { (None, Some(text)) };
        let others: Vec<Value> = items.iter().enumerate().filter(|(at, _)| *at != index).map(|(_, item)| item.clone()).collect();
        if count_same(&others, app_id, path) > 0 {
            return SetResult::AlreadyThere;
        }
        let node = &mut items[index];
        // 從 App 換成路徑（或反過來）時，新的屬性放在舊的那個位置。
        if node.get(field).is_none()
            && let Value::Object(members) = &mut *node
            && let Some(member) = members.iter_mut().find(|(key, _)| key.as_deref().is_some_and(|key| same_text(key, other)))
        {
            member.0 = Some(field.to_string());
        }
        node.set(field, Value::text(text));
        // 兩個都寫時會用 appId，所以舊的不能留著。
        node.remove(other);
        if trimmed_text(node, "name").is_none() {
            node.set("name", Value::text(shown));
        }
        SetResult::Changed
    }

    /// 設定要不要永遠以系統管理員身分啟動；找不到項目時回 false。
    pub fn set_admin(&mut self, group: &str, index: usize, admin: bool) -> bool {
        set_or_remove(self.item(group, index), ADMIN_PROPERTY, admin.then_some(Value::Bool(true)))
    }

    /// 換掉群組的圖示，None 是恢復原本的；找不到群組時回 false。icon 是 custom-icons 裡的檔名。
    pub fn set_group_icon(&mut self, group: &str, icon: Option<&str>) -> bool {
        set_or_remove(self.node(group), ICON_PROPERTY, icon.map(Value::text))
    }

    /// 換掉 App 的圖示，其他和 set_group_icon 相同。
    pub fn set_item_icon(&mut self, group: &str, index: usize, icon: Option<&str>) -> bool {
        set_or_remove(self.item(group, index), ICON_PROPERTY, icon.map(Value::text))
    }

    /// 有效的快捷鍵與群組的 id，和常駐程式讀到的相同：停用的不算，兩個群組寫同一組時只有前面那個。
    pub fn hotkeys(&self) -> Vec<(String, Hotkey)> {
        config::read_groups(&self.root).hotkeys
    }

    /// 這個群組有效的快捷鍵。
    pub fn hotkey(&self, group: &str) -> Option<Hotkey> {
        config::read_groups(&self.root).hotkey(group)
    }

    /// 這個群組存著的快捷鍵，停用或和別的群組重複而無效時也讀得到。
    pub fn stored_hotkey(&self, group: &str) -> Option<Hotkey> {
        config::hotkey_of(self.element(group)?)
    }

    /// 這個群組的快捷鍵有沒有啟用；沒設過、還沒有組合或找不到群組時都是啟用。
    pub fn is_hotkey_enabled(&self, group: &str) -> bool {
        !self.element(group).is_some_and(config::is_hotkey_off)
    }

    /// 設定群組的快捷鍵並啟用，None 是清除，不影響有沒有啟用。別的群組已經有效地用了同一組或找不到群組時不改任何東西。
    pub fn set_hotkey(&mut self, group: &str, hotkey: Option<Hotkey>) -> HotkeyResult {
        if self.index_of(group).is_none() {
            return HotkeyResult::NoGroup;
        }
        if let Some(id) = hotkey.and_then(|hotkey| self.other_user_of(hotkey, group)) {
            return HotkeyResult::UsedBy(id);
        }
        set_or_remove(self.node(group), HOTKEY_PROPERTY, hotkey.map(|hotkey| Value::text(hotkey.to_string())));
        if hotkey.is_some() {
            set_or_remove(self.node(group), HOTKEY_OFF_PROPERTY, None);
        }
        HotkeyResult::Changed
    }

    /// 啟用或停用群組的快捷鍵，存著的組合不變。啟用時別的群組已經有效地用了同一組，或找不到群組時，不改任何東西。
    pub fn set_hotkey_enabled(&mut self, group: &str, enabled: bool) -> HotkeyResult {
        if self.index_of(group).is_none() {
            return HotkeyResult::NoGroup;
        }
        let wanted = self.stored_hotkey(group).filter(|_| enabled);
        if let Some(id) = wanted.and_then(|hotkey| self.other_user_of(hotkey, group)) {
            return HotkeyResult::UsedBy(id);
        }
        set_or_remove(self.node(group), HOTKEY_OFF_PROPERTY, (!enabled).then_some(Value::Bool(true)));
        HotkeyResult::Changed
    }

    /// group 以外有效地用著這一組的群組。
    fn other_user_of(&self, hotkey: Hotkey, group: &str) -> Option<String> {
        self.hotkeys().into_iter().find(|(id, used)| id != group && *used == hotkey).map(|(id, _)| id)
    }

    /// to 是移動後的位置；任何一個位置超出範圍時回 false。
    pub fn move_item(&mut self, group: &str, from: usize, to: usize) -> bool {
        let Some(items) = self.items(group).filter(|items| from.max(to) < items.len()) else { return false };
        let item = items.remove(from);
        items.insert(to, item);
        true
    }

    /// 把 from 的第 index 個項目搬到 to 的最後面會怎樣，不改任何東西；找不到項目或群組時是 NoGroup。
    pub fn move_offer(&self, from: &str, index: usize, to: &str) -> AddResult {
        let items = |group: &str| self.element(group)?.get("items")?.as_array();
        let (Some(content), Some(there)) = (items(from).and_then(|items| items.get(index)), items(to)) else {
            return AddResult::NoGroup;
        };
        if count_same_as(there, content) > 0 {
            AddResult::AlreadyThere
        } else if there.len() >= MAX_ITEMS {
            AddResult::Full
        } else {
            AddResult::Added
        }
    }

    /// 把項目原本的內容整個搬到另一個群組的最後面，不認得的屬性也跟著走；結果不是 Added 時不改任何東西。
    pub fn move_to_group(&mut self, from: &str, index: usize, to: &str) -> AddResult {
        let result = self.move_offer(from, index, to);
        if result == AddResult::Added {
            let content = self.items(from).expect("move_offer checked it").remove(index);
            self.items(to).expect("move_offer checked it").push(content);
        }
        result
    }

    pub fn remove_item(&mut self, group: &str, index: usize) -> Option<RemovedItem> {
        let items = self.items(group).filter(|items| index < items.len())?;
        let content = items.remove(index);
        let same = count_same_as(items, &content);
        Some(RemovedItem { group: group.to_string(), index, content, same })
    }

    /// 放回原本的位置；移除後又加了同一個 App 或路徑時不放回。
    pub fn restore_item(&mut self, removed: &RemovedItem) -> AddResult {
        let Some(items) = self.items(&removed.group) else { return AddResult::NoGroup };
        if count_same_as(items, &removed.content) > removed.same {
            return AddResult::AlreadyThere;
        }
        if items.len() >= MAX_ITEMS {
            return AddResult::Full;
        }
        items.insert(removed.index.min(items.len()), removed.content.clone());
        AddResult::Added
    }

    /// 除了 Saved 以外，檔案都維持原狀。檔案正被別的程式使用時會等一下再試。
    pub fn save(&mut self) -> SaveResult {
        self.save_at(&win::local_stamp())
    }

    /// 和 save 相同，但是同一天只在第一次留備份；檔案在上次之後被別處改過時再留一份。
    /// 每次拖曳都重新載入，所以由呼叫的人保管 backup。
    pub fn save_dragged(&mut self, backup: &mut DayBackup) -> SaveResult {
        self.save_dragged_at(backup, &win::local_stamp())
    }

    fn save_dragged_at(&mut self, backup: &mut DayBackup, stamp: &str) -> SaveResult {
        self.backed_up |= self.file_content.as_ref().is_some_and(|content| backup.covers(stamp, content));
        let result = self.save_at(stamp);
        // 備份好了但是沒有寫成時也記著，再試一次才不會多一份一樣的，把舊的擠掉。
        if let Some(content) = self.file_content.as_ref().filter(|_| self.backed_up) {
            backup.remember(stamp, content);
        }
        result
    }

    fn save_at(&mut self, stamp: &str) -> SaveResult {
        if !self.errors.is_empty() {
            return SaveResult::Locked;
        }
        let text = serialize(&self.root);
        if text == self.saved {
            return SaveResult::Unchanged;
        }
        let mut backing_up = false;
        let result = safe_file::retry_while_busy(|| {
            backing_up = false;
            // 等待期間別人可能改了檔案，所以每次都要重新比對。
            if safe_file::read_or_none(&self.path)? != self.file_content {
                return Ok(false);
            }
            backing_up = true;
            // 每次載入或整份換掉後只備份一次。
            if let Some(content) = self.file_content.as_ref().filter(|_| !self.backed_up) {
                backups::save_original(&self.path, content)?;
                backups::save_dated(&self.path, content, stamp, Some(BACKUPS_TO_KEEP))?;
            }
            self.backed_up = true;
            backing_up = false;
            safe_file::write(&self.path, text.as_bytes())?;
            Ok(true)
        });
        match result {
            Ok(true) => {
                self.file_content = Some(text.clone().into_bytes());
                self.saved = text;
                SaveResult::Saved
            }
            Ok(false) => SaveResult::ChangedElsewhere,
            Err(error) => {
                let reason = safe_file::reason(&error);
                let reason = if backing_up { Texts::current().backup_failed(&reason) } else { reason };
                SaveResult::Failed { reason, error }
            }
        }
    }

    fn list(&mut self) -> &mut Vec<Value> {
        self.root.get_mut("groups").and_then(Value::as_array_mut).expect("groups was checked when loading")
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        let list = self.root.get("groups")?.as_array()?;
        list.iter().position(|group| group.get("id").and_then(Value::as_str) == Some(id))
    }

    fn element(&self, id: &str) -> Option<&Value> {
        self.root.get("groups")?.as_array()?.get(self.index_of(id)?)
    }

    fn node(&mut self, id: &str) -> Option<&mut Value> {
        let index = self.index_of(id)?;
        self.list().get_mut(index)
    }

    fn items(&mut self, group: &str) -> Option<&mut Vec<Value>> {
        self.node(group)?.get_mut("items")?.as_array_mut()
    }

    fn item(&mut self, group: &str, index: usize) -> Option<&mut Value> {
        self.items(group)?.get_mut(index)
    }
}

fn set_or_remove(node: Option<&mut Value>, name: &str, value: Option<Value>) -> bool {
    let Some(node) = node else { return false };
    match value {
        Some(value) => node.set(name, value),
        None => node.remove(name),
    }
    true
}

// 名稱沒變就不寫，原本沒寫 name 的才不會被補上。
fn rename(node: &mut Value, shown: &str, name: &str) {
    if name != shown {
        node.set("name", Value::text(name));
    }
}

fn clean_group_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= MAX_GROUP_NAME_LENGTH).then_some(name)
}

fn count_same_as(items: &[Value], content: &Value) -> usize {
    count_same(items, trimmed_text(content, "appId"), trimmed_text(content, "path"))
}

fn count_same(items: &[Value], app_id: Option<&str>, path: Option<&str>) -> usize {
    let matches = |existing: Option<&str>, wanted: Option<&str>| match (existing, wanted) {
        (Some(a), Some(b)) => same_text(&expand_variables(a), &expand_variables(b)),
        _ => false,
    };
    items.iter().filter(|i| matches(trimmed_text(i, "appId"), app_id) || matches(trimmed_text(i, "path"), path)).count()
}

fn empty_root() -> Value {
    Value::Object(vec![(Some("groups".into()), Value::Array(Vec::new()))])
}

/// 能不能當成 groups.json 的內容來編輯與存檔；沒有錯誤時是空的。
pub(crate) fn check(root: &Value) -> Vec<String> {
    // "\ud800" 這種不成對的跳脫字元讀得進來，但是寫不回去。
    if root.has_broken_text() {
        return vec![Texts::current().incomplete_escape()];
    }
    let mut errors = config::read_groups(root).errors;
    errors.extend(duplicate_names(root).iter().map(|name| Texts::current().duplicate_property(name)));
    errors
}

/// 同一個物件裡重複的屬性名稱，照出現的順序，同樣寫法的只列一次。
fn duplicate_names(value: &Value) -> Vec<String> {
    #[derive(Default)]
    struct Found<'a> {
        names: Vec<String>,
        listed: HashSet<&'a str>,
    }
    fn collect<'a>(value: &'a Value, found: &mut Found<'a>) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
            Value::Object(members) => {
                let mut seen = HashSet::new();
                for (key, value) in members {
                    // 不成對的跳脫字元沒有名稱可以比，check 會先擋下來。
                    if let Some(key) = key.as_deref()
                        && !seen.insert(folded(key))
                        && found.listed.insert(key)
                    {
                        found.names.push(key.to_string());
                    }
                    collect(value, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Found::default();
    collect(value, &mut found);
    found.names
}

fn serialize(root: &Value) -> String {
    root.to_pretty() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempFolder, busy};

    const TWO: &str = r#"{ "$schema": "x", // 註解
        "groups": [
          { "id": "dev", "name": "開發", "extra": 1.0, "items": [
            { "name": "A", "appId": "a", "note": "😀" }, { "appId": "b" }, { "path": "%SystemRoot%\\c.exe" } ] },
          { "id": "empty", "items": [] } ] }"#;

    fn open(content: &str) -> (TempFolder, GroupDocument) {
        let temp = TempFolder::new();
        std::fs::write(temp.file("groups.json"), content).unwrap();
        let document = GroupDocument::load(&temp.file("groups.json"));
        (temp, document)
    }

    fn names(document: &GroupDocument, group: &str) -> Vec<String> {
        document.group(group).unwrap().items.into_iter().map(|i| i.name).collect()
    }

    fn text(temp: &TempFolder) -> String {
        std::fs::read_to_string(temp.file("groups.json")).unwrap()
    }

    #[test]
    fn editing_keeps_everything_that_was_not_touched() {
        let (temp, mut document) = open(TWO);
        assert_eq!(document.errors, [""; 0]);
        assert_eq!(document.groups().iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["開發", "empty"]);
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert!(document.rename_group("dev", " 工作 "));
        assert!(document.set_admin("dev", 0, true));
        assert!(document.set_item_icon("dev", 1, Some("i.png")));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(
            text(&temp),
            "{\n  \"$schema\": \"x\",\n  \"groups\": [\n    {\n      \"id\": \"dev\",\n      \"name\": \"工作\",\n      \"extra\": 1.0,\n      \"items\": [\n        {\n          \"name\": \"A\",\n          \"appId\": \"a\",\n          \"note\": \"😀\",\n          \"admin\": true\n        },\n        {\n          \"appId\": \"b\",\n          \"icon\": \"i.png\"\n        },\n        {\n          \"path\": \"%SystemRoot%\\\\c.exe\"\n        }\n      ]\n    },\n    {\n      \"id\": \"empty\",\n      \"items\": []\n    }\n  ]\n}\n"
        );
        assert!(document.is_up_to_date(Some(text(&temp).as_bytes())));
        assert_eq!(std::fs::read_to_string(temp.file("backups/groups-original.json")).unwrap(), TWO);
        assert_eq!(std::fs::read_dir(temp.file("backups")).unwrap().count(), 2);

        document.set_admin("dev", 0, false);
        document.set_item_icon("dev", 1, None);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert!(!text(&temp).contains("admin") && !text(&temp).contains("icon"));
        assert_eq!(std::fs::read_dir(temp.file("backups")).unwrap().count(), 2);
    }

    fn backups(temp: &TempFolder) -> Vec<String> {
        let files = std::fs::read_dir(temp.file("backups")).unwrap().map(|file| file.unwrap());
        let dated = files.filter(|file| file.file_name() != "groups-original.json");
        let mut contents: Vec<_> = dated.map(|file| std::fs::read_to_string(file.path()).unwrap()).collect();
        contents.sort();
        contents
    }

    #[test]
    fn replacing_everything_backs_up_the_current_file_again() {
        let (temp, mut document) = open(TWO);
        assert!(document.rename_group("dev", "一"));
        assert!(matches!(document.save(), SaveResult::Saved));
        let first = text(&temp);
        let before = document.to_export().unwrap();
        assert_eq!(backups(&temp), [TWO]);

        let other = json::parse(r#"{"groups":[{"id":"new","items":[]}],"x":1.0}"#).unwrap();
        assert_eq!(document.replace_all(other.clone()), Some(before.clone()));
        assert!(matches!(document.save(), SaveResult::Saved));
        let second = text(&temp);
        assert_eq!(second, other.to_pretty() + "\n");
        let mut expected = [TWO.to_string(), first.clone()];
        expected.sort();
        assert_eq!(backups(&temp), expected);

        // 換回去也會先備份。
        assert_eq!(document.replace_all(before), Some(other));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), first);
        let mut expected = [TWO.to_string(), first, second];
        expected.sort();
        assert_eq!(backups(&temp), expected);
    }

    #[test]
    fn replacing_with_the_same_content_writes_nothing() {
        let (temp, mut document) = open(TWO);
        let same = document.to_export().unwrap();
        assert_eq!(document.replace_all(same.clone()), Some(same));
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert_eq!(text(&temp), TWO);
        assert!(!temp.file("backups").exists());
    }

    #[test]
    fn broken_content_is_neither_exported_nor_replaced() {
        let good = json::parse(r#"{"groups":[]}"#).unwrap();
        let (temp, mut document) = open("oops");
        assert_eq!((document.to_export(), document.replace_all(good)), (None, None));
        assert!(matches!(document.save(), SaveResult::Locked));
        assert_eq!(text(&temp), "oops");

        let (_temp, mut document) = open(TWO);
        assert_eq!(document.replace_all(json::parse("{}").unwrap()), None);
        assert_eq!(names(&document, "dev"), ["A", "b", "%SystemRoot%\\c.exe"]);
    }

    fn key(text: &str) -> Hotkey {
        Hotkey::parse(text).unwrap()
    }

    #[test]
    fn hotkey_is_written_where_it_was_and_removed_when_cleared() {
        let content = r#"{"groups":[{"id":"a","hotkey":"ctrl+alt+1","name":"甲","items":[]},{"id":"b","extra":1.0,"items":[{"appId":"x"}]}]}"#;
        let (temp, mut document) = open(content);
        assert_eq!(document.errors, [""; 0]);
        assert_eq!(document.hotkeys(), [("a".to_string(), key("Ctrl+Alt+1"))]);
        assert_eq!(document.hotkeys(), config::parse(content).hotkeys);
        assert_eq!((document.hotkey("a"), document.hotkey("b"), document.hotkey("zz")), (Some(key("Ctrl+Alt+1")), None, None));

        assert_eq!(document.set_hotkey("b", Some(key("Alt+Ctrl+1"))), HotkeyResult::UsedBy("a".into()));
        assert_eq!(document.set_hotkey("zz", Some(key("Alt+F5"))), HotkeyResult::NoGroup);
        assert_eq!(document.set_hotkey("zz", None), HotkeyResult::NoGroup);
        assert_eq!(document.set_hotkey("b", None), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert_eq!(text(&temp), content);

        assert_eq!(document.set_hotkey("b", Some(key("Ctrl+Shift+K"))), HotkeyResult::Changed);
        assert_eq!(document.set_hotkey("a", Some(key("Alt+F5"))), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(
            text(&temp),
            "{\n  \"groups\": [\n    {\n      \"id\": \"a\",\n      \"hotkey\": \"Alt+F5\",\n      \"name\": \"甲\",\n      \"items\": []\n    },\n    {\n      \"id\": \"b\",\n      \"extra\": 1.0,\n      \"items\": [\n        {\n          \"appId\": \"x\"\n        }\n      ],\n      \"hotkey\": \"Ctrl+Shift+K\"\n    }\n  ]\n}\n"
        );
        assert_eq!(document.hotkeys(), config::load(&temp.file("groups.json")).hotkeys);
        assert_eq!(document.hotkeys(), [("a".to_string(), key("Alt+F5")), ("b".to_string(), key("Ctrl+Shift+K"))]);

        assert_eq!(document.set_hotkey("a", None), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(
            text(&temp),
            "{\n  \"groups\": [\n    {\n      \"id\": \"a\",\n      \"name\": \"甲\",\n      \"items\": []\n    },\n    {\n      \"id\": \"b\",\n      \"extra\": 1.0,\n      \"items\": [\n        {\n          \"appId\": \"x\"\n        }\n      ],\n      \"hotkey\": \"Ctrl+Shift+K\"\n    }\n  ]\n}\n"
        );
        assert_eq!(config::load(&temp.file("groups.json")).hotkeys, [("b".to_string(), key("Ctrl+Shift+K"))]);
    }

    #[test]
    fn hand_written_duplicate_hotkey_works_once_the_first_one_is_cleared() {
        let content = r#"{"groups":[{"id":"a","hotkey":"Ctrl+Alt+1","items":[]},{"id":"b","hotkey":"alt+ctrl+1","items":[]}]}"#;
        let (_temp, mut document) = open(content);
        assert_eq!((document.hotkey("a"), document.hotkey("b")), (Some(key("Ctrl+Alt+1")), None));
        assert_eq!(document.hotkeys(), config::parse(content).hotkeys);
        assert_eq!(document.set_hotkey("b", Some(key("Ctrl+Alt+1"))), HotkeyResult::UsedBy("a".into()));
        // 後面那個沒有生效，所以不擋前面的。
        assert_eq!(document.set_hotkey("a", Some(key("Ctrl+Alt+1"))), HotkeyResult::Changed);
        assert_eq!(document.set_hotkey("a", None), HotkeyResult::Changed);
        assert_eq!(document.hotkeys(), [("b".to_string(), key("Ctrl+Alt+1"))]);
    }

    #[test]
    fn hotkey_can_be_turned_off_and_on_without_losing_it() {
        let content = r#"{"groups":[{"id":"a","hotkey":"ctrl+alt+1","name":"甲","items":[]},{"id":"b","items":[]}]}"#;
        let (temp, mut document) = open(content);
        assert!(document.is_hotkey_enabled("a") && document.is_hotkey_enabled("b") && document.is_hotkey_enabled("zz"));
        assert_eq!((document.stored_hotkey("a"), document.stored_hotkey("b"), document.stored_hotkey("zz")), (Some(key("Ctrl+Alt+1")), None, None));
        assert_eq!(document.set_hotkey_enabled("zz", false), HotkeyResult::NoGroup);
        assert_eq!(document.set_hotkey_enabled("zz", true), HotkeyResult::NoGroup);
        // 本來就啟用的再啟用一次，檔案不變。
        assert_eq!(document.set_hotkey_enabled("a", true), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert_eq!(text(&temp), content);

        let expected = |off: &str| {
            format!(
                "{{\n  \"groups\": [\n    {{\n      \"id\": \"a\",\n      \"hotkey\": \"ctrl+alt+1\",\n      \"name\": \"甲\",\n      \"items\": []{off}\n    }},\n    {{\n      \"id\": \"b\",\n      \"items\": []{off}\n    }}\n  ]\n}}\n"
            )
        };
        // 還沒有組合的群組也可以停用。
        assert_eq!(document.set_hotkey_enabled("a", false), HotkeyResult::Changed);
        assert_eq!(document.set_hotkey_enabled("b", false), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), expected(",\n      \"hotkeyOff\": true"));
        assert_eq!((document.is_hotkey_enabled("a"), document.is_hotkey_enabled("b")), (false, false));
        assert_eq!((document.hotkey("a"), document.stored_hotkey("a")), (None, Some(key("Ctrl+Alt+1"))));
        assert_eq!(document.hotkeys(), []);
        assert_eq!(GroupDocument::load(&temp.file("groups.json")).stored_hotkey("a"), Some(key("Ctrl+Alt+1")));

        assert_eq!(document.set_hotkey_enabled("a", true), HotkeyResult::Changed);
        assert_eq!(document.set_hotkey_enabled("b", true), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), expected(""));
        assert_eq!(document.hotkeys(), [("a".to_string(), key("Ctrl+Alt+1"))]);
    }

    #[test]
    fn hotkey_cannot_be_turned_on_while_another_group_uses_it() {
        let content = r#"{"groups":[{"id":"a","hotkey":"Ctrl+Alt+1","hotkeyOff":true,"items":[]},{"id":"b","hotkey":"Ctrl+Alt+1","items":[]}]}"#;
        let (temp, mut document) = open(content);
        assert_eq!((document.hotkey("a"), document.hotkey("b")), (None, Some(key("Ctrl+Alt+1"))));
        assert_eq!(document.set_hotkey_enabled("a", true), HotkeyResult::UsedBy("b".into()));
        assert_eq!(document.set_hotkey("a", Some(key("Ctrl+Alt+1"))), HotkeyResult::UsedBy("b".into()));
        assert!(!document.is_hotkey_enabled("a"));
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert_eq!(text(&temp), content);

        // 對方也停用後就可以啟用，換成對方不能啟用。
        assert_eq!(document.set_hotkey_enabled("b", false), HotkeyResult::Changed);
        assert_eq!(document.set_hotkey_enabled("a", true), HotkeyResult::Changed);
        assert_eq!(document.hotkeys(), [("a".to_string(), key("Ctrl+Alt+1"))]);
        assert_eq!(document.set_hotkey_enabled("b", true), HotkeyResult::UsedBy("a".into()));
    }

    #[test]
    fn clearing_keeps_a_hotkey_off_and_a_new_one_turns_it_on() {
        let (temp, mut document) = open(r#"{"groups":[{"id":"a","hotkeyOff":true,"hotkey":"Ctrl+Alt+1","items":[]}]}"#);
        assert_eq!(document.set_hotkey("a", None), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), "{\n  \"groups\": [\n    {\n      \"id\": \"a\",\n      \"hotkeyOff\": true,\n      \"items\": []\n    }\n  ]\n}\n");
        assert_eq!((document.stored_hotkey("a"), document.is_hotkey_enabled("a")), (None, false));

        assert_eq!(document.set_hotkey("a", Some(key("Ctrl+Alt+3"))), HotkeyResult::Changed);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), "{\n  \"groups\": [\n    {\n      \"id\": \"a\",\n      \"items\": [],\n      \"hotkey\": \"Ctrl+Alt+3\"\n    }\n  ]\n}\n");
        assert_eq!((document.hotkey("a"), document.is_hotkey_enabled("a")), (Some(key("Ctrl+Alt+3")), true));

        // 啟用中清除不會多出這一欄。
        assert_eq!(document.set_hotkey("a", None), HotkeyResult::Changed);
        assert!(document.is_hotkey_enabled("a"));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(text(&temp), "{\n  \"groups\": [\n    {\n      \"id\": \"a\",\n      \"items\": []\n    }\n  ]\n}\n");
    }

    #[test]
    fn missing_file_starts_empty_and_is_created_when_saved() {
        let temp = TempFolder::new();
        let mut document = GroupDocument::load(&temp.file("groups.json"));
        assert!(document.groups().is_empty() && document.is_up_to_date(None));
        let id = document.add_group("新群組").unwrap();
        assert!(id.len() == 10 && id.starts_with("g-"));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(GroupDocument::load(&temp.file("groups.json")).groups()[0].name, "新群組");
        assert!(!temp.file("backups").exists());
    }

    #[test]
    fn group_names_have_a_limit() {
        let (_temp, mut document) = open(TWO);
        for name in ["", "  ", &"字".repeat(41)] {
            assert!(!document.rename_group("dev", name));
            assert_eq!(document.add_group(name), None);
        }
        assert!(document.rename_group("dev", &"字".repeat(40)));
        assert!(!document.rename_group("no", "x"));
    }

    #[test]
    fn group_name_length_counts_characters_not_utf16() {
        let (temp, mut document) = open(TWO);
        let longest = "😀".repeat(40);
        assert!(document.rename_group("dev", &longest));
        assert!(!document.rename_group("dev", &"😀".repeat(41)));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(GroupDocument::load(&temp.file("groups.json")).group("dev").unwrap().name, longest);
    }

    #[test]
    fn duplicate_properties_are_found_in_any_case_and_listed_once() {
        let root = json::parse(r#"{"groups":[],"a":1,"A":2,"a":{"é":1,"É":2},"A":3,"ß":4,"SS":5,"b":[{"x":1},{"x":2}]}"#).unwrap();
        let expected = ["A", "a", "É", "SS"].map(|name| Texts::current().duplicate_property(name));
        assert_eq!(check(&root), expected);
        assert_eq!(expected[0], "groups.json 裡的「A」重複了，請先刪掉一個。");
    }

    #[test]
    fn unchanged_names_are_not_written() {
        let (_temp, mut document) = open(TWO);
        assert!(document.rename_group("empty", "empty") && document.rename_item("dev", 1, "b"));
        assert!(matches!(document.save(), SaveResult::Unchanged));
        assert!(!document.rename_item("dev", 0, " ") && !document.rename_item("dev", 9, "x"));
    }

    #[test]
    fn same_app_or_path_is_added_once_and_twelve_is_the_limit() {
        let (_temp, mut document) = open(TWO);
        assert_eq!(document.add_item("dev", &Item::app("x", "A")), AddResult::AlreadyThere);
        let path = std::env::var("SystemRoot").unwrap().to_lowercase() + "\\C.EXE";
        assert_eq!(document.add_item("dev", &Item::path("x", &path)), AddResult::AlreadyThere);
        assert_eq!(document.add_item("no", &Item::app("x", "x")), AddResult::NoGroup);
        for i in 0..9 {
            assert_eq!(document.add_item("dev", &Item::app("x", &format!("n{i}"))), AddResult::Added);
        }
        assert_eq!(document.add_item("dev", &Item::app("x", "last")), AddResult::Full);
        assert_eq!(names(&document, "dev").len(), 12);
    }

    #[test]
    fn new_target_changes_only_where_the_item_points() {
        let content = r#"{ "groups": [ { "id": "dev", "items": [
            { "name": "A", "path": "D:\\old\\a.exe", "admin": true, "icon": "i.png", "note": "留著" },
            { "appId": "b" }, { "name": "C", "path": "D:\\old\\c.exe" } ] } ] }"#;
        let (temp, mut document) = open(content);
        assert_eq!(document.errors, [""; 0]);
        assert_eq!(document.set_target("dev", 0, &Target::Path(r"D:\new\b.exe".into())), SetResult::Changed);
        // 原本沒寫名稱的，名稱照舊；appId 換成 path 時留在原位。
        assert_eq!(document.set_target("dev", 1, &Target::Path(r"D:\new\x.exe".into())), SetResult::Changed);
        // 群組裡已經有的不改，不分大小寫；指回自己現在的位置不算重複。
        assert_eq!(document.set_target("dev", 2, &Target::Path(r"d:\NEW\B.exe".into())), SetResult::AlreadyThere);
        assert_eq!(document.set_target("dev", 2, &Target::Path(r"D:\old\c.exe".into())), SetResult::Changed);
        assert_eq!(document.set_target("dev", 3, &Target::Path(r"D:\new\z.exe".into())), SetResult::NoItem);
        assert_eq!(document.set_target("no", 0, &Target::Path(r"D:\new\z.exe".into())), SetResult::NoItem);
        assert!(matches!(document.save(), SaveResult::Saved));
        assert_eq!(
            text(&temp),
            "{\n  \"groups\": [\n    {\n      \"id\": \"dev\",\n      \"items\": [\n        {\n          \"name\": \"A\",\n          \"path\": \"D:\\\\new\\\\b.exe\",\n          \"admin\": true,\n          \"icon\": \"i.png\",\n          \"note\": \"留著\"\n        },\n        {\n          \"path\": \"D:\\\\new\\\\x.exe\",\n          \"name\": \"b\"\n        },\n        {\n          \"name\": \"C\",\n          \"path\": \"D:\\\\old\\\\c.exe\"\n        }\n      ]\n    }\n  ]\n}\n"
        );
        let items = document.group("dev").unwrap().items;
        let first = Item { admin: true, icon: Some("i.png".into()), ..Item::path("A", r"D:\new\b.exe") };
        assert_eq!(items, [first, Item::path("b", r"D:\new\x.exe"), Item::path("C", r"D:\old\c.exe")]);

        // 路徑換成 App 也一樣。
        assert_eq!(document.set_target("dev", 2, &Target::AppId("b".into())), SetResult::Changed);
        assert_eq!(document.group("dev").unwrap().items[2], Item::app("C", "b"));
        assert!(matches!(document.save(), SaveResult::Saved));
        assert!(text(&temp).ends_with("{\n          \"name\": \"C\",\n          \"appId\": \"b\"\n        }\n      ]\n    }\n  ]\n}\n"), "{}", text(&temp));
    }

    #[test]
    fn items_move_and_come_back_where_they_were() {
        let (_temp, mut document) = open(TWO);
        assert!(document.move_item("dev", 0, 2) && !document.move_item("dev", 0, 3));
        assert_eq!(names(&document, "dev")[0], "b");
        let removed = document.remove_item("dev", 0).unwrap();
        assert_eq!(document.restore_item(&removed), AddResult::Added);
        assert_eq!(names(&document, "dev")[0], "b");
        let removed = document.remove_item("dev", 0).unwrap();
        document.add_item("dev", &Item::app("again", "b"));
        assert_eq!(document.restore_item(&removed), AddResult::AlreadyThere);
    }

    #[test]
    fn moved_item_takes_everything_written_in_it_along() {
        const FIRST: &str = r#"{ "name": "甲", "appId": "a", "icon": "i.png", "admin": true, "mine": [1, 2.0] }"#;
        let file = |items: [&str; 5]| {
            let other = r#"{ "id": "other", "items": [{ "appId": "B", "x": 1.0 }], "note": "留著" }"#;
            format!(r#"{{ "groups": [{{ "id": "dev", "items": [{}] }}, {other}] }}"#, items.join(","))
        };
        let rest = ["乙", "丙", "丁", "戊"].map(|name| format!(r#"{{ "appId": "{name}", "note": 1.0 }}"#));
        let [b, c, d, e] = rest.each_ref().map(String::as_str);
        // 移動後要和照新的順序手寫的檔案逐字相同，數字的寫法也是。
        for (from, to, expected) in [(0, 2, [b, c, FIRST, d, e]), (4, 0, [e, FIRST, b, c, d]), (0, 4, [b, c, d, e, FIRST])] {
            let (temp, mut document) = open(&file([FIRST, b, c, d, e]));
            assert!(document.move_item("dev", from, to));
            assert!(matches!(document.save_dragged(&mut DayBackup::default()), SaveResult::Saved));
            assert_eq!(text(&temp), serialize(&json::parse_lenient(&file(expected)).unwrap()), "{from} {to}");
        }
    }

    #[test]
    fn item_moves_to_the_end_of_another_group_with_everything_written_in_it() {
        const FIRST: &str = r#"{ "name": "甲", "appId": "a", "icon": "i.png", "admin": true, "mine": [1, 2.0] }"#;
        let file = |dev: &str, chat: &str| {
            format!(r#"{{ "groups": [{{ "id": "dev", "items": [{dev}] }}, {{ "id": "chat", "note": 3.0, "items": [{chat}] }}], "x": 1.0 }}"#)
        };
        let (second, there) = (r#"{ "appId": "b" }"#, r#"{ "path": "D:\\c.exe", "note": 1.0 }"#);
        // 搬完要和手寫的檔案逐字相同；搬走最後一個時群組留著。
        for (dev, chat, after_dev, after_chat) in [
            (format!("{FIRST}, {second}"), there.to_string(), second, format!("{there}, {FIRST}")),
            (FIRST.to_string(), String::new(), "", FIRST.to_string()),
        ] {
            let (temp, mut document) = open(&file(&dev, &chat));
            assert_eq!(document.move_offer("dev", 0, "chat"), AddResult::Added);
            assert!(matches!(document.save(), SaveResult::Unchanged));
            assert_eq!(document.move_to_group("dev", 0, "chat"), AddResult::Added);
            assert!(matches!(document.save(), SaveResult::Saved));
            assert_eq!(text(&temp), serialize(&json::parse_lenient(&file(after_dev, &after_chat)).unwrap()));
        }
    }

    #[test]
    fn item_does_not_move_to_a_group_that_has_it_or_is_full_or_is_gone() {
        let many = |count: usize| (0..count).map(|i| format!(r#"{{ "appId": "n{i}" }}"#)).collect::<Vec<_>>().join(",");
        let path = r#"{ "path": "%SystemRoot%\\c.exe" }"#;
        let same_path = format!(r#"{{ "path": "{}\\C.EXE" }}"#, std::env::var("SystemRoot").unwrap().replace('\\', "\\\\"));
        let app = r#"{ "appId": "a" }"#;
        for (item, chat, to, expected) in [
            (app, r#"{ "name": "別的名稱", "appId": "A" }"#.to_string(), "chat", AddResult::AlreadyThere),
            (path, same_path, "chat", AddResult::AlreadyThere),
            (app, many(12), "chat", AddResult::Full),
            (app, many(11), "gone", AddResult::NoGroup),
            (app, many(11), "dev", AddResult::AlreadyThere),
        ] {
            let content = format!(r#"{{ "groups": [{{ "id": "dev", "items": [{item}] }}, {{ "id": "chat", "items": [{chat}] }}] }}"#);
            let (temp, mut document) = open(&content);
            assert_eq!(document.errors, [""; 0]);
            assert_eq!((document.move_offer("dev", 0, to), document.move_to_group("dev", 0, to)), (expected, expected), "{chat}");
            assert_eq!(document.move_to_group("dev", 1, "chat"), AddResult::NoGroup, "沒有第 2 個項目");
            assert!(matches!(document.save(), SaveResult::Unchanged));
            assert_eq!(text(&temp), content);
        }
    }

    #[test]
    fn removed_group_comes_back_where_it_was() {
        let (_temp, mut document) = open(TWO);
        let removed = document.remove_group("dev").unwrap();
        assert!(document.remove_group("dev").is_none());
        assert!(document.restore_group(&removed) && !document.restore_group(&removed));
        assert_eq!(document.groups()[0].id, "dev");
        assert!(matches!(document.save(), SaveResult::Unchanged));
    }

    #[test]
    fn files_with_errors_are_locked() {
        let duplicate = r#"{"groups":[{"id":"a","Id":"a","items":[]}]}"#;
        let escape = r#"{"groups":[],"x":"\ud800"}"#;
        for (content, message) in [
            (b"{".to_vec(), Texts::current().format_error(1, 2)),
            (vec![0xA4, 0xA4], Texts::current().not_utf8()),
            (duplicate.into(), Texts::current().duplicate_property("Id")),
            (escape.into(), Texts::current().incomplete_escape()),
        ] {
            let temp = TempFolder::new();
            std::fs::write(temp.file("groups.json"), &content).unwrap();
            let mut document = GroupDocument::load(&temp.file("groups.json"));
            assert_eq!(document.errors, [message]);
            assert!(document.groups().is_empty() && document.add_group("x").is_none());
            assert!(matches!(document.save(), SaveResult::Locked));
        }
    }

    #[test]
    fn changes_made_elsewhere_are_never_overwritten() {
        let (temp, mut document) = open(TWO);
        document.rename_group("dev", "我的");
        std::fs::write(temp.file("groups.json"), "{}").unwrap();
        assert!(!document.is_up_to_date(Some(b"{}")));
        assert!(matches!(document.save(), SaveResult::ChangedElsewhere));
        assert_eq!(text(&temp), "{}");
    }

    #[test]
    fn locked_files_are_never_touched() {
        let wide = |text: &str, big: bool| -> Vec<u8> {
            text.encode_utf16().flat_map(|c| if big { c.to_be_bytes() } else { c.to_le_bytes() }).collect()
        };
        let many: Vec<String> = (0..13).map(|i| format!(r#"{{"appId":"{i}"}}"#)).collect();
        for content in [
            wide("\u{FEFF}{\"groups\":[]}", false),
            wide("\u{FEFF}{\"groups\":[]}", true),
            "\u{FEFF}{\"groups\":[]}".chars().flat_map(|c| (c as u32).to_le_bytes()).collect(),
            format!(r#"{{"groups":[{{"id":"a","items":[{}]}}]}}"#, many.join(",")).into_bytes(),
        ] {
            let temp = TempFolder::new();
            std::fs::write(temp.file("groups.json"), &content).unwrap();
            let mut document = GroupDocument::load(&temp.file("groups.json"));
            assert_eq!(document.errors.len(), 1);
            assert!(document.add_group("x").is_none() && matches!(document.save(), SaveResult::Locked));
            assert_eq!(std::fs::read(temp.file("groups.json")).unwrap(), content);
        }
    }

    #[test]
    fn file_that_cannot_be_read_is_locked_with_a_reason() {
        let temp = TempFolder::new();
        std::fs::write(temp.file("groups.json"), "{}").unwrap();
        let held = busy(&temp.file("groups.json"), None);
        let mut document = GroupDocument::load(&temp.file("groups.json"));
        held.join().unwrap();
        assert_eq!(document.errors, [Texts::current().cannot_read_groups(&Texts::current().file_in_use())]);
        assert!(document.read_error.is_some() && matches!(document.save(), SaveResult::Locked));
        assert_eq!(text(&temp), "{}");
    }

    #[test]
    fn change_that_leaves_size_and_time_the_same_is_still_noticed() {
        let (temp, mut document) = open(TWO);
        document.rename_group("dev", "我的");
        let time = std::fs::metadata(temp.file("groups.json")).unwrap().modified().unwrap();
        let other = TWO.replace("開發", "別人");
        std::fs::write(temp.file("groups.json"), &other).unwrap();
        std::fs::File::options().write(true).open(temp.file("groups.json")).unwrap().set_modified(time).unwrap();
        assert!(matches!(document.save(), SaveResult::ChangedElsewhere));
        assert_eq!(text(&temp), other);
    }

    #[test]
    fn deleted_file_is_not_created_again() {
        let (temp, mut document) = open(TWO);
        document.rename_group("dev", "我的");
        std::fs::remove_file(temp.file("groups.json")).unwrap();
        assert!(matches!(document.save(), SaveResult::ChangedElsewhere));
        assert!(!temp.file("groups.json").exists());
    }

    #[test]
    fn file_changed_while_waiting_is_not_overwritten() {
        let (temp, mut document) = open(TWO);
        document.rename_group("dev", "我的");
        let held = busy(&temp.file("groups.json"), Some("{}"));
        assert!(matches!(document.save(), SaveResult::ChangedElsewhere));
        held.join().unwrap();
        assert_eq!(text(&temp), "{}");
    }

    #[test]
    fn no_backup_means_no_save() {
        let (temp, mut document) = open(TWO);
        std::fs::write(temp.file("backups"), "占用名稱").unwrap();
        document.rename_group("dev", "我的");
        let SaveResult::Failed { reason, .. } = document.save() else { panic!() };
        assert!(reason.starts_with("備份失敗，"), "{reason}");
        assert_eq!(text(&temp), TWO);
    }

    /// 每次都重新載入再改，和拖曳存檔相同；回傳改之前的內容。
    fn drag(temp: &TempFolder, backup: &mut DayBackup, name: &str, stamp: &str) -> String {
        let before = text(temp);
        let mut document = GroupDocument::load(&temp.file("groups.json"));
        assert!(document.rename_group("dev", name));
        assert!(matches!(document.save_dragged_at(backup, stamp), SaveResult::Saved));
        before
    }

    /// 量的是最慢的情形：每次都要留一份備份。會受電腦快慢影響，所以平常不跑：
    /// cargo test -p taskbarpop-core dragging_is_saved_quickly -- --ignored --nocapture
    #[test]
    #[ignore = "量時間用"]
    fn dragging_is_saved_quickly() {
        let items = |group: usize| {
            let item = |i: usize| format!(r#"{{ "name": "App {i}", "path": "C:\\Program Files\\Vendor {group}\\app{i}.exe" }}"#);
            (0..MAX_ITEMS).map(item).collect::<Vec<_>>().join(",")
        };
        let groups = (0..10).map(|i| format!(r#"{{ "id": "g{i}", "name": "群組 {i}", "items": [{}] }}"#, items(i)));
        let (temp, _) = open(&format!(r#"{{ "groups": [{}] }}"#, groups.collect::<Vec<_>>().join(",")));
        let mut times: Vec<_> = (0..20)
            .map(|i| {
                let mut document = GroupDocument::load(&temp.file("groups.json"));
                assert!(document.move_item("g0", 0, MAX_ITEMS - 1));
                let started = std::time::Instant::now();
                let result = document.save_dragged_at(&mut DayBackup::default(), &format!("20261230-1000{i:02}"));
                let time = started.elapsed();
                assert!(matches!(result, SaveResult::Saved));
                time
            })
            .collect();
        times.sort();
        let median = (times[9] + times[10]) / 2;
        println!("拖曳存檔 20 次：中位數 {median:?}，最快 {:?}，最慢 {:?}", times[0], times[19]);
        assert!(median <= std::time::Duration::from_millis(50), "{median:?}");
    }

    fn dated_backups(temp: &TempFolder) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = std::fs::read_dir(temp.file("backups"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .map(|path| (path.file_name().unwrap().to_str().unwrap().into(), std::fs::read_to_string(&path).unwrap()))
            .filter(|(name, _)| name != "groups-original.json")
            .collect();
        found.sort();
        found
    }

    fn old_backups(temp: &TempFolder, count: usize) -> Vec<(String, String)> {
        std::fs::create_dir(temp.file("backups")).unwrap();
        for day in 1..=count {
            std::fs::write(temp.file(&format!("backups/groups-202601{day:02}-000000.json")), format!("舊的 {day}")).unwrap();
        }
        dated_backups(temp)
    }

    #[test]
    fn dragging_many_times_a_day_keeps_the_first_backup_and_the_old_ones() {
        for (count, lost) in [(9, 0), (10, 1)] {
            let (temp, _) = open(TWO);
            let mut expected = old_backups(&temp, count).split_off(lost);
            let mut backup = DayBackup::default();
            for i in 0..11 {
                drag(&temp, &mut backup, &format!("第 {i} 次"), &format!("20261230-1000{i:02}"));
            }
            expected.push(("groups-20261230-100000.json".into(), TWO.into()));
            assert_eq!(dated_backups(&temp), expected, "{count}");
            // 放回去就能還原。
            std::fs::copy(temp.file("backups/groups-20261230-100000.json"), temp.file("groups.json")).unwrap();
            assert_eq!(text(&temp), TWO);
        }
    }

    #[test]
    fn dragging_backs_up_again_after_someone_else_changed_the_file_or_on_another_day() {
        let (temp, _) = open(TWO);
        let mut backup = DayBackup::default();
        drag(&temp, &mut backup, "一", "20261230-100000");
        drag(&temp, &mut backup, "二", "20261230-100001");
        let others = text(&temp).replace("二", "別人改的");
        std::fs::write(temp.file("groups.json"), &others).unwrap();
        drag(&temp, &mut backup, "三", "20261230-100002");
        drag(&temp, &mut backup, "四", "20261230-100003");
        let next_day = drag(&temp, &mut backup, "五", "20261231-000000");
        let expected = [
            ("groups-20261230-100000.json".to_string(), TWO.to_string()),
            ("groups-20261230-100002.json".into(), others),
            ("groups-20261231-000000.json".into(), next_day),
        ];
        assert_eq!(dated_backups(&temp), expected);
    }

    #[test]
    fn dragging_needs_the_backup_folder_only_when_a_backup_is_due() {
        let (temp, _) = open(TWO);
        std::fs::write(temp.file("backups"), "占用名稱").unwrap();
        let mut backup = DayBackup::default();
        let mut document = GroupDocument::load(&temp.file("groups.json"));
        document.rename_group("dev", "一");
        let SaveResult::Failed { reason, .. } = document.save_dragged_at(&mut backup, "20261230-100000") else { panic!() };
        assert!(reason.starts_with("備份失敗，"), "{reason}");
        assert_eq!(text(&temp), TWO);

        std::fs::remove_file(temp.file("backups")).unwrap();
        drag(&temp, &mut backup, "二", "20261230-100001");
        std::fs::remove_dir_all(temp.file("backups")).unwrap();
        std::fs::write(temp.file("backups"), "占用名稱").unwrap();
        drag(&temp, &mut backup, "三", "20261230-100002");
        assert_eq!(GroupDocument::load(&temp.file("groups.json")).groups()[0].name, "三");
    }

    #[test]
    fn backup_in_use_is_tried_again() {
        let (temp, mut document) = open(TWO);
        document.rename_group("dev", "我的");
        std::fs::create_dir(temp.file("backups")).unwrap();
        let name = format!("backups/groups-original.json.{}-{}.tmp", std::process::id(), win::thread_id());
        let held = busy(&temp.file(&name), None);
        assert!(matches!(document.save(), SaveResult::Saved));
        held.join().unwrap();
        assert_eq!(std::fs::read_to_string(temp.file("backups/groups-original.json")).unwrap(), TWO);
        assert_eq!(std::fs::read_dir(temp.file("backups")).unwrap().count(), 2);
    }
}
