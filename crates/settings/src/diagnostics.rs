//! 回報問題時附的診斷資訊：固定用英文，只有版本、設定與數量，不含名稱、路徑、網址與記錄檔的內容。

use taskbarpop_core::config::Group;
use taskbarpop_core::language::Language;
use taskbarpop_core::paths;
use taskbarpop_core::settings::Settings;
use taskbarpop_shell::registry;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_core::BOOL;

/// 回報問題的網頁。
pub const REPORT_PAGE: &str = "https://github.com/evanz1215/TaskbarPop/issues/new";
/// 專案的網頁。
pub const PROJECT_PAGE: &str = "https://github.com/evanz1215/TaskbarPop";
/// 授權條款的全文。
pub const LICENSE_PAGE: &str = "https://github.com/evanz1215/TaskbarPop/blob/main/LICENSE";

/// 一個螢幕：實體像素的大小與縮放的百分比。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
}

/// error.log 有幾筆，以及最後一筆的時間；內容不留。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogSummary {
    pub entries: usize,
    pub last: Option<String>,
}

/// 要向 Windows 或磁碟問的部分；測試時換成固定的。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct System {
    pub windows: String,
    pub screens: Vec<Screen>,
    pub error_log: LogSummary,
}

/// 群組怎麼放到工作列。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pinning {
    /// 直接改工作列，不會跳出確認。
    Direct,
    /// 請 Windows 釘選，使用者要按「是」。
    Request,
    /// 只能請使用者自己從捷徑釘選。
    Manual,
}

pub struct Facts<'a> {
    pub version: &'a str,
    /// 畫面實際用的語言；選的是不是「跟隨系統」看 settings。
    pub language: Language,
    pub settings: Settings,
    pub pinning: Pinning,
    /// 只用來數數量。
    pub groups: &'a [Group],
    pub auto_start: bool,
    /// 沒有更新功能時是 false。
    pub can_update: bool,
    pub system: &'a System,
}

