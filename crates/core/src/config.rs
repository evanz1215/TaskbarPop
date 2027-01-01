//! 讀 groups.json。

use std::collections::HashSet;
use std::path::Path;

use crate::hotkey::Hotkey;
use crate::json::{self, Value};
use crate::layout::MAX_ITEMS;
use crate::paths::expand_variables;
use crate::safe_file;
use crate::texts::Texts;

/// true 時永遠以系統管理員身分啟動；其他的值都當成沒寫。
pub const ADMIN_PROPERTY: &str = "admin";
/// 群組或 App 的自訂圖示，是 custom-icons 裡的檔名；格式不對時當成沒寫。
pub const ICON_PROPERTY: &str = "icon";
/// 群組的全域快捷鍵，例如 "Ctrl+Alt+1"；寫法不對或不能用的組合當成沒寫。
pub const HOTKEY_PROPERTY: &str = "hotkey";
/// true 時停用群組的快捷鍵，組合留著；其他的值都當成沒寫，也就是啟用。
pub const HOTKEY_OFF_PROPERTY: &str = "hotkeyOff";

/// 項目開啟的東西；路徑已展開環境變數。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    AppId(String),
    Path(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub name: String,
    pub target: Target,
    /// 永遠以系統管理員身分啟動。
    pub admin: bool,
    /// 自訂圖示在 custom-icons 裡的檔名；None 時用 App 原本的圖示。
    pub icon: Option<String>,
}

impl Item {
    pub fn app(name: &str, app_id: &str) -> Self {
        Self { name: name.into(), target: Target::AppId(app_id.into()), admin: false, icon: None }
    }

