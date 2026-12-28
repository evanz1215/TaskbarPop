//! 有哪些語言，以及跟隨系統時用哪一種。

use std::sync::OnceLock;

use crate::messages::Messages;
use crate::texts::Texts;
use crate::win;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    ZhHant,
    En,
    ZhHans,
    Ja,
    Ko,
    Es,
    PtBr,
    Fr,
    De,
}

/// 使用者選的語言；System 是照 Windows 的顯示語言。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LanguageChoice {
    #[default]
    System,
    Set(Language),
}

static ENGLISH: Messages = Messages::new(include_str!("../locales/en.json"), None, false);

macro_rules! load {
    ($file:literal, $zero_is_singular:literal) => {{
        static MESSAGES: Messages =
            Messages::new(include_str!(concat!("../locales/", $file, ".json")), Some(&ENGLISH), $zero_is_singular);
        &MESSAGES
    }};
}

impl Language {
    /// 照選單的順序。
    pub const ALL: [Language; 9] = [
        Language::ZhHant,
        Language::En,
        Language::ZhHans,
        Language::Ja,
        Language::Ko,
        Language::Es,
        Language::PtBr,
        Language::Fr,
        Language::De,
    ];

    /// settings.json 裡的值，也是 JSON 檔的檔名。
    pub fn value(self) -> &'static str {
        match self {
            Language::ZhHant => "zh-Hant",
            Language::En => "en",
            Language::ZhHans => "zh-Hans",
            Language::Ja => "ja",
            Language::Ko => "ko",
            Language::Es => "es",
            Language::PtBr => "pt-BR",
            Language::Fr => "fr",
            Language::De => "de",
        }
    }

    pub fn messages(self) -> &'static Messages {
        match self {
            Language::En => &ENGLISH,
            Language::ZhHant => load!("zh-Hant", false),
            Language::ZhHans => load!("zh-Hans", false),
            Language::Ja => load!("ja", false),
            Language::Ko => load!("ko", false),
            Language::Es => load!("es", false),
            Language::PtBr => load!("pt-BR", false),
            Language::Fr => load!("fr", true),
            Language::De => load!("de", false),
        }
    }

    /// 中日韓文字要用的字型；和 Windows 的顯示語言相同或是其他語言時回 None，用原本的系統字型。
    // 不同語言的漢字寫法不同，沒有指定時會用 Windows 語言的字型來畫。
    pub fn font(self) -> Option<&'static str> {
        self.font_on(system())
    }

    fn font_on(self, windows: Language) -> Option<&'static str> {
        if self == windows {
            return None;
        }
        match self {
            Language::ZhHant => Some("Microsoft JhengHei UI"),
            Language::ZhHans => Some("Microsoft YaHei UI"),
            Language::Ja => Some("Yu Gothic UI"),
            Language::Ko => Some("Malgun Gothic"),
            _ => None,
        }
    }
}

impl LanguageChoice {
    pub fn value(self) -> &'static str {
        match self {
            LanguageChoice::System => "system",
            LanguageChoice::Set(language) => language.value(),
        }
    }
}

pub fn texts_for(choice: LanguageChoice) -> Texts {
    Texts(match choice {
        LanguageChoice::System => system(),
        LanguageChoice::Set(language) => language,
    })
}

/// Windows 的顯示語言。改了要重新登入才生效，所以只查一次。
pub fn system() -> Language {
    static SYSTEM: OnceLock<Language> = OnceLock::new();
    *SYSTEM.get_or_init(|| for_system(&ui_language()))
}

#[cfg(not(any(test, feature = "testing")))]
fn ui_language() -> String {
    win::ui_language()
}

/// 測試用 .cargo/config.toml 指定的語言，在哪一種語言的 Windows 上結果都一樣。
#[cfg(any(test, feature = "testing"))]
fn ui_language() -> String {
    std::env::var("TASKBARPOP_TEST_LANGUAGE").unwrap_or_else(|_| win::ui_language())
}

