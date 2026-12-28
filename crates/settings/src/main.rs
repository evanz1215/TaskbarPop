#![windows_subsystem = "windows"]
//! 設定視窗，和常駐程式是不同的程式：它要載入的畫面元件很大，不能讓常駐程式也載入。

mod dropped_files;
mod files;
mod groups_page;
mod icons;
mod look_settings;
mod name_box;
mod open_target;
mod outside;
mod pick_list;
mod picker;
mod pin_request;
mod row_drag;
mod session;
#[cfg(test)]
mod session_tests;
mod shortcut_updater;
mod style;
mod taskbar;
#[cfg(test)]
mod testing;
mod update_look;
mod watch;
mod window;
mod window_handle;
mod worker;

fn main() {}
