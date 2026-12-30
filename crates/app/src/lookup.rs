//! 記住圖示與項目的身分，展開時才不用重查。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use taskbarpop_core::config::Item;
use taskbarpop_core::window_match::{self, AppIdentity, Listed, Opener};
use taskbarpop_pop::view::Icon;
use taskbarpop_shell::switcher::Search;

#[derive(Default)]
pub struct Lookup {
    pub icons: HashMap<Item, Arc<Icon>>,
    identities: HashMap<Item, AppIdentity>,
}

/// 一次查詢：查的期間可能會清掉記住的身分，所以先留一份已經知道的。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    known: HashMap<Item, AppIdentity>,
    pub unknown: Vec<Item>,
}

/// 開著的 App 與點它時要切換到的視窗、它的全部視窗、可以用系統管理員身分啟動的 App，以及可以拿來開檔案的 App。
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub running: HashMap<Item, isize>,
    /// 開著的 App 才有，由前到後。
    pub windows: HashMap<Item, Vec<Listed>>,
    pub elevatable: HashSet<Item>,
    pub openers: HashMap<Item, Opener>,
}

impl Lookup {
    /// 設定檔變了，或設定視窗要求重新讀取：圖示與項目的身分都要重新載入。
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn missing_icons<'a>(&self, items: impl Iterator<Item = &'a Item>) -> Vec<Item> {
        unique(items.filter(|item| !self.icons.contains_key(item)))
    }

    /// retry：上次沒查到的項目也重查。連不上的網路捷徑很慢，會拖慢整組的小點，所以展開時不重查。
    pub fn plan(&self, items: &[Item], retry: bool) -> Plan {
        // 要重查的仍留在記住的裡面，重查途中展開群組時才有得用。
        let known: HashMap<Item, AppIdentity> = items
            .iter()
            .filter_map(|item| Some((item.clone(), self.identities.get(item)?.clone())))
            .filter(|(_, identity)| !(retry && identity.not_found))
            .collect();
        let unknown = unique(items.iter().filter(|item| !known.contains_key(item)));
        Plan { known, unknown }
    }

    pub fn finish(&mut self, plan: Plan, search: Search) -> Found {
        self.identities.extend(search.identities.clone());
        let mut found = Found::default();
        for (item, identity) in plan.known.into_iter().chain(search.identities) {
            if let Some(window) = window_match::choose(&search.windows, &identity) {
                found.running.insert(item.clone(), window.handle);
                found.windows.insert(item.clone(), window_match::all(&search.windows, &identity));
            }
            if let Some(opener) = identity.opener() {
                found.openers.insert(item.clone(), opener);
            }
            if identity.can_run_as_admin {
                found.elevatable.insert(item);
            }
        }
        found
    }
}