/// 中文分繁簡，其他語言不分地區；沒有的語言用英文。
fn for_system(culture: &str) -> Language {
    let mut parts = culture.split('-');
    match parts.next().unwrap_or("").to_ascii_lowercase().as_str() {
        "zh" => {
            // 名稱裡有寫文字（Hant、Hans）時以文字為準，沒寫才看地區。
            let parts: Vec<&str> = parts.collect();
            let traditional =
                parts.contains(&"Hant") || (!parts.contains(&"Hans") && parts.iter().any(|p| matches!(*p, "TW" | "HK" | "MO")));
            if traditional { Language::ZhHant } else { Language::ZhHans }
        }
        "ja" => Language::Ja,
        "ko" => Language::Ko,
        "es" => Language::Es,
        "pt" => Language::PtBr,
        "fr" => Language::Fr,
        "de" => Language::De,
        _ => Language::En,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{Part, parse};
    use std::collections::BTreeSet;

    #[test]
    fn system_language_follows_script_then_region() {
        for (culture, expected) in [
            ("zh-TW", Language::ZhHant),
            ("zh-Hant-CN", Language::ZhHant),
            ("zh-HK", Language::ZhHant),
            ("zh-Hans-HK", Language::ZhHans),
            ("zh-CN", Language::ZhHans),
            ("zh", Language::ZhHans),
            ("zh-MY", Language::ZhHans),
            ("ja-JP", Language::Ja),
            ("pt-PT", Language::PtBr),
            ("fr-CA", Language::Fr),
            ("it-IT", Language::En),
            ("", Language::En),
        ] {
            assert_eq!(for_system(culture), expected, "{culture}");
        }
    }

    #[test]
    fn font_depends_on_the_language_and_on_windows() {
        for (windows, language, expected) in [
            (Language::ZhHant, Language::Ja, Some("Yu Gothic UI")),
            (Language::ZhHant, Language::ZhHans, Some("Microsoft YaHei UI")),
            (Language::ZhHant, Language::Ko, Some("Malgun Gothic")),
            (Language::ZhHant, Language::ZhHant, None),
            (Language::ZhHant, Language::De, None),
            (Language::ZhHans, Language::ZhHant, Some("Microsoft JhengHei UI")),
            (Language::En, Language::ZhHant, Some("Microsoft JhengHei UI")),
            (Language::En, Language::En, None),
            (Language::Ja, Language::Ja, None),
        ] {
            assert_eq!(language.font_on(windows), expected, "{windows:?} {language:?}");
        }
    }

    fn arguments(sentence: &str) -> Vec<BTreeSet<&str>> {
        let pick = |part: &Part<'static>| match *part {
            Part::Argument(name) => Some(name),
            _ => None,
        };
        let sentence: &'static str = sentence.to_string().leak();
        parse(sentence).unwrap_or_else(|| panic!("{sentence}")).iter().map(|f| f.iter().filter_map(pick).collect()).collect()
    }

    #[test]
    fn every_language_has_every_sentence_with_the_same_arguments() {
        let base = Language::ZhHant.messages().sentences();
        assert!(base.len() > 150);
        for language in Language::ALL {
            let sentences = language.messages().sentences();
            assert_eq!(
                sentences.keys().collect::<BTreeSet<_>>(),
                base.keys().collect::<BTreeSet<_>>(),
                "{}",
                language.value()
            );
            for (key, sentence) in sentences {
                let wanted = &arguments(&base[key])[0];
                for form in arguments(sentence) {
                    assert_eq!(&form, wanted, "{} {key}", language.value());
                }
            }
        }
    }

    #[test]
    fn code_asks_only_for_sentences_that_exist() {
        let source = include_str!("texts.rs");
        let keys: BTreeSet<&str> =
            source.split("self.say(\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
        let known: BTreeSet<&str> = Language::En.messages().sentences().keys().map(String::as_str).collect();
        assert_eq!(keys, known);
    }

    #[test]
    fn settings_titles_differ_so_shortcuts_never_clash() {
        let titles: BTreeSet<String> = Language::ALL.iter().map(|&l| Texts(l).settings_title()).collect();
        assert_eq!(titles.len(), 9);
        assert_eq!(Texts(Language::Fr).app_count(0), Texts(Language::Fr).app_count(1).replace('1', "0"));
        assert_eq!(Texts(Language::ZhHant).app_count(3), "3 個 App");
    }
}
