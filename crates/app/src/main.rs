//! TaskbarPop：點工作列上的一個圖示，展開一組 App。

#![windows_subsystem = "windows"]

mod automation;
mod cli;
mod drag;
mod drag_label;
mod drop_target;
mod events;
mod fan_window;
mod frame_clock;
mod frame_trace;
mod hotkeys;
mod leave_watch;
mod lookup;
mod menu;
mod press_hold;
mod press_watch;
mod rebuild;
mod resident;
mod save;
mod tray;

fn main() {
    // 展開的視窗要接收拖曳，只有 STA 不夠。
    let _ole = taskbarpop_shell::com::Ole::enter();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // 訊息視窗可能還開著，直接結束就好。
    std::process::exit(cli::run(&arguments));
}