fn switch(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// 診斷資訊的全文，每一項一行。
pub fn text(facts: &Facts) -> String {
    let (settings, system) = (facts.settings, facts.system);
    let mut lines = vec![
        format!("TaskbarPop {}", facts.version),
        format!("Windows: {}", system.windows),
        format!("Language: {} (setting: {})", facts.language.value(), settings.language.value()),
        format!("Screens: {}", system.screens.len()),
    ];
    for (at, screen) in system.screens.iter().enumerate() {
        lines.push(format!("  {}: {}x{}, {}%", at + 1, screen.width, screen.height, screen.scale));
    }
    let pinning = match facts.pinning {
        Pinning::Direct => "direct",
        Pinning::Request => "asks Windows",
        Pinning::Manual => "manual, from the shortcuts folder",
    };
    lines.push(format!("Pinning: {pinning}"));
    lines.push(format!("Groups: {}", facts.groups.len()));
    for (at, group) in facts.groups.iter().enumerate() {
        lines.push(format!("  {}: {}", at + 1, counted(group.items.len(), "item", "items")));
    }
    lines.push(format!("Layout: {}", settings.layout.value()));
    lines.push(format!("Style: {}", settings.style.value()));
    lines.push(format!("Feel: {}", settings.feel.value()));
    lines.push(format!("Theme: {}", settings.theme.value()));
    lines.push(format!("Close on leave: {}", settings.collapse_on_leave.value()));
    lines.push(format!("Names: {}", settings.show_names.value()));
    lines.push(format!("Dots: {}", settings.show_dots.value()));
    lines.push(format!("Hint: {}", settings.show_hint.value()));
    lines.push(format!("Auto start: {}", switch(facts.auto_start)));
    let auto_update = if facts.can_update { settings.auto_update.value() } else { "not available" };
    lines.push(format!("Auto update: {auto_update}"));
    let log = &system.error_log;
    lines.push(match &log.last {
        Some(last) => format!("error.log: {}, last {last}", counted(log.entries, "entry", "entries")),
        None => format!("error.log: {}", counted(log.entries, "entry", "entries")),
    });
    lines.join("\n") + "\n"
}

/// 一行是不是由寫入的時間開頭：yyyy-MM-dd HH:mm:ss，後面是空白或結束。
fn stamp(line: &str) -> Option<&str> {
    const SHAPE: &[u8; 19] = b"dddd-dd-dd dd:dd:dd";
    let bytes = line.as_bytes();
    let fits = bytes.len() >= SHAPE.len() && SHAPE.iter().zip(bytes).all(|(shape, byte)| if *shape == b'd' { byte.is_ascii_digit() } else { byte == shape });
    (fits && bytes.get(SHAPE.len()).is_none_or(|next| *next == b' ')).then(|| &line[..SHAPE.len()])
}

/// 每一筆的第一行由時間開頭；只留筆數與最後一筆的時間。
pub fn summarize_log(content: &str) -> LogSummary {
    let stamps: Vec<&str> = content.lines().filter_map(stamp).collect();
    LogSummary { entries: stamps.len(), last: stamps.last().map(|last| last.to_string()) }
}

/// Windows 的名稱、版本與組建。release 是 24H2 這樣的版本，revision 是組建後面的小號碼。
pub fn windows_name(server: bool, build: Option<u32>, revision: Option<u32>, release: Option<&str>) -> String {
    let Some(build) = build else { return "unknown".into() };
    let name = match (server, build) {
        (true, _) => "Windows Server",
        (false, 22000..) => "Windows 11",
        (false, _) => "Windows 10",
    };
    let release = release.map(str::trim).filter(|release| !release.is_empty()).map(|release| format!(" {release}")).unwrap_or_default();
    let revision = revision.map(|revision| format!(".{revision}")).unwrap_or_default();
    format!("{name}{release} (build {build}{revision})")
}

fn read_windows() -> String {
    const PATH: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name: &str| registry::read_text(HKEY_LOCAL_MACHINE, PATH, name).ok().flatten();
    let server = text("InstallationType").is_some_and(|kind| kind.starts_with("Server"));
    let build = text("CurrentBuildNumber").and_then(|build| build.trim().parse().ok());
    let revision = registry::read_number(HKEY_LOCAL_MACHINE, PATH, "UBR").ok().flatten();
    windows_name(server, build, revision, text("DisplayVersion").as_deref())
}

unsafe extern "system" fn add_screen(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
    let screens = unsafe { &mut *(found.0 as *mut Vec<Screen>) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        let (mut dpi, mut other) = (96, 96);
        let known = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other) }.is_ok();
        let area = info.rcMonitor;
        screens.push(Screen {
            width: (area.right - area.left).max(0) as u32,
            height: (area.bottom - area.top).max(0) as u32,
            scale: if known { (dpi * 100 + 48) / 96 } else { 100 },
        });
    }
    true.into()
}

fn read_screens() -> Vec<Screen> {
    let mut screens: Vec<Screen> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add_screen), LPARAM(&raw mut screens as isize)) };
    screens
}

impl System {
    /// 向 Windows 與磁碟問；記錄檔可能很大，不要在畫面的執行緒做。
    pub fn read() -> Self {
        let log = std::fs::read(paths::error_log_file()).unwrap_or_default();
        Self { windows: read_windows(), screens: read_screens(), error_log: summarize_log(&String::from_utf8_lossy(&log)) }
    }
}

#[cfg(test)]
mod tests {
    use taskbarpop_core::config::Item;
    use taskbarpop_core::language::LanguageChoice;
    use taskbarpop_core::settings::{AutoUpdate, CollapseOnLeave, Feel, LayoutKind, Show, Style, Theme, WhenRunning};

    use super::*;

    const LOG: &str = "2026-01-01 23:59:59 第一筆\n第二行\n\n2026-01-02 03:04:05 讀不到 C:\\Users\\someone\n\n";

