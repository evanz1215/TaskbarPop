//! 加入 App 面板的內容：搜尋、勾選與還可以加幾個。

use std::collections::HashSet;

use taskbarpop_core::config::{Group, Item, Target};
use taskbarpop_core::layout::MAX_ITEMS;
use taskbarpop_core::texts::Texts;

pub struct PickList {
    apps: Vec<Item>,
    /// 已經在群組裡，不能改。
    added: Vec<bool>,
    room: usize,
    /// 照勾選的順序。
    chosen: Vec<usize>,
}

fn key(item: &Item) -> Option<String> {
    match &item.target {
        Target::AppId(id) => Some(id.to_lowercase()),
        Target::Path(_) => None,
    }
}

impl PickList {
    pub fn new(apps: Vec<Item>, group: &Group) -> Self {
        let there: HashSet<_> = group.items.iter().filter_map(key).collect();
        let added = apps.iter().map(|app| key(app).is_some_and(|id| there.contains(&id))).collect();
        Self { apps, added, room: MAX_ITEMS.saturating_sub(group.items.len()), chosen: Vec::new() }
    }

    pub fn app(&self, row: usize) -> &Item {
        &self.apps[row]
    }

    pub fn is_added(&self, row: usize) -> bool {
        self.added[row]
    }

    pub fn is_checked(&self, row: usize) -> bool {
        self.added[row] || self.chosen.contains(&row)
    }

    pub fn has_room(&self) -> bool {
        self.chosen.len() < self.room
    }

    pub fn can_change(&self, row: usize) -> bool {
        !self.added[row] && (self.chosen.contains(&row) || self.has_room())
    }

    pub fn check(&mut self, row: usize, checked: bool) {
        if checked == self.is_checked(row) || !self.can_change(row) {
            return;
        }
        if checked {
            self.chosen.push(row);
        } else {
            self.chosen.retain(|&chosen| chosen != row);
        }
    }

    pub fn can_add(&self) -> bool {
        !self.chosen.is_empty()
    }

    pub fn chosen(&self) -> Vec<Item> {
        self.chosen.iter().map(|&row| self.apps[row].clone()).collect()
    }

    pub fn note(&self) -> String {
        let texts = Texts::current();
        if self.has_room() {
            texts.room_for_more((self.room - self.chosen.len()) as i32)
        } else {
            texts.limit_reached(MAX_ITEMS as i32)
        }
    }

    pub fn add_text(&self) -> String {
        let texts = Texts::current();
        if self.can_add() { texts.add_count(self.chosen.len() as i32) } else { texts.add() }
    }

    /// 名稱的任何部分符合就列出，不分大小寫。
    pub fn search(&self, text: &str) -> Vec<usize> {
        let wanted = text.trim().to_lowercase();
        (0..self.apps.len()).filter(|&row| self.apps[row].name.to_lowercase().contains(&wanted)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(in_group: usize) -> PickList {
        let apps = ["Alpha", "Beta", "Gamma"].map(|name| Item::app(name, &format!("id.{name}")));
        let mut items = vec![Item::app("B", "ID.BETA")];
        items.extend((1..in_group).map(|n| Item::path("x", &format!(r"C:\{n}"))));
        PickList::new(apps.to_vec(), &Group { id: "g".into(), name: "G".into(), items, icon: None })
    }

    #[test]
    fn keeps_the_order_of_checking() {
        let mut list = list(1);
        assert!(list.is_added(1) && list.is_checked(1) && !list.can_change(1));
        list.check(1, false);
        for (row, checked) in [(2, true), (0, true), (0, true)] {
            list.check(row, checked);
        }
        assert_eq!(list.chosen().iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Gamma", "Alpha"]);
        list.check(2, false);
        assert_eq!(list.chosen().len(), 1);
    }

    #[test]
    fn stops_when_the_group_is_full() {
        let mut list = list(11);
        list.check(0, true);
        assert!(!list.has_room() && !list.can_change(2) && list.can_change(0));
        list.check(2, true);
        assert_eq!(list.chosen().len(), 1);
        list.check(0, false);
        assert!(list.can_change(2) && !list.can_add());
    }

    #[test]
    fn searches_any_part_of_the_name() {
        let list = list(1);
        assert_eq!(list.search(" A "), [0, 1, 2]);
        assert_eq!(list.search("ALP"), [0]);
        assert!(list.search("x").is_empty());
    }
}
