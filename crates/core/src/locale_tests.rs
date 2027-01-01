//! 每種語言代入參數後的句子，要照 docs/i18n-spec.md 的用語表與各語言的寫法。

use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;

use crate::language::Language;
use crate::messages::{Part, parse};
use crate::texts::Texts;

const SPEC: &str = include_str!("../../../docs/i18n-spec.md");
const NOT_QUOTED: &str = "（不引用）";
const NBSP: char = '\u{A0}';

/// 除了繁體中文與英文；用語表只有這 7 種，句子以英文為準。
fn new_languages() -> impl Iterator<Item = Language> {
    Language::ALL.into_iter().filter(|l| !matches!(l, Language::ZhHant | Language::En))
}

/// 每個 key 與代入參數後的文字，參數寫成 <名稱>。
fn all(language: Language) -> BTreeMap<&'static str, String> {
    let messages = language.messages();
    let say = |(key, sentence): (&'static String, &'static String)| {
        let names: Vec<(&str, String)> = parse(sentence)
            .unwrap()
            .into_iter()
            .flatten()
            .filter_map(|part| if let Part::Argument(name) = part { Some((name, format!("<{name}>"))) } else { None })
            .collect();
        let arguments: Vec<(&str, &dyn Display)> = names.iter().map(|(name, value)| (*name, value as &dyn Display)).collect();
        (key.as_str(), messages.say(key, &arguments, Some(2)))
    };
    messages.sentences().iter().map(say).collect()
}

/// 引號，法文包括內側的不換行空格。
fn quotes(language: Language) -> (&'static str, &'static str) {
    match language {
        Language::ZhHant | Language::Ja => ("「", "」"),
        Language::Fr => ("«\u{A0}", "\u{A0}»"),
        Language::De => ("„", "“"),
        _ => ("“", "”"),
    }
}

fn quoted(language: Language, text: &str) -> String {
    let (open, close) = quotes(language);
    format!("{open}{text}{close}")
}

/// 用語表：英文 → 語言自己的名稱 → 詞。
fn glossary() -> HashMap<String, HashMap<String, String>> {
    let spec = SPEC.replace("\r\n", "\n");
    let table = spec.split("\n## 用語表\n").nth(1).unwrap().split("\n## ").next().unwrap();
    let rows: Vec<Vec<String>> = table
        .lines()
        .filter(|line| line.starts_with('|') && !line.starts_with("|---"))
        .map(|line| line.trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect())
        .collect();
    let names = &rows[0];
    rows[1..].iter().map(|row| (row[0].clone(), names.iter().cloned().zip(row.iter().cloned()).skip(1).collect())).collect()
}

const WORDS: [(&str, &[&str]); 16] = [
    ("TaskbarPop Settings", &["settingsTitle"]),
    ("Language", &["languageLabel"]),
    ("Use system setting", &["useSystemSetting"]),
    ("Groups／Appearance／General", &["groupsPage", "appearancePage", "generalPage"]),
    ("About", &["aboutPage"]),
    ("Undo／Cancel", &["undo", "cancel"]),
    ("Settings…／Exit", &["settingsCommand", "exitCommand"]),
    ("Layout／Arc／Grid", &["layout", "layoutArc", "layoutGrid"]),
    ("Circles／Shared plate／Icons only", &["styleCircle", "styleFan", "styleBare"]),
    ("Smooth／Soft／Bouncy", &["feelSmooth", "feelSoft", "feelBouncy"]),
    ("Light／Dark", &["themeLight", "themeDark"]),
    ("Running", &["running"]),
    ("Open new window", &["openNewWindow"]),
    ("Only files, shortcuts, and folders", &["onlyFiles"]),
    ("Run as administrator", &["runAsAdmin"]),
    (
        "Browsers／Chat／Work／Media／Games／Development／AI & Design",
        &["browserGroup", "chatGroup", "workGroup", "mediaGroup", "gamesGroup", "developmentGroup", "aiDesignGroup"],
    ),
];

/// Windows 自己的文字，以及提到它的句子。
const WINDOWS_WORDS: [(&str, &str); 8] = [
    ("Pin to taskbar", "groupShortcutsHint"),
    ("Pin to taskbar", "pinFromFolderHint"),
    ("Pin to taskbar", "notPinnedOpenFolder"),
    ("Unpin from taskbar", "cannotUnpin"),
    ("Unpin from taskbar", "notUnpinned"),
    ("Yes（Windows 的確認）", "noAnswerFromWindows"),
    ("Yes（Windows 的確認）", "putOnTaskbarHint"),
    ("Yes（Windows 的確認）", "notAnsweredYet"),
];