    pub fn path(name: &str, path: &str) -> Self {
        Self { name: name.into(), target: Target::Path(path.into()), admin: false, icon: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub items: Vec<Item>,
    /// 自訂圖示在 custom-icons 裡的檔名；None 時用前四個 App 拼成的圖示。
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// 只有可以展開的群組。
    pub groups: Vec<Group>,
    /// 還沒放 App 的群組，不算錯誤。
    pub empty_groups: Vec<Group>,
    /// 有效的快捷鍵與群組的 id，照檔案的順序。兩個群組寫同一組時只有前面那個；停用的與被丟掉的群組不算。
    pub hotkeys: Vec<(String, Hotkey)>,
    pub errors: Vec<String>,
}

impl Config {
    fn failed(error: String) -> Self {
        Self { errors: vec![error], ..Self::default() }
    }

    /// 這個群組有效的快捷鍵。
    pub fn hotkey(&self, group: &str) -> Option<Hotkey> {
        self.hotkeys.iter().find(|(id, _)| id == group).map(|(_, hotkey)| *hotkey)
    }

    // 只給留下來的群組呼叫，被丟掉的群組才不會占位置。停用的也不占。
    fn claim_hotkey(&mut self, id: &str, element: &Value) {
        if is_hotkey_off(element) {
            return;
        }
        if let Some(hotkey) = hotkey_of(element).filter(|wanted| self.hotkeys.iter().all(|(_, used)| used != wanted)) {
            self.hotkeys.push((id.to_string(), hotkey));
        }
    }
}

/// 檔案內容，或讀不到的原因。留著可以重新解析，換語言後錯誤才能改用新的語言。
pub enum Source {
    Text(String),
    Unreadable(String),
}

impl Source {
    pub fn read(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(content) => Source::Text(decode(&content)),
            Err(error) => Source::Unreadable(safe_file::reason(&error)),
        }
    }

    pub fn parse(&self) -> Config {
        match self {
            Source::Text(text) => parse(text),
            Source::Unreadable(reason) => Config::failed(Texts::current().cannot_read_groups(reason)),
        }
    }
}

/// UTF-8，或有標記的 UTF-16；認不得的位元組換成代替的字。
fn decode(content: &[u8]) -> String {
    let utf16 = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = content[2..].chunks_exact(2).map(|pair| of([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match content {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        _ => String::from_utf8_lossy(content).into_owned(),
    }
}

pub fn load(path: &Path) -> Config {
    Source::read(path).parse()
}

pub fn parse(text: &str) -> Config {
    match json::parse_lenient(text.trim_start_matches('\u{FEFF}')) {
        Ok(root) => read_groups(&root),
        Err(at) => Config::failed(Texts::current().format_error(at.line as i32, at.column as i32)),
    }
}

pub fn read_groups(root: &Value) -> Config {
    let texts = Texts::current();
    let Some(list) = root.get("groups").and_then(Value::as_array) else {
        return Config::failed(texts.no_groups_list());
    };
    let mut config = Config::default();
    let mut seen: HashSet<&str> = HashSet::new();
    for (i, element) in list.iter().enumerate() {
        let id_value = element.get("id");
        let id = id_value.and_then(Value::as_str);
        let Some(id) = id.filter(|id| is_id(id)) else {
            let shown = match id_value {
                None | Some(Value::Null | Value::String(_)) => id.unwrap_or("").to_string(),
                Some(other) => other.to_compact(),
            };
            config.errors.push(texts.invalid_group_id(i as i32 + 1, &shown));
            continue;
        };
        if !seen.insert(id) {
            config.errors.push(texts.duplicate_group_id(id));
            continue;
        }

        let name = trimmed_text(element, "name").unwrap_or(id).to_string();
        let mut group = Group { id: id.to_string(), name, items: Vec::new(), icon: icon_of(element) };
        let list = element.get("items").and_then(Value::as_array);
        if list.is_some_and(Vec::is_empty) {
            config.claim_hotkey(id, element);
            config.empty_groups.push(group);
            continue;
        }
        group.items = read_items(list.map_or(&[], Vec::as_slice), &group.name, &mut config.errors);
        if group.items.is_empty() {
            config.errors.push(texts.group_has_no_apps(&group.name));
            continue;
        }
        if group.items.len() > MAX_ITEMS {
            config.errors.push(texts.group_has_too_many_apps(&group.name, MAX_ITEMS as i32));
            group.items.truncate(MAX_ITEMS);
        }
        config.claim_hotkey(id, element);
        config.groups.push(group);
    }
    config
}

fn read_items(list: &[Value], group: &str, errors: &mut Vec<String>) -> Vec<Item> {
    let mut items = Vec::new();
    for (i, element) in list.iter().enumerate() {
        let name = trimmed_text(element, "name");
        let app_id = trimmed_text(element, "appId");
        let path = trimmed_text(element, "path");
        let Some(shown) = app_id.or(path) else {
            let texts = Texts::current();
            let name = name.map_or_else(|| texts.unnamed_app(i as i32 + 1), str::to_string);
            errors.push(texts.app_has_no_target(group, &name));
            continue;
        };
        items.push(Item {
            name: name.unwrap_or(shown).to_string(),
            target: match app_id {
                Some(id) => Target::AppId(id.to_string()),
                None => Target::Path(expand_variables(shown)),
            },
            admin: element.get(ADMIN_PROPERTY) == Some(&Value::Bool(true)),
            icon: icon_of(element),
        });
    }
    items
}

fn is_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

// 只能是檔名，才不會讀到資料夾外面的檔案。
pub(crate) fn icon_of(element: &Value) -> Option<String> {
    let name = trimmed_text(element, ICON_PROPERTY)?;
    let split = name.len().checked_sub(4).filter(|&at| name.is_char_boundary(at))?;
    let (stem, extension) = name.split_at(split);
    let valid = extension.eq_ignore_ascii_case(".png")
        && (1..=64).contains(&stem.len())
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    valid.then(|| name.to_string())
}

/// 群組裡存著的快捷鍵，不管有沒有停用或和別的群組重複。
pub(crate) fn hotkey_of(element: &Value) -> Option<Hotkey> {
    Hotkey::parse(trimmed_text(element, HOTKEY_PROPERTY)?)
}

pub(crate) fn is_hotkey_off(element: &Value) -> bool {
    element.get(HOTKEY_OFF_PROPERTY) == Some(&Value::Bool(true))
}

/// 不是文字或只有空白時回 None。
pub fn trimmed_text<'a>(element: &'a Value, name: &str) -> Option<&'a str> {
    element.get(name).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    const GOOD: &str = r#"{ "id": "ok", "name": "好的", "items": [ { "name": "A", "appId": "a" } ] }"#;

    fn items(count: usize) -> String {
        (1..=count).map(|i| format!(r#"{{ "name": "App{i}", "appId": "id{i}" }}"#)).collect::<Vec<_>>().join(",")
    }

    fn ids(groups: &[Group]) -> Vec<&str> {
        groups.iter().map(|g| g.id.as_str()).collect()
    }

    #[test]
    fn reads_comments_trailing_commas_and_any_property_case() {
        let config = parse(
            r#"{
              // 註解
              "Groups": [
                { "ID": "dev", "Name": "開發", "Items": [
                  { "name": "VS Code", "APPID": "Microsoft.VisualStudioCode" },
                  { "name": "My App", "path": "%SystemRoot%\\x.lnk" },
                  { "name": "Both", "appId": "both", "path": "C:\\both.exe" },
                ] },
              ],
            }"#,
        );
        assert_eq!(config.errors, [""; 0]);
        let group = &config.groups[0];
        assert_eq!((config.groups.len(), group.id.as_str(), group.name.as_str()), (1, "dev", "開發"));
        let link = std::env::var("SystemRoot").unwrap() + "\\x.lnk";
        assert_eq!(
            group.items,
            [Item::app("VS Code", "Microsoft.VisualStudioCode"), Item::path("My App", &link), Item::app("Both", "both")]
        );
    }

    #[test]
    fn administrator_is_only_used_when_it_is_true() {
        for (value, expected) in [("true", true), ("false", false), ("\"true\"", false), ("1", false), ("null", false)] {
            let config = parse(&format!(
                r#"{{ "groups": [ {{ "id": "g", "items": [ {{ "appId": "a", "Admin": {value} }}, {{ "path": "b", "admin": {value} }} ] }} ] }}"#
            ));
            assert!(config.errors.is_empty());
            assert!(config.groups[0].items.iter().all(|i| i.admin == expected), "{value}");
        }
    }

    #[test]
    fn only_plain_png_names_are_custom_icons() {
        for (icon, expected) in
            [("a-1.png", true), ("A.PNG", true), ("..\\\\a.png", false), ("a.ico", false), (".png", false), ("圖.png", false), ("圖圖", false)]
        {
            let config = parse(&format!(r#"{{"groups":[{{"id":"g","icon":"{icon}","items":[{{"appId":"a","icon":"{icon}"}}]}}]}}"#));
            let group = &config.groups[0];
            assert_eq!((group.icon.is_some(), group.items[0].icon.is_some()), (expected, expected), "{icon}");
        }
    }

    fn hotkeys(config: &Config) -> Vec<(&str, String)> {
        config.hotkeys.iter().map(|(id, hotkey)| (id.as_str(), hotkey.to_string())).collect()
    }

    #[test]
    fn hotkey_is_read_and_a_bad_one_is_the_same_as_none() {
        let with = |hotkey: &str| parse(&format!(r#"{{ "groups": [ {{ "id": "g", {hotkey} "items": [ {{ "appId": "a" }} ] }} ] }}"#));
        for written in [r#""hotkey": "Ctrl+Alt+1","#, r#""Hotkey": " alt + ctrl + 1 ","#] {
            let config = with(written);
            assert_eq!((hotkeys(&config), config.errors.len()), (vec![("g", "Ctrl+Alt+1".to_string())], 0), "{written}");
            assert_eq!(config.hotkey("g"), Hotkey::parse("Ctrl+Alt+1"));
            assert_eq!(config.hotkey("other"), None);
        }
        let plain = with("");
        assert!(plain.hotkeys.is_empty());
        for bad in [r#""Ctrl+C""#, r#""Win+1""#, r#""""#, "5", "true", "null", r#"["Ctrl+Alt+1"]"#, r#"{"key":"Ctrl+Alt+1"}"#] {
            let config = with(&format!(r#""hotkey": {bad},"#));
            assert_eq!(config, plain, "{bad}");
            assert_eq!(config.errors, [""; 0], "{bad}");
        }
    }

    #[test]
    fn same_hotkey_belongs_to_the_first_group_that_is_kept() {
        let app = r#""items": [ { "appId": "a" } ]"#;
        let config = parse(&format!(
            r#"{{ "groups": [
              {{ "id": "none", "name": "空的", "hotkey": "Ctrl+Alt+1" }},
              {{ "id": "ok", "hotkey": "Ctrl+Alt+1", {app} }},
              {{ "id": "ok", "hotkey": "Ctrl+Alt+2", {app} }},
              {{ "id": "empty", "hotkey": "Ctrl+Alt+2", "items": [] }},
              {{ "id": "late", "hotkey": "alt+ctrl+1", {app} }},
              {{ "id": "later", "hotkey": " Ctrl + Alt + 2 ", {app} }},
              {{ "id": "own", "hotkey": "Alt+F5", {app} }}
            ] }}"#
        ));
        assert_eq!((ids(&config.groups), ids(&config.empty_groups)), (vec!["ok", "late", "later", "own"], vec!["empty"]));
        assert_eq!(
            hotkeys(&config),
            [("ok", "Ctrl+Alt+1".to_string()), ("empty", "Ctrl+Alt+2".to_string()), ("own", "Alt+F5".to_string())]
        );
        assert_eq!((config.hotkey("none"), config.hotkey("late"), config.hotkey("later")), (None, None, None));
        assert_eq!(config.errors, ["群組「空的」裡沒有可以用的 App。", "群組 id「ok」重複了，只會使用第一個。"]);
    }

    #[test]
    fn hotkey_is_only_off_when_it_is_true() {
        let with = |off: &str| parse(&format!(r#"{{ "groups": [ {{ "id": "g", "hotkey": "Ctrl+Alt+1", {off} "items": [ {{ "appId": "a" }} ] }} ] }}"#));
        let plain = with("");
        assert_eq!(hotkeys(&plain), [("g", "Ctrl+Alt+1".to_string())]);
        for on in ["false", "null", "1", "0", r#""true""#, r#""""#, "[true]", r#"{"a":true}"#] {
            assert_eq!(with(&format!(r#""hotkeyOff": {on},"#)), plain, "{on}");
        }
        for name in ["hotkeyOff", "HotkeyOff"] {
            let off = with(&format!(r#""{name}": true,"#));
            assert_eq!((hotkeys(&off), off.hotkey("g"), off.errors.len()), (vec![], None, 0), "{name}");
            // 只差快捷鍵，群組本身照常可以展開。
            assert_eq!(off.groups, plain.groups, "{name}");
        }
    }

    #[test]
    fn hotkey_that_is_off_is_free_for_a_later_group() {
        let config = parse(
            r#"{ "groups": [
              { "id": "off", "hotkey": "Ctrl+Alt+1", "hotkeyOff": true, "items": [ { "appId": "a" } ] },
              { "id": "empty", "hotkey": "Ctrl+Alt+2", "hotkeyOff": true, "items": [] },
              { "id": "first", "hotkey": "Ctrl+Alt+1", "items": [ { "appId": "a" } ] },
              { "id": "second", "hotkey": "Ctrl+Alt+2", "items": [] },
              { "id": "third", "hotkey": "Ctrl+Alt+1", "items": [] }
            ] }"#,
        );
        assert_eq!(hotkeys(&config), [("first", "Ctrl+Alt+1".to_string()), ("second", "Ctrl+Alt+2".to_string())]);
        assert_eq!(config.errors, [""; 0]);
    }

    #[test]
    fn syntax_error_reports_line_and_character() {
        for (text, line, column) in [
            ("{\n  \"groups\": [\n    { \"id\": \"dev\" \"name\": \"x\" }\n] }", 3, 19),
            ("{\r\n{ \"groups\": [] }", 2, 1),
            ("{ \"name\": \"開發\" x }", 1, 16),
            ("", 1, 1),
        ] {
            let config = parse(text);
            assert!(config.groups.is_empty());
            assert_eq!(config.errors, [format!("groups.json 第 {line} 行第 {column} 個字附近的格式有誤。")]);
        }
    }

    #[test]
    fn missing_groups_list_is_reported() {
        for text in ["{}", "[]", "null", r#"{ "groups": 5 }"#] {
            assert_eq!(parse(text).errors, ["groups.json 裡沒有 groups 清單。"]);
        }
    }

    #[test]
    fn bad_id_is_reported_and_other_groups_survive() {
        for (id, shown) in [
            ("\"Dev\"", "Dev"),
            ("\"a b\"", "a b"),
            ("\"dev\\n\"", "dev\n"),
            ("\"\"", ""),
            ("5", "5"),
            ("null", ""),
            ("\"\\ud800\"", ""),
            ("\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        ] {
            let config = parse(&format!(r#"{{ "groups": [ {GOOD}, {{ "id": {id}, "items": [ {{ "appId": "x" }} ] }} ] }}"#));
            assert_eq!(ids(&config.groups), ["ok"]);
            assert_eq!(
                config.errors,
                [format!("第 2 個群組的 id「{shown}」不能用，只能是小寫英數字和連字號，最多 32 個字。")]
            );
        }
        let id = "a".repeat(32);
        assert!(parse(&format!(r#"{{ "groups": [ {{ "id": "{id}", "items": [ {{ "appId": "x" }} ] }} ] }}"#)).errors.is_empty());
    }

    #[test]
    fn duplicate_id_keeps_the_first_group() {
        let config = parse(&format!(
            r#"{{ "groups": [ {GOOD}, {{ "id": "ok", "name": "第二個", "items": [ {{ "appId": "b" }} ] }} ] }}"#
        ));
        assert_eq!(config.groups[0].name, "好的");
        assert_eq!(config.errors, ["群組 id「ok」重複了，只會使用第一個。"]);
    }

    #[test]
    fn item_without_target_is_skipped_and_named() {
        let config = parse(
            r#"{ "groups": [ { "id": "dev", "name": "開發", "items": [
              { "name": "A", "appId": "a" }, { "name": "壞的" }, { "appId": " " }, 7 ] }, { "id": "b", "items": [ { "appId": "x" } ] } ] }"#,
        );
        assert_eq!(config.groups[0].items, [Item::app("A", "a")]);
        assert_eq!(config.groups[1].name, "b");
        assert_eq!(
            config.errors,
            [
                "群組「開發」的「壞的」沒有填 appId 或 path。",
                "群組「開發」的「第 3 個項目」沒有填 appId 或 path。",
                "群組「開發」的「第 4 個項目」沒有填 appId 或 path。",
            ]
        );
    }

    #[test]
    fn group_without_usable_items_is_left_out() {
        for (items, error) in [
            ("", None),
            (r#", "items": [ { "name": "x" } ]"#, Some("群組「空的」的「x」沒有填 appId 或 path。")),
            (r#", "items": "x" "#, None),
        ] {
            let config = parse(&format!(r#"{{ "groups": [ {{ "id": "empty", "name": "空的"{items} }}, {GOOD} ] }}"#));
            assert_eq!(ids(&config.groups), ["ok"]);
            assert!(config.empty_groups.is_empty());
            let expected: Vec<&str> = error.into_iter().chain(["群組「空的」裡沒有可以用的 App。"]).collect();
            assert_eq!(config.errors, expected);
        }
    }

    #[test]
    fn group_with_an_empty_list_is_not_an_error_but_cannot_be_opened() {
        let config = parse(&format!(r#"{{ "groups": [ {{ "id": "empty", "name": "空的", "items": [] }}, {GOOD} ] }}"#));
        assert!(config.errors.is_empty());
        assert_eq!((ids(&config.groups), ids(&config.empty_groups)), (vec!["ok"], vec!["empty"]));
    }

    #[test]
    fn twelve_items_fit_and_the_thirteenth_is_dropped() {
        let with = |count| parse(&format!(r#"{{ "groups": [ {{ "id": "g", "name": "滿", "items": [ {} ] }} ] }}"#, items(count)));
        assert!(with(12).errors.is_empty());
        let over = with(13);
        assert_eq!(over.errors, ["群組「滿」最多放 12 個 App，後面的不會顯示。"]);
        assert_eq!((over.groups[0].items.len(), over.groups[0].items[11].name.as_str()), (12, "App12"));
    }

    #[test]
    fn load_accepts_byte_order_marks_and_reports_missing_file() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        let text = format!(r#"{{ "groups": [ {GOOD} ] }}"#);
        let utf16: Vec<u8> = [0xFEFF].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        for content in [text.clone().into_bytes(), format!("\u{FEFF}{text}").into_bytes(), utf16] {
            std::fs::write(&path, content).unwrap();
            let config = load(&path);
            assert_eq!((config.errors.len(), config.groups[0].name.as_str()), (0, "好的"));
        }
        let missing = load(&temp.file("no.json"));
        assert!(missing.groups.is_empty());
        assert!(missing.errors[0].starts_with("讀不到 groups.json："));
        assert!(!missing.errors[0].contains("os error"));
    }
}
