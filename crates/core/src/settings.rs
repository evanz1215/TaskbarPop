//! settings.json：讀不到或不認得的欄位各自用預設值；存檔只改自己那一欄。

use std::io;
use std::path::Path;

use crate::json::{self, Value};
use crate::language::{Language, LanguageChoice};
use crate::{backups, safe_file, win};

macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $first:ident = $first_value:literal $(, $variant:ident = $value:literal)* } default $default:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $first $(, $variant)* }

        impl $name {
            pub const ALL: &[$name] = &[$name::$first $(, $name::$variant)*];

            /// settings.json 裡的值。
            pub fn value(self) -> &'static str {
                match self { $name::$first => $first_value $(, $name::$variant => $value)* }
            }
        }

        impl Default for $name {
            fn default() -> Self { $name::$default }
        }
    };
}

choice!(
    /// 展開後的項目怎麼排；所有群組共用。
    LayoutKind { Arc = "arc", Grid = "grid" } default Arc
);
choice!(Style { Circle = "circle", Fan = "fan", Bare = "bare" } default Circle);
choice!(Feel { Smooth = "smooth", Soft = "soft", Bouncy = "bouncy" } default Soft);
choice!(
    /// 使用者選的主題；System 是照 Windows 的設定。
    Theme { System = "system", Light = "light", Dark = "dark" } default System
);
choice!(
    /// 點已經開著的 App 時要做什麼：切換到它的視窗，或照樣啟動。
    WhenRunning { Switch = "switch", Launch = "launch" } default Switch
);
choice!(
    /// On 時自己檢查、下載並安裝新版；Off 時不會自己連線。
    AutoUpdate { On = "on", Off = "off" } default On
);
choice!(
    /// On 時滑鼠離開展開的群組一下子就收合。
    CollapseOnLeave { On = "on", Off = "off" } default Off
);
choice!(
    /// 展開後的一種輔助顯示要不要畫出來；名稱、小點與提示各有一欄。
    Show { On = "on", Off = "off" } default On
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub layout: LayoutKind,
    pub style: Style,
    pub feel: Feel,
    pub theme: Theme,
    pub language: LanguageChoice,
    pub when_running: WhenRunning,
    pub auto_update: AutoUpdate,
    pub collapse_on_leave: CollapseOnLeave,
    pub show_names: Show,
    pub show_dots: Show,
    pub show_hint: Show,
}

/// 要改的一欄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Layout(LayoutKind),
    Style(Style),
    Feel(Feel),
    Theme(Theme),
    Language(LanguageChoice),
    WhenRunning(WhenRunning),
    AutoUpdate(AutoUpdate),
    CollapseOnLeave(CollapseOnLeave),
    ShowNames(Show),
    ShowDots(Show),
    ShowHint(Show),
}

impl Change {
    fn field(self) -> (&'static str, &'static str) {
        match self {
            Change::Layout(value) => ("layout", value.value()),
            Change::Style(value) => ("style", value.value()),
            Change::Feel(value) => ("feel", value.value()),
            Change::Theme(value) => ("theme", value.value()),
            Change::Language(value) => ("language", value.value()),
            Change::WhenRunning(value) => ("whenRunning", value.value()),
            Change::AutoUpdate(value) => ("autoUpdate", value.value()),
            Change::CollapseOnLeave(value) => ("collapseOnLeave", value.value()),
            Change::ShowNames(value) => ("showNames", value.value()),
            Change::ShowDots(value) => ("showDots", value.value()),
            Change::ShowHint(value) => ("showHint", value.value()),
        }
    }
}

pub fn load(path: &Path) -> Settings {
    try_load(path).unwrap_or_default()
}

/// 和 load 相同，但是檔案在而暫時讀不到時回 None，才分得出是不是真的改了。
pub fn try_load(path: &Path) -> Option<Settings> {
    let content = safe_file::read_or_none(path).ok()?;
    let fields = content.and_then(|content| members(&content)).unwrap_or_default();
    let text = |name: &str| {
        let raw = &fields.iter().find(|(key, _)| key == name)?.1;
        match json::parse(raw) {
            Ok(Value::String(text)) => text,
            _ => None,
        }
    };
    fn pick<T: Copy + Default>(all: &[T], value: fn(T) -> &'static str, text: Option<String>) -> T {
        all.iter().copied().find(|&choice| Some(value(choice)) == text.as_deref()).unwrap_or_default()
    }
    let language = text("language");
    Some(Settings {
        layout: pick(LayoutKind::ALL, LayoutKind::value, text("layout")),
        style: pick(Style::ALL, Style::value, text("style")),
        feel: pick(Feel::ALL, Feel::value, text("feel")),
        theme: pick(Theme::ALL, Theme::value, text("theme")),
        language: Language::ALL
            .into_iter()
            .find(|l| Some(l.value()) == language.as_deref())
            .map_or(LanguageChoice::System, LanguageChoice::Set),
        when_running: pick(WhenRunning::ALL, WhenRunning::value, text("whenRunning")),
        auto_update: pick(AutoUpdate::ALL, AutoUpdate::value, text("autoUpdate")),
        collapse_on_leave: pick(CollapseOnLeave::ALL, CollapseOnLeave::value, text("collapseOnLeave")),
        show_names: pick(Show::ALL, Show::value, text("showNames")),
        show_dots: pick(Show::ALL, Show::value, text("showDots")),
        show_hint: pick(Show::ALL, Show::value, text("showHint")),
    })
}