#[test]
fn glossary_words_are_used_exactly() {
    let glossary = glossary();
    let english = all(Language::En);
    for (word, keys) in WORDS {
        assert_eq!(keys.iter().map(|key| english[key].as_str()).collect::<Vec<_>>().join("／"), word);
    }
    for language in new_languages() {
        let (own, texts) = (Texts(language).own_name(), all(language));
        for (word, keys) in WORDS {
            assert_eq!(keys.iter().map(|key| texts[key].as_str()).collect::<Vec<_>>().join("／"), glossary[word][&own], "{own}");
        }
        for (word, key) in WINDOWS_WORDS {
            let word = &glossary[word][&own];
            if word != NOT_QUOTED {
                assert!(texts[key].contains(&quoted(language, word)), "{own} {key}：{}", texts[key]);
            }
        }
    }
}

#[test]
fn about_page_and_sections_are_named_in_every_language() {
    let about = Language::ALL.map(|language| Texts(language).about_page());
    assert_eq!(about, ["關於", "About", "关于", "バージョン情報", "정보", "Acerca de", "Sobre", "À propos", "Info"]);
    let new = |language| {
        let texts = Texts(language);
        [
            texts.startup_section(),
            texts.open_group_section(),
            texts.files_section(),
            texts.project_and_license(),
            texts.project_page(),
            texts.license(),
        ]
    };
    assert_eq!(new(Language::ZhHant), ["啟動與語言", "展開群組", "檔案與備份", "專案與授權", "GitHub 專案頁", "授權條款"]);
    assert_eq!(new(Language::En), ["Startup and language", "Opening a group", "Files and backup", "Project and license", "GitHub project page", "License"]);
}

// 共用底板在格狀時不是弧形，所以風格的名稱不能和布局的相同。
#[test]
fn shared_plate_is_not_named_after_a_layout() {
    for language in Language::ALL {
        let texts = Texts(language);
        for layout in [texts.layout_arc(), texts.layout_grid()] {
            assert_ne!(texts.style_fan(), layout, "{language:?}");
        }
    }
    let texts = Texts(Language::ZhHant);
    assert_eq!([texts.style_fan(), texts.style_fan_hint()], ["共用底板", "整組共用一塊底板"]);
    assert_eq!([texts.layout(), texts.layout_arc(), texts.layout_grid()], ["布局", "弧形", "格狀"]);
    assert_eq!([texts.layout_arc_hint(), texts.layout_grid_hint()], ["排成半圓，7 個以上分兩圈", "排成整齊的行列，每列最多 4 個"]);
}

