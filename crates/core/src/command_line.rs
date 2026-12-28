//! 命令列參數。

use crate::texts::Texts;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// 沒有參數。
    Start,
    Install { open_folder: bool },
    Group(String),
    Settings(Option<String>),
    Background,
    Exit,
    /// 這三個只給安裝檔用，所以不列在用法裡。
    AfterInstall,
    DesktopShortcut,
    BeforeUninstall,
    Unknown,
}

pub fn parse<S: AsRef<str>>(arguments: &[S]) -> Command {
    let arguments: Vec<&str> = arguments.iter().map(AsRef::as_ref).collect();
    match arguments[..] {
        [] => Command::Start,
        ["--install"] => Command::Install { open_folder: true },
        ["--no-open"] | ["--install", "--no-open"] | ["--no-open", "--install"] => Command::Install { open_folder: false },
        ["--group", id] if !id.is_empty() => Command::Group(id.into()),
        ["--settings"] => Command::Settings(None),
        ["--settings", id] if !id.is_empty() => Command::Settings(Some(id.into())),
        ["--background"] => Command::Background,
        ["--exit"] => Command::Exit,
        ["--after-install"] => Command::AfterInstall,
        ["--desktop-shortcut"] => Command::DesktopShortcut,
        ["--before-uninstall"] => Command::BeforeUninstall,
        _ => Command::Unknown,
    }
}

pub fn usage() -> String {
    let texts = Texts::current();
    let id = texts.group_id_placeholder();
    format!(
        "{}\nTaskbarPop.exe --install [--no-open]\nTaskbarPop.exe --group <{id}>\nTaskbarPop.exe --settings [{id}]\nTaskbarPop.exe --background\nTaskbarPop.exe --exit",
        texts.unknown_command()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_recognized() {
        for (text, expected) in [
            ("", Command::Start),
            ("--install", Command::Install { open_folder: true }),
            ("--no-open", Command::Install { open_folder: false }),
            ("--install --no-open", Command::Install { open_folder: false }),
            ("--no-open --install", Command::Install { open_folder: false }),
            ("--group dev", Command::Group("dev".into())),
            ("--settings", Command::Settings(None)),
            ("--settings dev", Command::Settings(Some("dev".into()))),
            ("--background", Command::Background),
            ("--exit", Command::Exit),
            ("--after-install", Command::AfterInstall),
            ("--desktop-shortcut", Command::DesktopShortcut),
            ("--before-uninstall", Command::BeforeUninstall),
        ] {
            assert_eq!(parse(&text.split_whitespace().collect::<Vec<_>>()), expected);
        }
        for text in [
            "--after-install dev",
            "--desktop-shortcut dev",
            "--before-uninstall dev",
            "--settings dev extra",
            "--background dev",
            "--group",
            "--group dev extra",
            "--install dev",
            "dev",
        ] {
            assert_eq!(parse(&text.split_whitespace().collect::<Vec<_>>()), Command::Unknown, "{text}");
        }
    }

    #[test]
    fn usage_lists_only_commands_for_people() {
        let usage = usage();
        assert!(usage.contains("TaskbarPop.exe --settings [群組 id]") && usage.contains("TaskbarPop.exe --background"));
        assert!(["--after-install", "--desktop-shortcut", "--before-uninstall"].iter().all(|hidden| !usage.contains(hidden)));
    }
}