    fn private_groups() -> Vec<Group> {
        let items = vec![
            Item::app("秘密-App", "Private.Vendor_abc!App"),
            Item::path("秘密-App", r"C:\Users\someone\x.exe"),
            Item::path("秘密-App", "https://private.example/y"),
        ];
        vec![
            Group { id: "private-id".into(), name: "私人-群組".into(), items, icon: Some("private-icon.png".into()) },
            Group { id: "other".into(), name: "私人-群組".into(), items: vec![Item::path("秘密-App", r"C:\Users\someone\x.exe")], icon: None },
            Group { id: "none".into(), name: "私人-群組".into(), items: Vec::new(), icon: None },
        ]
    }

    fn system() -> System {
        System {
            windows: windows_name(false, Some(26100), Some(4061), Some("24H2")),
            screens: vec![Screen { width: 2560, height: 1440, scale: 150 }, Screen { width: 1920, height: 1080, scale: 100 }],
            error_log: summarize_log(LOG),
        }
    }

    fn settings() -> Settings {
        Settings {
            layout: LayoutKind::Grid,
            style: Style::Fan,
            feel: Feel::Bouncy,
            theme: Theme::Dark,
            language: LanguageChoice::System,
            when_running: WhenRunning::Switch,
            auto_update: AutoUpdate::Off,
            ..Default::default()
        }
    }

    #[test]
    fn text_lists_every_fact_in_english() {
        let (groups, system) = (private_groups(), system());
        let facts = Facts {
            version: "2.0.0",
            language: Language::ZhHant,
            settings: settings(),
            pinning: Pinning::Request,
            groups: &groups,
            auto_start: true,
            can_update: true,
            system: &system,
        };
        let expected = "TaskbarPop 2.0.0\n\
            Windows: Windows 11 24H2 (build 26100.4061)\n\
            Language: zh-Hant (setting: system)\n\
            Screens: 2\n\
            \x20 1: 2560x1440, 150%\n\
            \x20 2: 1920x1080, 100%\n\
            Pinning: asks Windows\n\
            Groups: 3\n\
            \x20 1: 3 items\n\
            \x20 2: 1 item\n\
            \x20 3: 0 items\n\
            Layout: grid\n\
            Style: fan\n\
            Feel: bouncy\n\
            Theme: dark\n\
            Close on leave: off\n\
            Names: on\n\
            Dots: on\n\
            Hint: on\n\
            Auto start: on\n\
            Auto update: off\n\
            error.log: 2 entries, last 2026-01-02 03:04:05\n";
        assert_eq!(text(&facts), expected);
    }

    #[test]
    fn text_without_screens_groups_updates_or_a_log() {
        let system = System { windows: windows_name(false, None, None, None), ..Default::default() };
        let chosen = Settings { language: LanguageChoice::Set(Language::Ja), ..Default::default() };
        let facts = Facts {
            version: "2.0.0",
            language: Language::Ja,
            settings: chosen,
            pinning: Pinning::Manual,
            groups: &[],
            auto_start: false,
            can_update: false,
            system: &system,
        };
        let expected = "TaskbarPop 2.0.0\n\
            Windows: unknown\n\
            Language: ja (setting: ja)\n\
            Screens: 0\n\
            Pinning: manual, from the shortcuts folder\n\
            Groups: 0\n\
            Layout: arc\n\
            Style: circle\n\
            Feel: soft\n\
            Theme: system\n\
            Close on leave: off\n\
            Names: on\n\
            Dots: on\n\
            Hint: on\n\
            Auto start: off\n\
            Auto update: not available\n\
            error.log: 0 entries\n";
        assert_eq!(text(&facts), expected);
        let direct = text(&Facts { pinning: Pinning::Direct, ..facts });
        assert_eq!(direct.lines().nth(4), Some("Pinning: direct"));
    }

