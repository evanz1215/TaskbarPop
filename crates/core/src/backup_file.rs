//! 匯出檔：一個 JSON 檔，裡面有 groups.json 的內容、外觀等設定與用到的自訂圖示。只做轉換與檢查，不讀寫檔案。

use std::collections::{HashMap, HashSet};

use crate::config::{ADMIN_PROPERTY, icon_of, trimmed_text};
use crate::document;
use crate::json::{self, Value, WrappedError, folded, same_text};
use crate::settings::{Change, Settings};
use crate::win;

/// 匯出檔最大的位元組數，超過的不匯入。讀檔前可以先用檔案大小判斷。
pub const MAX_BYTES: usize = 64 * 1024 * 1024;

const FORMAT: &str = "taskbarpop-backup";
const VERSION: u32 = 1;
const PROFILE_VARIABLE: &str = "%USERPROFILE%";

/// 檢查過的匯出檔。
#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    /// groups.json 的整份內容，可以直接交給 GroupDocument::replace_all。
    pub groups: Value,
    /// 認得的設定；檔案沒寫或值不認得的欄位不在裡面，要保留這台電腦原本的。
    pub settings: Vec<Change>,
    /// groups 用到的自訂圖示：custom-icons 裡的檔名與內容。內容壞了的不在裡面；還沒檢查是不是圖片。
    pub icons: Vec<(String, Vec<u8>)>,
    /// 永遠以系統管理員身分啟動的項目有幾個。
    pub admin_items: usize,
    /// 照檔案的順序，還沒放 App 的群組也在內。
    pub summary: Vec<GroupSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSummary {
    pub id: String,
    pub name: String,
    pub items: usize,
}

/// 不能匯入的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupError {
    TooLarge,
    NotJson,
    /// 是 JSON，但不是這個程式匯出的檔案。
    WrongFormat,
    /// 比較新的版本匯出的。
    NewerVersion,
    /// 群組的內容有錯，文字和 groups.json 有錯時相同。
    Groups(Vec<String>),
}

/// 匯出檔預設的檔名，日期是今天。
pub fn file_name() -> String {
    format!("TaskbarPop-{}.json", &win::local_stamp()[..8])
}

/// 所有項目都不再永遠以系統管理員身分啟動。
pub fn remove_admin(groups: &mut Value) {
    items_mut(groups).for_each(|item| item.remove(ADMIN_PROPERTY));
}

/// groups 用到的自訂圖示的檔名，不重複。
pub fn icon_names(groups: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut known = HashSet::new();
    for group in elements(groups, "groups") {
        for name in std::iter::once(group).chain(elements(group, "items")).filter_map(icon_of) {
            // Windows 的檔名不分大小寫。
            if known.insert(folded(&name)) {
                names.push(name);
            }
        }
    }
    names
}

/// 組成匯出檔。groups 是 GroupDocument::to_export 的內容；icons 是檔名與內容，沒用到的不會寫進去。
/// profile 是使用者資料夾，項目的路徑在它裡面時換成 %USERPROFILE%。
pub fn build(mut groups: Value, settings: &Settings, icons: &[(String, Vec<u8>)], profile: &str) -> Vec<u8> {
    let used = icon_names(&groups).into_iter().filter_map(|name| {
        let (_, content) = icons.iter().find(|(known, _)| same_text(known, &name))?;
        Some((name, Value::text(encode(content))))
    });
    let icons = used.map(|(name, content)| (Some(name), content)).collect();
    let settings = settings.exported().into_iter().map(Change::field);
    let settings = settings.map(|(field, value)| (Some(field.to_string()), Value::text(value))).collect();

    for item in items_mut(&mut groups) {
        if let Some(path) = trimmed_text(item, "path").and_then(|path| portable(path, profile)) {
            item.set("path", Value::text(path));
        }
    }
    let member = |name: &str, value| (Some(name.to_string()), value);
    let root = Value::Object(vec![
        member("format", Value::text(FORMAT)),
        member("version", Value::Number(VERSION.to_string())),
        member("groups", groups),
        member("settings", Value::Object(settings)),
        member("icons", Value::Object(icons)),
    ]);
    (root.to_pretty() + "\n").into_bytes()
}

