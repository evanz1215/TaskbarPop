//! 送到主迴圈的事情。視窗程序與背景執行緒都只排隊，由主迴圈依序處理。

use std::sync::Arc;
use std::sync::mpsc::Sender;

use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::request::Request;
use taskbarpop_pop::frame::Anchor;
use taskbarpop_pop::view::Icon;
use taskbarpop_shell::switcher::Search;
use windows::Win32::Foundation::*;
use windows::Win32::System::Performance::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::drag::Target;
use crate::drop_target::Drag;
use crate::lookup::Plan;

/// 叫醒主迴圈。
pub const WAKE: u32 = WM_APP;

/// 載入好的圖示。
#[derive(Default)]
pub struct Icons {
    pub loaded: Vec<(Item, Arc<Icon>)>,
    /// 其中取不到、先用通用圖示代替的。
    pub failed: Vec<Item>,
}

/// 要展開的群組。
#[derive(Clone, Debug)]
pub struct Opening {
    pub number: u64,
    pub group: Group,
    /// 收到開啟要求的時間。
    pub requested: f64,
    /// 使用者點擊後程序建立的時間。
    pub launched: Option<f64>,
    /// 用快捷鍵展開的：焦點直接停在第一個項目。
    pub by_hotkey: bool,
}

/// 訊息關閉後要做的事。
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Nothing,
    OpenSettings(Option<String>),
}

pub enum Event {
    Request(Request),
    Located { opening: Opening, anchor: Anchor, icons: Icons },
    Searched { number: u64, plan: Plan, search: Search },
    Prepared { icons: Icons, plan: Plan, search: Option<Search> },
    /// 換了內容的視窗用的圖示，或重試成功的圖示載入好了；這時可能又換過內容，所以不帶視窗編號。
    IconsLoaded(Icons),
    Launched(Option<String>),
    MessageClosed { text: String, then: Then },
    /// 更新有結果了。
    OpenSettings,
    SettingsFailed(String),
    TrayPlaced(bool),
    TrayMenu { x: i32, y: i32 },
    /// 輔助工具要按一個項目，或把焦點移過去。
    Invoke { window: isize, index: usize },
    Focus { window: isize, index: usize },
    /// 檔案拖到展開的視窗上。
    Dragged { window: isize, drag: Drag },
    /// 拿著的第 index 個項目可以拖到哪些群組。
    Targets { number: u64, index: usize, targets: Vec<Target> },
    Quit,
}

#[derive(Clone)]
pub struct Poster {
    sender: Sender<Event>,
    window: isize,
}

impl Poster {
    pub fn new(sender: Sender<Event>, window: HWND) -> Self {
        Self { sender, window: window.0 as isize }
    }

    pub fn post(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            let _ = unsafe { PostMessageW(Some(HWND(self.window as *mut _)), WAKE, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// 單調遞增的時間，秒。
pub fn now() -> f64 {
    let (mut ticks, mut frequency) = (0, 0);
    unsafe {
        let _ = QueryPerformanceCounter(&mut ticks);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    ticks as f64 / frequency as f64
}
