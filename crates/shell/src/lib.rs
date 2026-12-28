//! 常駐程式與設定視窗共用的 Windows 功能。

pub mod app_catalog;
pub mod com;
pub mod custom_icons;
pub mod error_log;
pub mod folders;
pub mod group_icon;
pub mod image_file;
pub mod launcher;
pub mod open_windows;
pub mod shell_icon;
pub mod shortcuts;
pub mod switcher;
pub mod target;

#[cfg(test)]
mod testing;