#[test]
fn quotes_and_ellipses_follow_the_language() {
    let (english, glossary) = (all(Language::En), glossary());
    let mut problems = Vec::new();
    for language in new_languages() {
        let own = Texts(language).own_name();
        let (open, close) = quotes(language);
        for (key, text) in all(language) {
            let unquoted = WINDOWS_WORDS.iter().any(|(word, k)| *k == key && glossary[*word][&own] == NOT_QUOTED);
            let expected = if unquoted { 0 } else { english[key].matches('“').count() };
            // 成對的拿掉之後不能剩下任何引號；’ 是撇號，不算。
            let (mut rest, mut found) = (text.clone(), 0);
            while let Some(start) = rest.find(open) {
                let Some(length) = rest[start + open.len()..].find(close) else { break };
                rest.replace_range(start..start + open.len() + length + close.len(), "");
                found += 1;
            }
            if found != expected || rest.contains(['“', '”', '„', '«', '»', '「', '」', '『', '』', '‘', '"', '\'']) {
                problems.push(format!("{own} {key} 的引號：{text}"));
            }
            for argument in english[key].split('“').skip(1).filter_map(|rest| rest.split('”').next()).filter(|t| t.starts_with('<')) {
                if !text.contains(&quoted(language, argument)) {
                    problems.push(format!("{own} {key} 的 {argument} 沒有引號：{text}"));
                }
            }
            if text.contains("..") || text.matches('…').count() != english[key].matches('…').count() {
                problems.push(format!("{own} {key} 的省略號：{text}"));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn buttons_are_mentioned_by_their_own_text() {
    for language in Language::ALL {
        let texts = all(language);
        for (button, sentence) in [
            ("browseFiles", "appNotFound"),
            ("addApps", "emptyGroupHint"),
            ("newGroup", "noGroups"),
            ("settingsTitle", "noGroupsInstalled"),
            ("openFolder", "pinFromFolderHint"),
            ("next", "pinFromFolderHint"),
            ("next", "putOnTaskbarHint"),
            ("next", "putOnTaskbarDirectlyHint"),
            ("putOnTaskbar", "putOnTaskbarDirectlyHint"),
            ("openFolder", "notPinnedOpenFolder"),
            ("switchToOpenWindows", "showDotsHint"),
        ] {
            assert!(texts[sentence].contains(&quoted(language, &texts[button])), "{language:?} {sentence}：{}", texts[sentence]);
        }
        let key = match language {
            Language::Es => "Mayús",
            Language::Fr => "Maj",
            Language::De => "Umschalt",
            _ => "Shift",
        };
        for sentence in ["groupShortcutsHint", "pinFromFolderHint", "switchToOpenWindowsHint", "showHintHint", "openNewWindowKeys", "openNewWindowHint"] {
            assert!(texts[sentence].contains(key), "{language:?} {sentence}");
            assert!(key == "Shift" || !texts[sentence].contains("Shift"), "{language:?} {sentence}");
        }
    }
}

#[test]
fn punctuation_follows_the_language() {
    for (key, text) in all(Language::Fr) {
        let characters: Vec<char> = text.chars().collect();
        for (i, c) in characters.iter().enumerate() {
            assert!(!":;?!%»".contains(*c) || i > 0 && characters[i - 1] == NBSP, "{key}：{text}");
            assert!(*c != '«' || characters.get(i + 1) == Some(&NBSP), "{key}：{text}");
        }
    }
    for language in new_languages() {
        let wrong = if matches!(language, Language::ZhHans | Language::Ja) { ':' } else { '：' };
        assert!(all(language).values().all(|text| !text.contains(wrong)), "{language:?}");
    }
    assert!(all(Language::ZhHans).values().all(|text| !text.contains('您')));
}

#[test]
fn every_language_uses_its_own_characters() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(page: u32, flags: u32, text: *const u16, length: i32, out: *mut u8, size: i32, other: *const u8, used: *mut i32) -> i32;
    }
    const GB2312: u32 = 20936;
    const SHIFT_JIS: u32 = 932;
    const NO_BEST_FIT: u32 = 0x400;
    let not_in = |page: u32, text: &str| -> String {
        let is_missing = |c: &char| {
            let (mut wide, mut out, mut used) = ([0; 2], [0; 8], 0);
            let wide = c.encode_utf16(&mut wide);
            let size =
                unsafe { WideCharToMultiByte(page, NO_BEST_FIT, wide.as_ptr(), wide.len() as i32, out.as_mut_ptr(), 8, std::ptr::null(), &mut used) };
            size == 0 || used != 0
        };
        text.chars().filter(is_missing).collect()
    };
    // 確認字碼頁分得出來：繁體字不在 GB2312，簡體字不在 Shift_JIS。
    assert_eq!((not_in(GB2312, "設組组设").as_str(), not_in(SHIFT_JIS, "設組组设").as_str()), ("設組", "组设"));
    let is_han = |c: &char| matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}');
    let characters = |language| all(language).into_values().collect::<String>();
    let simplified = characters(Language::ZhHans);
    assert_eq!(not_in(GB2312, &simplified.chars().filter(is_han).collect::<String>()), "");
    assert!(!simplified.chars().any(|c| matches!(c, '\u{3040}'..='\u{30FF}')));
    assert_eq!(not_in(SHIFT_JIS, &characters(Language::Ja)), "");
    assert!(!characters(Language::Ko).chars().any(|c| is_han(&c)));
    for language in [Language::Es, Language::PtBr, Language::Fr, Language::De] {
        let is_asian = |c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}');
        assert!(!characters(language).chars().any(is_asian), "{language:?}");
    }
}

