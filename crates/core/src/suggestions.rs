//! 依電腦上裝了什麼建議群組。清單與規則寫在 docs/spec.md 的「建議的群組」。

use std::io;
use std::path::Path;

use crate::config::{Group, Item, Target};
use crate::json::{same_text, write_string};
use crate::layout::MAX_ITEMS;
use crate::texts::Texts;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub group: Group,
    /// 預設要不要勾選。
    pub chosen: bool,
}

/// 只有一個 App 時收成群組沒有意義，列出來但不勾選。
const ENOUGH_TO_CHOOSE: usize = 2;

/// 一個 App 的各種名稱與識別碼。
struct Known(&'static [&'static str], Option<&'static str>);

const fn named(names: &'static [&'static str]) -> Known {
    Known(names, None)
}

const fn with_id(names: &'static [&'static str], id: &'static str) -> Known {
    Known(names, Some(id))
}

type Category = (&'static str, fn(Texts) -> String, &'static [Known]);

/// 照這個順序列出，放不下時留前面的，所以每個類別先是主要的 App，空一行之後才是多加的。
/// 名稱（後面可以多一個版本號）或識別碼有一個相同就算。
const CATEGORIES: &[Category] = &[
    ("browser", Texts::browser_group, &[
        with_id(&["Google Chrome"], "Chrome"), with_id(&["Microsoft Edge"], "MSEdge"), named(&["Firefox"]), named(&["Brave"]),
        named(&["Opera", "Opera Browser"]), named(&["Vivaldi"]),

        named(&["Opera GX", "Opera GX Browser"]), named(&["Arc"]), named(&["Zen", "Zen Browser"]), named(&["LibreWolf"]), named(&["Tor Browser"]),
        named(&["Chromium"]),
    ]),
    ("chat", Texts::chat_group, &[
        named(&["LINE"]), named(&["Discord"]), with_id(&["Telegram", "Telegram Desktop"], "Telegram.TelegramDesktop"),
        named(&["WhatsApp"]), named(&["Slack"]), named(&["Microsoft Teams"]), named(&["Zoom Workplace", "Zoom"]), named(&["Messenger"]),

        named(&["Signal"]), named(&["WeChat"]), named(&["KakaoTalk"]), named(&["Viber"]),
    ]),
    ("work", Texts::work_group, &[
        named(&["Word"]), named(&["Excel"]), named(&["PowerPoint"]), named(&["Outlook"]), named(&["Outlook (classic)"]), named(&["OneNote"]),
        named(&["Notion"]), named(&["Obsidian"]), named(&["Adobe Acrobat"]),

        named(&["Evernote"]), named(&["Todoist"]), named(&["Trello"]), named(&["Thunderbird"]),
    ]),
    ("media", Texts::media_group, &[
        named(&["Spotify"]), named(&["OBS Studio"]), named(&["VLC media player"]), named(&["iTunes"]), named(&["YouTube Music"]),

        named(&["Apple Music"]), named(&["KKBOX"]), named(&["foobar2000"]), named(&["Netflix"]), named(&["Plex"]), named(&["Audacity"]), named(&["DaVinci Resolve"]),
    ]),
    ("games", Texts::games_group, &[
        named(&["Steam"]), named(&["Epic Games Launcher"]), named(&["Battle.net"]), named(&["Ubisoft Connect"]), named(&["EA"]),

        named(&["GOG GALAXY"]), named(&["Rockstar Games Launcher"]), named(&["Minecraft Launcher"]), named(&["Roblox Player"]), named(&["Playnite"]),
    ]),
    ("dev", Texts::development_group, &[
        with_id(&["Visual Studio Code"], "Microsoft.VisualStudioCode"),
        // 名稱跟著 Windows 的語言，只能認 識別碼。
        with_id(&[], "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
        named(&["Visual Studio"]), named(&["Cursor"]), named(&["GitHub Desktop"]), named(&["Docker Desktop"]), named(&["Sourcetree"]),
        named(&["Navicat Premium"]), named(&["Navicat Premium Lite"]), named(&["Notepad++"]),

        named(&["Windsurf"]), named(&["Android Studio"]), named(&["IntelliJ IDEA", "IntelliJ IDEA Community Edition"]),
        named(&["PyCharm", "PyCharm Community Edition"]), named(&["WebStorm"]), named(&["JetBrains Rider"]), named(&["Sublime Text"]),
        named(&["Postman"]), named(&["DBeaver"]), named(&["Navicat for MySQL"]), named(&["Navicat for PostgreSQL"]),
    ]),
    ("ai-design", Texts::ai_design_group, &[
        with_id(&["Claude"], "Claude_pzs8sxrjxfjjc!Claude"), with_id(&["ChatGPT"], "OpenAI.Codex_2p2nqsd0c76g0!App"),
        with_id(&["Gemini"], "com.google.gemini.windows"), with_id(&["Muse"], "Facebook.Muse_8xx8rvfyw5nnt!App"),
        with_id(&["Figma"], "com.squirrel.Figma.Figma"), with_id(&["Pen"], "electron.app.Pen"), named(&["Canva"]),
        named(&["Adobe Photoshop"]), named(&["Blender"]),

        named(&["Perplexity"]), named(&["LM Studio"]), named(&["Ollama"]), named(&["Adobe Illustrator"]), named(&["Adobe InDesign"]), named(&["GIMP"]),
        named(&["Inkscape"]), named(&["Krita"]),
    ]),
];

/// 一個 App 都沒有的類別不列；類別名稱用 texts 的語言，App 用電腦上的名稱。
pub fn suggest(installed: &[Item], texts: Texts) -> Vec<Suggestion> {
    let categories = CATEGORIES.iter().map(|(id, name, apps)| {
        let items: Vec<Item> = apps.iter().filter_map(|known| known.best_in(installed)).take(MAX_ITEMS).collect();
        let chosen = items.len() >= ENOUGH_TO_CHOOSE;
        Suggestion { group: Group { id: id.to_string(), name: name(texts), items, icon: None }, chosen }
    });
    categories.filter(|s| !s.group.items.is_empty()).collect()
}

/// 沒有版本號的比任何版本號都大，排序時才會在最前面。
type Version = Vec<u32>;

fn unversioned() -> Version {
    vec![u32::MAX]
}

impl Known {
    /// 裝了好幾個版本時只取一個：沒有版本號的優先，再來是最新的；一樣時取前面的。
    fn best_in(&self, installed: &[Item]) -> Option<Item> {
        let mut best: Option<(Version, &Item)> = None;
        for app in installed {
            if let Some(version) = self.version_of(app)
                && best.as_ref().is_none_or(|(other, _)| version > *other)
            {
                best = Some((version, app));
            }
        }
        best.map(|(_, app)| app.clone())
    }

    /// 不是這個 App 時是 None。
    fn version_of(&self, app: &Item) -> Option<Version> {
        if let (Some(own), Target::AppId(id)) = (self.1, &app.target)
            && same_text(own, id)
        {
            return Some(unversioned());
        }
        self.0.iter().find_map(|known| version_after(known, &app.name))
    }
}

fn version_after(known: &str, name: &str) -> Option<Version> {
    let rest = name.get(known.len()..).filter(|_| same_text(&name[..known.len()], known))?;
    if rest.is_empty() {
        return Some(unversioned());
    }
    let parts: Option<Version> = rest.strip_prefix(' ')?.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| parts.len() <= 4 && rest[1..].bytes().all(|b| b.is_ascii_digit() || b == b'.'))
}

