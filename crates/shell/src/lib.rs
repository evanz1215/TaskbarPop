//! 常駐程式與設定視窗共用的 Windows 功能。

pub mod app_catalog;
pub mod appearance;
pub mod auto_start;
pub mod com;
pub mod custom_icons;
pub mod elevation;
pub mod environment;
pub mod error_log;
pub mod folders;
pub mod group_icon;
pub mod handle;
pub mod image_file;
pub mod installer;
pub mod instance;
pub mod launcher;
pub mod open_windows;
pub mod pin;
pub mod pipe;
pub mod presence;
pub mod rebuild_lock;
pub mod registry;
pub mod screens;
pub mod shell_icon;
pub mod shortcuts;
pub mod switcher;
pub mod target;
pub mod taskbar;
pub mod uninstaller;
pub mod update_files;

#[cfg(any(test, feature = "testing"))]
pub mod testing;
