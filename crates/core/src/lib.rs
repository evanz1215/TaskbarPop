//! 不碰畫面的部分：設定檔、排列、動畫、文字與各種判斷規則。

pub mod backup_file;
pub mod backups;
pub mod command_line;
pub mod config;
pub mod document;
pub mod dropped;
pub mod file_names;
pub mod gate;
pub mod hotkey;
pub mod json;
pub mod language;
pub mod layout;
pub mod messages;
pub mod paths;
pub mod request;
pub mod safe_file;
pub mod settings;
pub mod spring;
pub mod store;
pub mod suggestions;
pub mod texts;
pub mod version;
pub mod window_match;

mod win;

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod locale_tests;