/// 新的 groups.json 的內容，--install 與歡迎畫面共用；一個 App 一行，手動改比較方便。
pub fn file_content(groups: &[Group]) -> String {
    let quote = |text: &str| {
        let mut out = String::new();
        write_string(&mut out, text);
        out
    };
    let line = |item: &Item| {
        let (key, value) = match &item.target {
            Target::AppId(id) => ("appId", id),
            Target::Path(path) => ("path", path),
        };
        format!("        {{ \"name\": {}, \"{key}\": {} }}", quote(&item.name), quote(value))
    };
    let parts: Vec<String> = groups
        .iter()
        .map(|g| {
            let items: Vec<String> = g.items.iter().map(line).collect();
            let (id, name, items) = (quote(&g.id), quote(&g.name), items.join(",\n"));
            format!("    {{\n      \"id\": {id},\n      \"name\": {name},\n      \"items\": [\n{items}\n      ]\n    }}")
        })
        .collect();
    if parts.is_empty() {
        "{\n  \"groups\": []\n}\n".into()
    } else {
        format!("{{\n  \"groups\": [\n{}\n  ]\n}}\n", parts.join(",\n"))
    }
}

/// 已經有檔案時不動它，回傳有沒有寫入。沒有畫面可以勾選，所以只有一個 App 的建議也寫入。
/// installed 需要時才呼叫，列出已安裝的 App 要一點時間。
pub fn write_if_missing(path: &Path, installed: impl FnOnce() -> io::Result<Vec<Item>>) -> io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    // 先列好再建立檔案，列不出來時才不會留下空的檔案。
    let groups: Vec<Group> = suggest(&installed()?, Texts::current()).into_iter().map(|s| s.group).collect();
    crate::safe_file::write_new(path, file_content(&groups).as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::language::Language;
    use crate::testing::TempFolder;

    fn zh() -> Texts {
        Texts(Language::ZhHant)
    }

    fn app(name: &str) -> Item {
        Item::app(name, &format!("id of {name}"))
    }

    fn terminal() -> Item {
        Item::app("終端機", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")
    }

    /// 每個建議一行：id、名稱、有沒有勾選、App。
    fn lines(installed: &[Item]) -> Vec<String> {
        let line = |s: Suggestion| {
            let names: Vec<&str> = s.group.items.iter().map(|i| i.name.as_str()).collect();
            format!("{} {} {}：{}", s.group.id, s.group.name, if s.chosen { "勾選" } else { "不勾選" }, names.join("、"))
        };
        suggest(installed, zh()).into_iter().map(line).collect()
    }

    fn names(names: &[&str]) -> Vec<String> {
        let apps: Vec<Item> = names.iter().map(|n| if *n == "終端機" { terminal() } else { app(n) }).collect();
        suggest(&apps, zh()).into_iter().flat_map(|s| s.group.items).map(|i| i.name).collect()
    }

    #[test]
    fn common_app_names_give_exactly_these_groups() {
        let mut installed: Vec<Item> = [
            "Blend for Visual Studio", "Blender 5.3", "Brave", "Canva", "Docker Desktop", "Excel", "Firefox",
            "Firefox Private Browsing", "GOG GALAXY", "Google Chrome", "Microsoft Edge", "Microsoft Store", "Microsoft Teams",
            "Navicat Premium Lite 18", "Notepad++", "OneNote", "Slack", "Spotify", "Steam", "Steam Support Center",
            "Uninstall Telegram", "Visual Studio", "Visual Studio Code", "Visual Studio Installer", "VLC media player",
            "Windows Media Player Legacy", "Windows PowerShell", "Word", "小畫家", "移除LINE", "記事本", "檔案總管",
        ]
        .map(app)
        .to_vec();
        installed.push(terminal());
        assert_eq!(
            lines(&installed),
            [
                "browser 瀏覽器 勾選：Google Chrome、Microsoft Edge、Firefox、Brave",
                "chat 通訊 勾選：Slack、Microsoft Teams",
                "work 工作 勾選：Word、Excel、OneNote",
                "media 影音 勾選：Spotify、VLC media player",
                "games 遊戲 勾選：Steam、GOG GALAXY",
                "dev 開發 勾選：Visual Studio Code、終端機、Visual Studio、Docker Desktop、Navicat Premium Lite 18、Notepad++",
                "ai-design AI 與設計 勾選：Canva、Blender 5.3",
            ]
        );
        assert_eq!(lines(&[app("LINE")]), ["chat 通訊 不勾選：LINE"]);
        assert!(lines(&[app("記事本")]).is_empty());
    }

    #[test]
    fn apps_with_a_known_id_are_found_under_any_name() {
        for (group, id) in [
            ("browser", "Chrome"),
            ("browser", "MSEdge"),
            ("chat", "Telegram.TelegramDesktop"),
            ("dev", "Microsoft.VisualStudioCode"),
            ("dev", "microsoft.windowsterminal_8WEKYB3D8BBWE!app"),
            ("ai-design", "Claude_pzs8sxrjxfjjc!Claude"),
            ("ai-design", "OpenAI.Codex_2p2nqsd0c76g0!App"),
            ("ai-design", "com.google.gemini.windows"),
            ("ai-design", "Facebook.Muse_8xx8rvfyw5nnt!App"),
            ("ai-design", "com.squirrel.Figma.Figma"),
            ("ai-design", "electron.app.Pen"),
        ] {
            let found = suggest(&[Item::app("ターミナル", id)], zh());
            assert_eq!((found.len(), found[0].group.id.as_str()), (1, group), "{id}");
            assert_eq!(found[0].group.items, [Item::app("ターミナル", id)]);
        }
    }

    /// 每個類別先是主要的 App，「|」後面是多加的；裝了全部時只留 12 個，主要的一個都不能少。
    #[test]
    fn main_apps_come_first_and_are_never_pushed_out() {
        for apps in [
            "Google Chrome、Microsoft Edge、Firefox、Brave、Opera、Vivaldi|Opera GX、Arc、Zen、LibreWolf、Tor Browser、Chromium",
            "LINE、Discord、Telegram、WhatsApp、Slack、Microsoft Teams、Zoom Workplace、Messenger|Signal、WeChat、KakaoTalk、Viber",
            "Word、Excel、PowerPoint、Outlook、Outlook (classic)、OneNote、Notion、Obsidian、Adobe Acrobat|Evernote、Todoist、Trello、Thunderbird",
            "Spotify、OBS Studio、VLC media player、iTunes、YouTube Music|Apple Music、KKBOX、foobar2000、Netflix、Plex、Audacity、DaVinci Resolve",
            "Steam、Epic Games Launcher、Battle.net、Ubisoft Connect、EA|GOG GALAXY、Rockstar Games Launcher、Minecraft Launcher、Roblox Player、Playnite",
            "Visual Studio Code、終端機、Visual Studio、Cursor、GitHub Desktop、Docker Desktop、Sourcetree、Navicat Premium、Navicat Premium Lite、Notepad++|Windsurf、Android Studio、IntelliJ IDEA、PyCharm、WebStorm、JetBrains Rider、Sublime Text、Postman、DBeaver、Navicat for MySQL、Navicat for PostgreSQL",
            "Claude、ChatGPT、Gemini、Muse、Figma、Pen、Canva、Adobe Photoshop、Blender|Perplexity、LM Studio、Ollama、Adobe Illustrator、Adobe InDesign、GIMP、Inkscape、Krita",
        ] {
            let (main, extra) = apps.split_once('|').unwrap();
            let (main, extra): (Vec<&str>, Vec<&str>) = (main.split('、').collect(), extra.split('、').collect());
            let all = [main.clone(), extra.clone()].concat();
            let reversed = |list: &[&str]| names(&list.iter().rev().copied().collect::<Vec<_>>());
            assert_eq!(reversed(&main), main);
            assert_eq!(reversed(&all), all[..all.len().min(12)]);
            assert_eq!(reversed(&extra), extra);
        }
    }

    #[test]
    fn only_the_unversioned_or_newest_app_is_taken() {
        for (expected, installed) in [
            ("Blender 5.3", ["Blender 4.2", "Blender 5.3"]),
            ("Blender 5.10", ["Blender 5.10", "Blender 5.9"]),
            ("Blender", ["Blender", "Blender 5.3"]),
            ("Visual Studio 2026", ["Visual Studio 2022", "Visual Studio 2026"]),
        ] {
            assert_eq!(names(&installed), [expected]);
            assert_eq!(names(&[installed[1], installed[0]]), [expected]);
        }
        assert_eq!(names(&["Navicat Premium Lite 17", "Navicat Premium Lite 18", "Navicat Premium 17"]), ["Navicat Premium 17", "Navicat Premium Lite 18"]);
        for name in ["Blender Manual", "Blender 5.3 Manual", "Blender5", "Blender ", "Uninstall Blender 5.3"] {
            assert!(names(&[name]).is_empty(), "{name}");
        }
    }

    #[test]
    fn groups_are_named_in_the_given_language() {
        let apps = ["Firefox", "LINE", "Notion", "Spotify", "Steam", "Cursor", "Claude"].map(app);
        let found: Vec<String> = suggest(&apps, Texts(Language::En)).into_iter().map(|s| s.group.name).collect();
        assert_eq!(found, ["Browsers", "Chat", "Work", "Media", "Games", "Development", "AI & Design"]);
    }

    #[test]
    fn the_file_has_one_app_on_each_line_and_is_never_overwritten() {
        let temp = TempFolder::new();
        let path = temp.file("home/groups.json");
        let apps = || Ok(vec![Item::app("Google Chrome", "Chrome"), Item::app("Microsoft Edge", "MSEdge")]);
        assert!(write_if_missing(&path, || Err(io::Error::other("x"))).is_err() && !path.exists());
        assert!(write_if_missing(&path, apps).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "{\n  \"groups\": [\n    {\n      \"id\": \"browser\",\n      \"name\": \"瀏覽器\",\n      \"items\": [\n        { \"name\": \"Google Chrome\", \"appId\": \"Chrome\" },\n        { \"name\": \"Microsoft Edge\", \"appId\": \"MSEdge\" }\n      ]\n    }\n  ]\n}\n"
        );
        let config = config::parse(&text);
        assert!(config.errors.is_empty());
        assert_eq!(config.groups[0].items, apps().unwrap());
        assert!(config::parse(&file_content(&[])).errors.is_empty());
        assert!(!write_if_missing(&path, || panic!("已經有檔案時不用列出 App")).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}