// 這些在那種語言裡本來就這樣寫，不是漏翻。
#[test]
fn only_the_listed_texts_are_the_same_as_in_english() {
    let english = all(Language::En);
    for language in new_languages() {
        let mut expected = match language {
            Language::Ja => vec!["ok"],
            Language::Es => vec!["generalPage", "chatGroup"],
            Language::PtBr => vec!["ok", "unnamedApp", "chatGroup"],
            Language::Fr => vec!["pages", "ok", "layoutArc", "style", "feel", "versionLabel"],
            Language::De => vec!["ok", "groupName", "feel", "chatGroup", "versionLabel"],
            _ => vec![],
        };
        expected.push("countOfMax");
        expected.sort();
        let same: Vec<&str> = all(language).into_iter().filter(|(key, text)| *text == english[key]).map(|(key, _)| key).collect();
        assert_eq!(same, expected, "{language:?}");
    }
}

#[test]
fn counts_use_the_singular_and_plural_of_each_language() {
    for (language, expected) in [
        (Language::En, ["0 apps", "1 app", "2 apps", "A group can have up to 12 apps. 1 app wasn’t added.", "A group can have up to 12 apps. 2 apps weren’t added."]),
        (
            Language::Es,
            [
                "0 aplicaciones",
                "1 aplicación",
                "2 aplicaciones",
                "Un grupo puede tener hasta 12 aplicaciones. No se agregó 1 aplicación.",
                "Un grupo puede tener hasta 12 aplicaciones. No se agregaron 2 aplicaciones.",
            ],
        ),
        (
            Language::PtBr,
            [
                "0 aplicativos",
                "1 aplicativo",
                "2 aplicativos",
                "Um grupo pode ter até 12 aplicativos. 1 aplicativo não foi adicionado.",
                "Um grupo pode ter até 12 aplicativos. 2 aplicativos não foram adicionados.",
            ],
        ),
        // 法文的 0 也是單數。
        (
            Language::Fr,
            [
                "0 application",
                "1 application",
                "2 applications",
                "Un groupe peut contenir jusqu’à 12 applications. 1 application n’a pas été ajoutée.",
                "Un groupe peut contenir jusqu’à 12 applications. 2 applications n’ont pas été ajoutées.",
            ],
        ),
        (
            Language::De,
            [
                "0 Apps",
                "1 App",
                "2 Apps",
                "Eine Gruppe kann bis zu 12 Apps enthalten. 1 App wurde nicht hinzugefügt.",
                "Eine Gruppe kann bis zu 12 Apps enthalten. 2 Apps wurden nicht hinzugefügt.",
            ],
        ),
    ] {
        let texts = Texts(language);
        let found = [texts.app_count(0), texts.app_count(1), texts.app_count(2), texts.not_all_added(12, 1), texts.not_all_added(12, 2)];
        assert_eq!(found, expected);
    }
}

#[test]
fn settings_titles_can_be_file_names() {
    for language in Language::ALL {
        let title = Texts(language).settings_title();
        assert_eq!(crate::file_names::sanitize(&title), title);
    }
}

#[test]
fn drag_labels_name_the_group_and_have_no_full_stop() {
    let mut seen = Vec::new();
    for language in Language::ALL {
        let texts = Texts(language);
        let into = texts.drop_into_group("開發");
        assert!(into.contains(&quoted(language, "開發")), "{language:?}：{into}");
        let with = texts.open_with("記事本");
        assert!(with.contains(&quoted(language, "記事本")), "{language:?}：{with}");
        for text in [into, texts.only_files(), with, texts.move_here(), texts.put_back()] {
            assert!(!text.ends_with(['.', '。']), "{language:?}：{text}");
            seen.push(text);
        }
    }
    assert_eq!(seen[..5], ["加入「開發」", "只能放檔案、捷徑或資料夾", "用「記事本」開啟", "移到這裡", "放回原位"]);
    assert_eq!(seen[5..10], ["Add to “開發”", "Only files, shortcuts, and folders", "Open with “記事本”", "Move here", "Put back"]);
}

#[test]
fn labels_for_another_group_name_it_and_have_no_full_stop() {
    let labels = |language| [Texts(language).move_to_group("聊天"), Texts(language).already_in_that_group("聊天")];
    for language in Language::ALL {
        let [to, there] = labels(language);
        assert_ne!(to, there, "{language:?}");
        for text in [to, there] {
            assert!(text.contains(&quoted(language, "聊天")) && !text.ends_with(['.', '。']), "{language:?}：{text}");
        }
    }
    assert_eq!(labels(Language::ZhHant), ["移到「聊天」", "「聊天」裡已經有了"]);
    assert_eq!(labels(Language::En), ["Move to “聊天”", "Already in “聊天”"]);
}