/// 整份檢查完才回傳，有問題就不能匯入；只有壞掉的圖示是略過那一個。
pub fn parse(content: &[u8]) -> Result<Backup, BackupError> {
    if content.len() > MAX_BYTES {
        return Err(BackupError::TooLarge);
    }
    let text = std::str::from_utf8(content).map_err(|_| BackupError::NotJson)?;
    let mut root = json::parse_wrapped(text.trim_start_matches('\u{FEFF}')).map_err(|error| match error {
        WrappedError::Syntax(_) => BackupError::NotJson,
        // 正常的匯出檔遠低於這個數字。
        WrappedError::TooManyValues => BackupError::WrongFormat,
    })?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(BackupError::WrongFormat);
    }
    let version = match root.get("version") {
        Some(Value::Number(raw)) => raw.parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    if version > f64::from(VERSION) {
        return Err(BackupError::NewerVersion);
    }
    if version != f64::from(VERSION) {
        return Err(BackupError::WrongFormat);
    }

    let groups = root.get_mut("groups").map_or(Value::Null, |groups| std::mem::replace(groups, Value::Null));
    // 和載入 groups.json 時是同一個檢查。
    let errors = document::check(&groups);
    if !errors.is_empty() {
        return Err(BackupError::Groups(errors));
    }

    // 檔名重複時用最後一個，和 Value::get 相同。
    let contents: HashMap<String, &Value> = match root.get("icons") {
        Some(Value::Object(members)) => {
            members.iter().filter_map(|(name, content)| Some((folded(name.as_deref()?), content))).collect()
        }
        _ => HashMap::new(),
    };
    let mut icons = Vec::new();
    for name in icon_names(&groups) {
        // 匯出時檔案就不見了的圖示不在裡面，和內容壞了的一樣略過：匯入後改用 App 的圖示。
        if let Some(content) = contents.get(&folded(&name)).and_then(|content| content.as_str()).and_then(decode) {
            icons.push((name, content));
        }
    }
    let settings = match root.get("settings") {
        Some(Value::Object(members)) => {
            members.iter().filter_map(|(field, value)| Change::imported(field.as_deref()?, value.as_str()?)).collect()
        }
        _ => Vec::new(),
    };
    let is_admin = |item: &&Value| item.get(ADMIN_PROPERTY) == Some(&Value::Bool(true));
    let admin_items = elements(&groups, "groups").iter().flat_map(|group| elements(group, "items")).filter(is_admin).count();
    let summary = elements(&groups, "groups").iter().map(|group| {
        let id = group.get("id").and_then(Value::as_str).unwrap_or("");
        let name = trimmed_text(group, "name").unwrap_or(id);
        GroupSummary { id: id.into(), name: name.into(), items: elements(group, "items").len() }
    });
    let summary = summary.collect();
    Ok(Backup { groups, settings, icons, admin_items, summary })
}

fn elements<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value.get(name).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn items_mut(groups: &mut Value) -> impl Iterator<Item = &mut Value> {
    let groups = groups.get_mut("groups").and_then(Value::as_array_mut).into_iter().flatten();
    groups.filter_map(|group| group.get_mut("items").and_then(Value::as_array_mut)).flatten()
}