fn unique<'a>(items: impl Iterator<Item = &'a Item>) -> Vec<Item> {
    let mut seen = HashSet::new();
    items.filter(|item| seen.insert(*item)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskbarpop_core::window_match::OpenWindow;

    fn item(name: &str) -> Item {
        Item::app(name, &format!("TaskbarPop.Tests.{name}"))
    }

    fn known(name: &str) -> AppIdentity {
        AppIdentity { id: Some(format!("TaskbarPop.Tests.{name}")), can_run_as_admin: name == "B", ..Default::default() }
    }

    fn window(handle: isize, id: &str, title: &str) -> OpenWindow {
        OpenWindow { handle, id: Some(id.into()), title: title.into(), ..Default::default() }
    }

    fn listed(handle: isize, title: &str) -> Listed {
        Listed { handle, title: title.into() }
    }

    /// A 開著，視窗是 11。
    fn search(identities: &[(&str, AppIdentity)]) -> Search {
        Search {
            windows: vec![window(99, "別的", "別的"), window(11, "TaskbarPop.Tests.A", "甲")],
            identities: identities.iter().map(|(name, identity)| (item(name), identity.clone())).collect(),
        }
    }

    fn not_found() -> AppIdentity {
        AppIdentity { not_found: true, ..Default::default() }
    }

    #[test]
    fn identities_are_looked_up_once_until_the_groups_change() {
        let (a, b) = (item("A"), item("B"));
        let items = [a.clone(), b.clone(), a.clone()];
        let mut lookup = Lookup::default();
        let plan = lookup.plan(&items, false);
        assert_eq!(plan.unknown, [a.clone(), b.clone()]);
        let expected = Found {
            running: [(a.clone(), 11)].into(),
            windows: [(a.clone(), vec![listed(11, "甲")])].into(),
            elevatable: [b.clone()].into(),
            openers: HashMap::new(),
        };
        assert_eq!(lookup.finish(plan, search(&[("A", known("A")), ("B", known("B"))])), expected);
        let plan = lookup.plan(&items, true);
        assert!(plan.unknown.is_empty());
        // 查詢途中改了設定檔，手上的這一份照樣能用。
        lookup.forget();
        assert_eq!(lookup.finish(plan, search(&[])), expected);
        assert_eq!(lookup.plan(&items, false).unknown, [a, b]);
    }

    #[test]
    fn item_that_was_not_found_is_looked_up_again_only_when_idle() {
        let items = [item("A"), item("B")];
        let mut lookup = Lookup::default();
        let plan = lookup.plan(&items, false);
        lookup.finish(plan, search(&[("A", not_found()), ("B", known("B"))]));
        assert!(lookup.plan(&items, false).unknown.is_empty());
        let retry = lookup.plan(&items, true);
        assert_eq!(retry.unknown, [item("A")]);
        // 重查途中展開的不用等它。
        let opened = lookup.plan(&items, false);
        assert!(lookup.finish(opened, search(&[])).running.is_empty());
        assert_eq!(lookup.finish(retry, search(&[("A", known("A"))])).running, [(item("A"), 11)].into());
        assert!(lookup.plan(&items, true).unknown.is_empty());
    }

    #[test]
    fn apps_that_open_files_are_known_after_the_search() {
        let (a, b) = (item("A"), item("B"));
        let program = AppIdentity { target: Some(r"C:\A.exe".into()), ..known("A") };
        let mut lookup = Lookup::default();
        let plan = lookup.plan(&[a.clone(), b.clone()], false);
        let expected = HashMap::from([(a.clone(), Opener::Program(r"C:\A.exe".into()))]);
        assert_eq!(lookup.finish(plan, search(&[("A", program), ("B", known("B"))])).openers, expected);
        // 記住的身分也一樣。
        let plan = lookup.plan(&[a, b], false);
        assert_eq!(lookup.finish(plan, search(&[])).openers, expected);
    }

    #[test]
    fn every_window_of_an_item_is_listed_and_the_one_to_switch_to_stays_the_same() {
        let (a, b) = (item("A"), item("B"));
        let find = |front_to_back: Vec<OpenWindow>| {
            let mut lookup = Lookup::default();
            let plan = lookup.plan(&[a.clone(), b.clone()], false);
            let identities = [(a.clone(), known("A")), (b.clone(), known("B"))].into();
            lookup.finish(plan, Search { windows: front_to_back, identities })
        };
        let (first, second) = (|| window(11, "TaskbarPop.Tests.A", "甲"), || window(12, "TaskbarPop.Tests.A", "乙"));
        let both = HashMap::from([(a.clone(), vec![listed(11, "甲"), listed(12, "乙")])]);
        // 別的 App 在最前面：切換到 A 最近用過的視窗。
        let found = find(vec![window(99, "別的", "別的"), first(), second()]);
        assert_eq!((found.running, found.windows), (HashMap::from([(a.clone(), 11)]), both.clone()));
        // A 已經在最前面：切換到最久沒用的，清單的順序不變。
        let found = find(vec![first(), second(), window(99, "別的", "別的")]);
        // 沒開著的 B 沒有清單。
        assert_eq!(found.windows.get(&b), None);
        assert_eq!((found.running, found.windows), (HashMap::from([(a.clone(), 12)]), both));
    }
}