    #[test]
    fn each_display_option_has_its_own_line() {
        let system = System::default();
        let lines = |settings: Settings| {
            let facts = Facts {
                version: "2.0.0",
                language: Language::En,
                settings,
                pinning: Pinning::Direct,
                groups: &[],
                auto_start: false,
                can_update: true,
                system: &system,
            };
            text(&facts).lines().skip_while(|line| !line.starts_with("Theme: ")).skip(1).take(4).map(str::to_string).collect::<Vec<_>>()
        };
        let usual = Settings::default();
        for (settings, expected) in [
            (Settings { collapse_on_leave: CollapseOnLeave::On, ..usual }, ["Close on leave: on", "Names: on", "Dots: on", "Hint: on"]),
            (Settings { show_names: Show::Off, ..usual }, ["Close on leave: off", "Names: off", "Dots: on", "Hint: on"]),
            (Settings { show_dots: Show::Off, ..usual }, ["Close on leave: off", "Names: on", "Dots: off", "Hint: on"]),
            (Settings { show_hint: Show::Off, ..usual }, ["Close on leave: off", "Names: on", "Dots: on", "Hint: off"]),
        ] {
            assert_eq!(lines(settings), expected);
        }
    }

    #[test]
    fn text_has_no_names_paths_addresses_or_log_content() {
        let (groups, system) = (private_groups(), system());
        let facts = Facts {
            version: "2.0.0",
            language: Language::ZhHant,
            settings: settings(),
            pinning: Pinning::Request,
            groups: &groups,
            auto_start: true,
            can_update: true,
            system: &system,
        };
        let text = text(&facts);
        // 先確認這些真的在輸入裡，下面的檢查才有意義。
        assert_eq!((groups[0].name.as_str(), groups[0].items[0].name.as_str()), ("私人-群組", "秘密-App"));
        assert!(LOG.contains(r"讀不到 C:\Users\someone"));
        for private in [
            "私人-群組",
            "秘密-App",
            r"C:\Users\someone\x.exe",
            "https://private.example/y",
            r"讀不到 C:\Users\someone",
            "someone",
            "private",
            "Private.Vendor_abc!App",
            "第一筆",
            "第二行",
        ] {
            assert!(!text.contains(private), "輸出裡有「{private}」：\n{text}");
        }
    }

    #[test]
    fn log_entries_are_counted_by_the_time_they_start_with() {
        assert_eq!(summarize_log(LOG), LogSummary { entries: 2, last: Some("2026-01-02 03:04:05".into()) });
        assert_eq!(summarize_log(""), LogSummary { entries: 0, last: None });
        // 內容裡的時間、少一位數的與後面直接接著字的都不算一筆。
        let odd = "讀不到 2026-01-02 03:04:05\n2026-01-02 3:04:05 x\n2026-01-02 03:04:05x\n2026-01-03 00:00:00\n";
        assert_eq!(summarize_log(odd), LogSummary { entries: 1, last: Some("2026-01-03 00:00:00".into()) });
    }

    #[test]
    fn windows_is_named_by_its_build() {
        for (server, build, revision, release, expected) in [
            (false, Some(19045), Some(5011), Some("22H2"), "Windows 10 22H2 (build 19045.5011)"),
            (false, Some(22000), None, None, "Windows 11 (build 22000)"),
            (false, Some(26100), Some(1), Some(" "), "Windows 11 (build 26100.1)"),
            (true, Some(20348), Some(2), Some("21H2"), "Windows Server 21H2 (build 20348.2)"),
            (true, None, Some(2), Some("21H2"), "unknown"),
        ] {
            assert_eq!(windows_name(server, build, revision, release), expected);
        }
    }

    #[test]
    fn this_computer_can_be_described() {
        let _home = taskbarpop_shell::testing::TestHome::new();
        std::fs::write(paths::error_log_file(), LOG).unwrap();
        let system = System::read();
        assert!(system.windows.starts_with("Windows ") && system.windows.contains("(build "), "{}", system.windows);
        assert_eq!(system.error_log, LogSummary { entries: 2, last: Some("2026-01-02 03:04:05".into()) });
        for screen in &system.screens {
            assert!(screen.width > 0 && screen.height > 0 && (100..=500).contains(&screen.scale), "{screen:?}");
        }
    }
}