/// 在使用者資料夾裡時回傳換成 %USERPROFILE% 的路徑，不在時回 None。不分大小寫，斜線的方向也不管。
fn portable(path: &str, profile: &str) -> Option<String> {
    let clean = |text: &str| text.replace('/', "\\");
    let profile = clean(profile);
    let profile = profile.trim_end_matches('\\');
    if profile.is_empty() {
        return None;
    }
    // 只在資料夾名稱結束的地方比對，C:\Users\Ab 才不會被當成在 C:\Users\A 裡。
    let ends = path.match_indices(['\\', '/']).map(|(at, _)| at).chain([path.len()]);
    let end = ends.into_iter().find(|&at| same_text(&clean(&path[..at]), profile))?;
    Some(format!("{PROFILE_VARIABLE}{}", &path[end..]))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 標準的 base64，結尾補 =。
fn encode(content: &[u8]) -> String {
    let mut out = String::with_capacity(content.len().div_ceil(3) * 4);
    for chunk in content.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            let digit = ALPHABET[(bits >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= chunk.len() { digit as char } else { '=' });
        }
    }
    out
}

/// 不是 encode 寫得出來的內容就回 None。
fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let digits = text.strip_suffix(b"==").or_else(|| text.strip_suffix(b"=")).unwrap_or(text);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in digits.chunks(4) {
        let mut bits = 0;
        for i in 0..4 {
            let digit = match chunk.get(i) {
                Some(b) => match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return None,
                },
                None => 0,
            };
            bits = bits << 6 | u32::from(digit);
        }
        let bytes = [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8];
        // 剩下的位元要是 0，不然內容缺了一段。
        let (kept, rest) = bytes.split_at(chunk.len() - 1);
        if rest.iter().any(|&b| b != 0) {
            return None;
        }
        out.extend_from_slice(kept);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::GroupDocument;
    use crate::language::{Language, LanguageChoice};
    use crate::settings::{self, AutoUpdate, CollapseOnLeave, Feel, LayoutKind, Show, Style, Theme, WhenRunning};
    use crate::testing::TempFolder;

    const GROUPS: &str = r#"{"$schema":"x","groups":[
        {"id":"dev","name":"開發","hotkey":"ctrl+alt+1","hotkeyOff":true,"icon":"group.png","extra":1.0,"items":[
            {"name":"A","path":"D:\\a.exe","admin":true,"note":"😀"},
            {"appId":"b","icon":"b-1.png"},
            {"appId":"c","icon":"B-1.PNG"}]},
        {"id":"empty","hotkey":"Alt+F5","items":[]}],"more":{"n":2.50}}"#;

    fn json(text: &str) -> Value {
        json::parse(text).unwrap()
    }

    fn file(groups: &str, rest: &str) -> String {
        format!(r#"{{"format":"taskbarpop-backup","version":1,"groups":{groups}{rest}}}"#)
    }

    #[test]
    fn everything_comes_back_the_same() {
        let wanted = Settings {
            layout: LayoutKind::Grid,
            style: Style::Bare,
            feel: Feel::Bouncy,
            theme: Theme::Dark,
            language: LanguageChoice::Set(Language::PtBr),
            when_running: WhenRunning::Launch,
            auto_update: AutoUpdate::Off,
            collapse_on_leave: CollapseOnLeave::On,
            show_names: Show::Off,
            show_dots: Show::Off,
            show_hint: Show::Off,
        };
        let icons = [("group.png", vec![0, 255, 16]), ("unused.png", vec![9]), ("b-1.png", vec![1, 2, 3, 4])];
        let icons = icons.map(|(name, content)| (name.to_string(), content));
        let built = build(json(GROUPS), &wanted, &icons, r"C:\Users\A");
        let text = std::str::from_utf8(&built).unwrap();
        assert!(!text.contains("autoUpdate") && !text.contains("unused.png"), "{text}");

        let backup = parse(&built).unwrap();
        assert_eq!(backup.groups, json(GROUPS));
        assert_eq!(backup.icons, [icons[0].clone(), icons[2].clone()]);
        assert_eq!(backup.admin_items, 1);
        let summary = |id: &str, name: &str, items| GroupSummary { id: id.into(), name: name.into(), items };
        assert_eq!(backup.summary, [summary("dev", "開發", 3), summary("empty", "empty", 0)]);

        // 套用到另一台電腦：除了 autoUpdate 以外都和匯出的相同。
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        settings::save_all(&path, &backup.settings).unwrap();
        assert_eq!(settings::load(&path), Settings { auto_update: AutoUpdate::On, ..wanted });

        let mut document = GroupDocument::load(&temp.file("groups.json"));
        document.replace_all(backup.groups).unwrap();
        document.save();
        assert_eq!(GroupDocument::load(&temp.file("groups.json")).to_export(), Some(json(GROUPS)));
    }

    #[test]
    fn default_settings_are_written_too() {
        let backup = parse(&build(json(r#"{"groups":[]}"#), &Settings::default(), &[], "")).unwrap();
        assert_eq!(backup.settings, Settings::default().exported());
        assert_eq!(backup.settings.len(), 10);
        assert!(backup.settings.contains(&Change::Language(LanguageChoice::System)));
    }

    #[test]
    fn unknown_or_missing_settings_are_left_out() {
        for (rest, expected) in [
            (r#","settings":{"theme":"dark","layout":"neon"}"#, vec![Change::Theme(Theme::Dark)]),
            (r#","settings":{"autoUpdate":"off","style":5,"language":"xx","showDots":"off"}"#, vec![Change::ShowDots(Show::Off)]),
            (r#","settings":{"\ud800":"dark"}"#, vec![]),
            (r#","settings":[]"#, vec![]),
            ("", vec![]),
        ] {
            assert_eq!(parse(file(r#"{"groups":[]}"#, rest).as_bytes()).unwrap().settings, expected, "{rest}");
        }

        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, r#"{"layout":"grid","theme":"light","autoUpdate":"off"}"#).unwrap();
        let backup = parse(file(r#"{"groups":[]}"#, r#","settings":{"theme":"dark","layout":"neon"}"#).as_bytes()).unwrap();
        settings::save_all(&path, &backup.settings).unwrap();
        let expected = "{ \"layout\": \"grid\", \"theme\": \"dark\", \"autoUpdate\": \"off\" }\n";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    }

    #[test]
    fn paths_in_the_user_folder_use_the_variable() {
        for (path, expected) in [
            (r"C:\Users\A\x.exe", r"%USERPROFILE%\x.exe"),
            (r"c:\USERS\a\Sub\x.exe", r"%USERPROFILE%\Sub\x.exe"),
            ("C:/Users/A/x.exe", "%USERPROFILE%/x.exe"),
            (r"C:\Users\A", "%USERPROFILE%"),
            (r"C:\Users\Ab\x.exe", r"C:\Users\Ab\x.exe"),
            (r"D:\x.exe", r"D:\x.exe"),
            (r"D:\C:\Users\A\x.exe", r"D:\C:\Users\A\x.exe"),
            (r"%SystemRoot%\x.exe", r"%SystemRoot%\x.exe"),
            ("https://example.com/", "https://example.com/"),
        ] {
            for profile in [r"C:\Users\A", r"C:\Users\A\"] {
                let item = Value::Object(vec![(Some("path".into()), Value::text(path))]);
                let mut groups = json(r#"{"groups":[{"id":"g","items":[]}]}"#);
                let list = groups.get_mut("groups").unwrap().as_array_mut().unwrap();
                list[0].get_mut("items").unwrap().as_array_mut().unwrap().push(item);
                let built = parse(&build(groups, &Settings::default(), &[], profile)).unwrap().groups;
                let exported = &elements(&elements(&built, "groups")[0], "items")[0];
                assert_eq!(exported.get("path"), Some(&Value::text(expected)), "{path}");
            }
        }
    }

    #[test]
    fn files_that_cannot_be_imported_say_why() {
        let good = r#"{"groups":[]}"#;
        for (content, expected) in [
            ("".to_string(), BackupError::NotJson),
            ("oops".into(), BackupError::NotJson),
            (good.into(), BackupError::WrongFormat),
            ("[]".into(), BackupError::WrongFormat),
            (file(good, "").replace("taskbarpop-backup", "other"), BackupError::WrongFormat),
            (file(good, "").replace(r#""version":1,"#, ""), BackupError::WrongFormat),
            (file(good, "").replace(":1,", ":0,"), BackupError::WrongFormat),
            (file(good, "").replace(":1,", ":\"1\","), BackupError::WrongFormat),
            (file(good, "").replace(":1,", ":2,"), BackupError::NewerVersion),
            (file("5", "").replace(":1,", ":99999999999999999999,"), BackupError::NewerVersion),
        ] {
            assert_eq!(parse(content.as_bytes()), Err(expected), "{content}");
        }
        assert_eq!(parse(&[0xFF]), Err(BackupError::NotJson));
        assert_eq!(parse(&vec![0xFF; MAX_BYTES]), Err(BackupError::NotJson));
        assert_eq!(parse(&vec![0xFF; MAX_BYTES + 1]), Err(BackupError::TooLarge));
        assert!(parse(format!("\u{FEFF}{}", file(good, "")).as_bytes()).is_ok());
    }

    #[test]
    fn groups_are_checked_the_same_way_as_the_file() {
        let temp = TempFolder::new();
        let path = temp.file("groups.json");
        for (groups, error) in [
            (r#"{"groups":[{"id":"a","items":[]},{"id":"a","items":[]}]}"#, "群組 id「a」重複了，只會使用第一個。"),
            (r#"{}"#, "groups.json 裡沒有 groups 清單。"),
            (r#"{"groups":[],"x":1,"X":2}"#, ""),
            (r#"{"groups":[],"x":"\ud800"}"#, ""),
        ] {
            std::fs::write(&path, groups).unwrap();
            let errors = GroupDocument::load(&path).errors;
            assert_eq!(errors.len(), 1, "{groups}");
            assert!(error.is_empty() || errors[0] == error, "{groups}");
            assert_eq!(parse(file(groups, "").as_bytes()), Err(BackupError::Groups(errors)), "{groups}");
        }
        let missing = r#"{"format":"taskbarpop-backup","version":1}"#;
        let expected = BackupError::Groups(vec!["groups.json 裡沒有 groups 清單。".into()]);
        assert_eq!(parse(missing.as_bytes()), Err(expected));
    }

    #[test]
    fn groups_as_deep_as_the_file_allows_can_be_exported() {
        let deep = format!(r#"{{"groups":[],"x":{}{}}}"#, "[".repeat(63), "]".repeat(63));
        let built = build(json(&deep), &Settings::default(), &[], "");
        assert_eq!(parse(&built).unwrap().groups, json(&deep));
    }

    #[test]
    fn only_icons_in_use_are_read_and_broken_ones_are_left_out() {
        let groups = r#"{"groups":[{"id":"g","icon":"a.png","items":[{"appId":"x","icon":"..\\b.png"},{"appId":"y","icon":"d.png"}]}]}"#;
        let icons = |text: &str| parse(file(groups, &format!(r#","icons":{text}"#)).as_bytes()).map(|backup| backup.icons);
        assert_eq!(icons(r#"{"A.png":"AQI=","..\\b.png":"AQI=","c.png":"?"}"#), Ok(vec![("a.png".to_string(), vec![1, 2])]));
        assert_eq!(icons("{}"), Ok(vec![]));
        for broken in [r#""AQI""#, r#""?""#, "5"] {
            let others = icons(&format!(r#"{{"a.png":{broken},"d.png":"AQI="}}"#));
            assert_eq!(others, Ok(vec![("d.png".to_string(), vec![1, 2])]), "{broken}");
        }
    }

    /// 在別的執行緒檢查，太慢時測試才不會一直等下去。
    fn parse_in_time(content: String) -> Result<Backup, BackupError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(parse(content.as_bytes())));
        receiver.recv_timeout(std::time::Duration::from_secs(5)).expect("5 秒內要檢查完")
    }

    fn many(count: usize, each: impl Fn(usize) -> String) -> String {
        (0..count).map(each).collect::<Vec<_>>().join(",")
    }

    #[test]
    fn object_with_very_many_properties_is_checked_in_time() {
        let members = many(200_000, |i| format!(r#""p{i}":0"#));
        let backup = parse_in_time(file(&format!(r#"{{"groups":[],{members}}}"#), "")).unwrap();
        let Value::Object(members) = &backup.groups else { panic!() };
        assert_eq!((members.len(), members[200_000].0.as_deref()), (200_001, Some("p199999")));
    }

    #[test]
    fn very_many_duplicate_properties_are_listed_in_time() {
        let members = many(50_000, |i| format!(r#""p{i}":0,"P{i}":0"#));
        let Err(BackupError::Groups(errors)) = parse_in_time(file(&format!(r#"{{"groups":[],{members}}}"#), "")) else { panic!() };
        assert_eq!(errors.len(), 50_000);
        assert_eq!(errors[49_999], "groups.json 裡的「P49999」重複了，請先刪掉一個。");
    }

    #[test]
    fn very_many_groups_and_icons_are_checked_in_time() {
        let groups = many(50_000, |i| format!(r#"{{"id":"g{i}","icon":"i{i}.png","items":[]}}"#));
        let icons = many(50_000, |i| format!(r#""I{i}.png":"AQI=""#));
        let backup = parse_in_time(file(&format!(r#"{{"groups":[{groups}]}}"#), &format!(r#","icons":{{{icons}}}"#))).unwrap();
        assert_eq!((backup.summary.len(), backup.icons.len()), (50_000, 50_000));
        assert_eq!(backup.icons[49_999], ("i49999.png".to_string(), vec![1, 2]));
    }

    #[test]
    fn a_million_values_are_allowed_but_not_one_more() {
        // 最外層、format、version、groups 與它的清單、x 本身，一共 6 個。
        let with = |count: usize| parse(file(r#"{"groups":[]}"#, &format!(r#","x":[{}]"#, many(count, |_| "0".into()))).as_bytes());
        assert_eq!(with(999_994).map(|backup| backup.groups), Ok(json(r#"{"groups":[]}"#)));
        assert_eq!(with(999_995), Err(BackupError::WrongFormat));
    }

    #[test]
    fn administrator_can_be_removed_from_every_item() {
        let mut groups = json(r#"{"groups":[{"id":"a","admin":true,"items":[{"appId":"x","Admin":true,"note":1},{"appId":"y"}]},{"id":"b","items":[{"path":"z","admin":true}]}]}"#);
        remove_admin(&mut groups);
        let expected = r#"{"groups":[{"id":"a","admin":true,"items":[{"appId":"x","note":1},{"appId":"y"}]},{"id":"b","items":[{"path":"z"}]}]}"#;
        assert_eq!(groups, json(expected));
    }

    #[test]
    fn default_file_name_has_the_date() {
        let name = file_name();
        let day = name.strip_prefix("TaskbarPop-").and_then(|rest| rest.strip_suffix(".json")).unwrap();
        assert!(day.len() == 8 && day.starts_with("20") && day.bytes().all(|b| b.is_ascii_digit()), "{name}");
    }

    #[test]
    fn base64_matches_the_standard() {
        for (content, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (&[0xFB, 0xFF, 0xFE], "+//+"),
        ] {
            assert_eq!(encode(content), text);
            assert_eq!(decode(text).as_deref(), Some(content), "{text}");
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)), Some(all));
        for bad in ["Zg", "Zg=", "Zh==", "Zm9=", "Z===", "====", "Zg==Zg==", "Zm9v\n", "圖a"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