/// 只改一欄，其他內容不動。檔案正被別的程式使用時會等一下再試；寫不進去時原本的檔案不變。
pub fn save(path: &Path, change: Change) -> io::Result<()> {
    let (field, value) = change.field();
    let mut backed_up: Option<Vec<u8>> = None;
    safe_file::retry_while_busy(|| {
        // 展開端與設定視窗是兩個程序，每次寫之前一定要重讀。
        let mut fields = Vec::new();
        if let Some(content) = safe_file::read_or_none(path)? {
            match members(&content) {
                Some(known) => fields = known,
                // 再試時內容沒變就不用再備份一份。
                None if backed_up.as_ref() != Some(&content) => {
                    backups::save_dated(path, &content, &win::local_stamp(), None)?;
                    backed_up = Some(content);
                }
                None => {}
            }
        }
        let raw = format!("\"{value}\"");
        match fields.iter_mut().find(|(key, _)| key == field) {
            Some(existing) => existing.1 = raw,
            None => fields.push((field.to_string(), raw)),
        }
        let mut body = String::from("{ ");
        for (i, (key, raw)) in fields.iter().enumerate() {
            if i > 0 {
                body.push_str(", ");
            }
            json::write_string(&mut body, key);
            body.push_str(": ");
            body.push_str(raw);
        }
        body.push_str(" }\n");
        safe_file::write(path, body.as_bytes())
    })
}

