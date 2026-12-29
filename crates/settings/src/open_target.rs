//! 打開設定檔、記錄檔、捷徑資料夾與網頁。成功時回 None，否則回要告訴使用者的話。
//! 都要在 STA 的背景執行緒呼叫：Windows 啟動程式時會處理視窗訊息，不能在畫面更新到一半時做。

use std::path::Path;

use taskbarpop_core::config::Item;
use taskbarpop_core::{paths, safe_file};
use taskbarpop_core::texts::Texts;
use taskbarpop_shell::launcher::{self, Outcome};
use taskbarpop_shell::{error_log, open_windows};

use crate::files::Files;

fn message(outcome: Outcome) -> Option<String> {
    match outcome {
        Outcome::Failed(message) => Some(message),
        Outcome::Started | Outcome::CancelledByUser => None,
    }
}

/// 用系統預設的程式；沒有指定時用記事本。extension 包含前面的點。
fn text_file(file: &Path, extension: &str) -> Option<String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if open_windows::has_association(extension) {
        return message(launcher::launch(&Item::path(&name, &file.to_string_lossy())));
    }
    let error = std::process::Command::new("notepad.exe").arg(file).spawn().err()?;
    error_log::write(&error);
    Some(Texts::current().cannot_open(&name, &safe_file::reason(&error)))
}

pub fn groups_file(files: &Files) -> Option<String> {
    text_file(&files.groups, ".json")
}

pub fn error_log() -> Option<String> {
    text_file(&paths::error_log_file(), ".log")
}

pub fn shortcuts_folder(files: &Files) -> Option<String> {
    let folder = Item::path("", &files.shortcuts.to_string_lossy());
    message(launcher::launch_with(&folder, |texts, reason| texts.cannot_open_shortcuts_folder(reason)))
}

pub fn page(name: &str, address: &str) -> Option<String> {
    message(launcher::launch(&Item::path(name, address)))
}