/// 不是 JSON 物件時回 None。
fn members(content: &[u8]) -> Option<Vec<(String, String)>> {
    json::raw_members(String::from_utf8_lossy(content).trim_start_matches('\u{FEFF}'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempFolder, busy};

    fn loaded(content: &str) -> Settings {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, content).unwrap();
        load(&path)
    }

    #[test]
    fn missing_broken_or_unknown_values_use_the_defaults() {
        let temp = TempFolder::new();
        assert_eq!(load(&temp.file("settings.json")), Settings::default());
        for content in ["", "[]", "{", r#"{"style":"Fan","feel":5,"theme":null,"language":"zh-hant","whenRunning":"x"}"#] {
            assert_eq!(loaded(content), Settings::default(), "{content}");
        }
    }

    #[test]
    fn each_field_is_judged_on_its_own() {
        assert_eq!(
            loaded(r#"{"style":"fan","feel":"?","theme":"dark","language":"pt-BR","whenRunning":"launch","autoUpdate":"off"}"#),
            Settings {
                layout: LayoutKind::Arc,
                style: Style::Fan,
                feel: Feel::Soft,
                theme: Theme::Dark,
                language: LanguageChoice::Set(Language::PtBr),
                when_running: WhenRunning::Launch,
                auto_update: AutoUpdate::Off,
                collapse_on_leave: CollapseOnLeave::Off,
                show_names: Show::On,
                show_dots: Show::On,
                show_hint: Show::On,
            }
        );
    }

    #[test]
    fn display_options_are_on_or_off_and_anything_else_is_the_default() {
        let of = |s: Settings| (s.collapse_on_leave, s.show_names, s.show_dots, s.show_hint);
        let defaults = (CollapseOnLeave::Off, Show::On, Show::On, Show::On);
        assert_eq!(of(loaded("{}")), defaults);
        for bad in ["true", "false", r#""ON""#, r#""Off""#, "5", "null"] {
            let content = format!(r#"{{"collapseOnLeave":{bad},"showNames":{bad},"showDots":{bad},"showHint":{bad},"theme":"dark"}}"#);
            assert_eq!(loaded(&content), Settings { theme: Theme::Dark, ..Default::default() }, "{content}");
        }
        let all = |value: &str| {
            loaded(&format!(r#"{{"collapseOnLeave":"{value}","showNames":"{value}","showDots":"{value}","showHint":"{value}"}}"#))
        };
        assert_eq!(of(all("on")), (CollapseOnLeave::On, Show::On, Show::On, Show::On));
        assert_eq!(of(all("off")), (CollapseOnLeave::Off, Show::Off, Show::Off, Show::Off));
        // 每一欄各自讀，不會讀到別欄的。
        assert_eq!(of(loaded(r#"{"collapseOnLeave":"on"}"#)), (CollapseOnLeave::On, Show::On, Show::On, Show::On));
        assert_eq!(of(loaded(r#"{"showNames":"off"}"#)), (CollapseOnLeave::Off, Show::Off, Show::On, Show::On));
        assert_eq!(of(loaded(r#"{"showDots":"off"}"#)), (CollapseOnLeave::Off, Show::On, Show::Off, Show::On));
        assert_eq!(of(loaded(r#"{"showHint":"off"}"#)), (CollapseOnLeave::Off, Show::On, Show::On, Show::Off));
    }

    #[test]
    fn saving_a_display_option_keeps_everything_else_as_written() {
        const BEFORE: &str = r#"{"theme":"dark","other":{ "x":  1.0 },"showDots":5}"#;
        for (change, after) in [
            (Change::CollapseOnLeave(CollapseOnLeave::On), r#""showDots": 5, "collapseOnLeave": "on""#),
            (Change::ShowNames(Show::Off), r#""showDots": 5, "showNames": "off""#),
            (Change::ShowDots(Show::Off), r#""showDots": "off""#),
            (Change::ShowHint(Show::Off), r#""showDots": 5, "showHint": "off""#),
        ] {
            let temp = TempFolder::new();
            let path = temp.file("settings.json");
            std::fs::write(&path, BEFORE).unwrap();
            save(&path, change).unwrap();
            let written = format!("{{ \"theme\": \"dark\", \"other\": {{ \"x\":  1.0 }}, {after} }}\n");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
        }
    }

    #[test]
    fn layout_is_an_arc_unless_it_says_grid() {
        for content in ["{}", r#"{"layout":"Grid"}"#, r#"{"layout":5}"#, r#"{"layout":null}"#, r#"{"layout":"arc"}"#] {
            assert_eq!(loaded(content).layout, LayoutKind::Arc, "{content}");
        }
        assert_eq!(
            loaded(r#"{"style":"bare","layout":"grid"}"#),
            Settings { layout: LayoutKind::Grid, style: Style::Bare, ..Default::default() }
        );
        // 寫錯的 layout 不影響別的欄位。
        assert_eq!(loaded(r#"{"layout":5,"theme":"dark"}"#), Settings { theme: Theme::Dark, ..Default::default() });
    }

    #[test]
    fn saving_the_layout_keeps_everything_else_as_written() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, r#"{"theme":"dark","other":{ "x":  1.0 },"style":"fan"}"#).unwrap();
        save(&path, Change::Layout(LayoutKind::Grid)).unwrap();
        let written = "{ \"theme\": \"dark\", \"other\": { \"x\":  1.0 }, \"style\": \"fan\", \"layout\": \"grid\" }\n";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
        save(&path, Change::Layout(LayoutKind::Arc)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written.replace("grid", "arc"));
    }

    #[test]
    fn saving_changes_one_field_and_keeps_the_rest_as_written() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, "\u{FEFF}{\"style\":\"fan\",\"other\":{ \"x\":  1.0 },\"feel\":\"soft\"}").unwrap();
        save(&path, Change::Style(Style::Bare)).unwrap();
        save(&path, Change::Language(LanguageChoice::Set(Language::Ja))).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ \"style\": \"bare\", \"other\": { \"x\":  1.0 }, \"feel\": \"soft\", \"language\": \"ja\" }\n"
        );
        assert!(!temp.file("backups").exists());
    }

    #[test]
    fn broken_file_is_backed_up_before_it_is_replaced() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, "oops").unwrap();
        save(&path, Change::Theme(Theme::Light)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ \"theme\": \"light\" }\n");
        let backup = std::fs::read_dir(temp.file("backups")).unwrap().next().unwrap().unwrap();
        assert_eq!(std::fs::read(backup.path()).unwrap(), b"oops");
    }

    #[test]
    fn unreadable_file_is_not_mistaken_for_the_defaults() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        assert_eq!(try_load(&path), Some(Settings::default()));
        std::fs::write(&path, r#"{"autoUpdate":"off"}"#).unwrap();
        let held = busy(&path, None);
        assert_eq!(try_load(&path), None);
        held.join().unwrap();
    }

    #[test]
    fn field_written_by_the_other_process_while_waiting_is_kept() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, r#"{"style":"fan"}"#).unwrap();
        let held = busy(&path, Some(r#"{"style":"bare"}"#));
        save(&path, Change::Theme(Theme::Dark)).unwrap();
        held.join().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ \"style\": \"bare\", \"theme\": \"dark\" }\n");
    }

    #[test]
    fn broken_file_stays_when_it_cannot_be_backed_up() {
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, "oops").unwrap();
        std::fs::write(temp.file("backups"), "占用名稱").unwrap();
        assert!(save(&path, Change::Theme(Theme::Light)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "oops");
    }

    #[test]
    fn broken_file_in_use_is_backed_up_once() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = TempFolder::new();
        let path = temp.file("settings.json");
        std::fs::write(&path, "oops").unwrap();
        // 可以讀、不能取代，所以每次再試都會走到備份那一步。
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(held);
        });
        save(&path, Change::Theme(Theme::Light)).unwrap();
        release.join().unwrap();
        assert_eq!(std::fs::read_dir(temp.file("backups")).unwrap().count(), 1);
    }
}
