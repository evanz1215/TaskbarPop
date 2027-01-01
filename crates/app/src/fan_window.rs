//! 一個群組展開的視窗。收合後就關閉，下次展開是新的視窗。

use std::sync::Arc;

use taskbarpop_core::config::Group;
use taskbarpop_core::dropped::Offer;
use taskbarpop_core::layout::{MAX_ITEMS, Rect};
use taskbarpop_core::settings::CollapseOnLeave;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::window_match::Opener;
use taskbarpop_pop::fan::{Action, Fan, Phase};
use taskbarpop_pop::frame::{Anchor, Frame};
use taskbarpop_pop::raster::Canvas;
use taskbarpop_pop::view::{Icon, Move};
use taskbarpop_shell::com::to_io;
use taskbarpop_shell::{error_log, screens, shell_icon};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};

use crate::automation::{self, Automation};
use crate::drag::{self, ItemDrag, Target};
use crate::drag_label::{Held, Said};
use crate::drop_target::{Drag, Landing, Registration, Spot, Spots};
use crate::events::Poster;
use crate::frame_trace::{self, FrameTrace};
use crate::leave_watch::LeaveWatch;
use crate::press_hold::{self, PressHold, Under};
use crate::press_watch::PressWatch;

pub const CLASS: PCWSTR = w!("TaskbarPop.Fan");

/// 視窗的點陣圖，直接畫在 Windows 配置的記憶體上。
pub(crate) struct Surface {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
    width: usize,
    height: usize,
}

impl Surface {
    pub(crate) fn new(width: usize, height: usize) -> windows_core::Result<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // 負的代表由上到下。
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let context = CreateCompatibleDC(None);
            let before = SelectObject(context, bitmap.into());
            Ok(Self { context, bitmap, before, bits: bits.cast(), width, height })
        }
    }

    pub(crate) fn canvas(&mut self) -> Canvas<'_> {
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, self.width * self.height) };
        Canvas { width: self.width, height: self.height, pixels }
    }

    /// 把內容放到 window 上；at 是螢幕上的位置，None 是不移動。
    pub(crate) fn present(&self, window: HWND, at: Option<POINT>) {
        let size = SIZE { cx: self.width as i32, cy: self.height as i32 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let from = POINT::default();
        unsafe {
            let (at, context) = (at.as_ref().map(|at| at as *const _), Some(self.context));
            let _ = UpdateLayeredWindow(window, None, at, Some(&size), context, Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteDC(self.context);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// 視窗自己處理不了的事。
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Do(Action),
    /// 因為使用者去點別的地方而收合。
    Dismissed,
    /// 在這個項目打開選單，位置是螢幕上的像素。
    Menu { index: usize, x: i32, y: i32 },
    /// 把這些檔案加到群組最後面。
    Add(Vec<String>),
    /// 把第 from 個項目移到第 to 個。沒有存成時要呼叫 put_back。
    Reorder { from: usize, to: usize },
    /// 把第 index 個項目搬到群組 group 的最後面。沒有存成時要呼叫 put_back。
    MoveTo { index: usize, group: String },
    /// 用這個 App 開啟這些檔案；name 是它的名稱。
    Open { name: String, opener: Opener, files: Vec<String> },
}

pub struct FanWindow {
    pub number: u64,
    pub fan: Fan,
    pub anchor: Anchor,
    window: HWND,
    surface: Surface,
    automation: Automation,
    presses: PressWatch,
    hold: PressHold,
    under: fn() -> Under,
    /// 正拖在上面時放開會怎樣、游標旁要說的話，以及滑鼠的位置。
    said: Option<(Landing, String, (i32, i32))>,
    /// 接收拖曳的那一端看的：每個項目在哪裡、是不是 App。
    spots: Spots,
    /// 顯示之後才登記；登記不了就只是不能拖進來。
    drops: Option<Registration>,
    leave: LeaveWatch,
    /// 按下左鍵之後：點選，或拖圖示排順序與搬到另一個群組。
    drag: ItemDrag,
    /// Esc 現在的狀態；沒有拿到焦點時也要能取消拖曳。
    escape: fn() -> i16,
    /// 這一次按的 Esc 已經用來取消拖曳了，放開之前不能再拿來收合。
    escape_used: bool,
    /// 空白鍵是在這個視窗按下的，放開時才算數。
    space_pressed: bool,
    /// 顯示視窗與取得焦點；測試換成假的。
    show: fn(HWND, SHOW_WINDOW_CMD),
    take_focus: fn(HWND),
    /// 收到按鍵訊息的當下，另一個鍵是不是按著；測試換成假的。
    key_down: fn(VIRTUAL_KEY) -> bool,
    had_foreground: bool,
    dirty: bool,
    /// 上一格畫面的時間：展開途中改成收合時接著算，才不會停頓。
    last_frame: f64,
    was_moving: bool,
    traces: Vec<FrameTrace>,
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

fn async_state(key: i32) -> i16 {
    unsafe { GetAsyncKeyState(key) }
}

/// 設定成左右對調時，查到的是實體的鍵，要換回使用者認為的左右鍵。
fn button_state(button: i32) -> i16 {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    async_state(if swapped && button <= 2 { 3 - button } else { button })
}

// 視窗不一定拿得到焦點，所以直接問按鍵現在的狀態。
fn is_shift_down() -> bool {
    async_state(VK_SHIFT.0 as i32) < 0
}

fn escape_state() -> i16 {
    async_state(VK_ESCAPE.0 as i32)
}

fn show(window: HWND, how: SHOW_WINDOW_CMD) {
    let _ = unsafe { ShowWindow(window, how) };
}

fn take_focus(window: HWND) {
    let _ = unsafe { SetForegroundWindow(window) };
}

/// 滑鼠訊息的 wparam 裡代表左鍵按著的位元。
const LEFT_HELD: usize = 0x0001;
/// 按鍵訊息的 lparam 裡代表按住不放、重複送出的位元。
const REPEATED: isize = 1 << 30;

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmAssociateContext(window: HWND, context: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

impl FanWindow {
    /// 建立視窗並畫好第一格，還不顯示。
    pub fn new(
        number: u64, fan: Fan, anchor: Anchor, poster: Poster, now: f64, requested: f64, launched: Option<f64>,
    ) -> std::io::Result<Self> {
        let pixels = fan.frame.pixels;
        let title = format!("TaskbarPop - {}", fan.group.name);
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = unsafe {
            CreateWindowExW(
                style, CLASS, &HSTRING::from(&title), WS_POPUP, pixels.x, pixels.y, pixels.width, pixels.height, None, None, None, None,
            )
        }
        .map_err(to_io)?;
        // 這裡不用打字。留著輸入法的話，注音之類的會先把數字鍵收走。
        unsafe { ImmAssociateContext(window, std::ptr::null_mut()) };
        let surface = match Surface::new(pixels.width as usize, pixels.height as usize) {
            Ok(surface) => surface,
            Err(error) => {
                let _ = unsafe { DestroyWindow(window) };
                return Err(to_io(error));
            }
        };
        let area = Rect {
            left: pixels.x as f64,
            top: pixels.y as f64,
            right: (pixels.x + pixels.width) as f64,
            bottom: (pixels.y + pixels.height) as f64,
        };
        let leave = LeaveWatch::new(fan.settings().collapse_on_leave == CollapseOnLeave::On, [area, anchor.button], screens::cursor);
        let automation = Automation::new(window, poster, automation::State { title, ..Default::default() });
        let drag = ItemDrag::new(drag::threshold(fan.frame.scale));
        let mut fan_window = Self {
            number,
            fan,
            anchor,
            window,
            surface,
            automation,
            presses: PressWatch::new(button_state),
            hold: PressHold::new(),
            under: press_hold::under_cursor,
            said: None,
            spots: Spots::default(),
            drops: None,
            leave,
            drag,
            escape: escape_state,
            escape_used: false,
            space_pressed: false,
            show,
            take_focus,
            key_down,
            had_foreground: false,
            dirty: true,
            last_frame: now,
            was_moving: false,
            traces: Vec::new(),
        };
        if fan_window.fan.is_moving() {
            fan_window.trace("展開", Some(requested), launched);
        }
        fan_window.draw();
        Ok(fan_window)
    }

    pub fn open(&mut self, poster: Poster) {
        (self.show)(self.window, SW_SHOW);
        (self.take_focus)(self.window);
        self.accept_drops(poster);
    }

    /// 內容換成 group 的新視窗，在同一個地方，還不顯示；圖示沿用，新的項目先用通用圖示。
    /// 新視窗從來沒有拿到焦點，所以前景是別人也不收合，之後在別處按下才收合。
    pub fn replaced(&self, number: u64, group: Group, poster: Poster) -> std::io::Result<Self> {
        let now = crate::events::now();
        let frame = Frame::compute(self.fan.settings().layout, group.items.len(), &self.anchor);
        let image = shell_icon::generic(shell_icon::SIZE_IN_FAN);
        let icon = Arc::new(Icon { pale: shell_icon::is_pale(&image), image });
        Self::new(number, self.fan.replaced(group, &icon, frame, now), self.anchor, poster, now, now, None)
    }

    /// 同 replaced，group 是把第 from 個移到第 to 個之後的內容；原本的焦點跟著項目走。
    pub fn reordered(&self, number: u64, group: Group, from: usize, to: usize, poster: Poster) -> std::io::Result<Self> {
        let mut new = self.replaced(number, group, poster)?;
        new.fan.keep_focus(&self.fan, from, to);
        new.draw();
        Ok(new)
    }

    /// 同 replaced，group 是搬走第 index 個之後的內容；焦點在搬走的那個時，換到補上來的項目。
    pub fn without(&self, number: u64, group: Group, index: usize, poster: Poster) -> std::io::Result<Self> {
        let mut new = self.replaced(number, group, poster)?;
        let (view, last) = (&self.fan.view, new.fan.view.len().saturating_sub(1));
        let focused = view.focused().map(|focused| if focused > index { focused - 1 } else { focused.min(last) });
        new.fan.view.focus(focused);
        new.fan.view.set_keyboard(view.keyboard());
        new.draw();
        Ok(new)
    }

    /// 剛拿起第幾個項目，要去查它可以拖到哪些群組；每次拿起只回報一次。
    pub fn take_lifted(&mut self) -> Option<usize> {
        self.drag.take_lifted()
    }

    /// 第 index 個項目可以拖到的群組查好了；已經放開時不理會。
    pub fn set_targets(&mut self, index: usize, targets: Vec<Target>) {
        if self.drag.set_targets(index, targets) {
            self.make_room();
        }
    }

    pub fn is_foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.window }
    }

    /// 顯示但不搶焦點：使用者正在用檔案總管或桌面。
    pub fn open_quietly(&mut self, poster: Poster) {
        (self.show)(self.window, SW_SHOWNOACTIVATE);
        self.accept_drops(poster);
    }

    fn accept_drops(&mut self, poster: Poster) {
        match Registration::new(self.window, &self.fan.group.items, self.spots.clone(), poster) {
            Ok(drops) => self.drops = Some(drops),
            Err(error) => error_log::write(error),
        }
    }

    pub fn handle(&self) -> HWND {
        self.window
    }

    /// 回答 WM_GETOBJECT。
    pub fn answer(&self, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        self.automation.answer(self.window, wparam, lparam)
    }

    fn trace(&mut self, action: &str, requested: Option<f64>, launched: Option<f64>) {
        if frame_trace::enabled() {
            let settings = self.fan.settings();
            let label = format!("{} {:?} {:?} {action}", self.fan.group.id, settings.style, settings.feel);
            self.traces.push(FrameTrace::new(label, self.anchor.screen.refresh_ms, requested, launched));
        }
    }

    pub fn is_closed(&self) -> bool {
        self.fan.phase() == Phase::Closed
    }

    /// 每一格畫面呼叫一次；回傳還需不需要下一格。
    pub fn frame(&mut self, now: f64) -> bool {
        let moving = self.fan.is_moving();
        if moving {
            self.fan.step(now);
            self.last_frame = now;
            if let Some(trace) = self.traces.last_mut() {
                trace.frame(now);
            }
        }
        if self.was_moving && !self.fan.is_moving() {
            self.save_traces();
        }
        self.was_moving = self.fan.is_moving();
        let (zooming, sliding) = (self.fan.view.zooming(now), self.fan.view.sliding(now));
        if moving || zooming || sliding || self.dirty {
            self.draw();
        }
        self.fan.is_moving() || zooming || sliding
    }

    fn save_traces(&mut self) {
        for trace in self.traces.drain(..) {
            trace.save();
        }
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    fn draw(&mut self) {
        self.dirty = false;
        self.fan.view.render(&mut self.surface.canvas());
        self.surface.present(self.window, None);
        self.automation.update(self.state());
        self.spots.set(self.item_spots());
    }

    /// 和點擊相同的圓形範圍，也跟著動畫移動。
    fn item_spots(&self) -> Vec<Spot> {
        let pixels = self.fan.frame.pixels;
        let spot = |index| {
            let (left, top, side) = self.fan.view.area(index);
            let reach = side / 2.0;
            let (x, y) = (pixels.x as f64 + left + reach, pixels.y as f64 + top + reach);
            Spot { x, y, reach, is_app: self.fan.opener(index).is_some() }
        };
        (0..self.fan.view.len()).map(spot).collect()
    }

    fn state(&self) -> automation::State {
        let pixels = self.fan.frame.pixels;
        let (left, top) = (pixels.x as f64, pixels.y as f64);
        let texts = Texts::current();
        let view = &self.fan.view;
        let items = self.fan.group.items.iter().enumerate().map(|(index, item)| {
            let (x, y, side) = view.area(index);
            let status = status(texts, view.windows(index));
            automation::Item { name: item.name.clone(), area: [left + x, top + y, side, side], status }
        });
        let hint = view.hint_text().zip(view.tags()[1]).map(|(text, (x, y, width, height))| automation::Hint {
            text: text.to_string(),
            area: [left + x, top + y, width, height],
        });
        automation::State {
            title: format!("TaskbarPop - {}", self.fan.group.name),
            area: [left, top, pixels.width as f64, pixels.height as f64],
            items: items.collect(),
            hint,
            focused: view.focused(),
        }
    }

    pub fn collapse(&mut self) {
        if self.fan.is_closing() {
            return;
        }
        self.fan.collapse(self.last_frame_or(crate::events::now()));
        self.after_actions();
    }

    // 展開途中改成收合就接著上一格算；靜止時從現在起算。
    fn last_frame_or(&self, now: f64) -> f64 {
        if self.fan.is_moving() { self.last_frame } else { now }
    }

    fn after_actions(&mut self) {
        self.dirty = true;
        if self.fan.is_closing() && self.drag.finish().is_some() {
            self.release_mouse();
        }
        if self.fan.phase() == Phase::Closing && !self.traces.iter().any(|trace| trace.is_closing()) {
            self.trace("收合", None, None);
        }
    }

    pub fn act(&mut self, act: impl FnOnce(&mut Fan, f64) -> Vec<Action>) -> Vec<Outcome> {
        let at = self.last_frame_or(crate::events::now());
        let actions = act(&mut self.fan, at);
        self.after_actions();
        actions.into_iter().map(Outcome::Do).collect()
    }

    pub fn choose(&mut self, index: usize) -> Vec<Outcome> {
        self.choose_with(index, is_shift_down())
    }

    fn choose_with(&mut self, index: usize, shift: bool) -> Vec<Outcome> {
        if index >= self.fan.view.len() {
            return Vec::new();
        }
        self.act(|fan, at| fan.choose(index, shift, at))
    }

    pub fn focus(&mut self, index: usize) {
        if index < self.fan.view.len() && !self.fan.is_closing() {
            self.fan.view.focus(Some(index));
            self.leave.wait_for_move();
            self.fan.view.set_keyboard(true);
            self.dirty = true;
        }
    }

    pub fn dismiss(&mut self) -> Vec<Outcome> {
        if self.fan.is_closing() {
            return Vec::new();
        }
        self.collapse();
        vec![Outcome::Dismissed]
    }

    /// 處理一個視窗訊息。
    pub fn message(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM, menu_open: bool) -> Vec<Outcome> {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        // 拖曳中或選單開著時也要看，之後才不會拿以前按的來算。
        let released_space = message == WM_KEYUP && VIRTUAL_KEY(wparam.0 as u16) == VK_SPACE;
        let deactivated = message == WM_ACTIVATE && wparam.0 as u32 & 0xFFFF == WA_INACTIVE;
        let space_pressed = self.space_pressed;
        if released_space || deactivated {
            self.space_pressed = false;
        }
        if self.drag.carrying().is_some()
            && let Some(outcomes) = self.while_carrying(message, wparam, (x, y))
        {
            return outcomes;
        }
        let on = || self.fan.view.item_at(x as f64, y as f64);
        match message {
            WM_MOUSEMOVE => {
                let on = on();
                // 展開還沒走完或正在收合時不開始拖曳。
                if wparam.0 & LEFT_HELD != 0
                    && self.fan.phase() == Phase::Open
                    && let Some(index) = self.drag.start((x, y))
                {
                    // 清掉之前按過 Esc 的紀錄。
                    (self.escape)();
                    self.fan.view.lift(index, crate::events::now());
                    self.carry((x, y));
                    return Vec::new();
                }
                self.hover(on);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.window,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
            WM_MOUSELEAVE => self.hover(None),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let on = on();
                self.fan.press(on.filter(|_| message == WM_MBUTTONDOWN));
                self.drag.press(on.filter(|_| message == WM_LBUTTONDOWN), (x, y));
                self.dirty = true;
                if on.is_none() {
                    // 底板的空白處和陰影也算「外面」。
                    self.collapse();
                } else if message == WM_LBUTTONDOWN {
                    unsafe { SetCapture(self.window) };
                }
            }
            WM_LBUTTONUP => {
                let (on, pressed) = (on(), self.drag.release());
                let _ = unsafe { ReleaseCapture() };
                if let Some(index) = on.filter(|_| on == pressed) {
                    return self.choose(index);
                }
            }
            WM_MBUTTONUP => {
                let on = on();
                return self.act(|fan, at| fan.release_middle(on, at));
            }
            WM_RBUTTONUP => {
                if let Some(index) = on().filter(|_| !self.fan.is_closing()) {
                    let pixels = self.fan.frame.pixels;
                    return vec![Outcome::Menu { index, x: pixels.x + x, y: pixels.y + y }];
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => return self.key(VIRTUAL_KEY(wparam.0 as u16), lparam.0 & REPEATED != 0),
            WM_KEYUP if released_space && space_pressed => {
                if let Some(index) = self.fan.view.focused() {
                    return self.choose(index);
                }
            }
            WM_ACTIVATE if deactivated && !menu_open => {
                self.read_presses();
                return self.dismiss_or_hold();
            }
            WM_CLOSE => self.collapse(),
            _ => {}
        }
        Vec::new()
    }

    /// 拿著圖示時收到的訊息；None 是和平常一樣處理。at 是視窗裡的像素。
    fn while_carrying(&mut self, message: u32, wparam: WPARAM, at: (i32, i32)) -> Option<Vec<Outcome>> {
        match message {
            WM_MOUSEMOVE if wparam.0 & LEFT_HELD != 0 => self.carry(at),
            // 左鍵不知道什麼時候放開了。
            WM_MOUSEMOVE | WM_LBUTTONDOWN => self.put_back(),
            WM_LBUTTONUP => {
                self.carry(at);
                return Some(self.put_down());
            }
            WM_CAPTURECHANGED => {
                // 也可能是之前自己放開時的通知。
                if unsafe { GetCapture() } != self.window {
                    self.put_back();
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if VIRTUAL_KEY(wparam.0 as u16) == VK_ESCAPE {
                    self.escape_used = true;
                    self.put_back();
                }
            }
            WM_KEYUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {}
            _ => return None,
        }
        Some(Vec::new())
    }

    /// 拿著的圖示跟到這裡，其他的讓位；拖到整組外面或另一個群組的按鈕上時回到原位。
    fn carry(&mut self, (x, y): (i32, i32)) {
        let Some(index) = self.drag.carrying().map(|carrying| carrying.index) else { return };
        let to = self.fan.view.slot_at(x as f64, y as f64).unwrap_or(index);
        let pixels = self.fan.frame.pixels;
        self.drag.carry(to, (pixels.x + x, pixels.y + y));
        self.make_room();
    }

    fn make_room(&mut self) {
        if let Some(carrying) = self.drag.carrying() {
            self.fan.view.make_room(carrying.to, crate::events::now());
            self.dirty = true;
        }
    }

    /// 放開了：位置有變，或在收得下的群組按鈕上，才要存檔。存檔期間畫面維持讓位後的樣子，換成新內容時才不會跳動。
    fn put_down(&mut self) -> Vec<Outcome> {
        let Some(carrying) = self.drag.finish() else { return Vec::new() };
        self.release_mouse();
        self.leave.restart();
        if let Some(target) = carrying.target().filter(|target| target.accepts) {
            return vec![Outcome::MoveTo { index: carrying.index, group: target.group.clone() }];
        }
        if carrying.to == carrying.index {
            self.put_back();
            return Vec::new();
        }
        vec![Outcome::Reorder { from: carrying.index, to: carrying.to }]
    }

    /// 取消拖曳，或沒有存成：全部回到原位，檔案不變。
    pub fn put_back(&mut self) {
        if self.drag.finish().is_some() {
            self.release_mouse();
        }
        self.leave.restart();
        self.fan.view.put_down(crate::events::now());
        self.dirty = true;
    }

    /// 只放開自己的；滑鼠可能已經歸別的視窗管了。
    fn release_mouse(&self) {
        unsafe {
            if GetCapture() == self.window {
                let _ = ReleaseCapture();
            }
        }
    }

    fn hover(&mut self, on: Option<usize>) {
        self.fan.view.hover(on, crate::events::now());
        self.dirty = true;
    }

    fn key(&mut self, key: VIRTUAL_KEY, repeated: bool) -> Vec<Outcome> {
        if self.fan.is_closing() {
            return Vec::new();
        }
        if key == VK_ESCAPE && self.escape_used {
            return Vec::new();
        }
        let held = self.key_down;
        let (shift, ctrl) = (held(VK_SHIFT), held(VK_CONTROL));
        let alt_or_windows = [VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(held);
        if let Some(index) = digit(key) {
            // 用快捷鍵展開時手指可能還按著數字，所以重複送出的不算。
            return if ctrl || alt_or_windows || repeated { Vec::new() } else { self.choose_with(index, shift) };
        }
        if key == VK_RETURN && ctrl && !shift && !alt_or_windows {
            return if repeated { Vec::new() } else { self.act(Fan::open_all) };
        }
        if key == VK_SPACE {
            // 重複送出的不算新按下的：可能是在別的視窗按住，焦點才移過來。
            if !repeated {
                self.space_pressed = !ctrl && !alt_or_windows;
            }
            return Vec::new();
        }
        let view = &mut self.fan.view;
        if let Some(to) = focus_key(key, shift, &mut self.leave) {
            view.move_focus(to);
            self.dirty = true;
            return Vec::new();
        }
        match key {
            VK_ESCAPE => self.collapse(),
            VK_RETURN => {
                if let Some(index) = view.focused() {
                    return self.choose(index);
                }
            }
            VK_APPS | VK_F10 if key == VK_APPS || shift => {
                if let Some(index) = view.focused() {
                    let (x, y, side) = view.area(index);
                    let (pixels, half) = (self.fan.frame.pixels, side / 2.0);
                    return vec![Outcome::Menu { index, x: pixels.x + (x + half) as i32, y: pixels.y + (y + half) as i32 }];
                }
            }
            _ => return Vec::new(),
        }
        self.dirty = true;
        Vec::new()
    }

    /// 有沒有新按下滑鼠鍵；同時記住按在哪裡，之後才知道是不是要從那裡拖東西過來。
    fn read_presses(&mut self) -> bool {
        let pressed = self.presses.poll();
        if pressed {
            self.hold.pressed(self.presses.pressed_only_left(), &(self.under)().class);
        }
        pressed
    }

    /// 使用者去了別的地方：按在桌面或檔案總管上時先不收，其他的立刻收。
    fn dismiss_or_hold(&mut self) -> Vec<Outcome> {
        if self.fan.is_closing() || !self.hold.begin(self.presses.is_left_down()) {
            return self.dismiss();
        }
        self.show_zone();
        Vec::new()
    }

    fn show_zone(&mut self) {
        self.dirty |= self.fan.view.set_drop_zone(self.hold.zone());
    }

    /// 檔案拖到視窗上、離開或放下。
    pub fn dragged(&mut self, drag: Drag) -> Vec<Outcome> {
        if self.fan.is_closing() {
            return Vec::new();
        }
        let mut outcomes = Vec::new();
        match drag {
            Drag::Entered { landing, at } | Drag::Moved { landing, at } => {
                self.hold.entered(usize::from(landing.is_accepted()));
                // 結果沒變就只移動，不用每次都重讀語言。
                let same = self.said.take().filter(|(before, ..)| *before == landing);
                let text = same.map_or_else(|| self.explain(landing), |(_, text, _)| text);
                self.said = Some((landing, text, at));
            }
            Drag::Left => {
                self.said = None;
                self.read_presses();
                if self.hold.left(self.presses.is_left_down()) {
                    self.collapse();
                    return Vec::new();
                }
            }
            Drag::Dropped { landing, files } => {
                self.said = None;
                self.hold.finish();
                // 群組留著，而前景還是桌面：當成從來沒有拿到焦點，之後在別處按下才收合。
                self.had_foreground = false;
                self.leave.restart();
                match landing {
                    _ if files.is_empty() => {}
                    Landing::Group(_) => outcomes.push(Outcome::Add(files)),
                    Landing::App(index) => {
                        if let Some(opener) = self.fan.opener(index).cloned() {
                            let name = self.fan.group.items[index].name.clone();
                            self.collapse();
                            return vec![Outcome::Open { name, opener, files }];
                        }
                    }
                }
            }
        }
        self.show_zone();
        outcomes
    }

    /// 在這裡放開會怎樣。
    fn explain(&self, landing: Landing) -> String {
        let texts = Texts::reload();
        match landing {
            Landing::App(index) => texts.open_with(&self.fan.group.items[index].name),
            Landing::Group(Offer::Add) => texts.drop_into_group(&self.fan.group.name),
            Landing::Group(Offer::NoFiles) => texts.only_files(),
            Landing::Group(Offer::AlreadyThere) => texts.already_in_group(),
            Landing::Group(Offer::Full) => texts.group_is_full(MAX_ITEMS as i32),
        }
    }

    /// 游標旁現在要說的話。
    pub fn said(&self) -> Option<Said> {
        if self.fan.is_closing() {
            return None;
        }
        let theme = self.fan.theme();
        if let Some(carrying) = self.drag.carrying() {
            let held = Held { icon: self.fan.icon(carrying.index).clone(), style: self.fan.settings().style };
            return Some(Said { text: carrying.text().into(), at: carrying.at, theme, held: Some(held) });
        }
        let (_, text, at) = self.said.as_ref()?;
        Some(Said { text: text.clone(), at: *at, theme, held: None })
    }

    /// 選單關閉後，它開著時按過的滑鼠鍵都不算；滑鼠可能停在選單上，等它動過才看有沒有離開。
    pub fn forget_presses(&mut self) {
        self.read_presses();
        self.leave.wait_for_move();
        self.drag.press(None, (0, 0));
    }

    /// 沒拿到焦點就不會收到失焦通知，要自己看滑鼠有沒有按在外面；選單開著時略過的失焦也在這裡補上。
    /// 停留提示與滑鼠離開後的收合也在這裡。
    pub fn poll(&mut self, menu_open: bool) -> Vec<Outcome> {
        let foreground = match unsafe { GetForegroundWindow() } {
            window if window == self.window => Foreground::Own,
            window if window.is_invalid() => Foreground::Nothing,
            _ => Foreground::Other,
        };
        self.poll_at(foreground, menu_open, crate::events::now())
    }

    fn poll_at(&mut self, foreground: Foreground, menu_open: bool, now: f64) -> Vec<Outcome> {
        if self.fan.is_closing() {
            return Vec::new();
        }
        self.dirty |= self.fan.view.update_hint(now);
        let pressed = self.read_presses();
        if self.drag.carrying().is_some() {
            return self.poll_carrying(foreground);
        }
        // 每次檢查之前都先處理完按鍵訊息，所以放開之後不會再收到同一次的。
        self.escape_used = self.escape_used && (self.escape)() != 0;
        if self.hold.is_holding() && !menu_open {
            self.leave.restart();
            let under = (self.under)();
            let over = under.window == self.window.0 as isize;
            if self.hold.poll(now, self.presses.is_left_down(), pressed && !under.is_own, over) {
                self.collapse();
            }
            return Vec::new();
        }
        self.had_foreground |= foreground == Foreground::Own;
        let left = self.check_leave(foreground, menu_open, pressed, now);
        let pressed_outside = pressed && !menu_open && foreground != Foreground::Own && !(self.under)().is_own;
        match decide(foreground, self.had_foreground, menu_open, pressed_outside, left) {
            Decision::Stay => Vec::new(),
            Decision::Collapse => {
                self.collapse();
                Vec::new()
            }
            Decision::Dismiss => self.dismiss_or_hold(),
        }
    }

    /// 拿著圖示時只看 Esc 與焦點：滑鼠離開多久都不收合。
    fn poll_carrying(&mut self, foreground: Foreground) -> Vec<Outcome> {
        self.leave.restart();
        self.had_foreground |= foreground == Foreground::Own;
        if (self.escape)() != 0 {
            self.escape_used = true;
            self.put_back();
        } else if self.had_foreground && foreground == Foreground::Other {
            self.put_back();
            return self.dismiss_or_hold();
        }
        Vec::new()
    }

    /// 滑鼠是不是離開得夠久了；pressed 是上次檢查之後按過滑鼠鍵。
    fn check_leave(&mut self, foreground: Foreground, menu_open: bool, pressed: bool, now: f64) -> bool {
        if menu_open {
            self.leave.wait_for_move();
            return false;
        }
        if is_switching(foreground, self.had_foreground) {
            // 這時不會收合，問了會用掉只有一次的回報；前景恢復後重新算。
            self.leave.restart();
            return false;
        }
        self.leave.poll(now, pressed || self.presses.is_down())
    }
}

/// 現在的前景視窗是誰。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foreground {
    Own,
    Other,
    Nothing,
}

/// 一次 poll 之後要做的事；Dismiss 是因為使用者去了別的地方，Collapse 和按 Esc 相同。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Stay,
    Collapse,
    Dismiss,
}

/// 切換視窗的瞬間會沒有前景視窗，等下一次再判斷。
fn is_switching(foreground: Foreground, had_foreground: bool) -> bool {
    had_foreground && foreground == Foreground::Nothing
}

/// left 是滑鼠離開得夠久了。
fn decide(foreground: Foreground, had_foreground: bool, menu_open: bool, pressed_outside: bool, left: bool) -> Decision {
    if menu_open {
        return Decision::Stay;
    }
    let lost = had_foreground && foreground == Foreground::Other;
    if lost || pressed_outside && foreground != Foreground::Own {
        return Decision::Dismiss;
    }
    if left && !is_switching(foreground, had_foreground) { Decision::Collapse } else { Decision::Stay }
}

/// 同 focus_move；用鍵盤移動焦點之後，滑鼠要動過才算離開。
fn focus_key(key: VIRTUAL_KEY, shift: bool, leave: &mut LeaveWatch) -> Option<Move> {
    let to = focus_move(key, shift);
    if to.is_some() {
        leave.wait_for_move();
    }
    to
}

/// 數字鍵選第幾個項目，從 0 起算：1 到 9 是前九個，0 是第十個；包括數字鍵盤。
fn digit(key: VIRTUAL_KEY) -> Option<usize> {
    let number = match key.0 {
        code @ 0x30..=0x39 => code - VK_0.0,
        code @ 0x60..=0x69 => code - VK_NUMPAD0.0,
        _ => return None,
    };
    Some((number as usize + 9) % 10)
}

/// 這個鍵怎麼移動焦點；不是移動焦點的鍵是 None。
fn focus_move(key: VIRTUAL_KEY, shift: bool) -> Option<Move> {
    match key {
        VK_LEFT => Some(Move::Item(-1)),
        VK_RIGHT => Some(Move::Item(1)),
        VK_TAB => Some(Move::Item(if shift { -1 } else { 1 })),
        VK_UP => Some(Move::Row(-1)),
        VK_DOWN => Some(Move::Row(1)),
        _ => None,
    }
}

impl Drop for FanWindow {
    fn drop(&mut self) {
        self.save_traces();
        // 要在視窗還在時取消登記。
        self.drops = None;
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// 給輔助工具讀的狀態：沒有開著是空的，兩個以上的視窗連數量一起說。
fn status(texts: Texts, windows: usize) -> String {
    match windows {
        0 => String::new(),
        1 => texts.running(),
        more => texts.running_windows(more.min(i32::MAX as usize) as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::mpsc::channel;
    use taskbarpop_core::backups::DayBackup;
    use taskbarpop_core::config::Item;
    use taskbarpop_core::document::GroupDocument;
    use taskbarpop_core::language::{Language, LanguageChoice};
    use taskbarpop_core::layout::Point;
    use taskbarpop_core::settings::Settings;
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_pop::frame::Screen;
    use taskbarpop_pop::raster::Bitmap;
    use taskbarpop_pop::theme::Theme;
    use taskbarpop_pop::view::DropZone;
    use taskbarpop_shell::com::Ole;
    use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE};
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

    use crate::drop_target::{self, tests as drops};
    use crate::save;

    #[test]
    fn arrow_keys_and_tab_move_the_focus_and_other_keys_do_not() {
        for shift in [false, true] {
            let moves = [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN].map(|key| focus_move(key, shift));
            assert_eq!(moves, [Some(Move::Item(-1)), Some(Move::Item(1)), Some(Move::Row(-1)), Some(Move::Row(1))]);
            assert_eq!([VK_ESCAPE, VK_RETURN, VK_SPACE, VK_F10].map(|key| focus_move(key, shift)), [None; 4]);
        }
        assert_eq!([false, true].map(|shift| focus_move(VK_TAB, shift)), [Some(Move::Item(1)), Some(Move::Item(-1))]);
    }

    #[test]
    fn only_keys_that_move_the_focus_pause_leaving() {
        thread_local!(static CURSOR: Cell<Point> = const { Cell::new(Point { x: 0.0, y: 0.0 }) });
        fn cursor() -> Point {
            CURSOR.get()
        }
        let area = Rect { left: 0.0, top: 0.0, right: 10.0, bottom: 10.0 };
        // 離開 0.25 秒時按這個鍵，滑鼠不再動；回傳 0.5 秒時收不收。
        let leaves = |key, shift| {
            let mut leave = LeaveWatch::new(true, [area, area], cursor);
            CURSOR.set(Point::new(5.0, 5.0));
            assert!(!leave.poll(1.0, false));
            CURSOR.set(Point::new(50.0, 5.0));
            assert!(!leave.poll(2.0, false));
            assert!(!leave.poll(2.25, false));
            assert_eq!(focus_key(key, shift, &mut leave), focus_move(key, shift));
            leave.poll(2.5, false)
        };
        for shift in [false, true] {
            assert_eq!([VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_TAB].map(|key| leaves(key, shift)), [false; 5]);
            assert_eq!([VK_ESCAPE, VK_RETURN, VK_SPACE, VK_F10, VK_SHIFT, VK_A].map(|key| leaves(key, shift)), [true; 6]);
        }
    }

    unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// 兩個項目的視窗，只建立、不顯示。
    fn hidden_window(settings: Settings) -> FanWindow {
        let items = ["甲", "乙"].map(|name| Item::app(name, name)).to_vec();
        window_of(Group { id: "dev".into(), name: "開發".into(), items, icon: None }, settings)
    }

    fn window_of(group: Group, settings: Settings) -> FanWindow {
        window_with(group, settings, false)
    }

    fn window_with(group: Group, settings: Settings, animate: bool) -> FanWindow {
        let class = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: CLASS, ..Default::default() };
        // 已經註冊過時會失敗，沿用就好。
        unsafe { RegisterClassW(&class) };
        let bounds = Rect { left: 0.0, top: 0.0, right: 2560.0, bottom: 1440.0 };
        let screen = Screen { bounds, work: Rect { bottom: 1392.0, ..bounds }, scale: 1.0, refresh_ms: 8.33 };
        let anchor = Anchor::from_screen(screen);
        let count = group.items.len();
        let icon = Arc::new(Icon { image: Bitmap::new(96, 96), pale: false });
        let frame = Frame::compute(settings.layout, count, &anchor);
        let fan = Fan::new(group, vec![icon; count], settings, Theme { light: false, accent: 0xFF0067C0 }, frame, animate);
        let poster = Poster::new(std::sync::mpsc::channel().0, HWND::default());
        FanWindow::new(1, fan, anchor, poster, 0.0, 0.0, None).unwrap()
    }

    #[test]
    fn focus_moved_by_assistive_technology_pauses_leaving() {
        thread_local!(static CURSOR: Cell<Point> = const { Cell::new(Point { x: 0.0, y: 0.0 }) });
        fn cursor() -> Point {
            CURSOR.get()
        }
        let area = Rect { left: 0.0, top: 0.0, right: 10.0, bottom: 10.0 };
        // 離開 0.25 秒時移動焦點；沒有第 2 個項目，焦點沒有移動就照常收合。
        for (index, focused, leaves) in [(1, Some(1), false), (2, None, true)] {
            let mut window = hidden_window(Settings::default());
            window.leave = LeaveWatch::new(true, [area, area], cursor);
            CURSOR.set(Point::new(5.0, 5.0));
            assert!(!window.leave.poll(1.0, false));
            CURSOR.set(Point::new(50.0, 5.0));
            assert!(!window.leave.poll(2.0, false));
            assert!(!window.leave.poll(2.25, false));
            window.focus(index);
            assert_eq!(window.fan.view.focused(), focused);
            assert_eq!(window.leave.poll(2.5, false), leaves, "{index}");
            if !leaves {
                // 滑鼠動過之後重新算。
                assert!(!window.leave.poll(12.5, false));
                CURSOR.set(Point::new(51.0, 5.0));
                assert!(!window.leave.poll(13.0, false));
                assert!(window.leave.poll(13.5, false));
            }
        }
    }

    thread_local! {
        static POINTER: Cell<Point> = const { Cell::new(Point { x: 0.0, y: 0.0 }) };
        static BUTTON: Cell<i16> = const { Cell::new(0) };
    }

    /// 離展開的視窗與工作列按鈕都很遠的兩個位置。
    const AWAY: Point = Point { x: 10.0, y: 10.0 };
    const FARTHER: Point = Point { x: 11.0, y: 10.0 };

    /// 滑鼠位置與按鍵都是假的、滑鼠在視窗裡的視窗；button 是建立時滑鼠鍵的狀態。
    fn watched_window(collapse_on_leave: CollapseOnLeave, button: i16) -> FanWindow {
        let mut window = hidden_window(Settings { collapse_on_leave, ..Default::default() });
        let pixels = window.fan.frame.pixels;
        POINTER.set(Point::new((pixels.x + pixels.width / 2) as f64, (pixels.y + pixels.height / 2) as f64));
        BUTTON.set(button);
        window.leave.read_from(|| POINTER.get());
        window.presses = PressWatch::new(|_| BUTTON.get());
        window
    }

    /// 照常駐程式的方式一直問，直到收合或過了 seconds 秒；回傳過了幾秒收合。
    fn poll_for(window: &mut FanWindow, menu_open: bool, seconds: f64) -> Option<f64> {
        let start = crate::events::now();
        loop {
            // 和按 Esc 一樣，自己收合，沒有要別人做的事。
            assert_eq!(window.poll(menu_open), []);
            let elapsed = crate::events::now() - start;
            if window.fan.is_closing() {
                return Some(elapsed);
            }
            if elapsed >= seconds {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// 時限內收合，而且不早於半秒。
    fn assert_leaves(window: &mut FanWindow) {
        let elapsed = poll_for(window, false, 10.0).expect("10 秒內要收合");
        assert!(elapsed >= 0.5, "{elapsed}");
    }

    #[test]
    fn polling_collapses_after_leaving_only_when_turned_on() {
        for setting in [CollapseOnLeave::On, CollapseOnLeave::Off] {
            let mut window = watched_window(setting, 0);
            assert_eq!(poll_for(&mut window, false, 0.0), None);
            POINTER.set(AWAY);
            match setting {
                CollapseOnLeave::On => assert_leaves(&mut window),
                CollapseOnLeave::Off => assert_eq!(poll_for(&mut window, false, 0.8), None),
            }
        }
    }

    #[test]
    fn polling_waits_for_the_pointer_to_move_after_a_menu() {
        let mut window = watched_window(CollapseOnLeave::On, 0);
        assert_eq!(poll_for(&mut window, false, 0.0), None);
        POINTER.set(AWAY);
        assert_eq!(poll_for(&mut window, true, 0.8), None);
        window.forget_presses();
        assert_eq!(poll_for(&mut window, false, 0.8), None);
        POINTER.set(FARTHER);
        assert_leaves(&mut window);
    }

    #[test]
    fn polling_takes_the_held_button_from_the_press_watch() {
        // 建立時就按著，不算新按下。
        let mut window = watched_window(CollapseOnLeave::On, i16::MIN);
        assert_eq!(poll_for(&mut window, false, 0.0), None);
        POINTER.set(AWAY);
        assert_eq!(poll_for(&mut window, false, 0.8), None);
        BUTTON.set(0);
        assert_leaves(&mut window);
    }

    #[test]
    fn switching_windows_starts_leaving_over() {
        use Foreground::*;
        // 沒有前景視窗的時間點；之後第 4 秒恢復，滑鼠一直停在同一個地方。
        for gaps in [&[3.75][..], &[2.25, 2.5, 3.0, 3.75]] {
            let mut window = watched_window(CollapseOnLeave::On, 0);
            window.had_foreground = true;
            assert!(!window.check_leave(Own, false, false, 1.0));
            POINTER.set(AWAY);
            let left = if gaps.len() == 1 { 3.5 } else { 2.0 };
            assert!(!window.check_leave(Own, false, false, left));
            for &now in gaps {
                assert!(!window.check_leave(Nothing, false, false, now), "{now}");
            }
            let reports = [4.0, 4.25, 4.375, 4.5].map(|now| window.check_leave(Own, false, false, now));
            assert_eq!(reports, [false, false, false, true], "{gaps:?}");
        }
    }

    #[test]
    fn leaving_collapses_only_while_nothing_else_decides() {
        use Decision::*;
        use Foreground::*;
        // 現在的前景、曾是前景、按在外面 → 滑鼠沒離開時、離開時。選單沒有開著。
        for (foreground, had, pressed, staying, left) in [
            (Own, false, false, Stay, Collapse),
            (Own, false, true, Stay, Collapse),
            (Own, true, false, Stay, Collapse),
            (Own, true, true, Stay, Collapse),
            (Other, false, false, Stay, Collapse),
            (Other, false, true, Dismiss, Dismiss),
            (Other, true, false, Dismiss, Dismiss),
            (Other, true, true, Dismiss, Dismiss),
            (Nothing, false, false, Stay, Collapse),
            (Nothing, false, true, Dismiss, Dismiss),
            (Nothing, true, false, Stay, Stay),
            (Nothing, true, true, Dismiss, Dismiss),
        ] {
            let when = format!("{foreground:?} {had} {pressed}");
            assert_eq!(decide(foreground, had, false, pressed, false), staying, "{when}");
            assert_eq!(decide(foreground, had, false, pressed, true), left, "{when}");
            assert_eq!([false, true].map(|left| decide(foreground, had, true, pressed, left)), [Stay; 2], "{when}");
            // 2.3 的判斷；關閉設定時 left 永遠是 false。
            for menu_open in [false, true] {
                let before = foreground != Own && !menu_open && (had && foreground != Nothing || pressed);
                let expected = if before { Dismiss } else { Stay };
                assert_eq!(decide(foreground, had, menu_open, pressed, false), expected, "{when} {menu_open}");
            }
        }
    }

    thread_local! {
        /// 左、右、中鍵的狀態。
        static BUTTONS: Cell<[i16; 3]> = const { Cell::new([0; 3]) };
        /// 滑鼠下方的視窗與它的最上層類別。
        static UNDER: Cell<(isize, &str)> = const { Cell::new((0, "")) };
    }

    const DOWN: i16 = i16::MIN;
    /// 別人的視窗。
    const OTHERS: isize = -1;

    /// 曾經拿到焦點、按鍵與滑鼠下方的視窗都是假的視窗。
    fn focused_window() -> FanWindow {
        let mut window = hidden_window(Settings::default());
        window.had_foreground = true;
        with_fake_mouse(&mut window);
        window
    }

    fn with_fake_mouse(window: &mut FanWindow) {
        BUTTONS.set([0; 3]);
        UNDER.set((OTHERS, ""));
        window.presses = PressWatch::new(|button| BUTTONS.get()[[1, 2, 4].iter().position(|&b| b == button).unwrap()]);
        window.under = || {
            let (window, class) = UNDER.get();
            Under { window, is_own: window != OTHERS, class: class.into() }
        };
    }

    /// 在 class 上按下 buttons，並用兩種方式之一得知失焦：視窗訊息，或定期檢查。
    fn press(window: &mut FanWindow, class: &'static str, buttons: [i16; 3], by_message: bool) -> Vec<Outcome> {
        UNDER.set((OTHERS, class));
        BUTTONS.set(buttons);
        if by_message {
            window.message(WM_ACTIVATE, WPARAM(WA_INACTIVE as usize), LPARAM(0), false)
        } else {
            window.poll_at(Foreground::Other, false, 1.0)
        }
    }

    /// 之後在 now 檢查一次，回傳是不是已經在收合。
    fn closes_at(window: &mut FanWindow, now: f64) -> bool {
        assert_eq!(window.poll_at(Foreground::Other, false, now), []);
        window.fan.is_closing()
    }

    #[test]
    fn pressing_the_desktop_or_explorer_collapses_on_release() {
        for by_message in [true, false] {
            for had_foreground in [true, false] {
                for class in ["Progman", "WorkerW", "CabinetWClass"] {
                    let when = format!("{class} {by_message} {had_foreground}");
                    let mut window = focused_window();
                    window.had_foreground = had_foreground;
                    assert_eq!(press(&mut window, class, [DOWN, 0, 0], by_message), [], "{when}");
                    assert!(!closes_at(&mut window, 1.1) && !closes_at(&mut window, 60.0), "{when}");
                    assert_eq!(window.fan.view.drop_zone(), DropZone::Ready, "{when}");
                    BUTTONS.set([0; 3]);
                    assert!(closes_at(&mut window, 60.1), "{when}");
                }
            }
        }
    }

    #[test]
    fn pressing_anything_else_collapses_at_once() {
        for by_message in [true, false] {
            for (class, buttons) in [
                ("Chrome_WidgetWin_1", [DOWN, 0, 0]),
                ("Shell_TrayWnd", [DOWN, 0, 0]),
                ("Progman", [0, DOWN, 0]),
                ("CabinetWClass", [0, 0, DOWN]),
                ("Progman", [DOWN, DOWN, 0]),
                // 按了又放開，不用再等。
                ("Progman", [1, 0, 0]),
            ] {
                let mut window = focused_window();
                assert_eq!(press(&mut window, class, buttons, by_message), [Outcome::Dismissed], "{class} {buttons:?} {by_message}");
                assert!(window.fan.is_closing());
            }
        }
    }

    #[test]
    fn a_press_seen_before_losing_the_focus_still_holds() {
        let mut window = focused_window();
        UNDER.set((OTHERS, "Progman"));
        BUTTONS.set([DOWN, 0, 0]);
        assert_eq!(window.poll_at(Foreground::Own, false, 1.0), []);
        assert!(!window.hold.is_holding());
        // 失焦通知到的時候滑鼠已經移到別的視窗上，仍然算按在桌面。
        assert_eq!(press(&mut window, "Chrome_WidgetWin_1", [DOWN, 0, 0], true), []);
        assert!(window.hold.is_holding() && !window.fan.is_closing());
    }

    const ENTERED: Drag = Drag::Entered { landing: ADD, at: (100, 200) };
    const ADD: Landing = Landing::Group(Offer::Add);

    /// 從桌面拖了一個檔案到視窗上，還沒放開。
    fn dragged_over() -> FanWindow {
        let mut window = focused_window();
        assert_eq!(press(&mut window, "Progman", [DOWN, 0, 0], true), []);
        UNDER.set((window.window.0 as isize, "TaskbarPop.Fan"));
        assert_eq!(window.dragged(ENTERED), []);
        assert_eq!(window.fan.view.drop_zone(), DropZone::Over);
        assert!(!closes_at(&mut window, 5.0));
        window
    }

    #[test]
    fn released_over_us_waits_for_windows_but_not_forever() {
        let mut window = dragged_over();
        BUTTONS.set([0; 3]);
        assert!(!closes_at(&mut window, 10.0) && !closes_at(&mut window, 11.99));
        assert!(closes_at(&mut window, 12.0));

        // 等到 DragLeave 就收合。
        let mut window = dragged_over();
        BUTTONS.set([0; 3]);
        assert!(!closes_at(&mut window, 10.0));
        window.dragged(Drag::Left);
        assert!(window.fan.is_closing());

        // 還按著時離開：先不收，放開才收。
        let mut window = dragged_over();
        window.dragged(Drag::Left);
        assert_eq!(window.fan.view.drop_zone(), DropZone::Ready);
        UNDER.set((OTHERS, "Progman"));
        assert!(!closes_at(&mut window, 10.0));
        BUTTONS.set([0; 3]);
        assert!(closes_at(&mut window, 10.1));
    }

    #[test]
    fn after_a_drop_the_group_stays_until_the_next_press_elsewhere() {
        for released_first in [true, false] {
            let mut window = dragged_over();
            BUTTONS.set([0; 3]);
            if released_first {
                assert!(!closes_at(&mut window, 10.0));
            }
            assert_eq!(window.dragged(Drag::Dropped { landing: ADD, files: vec!["甲.txt".into()] }), [Outcome::Add(vec!["甲.txt".into()])]);
            assert_eq!(window.fan.view.drop_zone(), DropZone::Off);
            assert!(!closes_at(&mut window, 10.1) && !closes_at(&mut window, 100.0), "{released_first}");
            assert_eq!(press(&mut window, "Shell_TrayWnd", [DOWN, 0, 0], false), [Outcome::Dismissed]);
        }
    }

    #[test]
    fn label_says_what_dropping_would_do_until_the_drag_ends() {
        let said = |window: &FanWindow| window.said().map(|said| (said.text, said.at));
        for (offer, text, zone) in [
            (Offer::Add, "加入「開發」", DropZone::Over),
            (Offer::NoFiles, "只能放檔案、捷徑或資料夾", DropZone::Off),
            (Offer::AlreadyThere, "這些已經在群組裡了。", DropZone::Off),
            (Offer::Full, &Texts(Language::ZhHant).group_is_full(12), DropZone::Off),
        ] {
            let mut window = focused_window();
            assert_eq!(said(&window), None);
            let landing = Landing::Group(offer);
            window.dragged(Drag::Entered { landing, at: (100, 200) });
            assert_eq!((said(&window), window.fan.view.drop_zone()), (Some((text.into(), (100, 200))), zone));
            window.dragged(Drag::Moved { landing, at: (101, 199) });
            assert_eq!(said(&window), Some((text.into(), (101, 199))));
            window.dragged(Drag::Left);
            assert_eq!(said(&window), None);
        }
        // 放下、不接受時的放下與收合之後都不說了。
        for paths in [vec!["甲.txt".to_string()], Vec::new()] {
            let mut window = dragged_over();
            let expected = if paths.is_empty() { vec![] } else { vec![Outcome::Add(paths.clone())] };
            assert_eq!(window.dragged(Drag::Dropped { landing: ADD, files: paths }), expected);
            assert_eq!(said(&window), None);
        }
        let mut window = dragged_over();
        window.collapse();
        assert_eq!(said(&window), None);
        assert_eq!(window.dragged(Drag::Dropped { landing: ADD, files: vec!["甲.txt".into()] }), [], "已經在收合");
    }

    const PROGRAM: &str = r"C:\P\A.exe";

    /// 三個項目：甲是有執行檔的 App，乙不是 App，丙是商店 App。
    /// known 是已經查好身分；admin 是丙設成永遠以系統管理員身分執行。
    fn window_with_apps(known: bool, admin: bool) -> FanWindow {
        let items = vec![Item::app("甲", "甲"), Item::app("乙", "乙"), Item { admin, ..Item::app("丙", "丙") }];
        let mut window = window_of(Group { id: "dev".into(), name: "開發".into(), items: items.clone(), icon: None }, Settings::default());
        with_fake_mouse(&mut window);
        if known {
            let openers = [(items[0].clone(), Opener::Program(PROGRAM.into())), (items[2].clone(), Opener::Store("丙!App".into()))];
            window.fan.set_openers(openers.into());
            // 常駐程式也是這樣換上查到的結果。
            window.redraw();
            window.frame(1.0);
        }
        window
    }

    /// 項目中心往右 dx 的位置，螢幕上的像素。
    fn beside(window: &FanWindow, index: usize, dx: f64) -> POINTL {
        let (frame, center) = (&window.fan.frame, window.fan.frame.centers[index]);
        POINTL { x: frame.pixels.x + (center.x + dx).round() as i32, y: frame.pixels.y + center.y.round() as i32 }
    }

    #[test]
    fn documents_dropped_on_an_app_open_with_it_and_the_group_collapses() {
        let _ole = Ole::enter();
        let temp = TempFolder::new();
        std::fs::create_dir(temp.file("資料夾")).unwrap();
        drops::create(&temp, &["甲.png", "乙.txt", "丙.lnk", "丁.url", "戊.exe"]);
        let paths = |names: &[&str]| names.iter().map(|name| temp.file(name)).collect::<Vec<_>>();
        let (documents, texts) = (paths(&["甲.png", "乙.txt"]), Texts(Language::ZhHant));
        let program = |files| Outcome::Open { name: "甲".into(), opener: Opener::Program(PROGRAM.into()), files };
        let store = |files| Outcome::Open { name: "丙".into(), opener: Opener::Store("丙!App".into()), files };
        type Expected<'a> = &'a dyn Fn(Vec<String>) -> Outcome;
        let into_group = Outcome::Add;
        for (known, admin, index, dx, files, expected, said) in [
            (true, false, 0, 0.0, documents.clone(), &program as Expected, texts.open_with("甲")),
            (true, false, 0, 26.0, documents.clone(), &program, texts.open_with("甲")),
            (true, false, 2, 0.0, documents.clone(), &store, texts.open_with("丙")),
            // 圓形範圍的外面是空位。
            (true, false, 2, 31.0, documents.clone(), &into_group, "加入「開發」".into()),
            // 不是 App、還沒查好、永遠以系統管理員身分執行。
            (true, false, 1, 0.0, documents.clone(), &into_group, "加入「開發」".into()),
            (false, false, 0, 0.0, documents.clone(), &into_group, "加入「開發」".into()),
            (true, true, 2, 0.0, documents.clone(), &into_group, "加入「開發」".into()),
            // 捷徑、程式與資料夾，或混在一起的。
            (true, false, 0, 0.0, paths(&["丙.lnk"]), &into_group, "加入「開發」".into()),
            (true, false, 0, 0.0, paths(&["丁.url"]), &into_group, "加入「開發」".into()),
            (true, false, 0, 0.0, paths(&["戊.exe"]), &into_group, "加入「開發」".into()),
            (true, false, 0, 0.0, paths(&["資料夾"]), &into_group, "加入「開發」".into()),
            (true, false, 0, 0.0, paths(&["甲.png", "丙.lnk"]), &into_group, "加入「開發」".into()),
        ] {
            let mut window = window_with_apps(known, admin);
            let when = format!("{known} {admin} {index} {dx} {files:?}");
            let (sender, events) = channel();
            let poster = Poster::new(sender, HWND::default());
            let target = drop_target::target(window.window, &window.fan.group.items, window.spots.clone(), poster, None);
            let (keys, at, data, mut effect) = (MODIFIERKEYS_FLAGS(1), beside(&window, index, dx), drops::data(&files), drops::EVERY);
            unsafe { target.DragEnter(&data, keys, at, &mut effect) }.unwrap();
            for (_, drag) in drops::drags(&events) {
                assert_eq!(window.dragged(drag), []);
            }
            assert_eq!(window.said().map(|said| said.text), Some(said), "{when}");
            assert_eq!((window.fan.view.drop_zone(), window.fan.is_closing()), (DropZone::Over, false), "{when}");

            let mut effect = drops::EVERY;
            unsafe { target.Drop(&data, keys, at, &mut effect) }.unwrap();
            assert_eq!(effect, DROPEFFECT_LINK, "{when}");
            let outcomes: Vec<Outcome> = drops::drags(&events).into_iter().flat_map(|(_, drag)| window.dragged(drag)).collect();
            let expected = expected(files.iter().map(|file| drops::text(file)).collect());
            let opens = matches!(expected, Outcome::Open { .. });
            assert_eq!(outcomes, [expected], "{when}");
            // 開啟後收合，加入後留著。
            assert_eq!((window.fan.is_closing(), window.said()), (opens, None), "{when}");
        }
    }

    /// 對接收拖曳的那一端直接送檔案，回傳每一步的回答與視窗要別人做的事。
    fn drop_on(window: &mut FanWindow, files: &[std::path::PathBuf], allowed: DROPEFFECT) -> ([DROPEFFECT; 3], Vec<Outcome>) {
        let (sender, events) = channel();
        let poster = Poster::new(sender, HWND::default());
        let target = drop_target::target(window.window, &window.fan.group.items, window.spots.clone(), poster, None);
        let (keys, at, data, mut effects) = (MODIFIERKEYS_FLAGS(1), POINTL { x: 10, y: 20 }, drops::data(files), [allowed; 3]);
        unsafe {
            target.DragEnter(&data, keys, at, &mut effects[0]).unwrap();
            target.DragOver(keys, at, &mut effects[1]).unwrap();
            // 不接受時 Windows 不會呼叫 Drop，而是 DragLeave。
            if effects[1] == DROPEFFECT_NONE {
                target.DragLeave().unwrap();
                effects[2] = DROPEFFECT_NONE;
            } else {
                target.Drop(&data, keys, at, &mut effects[2]).unwrap();
            }
        }
        let outcomes = drops::drags(&events).into_iter().flat_map(|(_, drag)| window.dragged(drag)).collect();
        (effects, outcomes)
    }

    #[test]
    fn files_dropped_from_the_desktop_are_saved_and_shown_without_taking_the_focus() {
        let _ole = Ole::enter();
        for (allowed, answer) in [(drops::EVERY, DROPEFFECT_LINK), (DROPEFFECT_COPY | DROPEFFECT_MOVE, DROPEFFECT_COPY)] {
            let temp = TempFolder::new();
            let files = drops::create(&temp, &["丙.txt", "丁.b.txt"]);
            let groups = temp.file("groups.json");
            std::fs::write(&groups, r#"{"groups":[{"id":"dev","name":"開發","items":[{"appId":"甲"},{"appId":"乙","mine":2.0}]}]}"#).unwrap();
            let mut window = window_of(GroupDocument::load(&groups).group("dev").unwrap(), Settings::default());
            window.had_foreground = true;
            with_fake_mouse(&mut window);
            assert_eq!(press(&mut window, "CabinetWClass", [DOWN, 0, 0], true), []);

            let (effects, outcomes) = drop_on(&mut window, &files, allowed);
            BUTTONS.set([0; 3]);
            assert_eq!(effects, [answer; 3]);
            let [Outcome::Add(paths)] = &outcomes[..] else { panic!("{outcomes:?}") };
            let log = |error: &std::io::Error| panic!("{error}");
            let added = save::add(&groups, &window.fan.shown_group(), paths, &mut DayBackup::default(), log).unwrap();
            let names = |group: &Group| group.items.iter().map(|item| item.name.clone()).collect::<Vec<_>>();
            assert_eq!(names(&added.group), ["甲", "乙", "丙", "丁.b"]);
            assert_eq!(GroupDocument::load(&groups).group("dev"), Some(added.group.clone()));
            assert!(std::fs::read_to_string(&groups).unwrap().contains("2.0"));
            assert!(files.iter().all(|file| std::fs::read_to_string(file).unwrap() == file.file_name().unwrap().to_str().unwrap()));

            let poster = Poster::new(channel().0, HWND::default());
            let mut new = window.replaced(2, added.group.clone(), poster).unwrap();
            drop(window);
            with_fake_mouse(&mut new);
            assert_eq!((new.number, new.fan.phase(), &new.fan.group), (2, Phase::Open, &added.group));
            assert_eq!(new.fan.frame.centers.len(), 4);
            // 前景仍是檔案總管：不收合，直到在別處按下。
            assert!(!closes_at(&mut new, 10.0) && !closes_at(&mut new, 100.0));
            assert_eq!(press(&mut new, "Shell_TrayWnd", [DOWN, 0, 0], false), [Outcome::Dismissed]);
        }
    }

    #[test]
    fn refused_drags_change_nothing() {
        let _ole = Ole::enter();
        let temp = TempFolder::new();
        let files = drops::create(&temp, &["甲.txt"]);
        let there = Item::path("x", &drops::text(&files[0]));
        let full = (0..12).map(|i| Item::app("x", &i.to_string())).collect();
        for (items, dragged) in [(vec![there.clone()], &files[..]), (vec![there], &[]), (full, &files)] {
            let mut window = window_of(Group { id: "dev".into(), name: "開發".into(), items, icon: None }, Settings::default());
            with_fake_mouse(&mut window);
            assert_eq!(drop_on(&mut window, dragged, drops::EVERY), ([DROPEFFECT_NONE; 3], vec![]));
        }
    }

    const FIVE: [&str; 5] = ["甲", "乙", "丙", "丁", "戊"];
    const PUT_BACK: &str = "放回原位";
    const MOVE_HERE: &str = "移到這裡";

    thread_local! {
        static ESCAPE: Cell<i16> = const { Cell::new(0) };
        /// 按著的鍵。
        static HELD: Cell<&'static [VIRTUAL_KEY]> = const { Cell::new(&[]) };
        /// 顯示與取得焦點的紀錄；None 是取得焦點。
        static SHOWN: std::cell::RefCell<Vec<Option<SHOW_WINDOW_CMD>>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// 五個項目，拖曳門檻是 (5, 3)，滑鼠、按鍵與顯示都是假的。
    fn draggable(settings: Settings, animate: bool) -> FanWindow {
        let items = FIVE.map(|name| Item::app(name, name)).to_vec();
        with_fakes(window_with(Group { id: "dev".into(), name: "開發".into(), items, icon: None }, settings, animate))
    }

    fn with_fakes(mut window: FanWindow) -> FanWindow {
        with_fake_mouse(&mut window);
        ESCAPE.set(0);
        window.escape = || ESCAPE.get();
        HELD.set(&[]);
        window.key_down = |key| HELD.get().contains(&key);
        window.show = |_, how| SHOWN.with_borrow_mut(|shown| shown.push(Some(how)));
        window.take_focus = |_| SHOWN.with_borrow_mut(|shown| shown.push(None));
        window.drag.set_threshold((5, 3));
        window
    }

    /// 項目原本的位置，視窗裡的像素。
    fn slot(window: &FanWindow, index: usize) -> (i32, i32) {
        let center = window.fan.frame.centers[index];
        (center.x.round() as i32, center.y.round() as i32)
    }

    fn mouse(window: &mut FanWindow, message: u32, at: (i32, i32)) -> Vec<Outcome> {
        let held = if message == WM_LBUTTONUP { 0 } else { LEFT_HELD };
        window.message(message, WPARAM(held), LPARAM(((at.1 as i16 as u16 as isize) << 16) | at.0 as i16 as u16 as isize), false)
    }

    /// 按住第 from 個拖到 at，還沒放開。
    fn carry_to(window: &mut FanWindow, from: usize, at: (i32, i32)) {
        let start = slot(window, from);
        assert_eq!(mouse(window, WM_LBUTTONDOWN, start), []);
        assert_eq!(mouse(window, WM_MOUSEMOVE, at), []);
        assert_eq!(window.drag.carrying().map(|carrying| carrying.index), Some(from));
    }

    /// 每個項目現在在第幾個位置；在半路上的是 None。
    fn places(window: &FanWindow) -> Vec<Option<usize>> {
        let view = &window.fan.view;
        let at = |i| {
            let (left, top, side) = view.area(i);
            let (x, y) = (left + side / 2.0, top + side / 2.0);
            window.fan.frame.centers.iter().position(|c| (c.x - x).hypot(c.y - y) < 1e-6)
        };
        (0..view.len()).map(at).collect()
    }

    fn at_home() -> Vec<Option<usize>> {
        (0..5).map(Some).collect()
    }

    const FAR: (i32, i32) = (-900, -900);

    #[test]
    fn moving_no_farther_than_the_threshold_is_still_a_click() {
        for ((dx, dy), drags) in [((0, 0), false), ((5, 3), false), ((-5, -3), false), ((6, 0), true), ((0, -4), true)] {
            let mut window = draggable(Settings::default(), false);
            let (x, y) = slot(&window, 1);
            assert_eq!(mouse(&mut window, WM_LBUTTONDOWN, (x, y)), []);
            assert_eq!(mouse(&mut window, WM_MOUSEMOVE, (x + dx, y + dy)), []);
            assert_eq!((window.drag.carrying().is_some(), window.said().is_some()), (drags, drags), "{dx} {dy}");
            let outcomes = mouse(&mut window, WM_LBUTTONUP, (x + dx, y + dy));
            let chosen = Outcome::Do(Action::Choose { item: Item::app("乙", "乙"), window: None });
            assert_eq!(outcomes, if drags { vec![] } else { vec![chosen] }, "{dx} {dy}");
            assert_eq!(window.fan.is_closing(), !drags);
        }
        // 沒有按著左鍵的移動不算。
        let mut window = draggable(Settings::default(), false);
        let (start, end) = (slot(&window, 0), slot(&window, 2));
        mouse(&mut window, WM_LBUTTONDOWN, start);
        window.message(WM_MOUSEMOVE, WPARAM(0), LPARAM((end.1 << 16 | end.0) as isize), false);
        assert_eq!(window.drag.carrying(), None);
    }

    #[test]
    fn nothing_can_be_dragged_while_opening_or_collapsing() {
        for closing in [false, true] {
            let mut window = draggable(Settings::default(), true);
            let phase = if closing { Phase::Closing } else { Phase::Opening };
            if closing {
                window.collapse();
            }
            assert_eq!(window.fan.phase(), phase);
            // 動畫中的項目還在起點附近，按在它現在的位置上。
            let (left, top, side) = window.fan.view.area(0);
            let start = ((left + side / 2.0) as i32, (top + side / 2.0) as i32);
            window.drag.press(Some(0), start);
            mouse(&mut window, WM_MOUSEMOVE, (start.0 - 100, start.1 - 100));
            assert_eq!((window.drag.carrying(), window.said(), window.fan.phase()), (None, None, phase));
        }
    }

    #[test]
    fn dropping_in_another_place_asks_to_save_the_new_order() {
        use taskbarpop_core::settings::LayoutKind;
        for &layout in LayoutKind::ALL {
            let mut window = draggable(Settings { layout, ..Default::default() }, false);
            let there = slot(&window, 2);
            carry_to(&mut window, 0, there);
            let pixels = window.fan.frame.pixels;
            let said = window.said().unwrap();
            assert_eq!((said.text.as_str(), said.at), (MOVE_HERE, (pixels.x + there.0, pixels.y + there.1)));
            assert!(Arc::ptr_eq(&said.held.unwrap().icon, window.fan.icon(0)));
            assert_eq!(places(&window), [2, 0, 1, 3, 4].map(Some));
            // 拖到外面全部回去，再拖回來。
            mouse(&mut window, WM_MOUSEMOVE, FAR);
            assert_eq!((window.said().unwrap().text.as_str(), places(&window)), (PUT_BACK, at_home()));
            mouse(&mut window, WM_MOUSEMOVE, there);
            assert_eq!(mouse(&mut window, WM_LBUTTONUP, there), [Outcome::Reorder { from: 0, to: 2 }], "{layout:?}");
            assert_eq!((window.said(), window.fan.is_closing()), (None, false));
            // 存檔之前維持讓位後的樣子；沒有存成就回去。
            assert_eq!(places(&window), [2, 0, 1, 3, 4].map(Some));
            window.put_back();
            assert_eq!(places(&window), at_home());
        }
    }

    #[test]
    fn every_way_to_cancel_changes_nothing_and_puts_the_icons_back() {
        type Cancel = fn(&mut FanWindow) -> Vec<Outcome>;
        let cancels: [(&str, Cancel); 7] = [
            ("拖回原位", |window| {
                let home = slot(window, 0);
                mouse(window, WM_MOUSEMOVE, home);
                mouse(window, WM_LBUTTONUP, home)
            }),
            ("放在外面", |window| mouse(window, WM_LBUTTONUP, FAR)),
            ("有焦點時按 Esc", |window| {
                ESCAPE.set(DOWN);
                window.message(WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0), false)
            }),
            ("沒有焦點時按 Esc", |window| {
                ESCAPE.set(DOWN);
                window.poll_at(Foreground::Other, false, 1.0)
            }),
            ("很快按一下 Esc", |window| {
                ESCAPE.set(1);
                window.poll_at(Foreground::Other, false, 1.0)
            }),
            ("失去滑鼠控制", |window| {
                let _ = unsafe { ReleaseCapture() };
                window.message(WM_CAPTURECHANGED, WPARAM(0), LPARAM(0), false)
            }),
            ("左鍵不知道什麼時候放開了", |window| window.message(WM_MOUSEMOVE, WPARAM(0), LPARAM(0), false)),
        ];
        for (when, cancel) in cancels {
            for animate in [false, true] {
                let mut window = draggable(Settings::default(), animate);
                window.frame(0.0);
                window.frame(5.0);
                assert_eq!(window.fan.phase(), Phase::Open);
                let there = slot(&window, 2);
                carry_to(&mut window, 0, there);
                window.frame(crate::events::now() + 1.0);
                assert_eq!(places(&window), [2, 0, 1, 3, 4].map(Some), "{when}");

                assert_eq!(cancel(&mut window), [], "{when}");
                assert_eq!((window.drag.carrying(), window.said()), (None, None), "{when}");
                window.frame(crate::events::now() + 1.0);
                assert_eq!((places(&window), window.fan.is_closing()), (at_home(), false), "{when}");
                // 取消之後才放開左鍵，不會啟動 App。
                assert_eq!(mouse(&mut window, WM_LBUTTONUP, there), [], "{when}");
                assert!(!window.fan.is_closing(), "{when}");
            }
        }
    }

    #[test]
    fn escape_that_cancelled_a_drag_does_not_also_collapse() {
        for by_message in [true, false] {
            let mut window = draggable(Settings::default(), false);
            window.had_foreground = true;
            let escape = |window: &mut FanWindow| window.message(WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0), false);
            let there = slot(&window, 2);
            carry_to(&mut window, 0, there);
            ESCAPE.set(DOWN);
            if by_message {
                escape(&mut window);
            } else {
                window.poll_at(Foreground::Own, false, 1.0);
            }
            assert_eq!(window.drag.carrying(), None);
            // 還按著：重複送來的不算。
            for now in [1.1, 1.2] {
                escape(&mut window);
                window.poll_at(Foreground::Own, false, now);
                assert!(!window.fan.is_closing(), "{by_message}");
            }
            // 放開後再按一次才收合。
            ESCAPE.set(0);
            window.poll_at(Foreground::Own, false, 1.3);
            escape(&mut window);
            assert!(window.fan.is_closing(), "{by_message}");
        }
    }

    #[test]
    fn keys_and_other_buttons_do_nothing_while_dragging() {
        let mut window = draggable(Settings::default(), false);
        window.fan.view.focus(Some(3));
        let there = slot(&window, 2);
        carry_to(&mut window, 0, there);
        for key in [VK_RETURN, VK_LEFT, VK_APPS, VK_TAB] {
            assert_eq!(window.message(WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(0), false), []);
        }
        assert_eq!(window.message(WM_KEYUP, WPARAM(VK_SPACE.0 as usize), LPARAM(0), false), []);
        for message in [WM_RBUTTONDOWN, WM_RBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP] {
            assert_eq!(mouse(&mut window, message, there), []);
        }
        assert_eq!((window.fan.view.focused(), window.fan.is_closing()), (Some(3), false));
        assert_eq!(window.drag.carrying().map(|carrying| carrying.to), Some(2));
    }

    /// 按著 held 時按下 key；lparam 的低位元和真的訊息一樣是次數與掃描碼。
    fn press_key(window: &mut FanWindow, key: VIRTUAL_KEY, held: &'static [VIRTUAL_KEY], repeated: bool) -> Vec<Outcome> {
        HELD.set(held);
        let message = if held.contains(&VK_MENU) { WM_SYSKEYDOWN } else { WM_KEYDOWN };
        window.message(message, WPARAM(key.0 as usize), LPARAM(0x0002_0001 | if repeated { 1 << 30 } else { 0 }), false)
    }

    /// 最多項目的群組，第 2 個開著。
    fn numbered(count: usize) -> FanWindow {
        let items: Vec<Item> = (1..=count).map(|i| Item::app(&format!("第 {i} 個"), &i.to_string())).collect();
        let running = items.get(1).map(|item| (item.clone(), 22)).into_iter().collect();
        let mut window = with_fakes(window_of(Group { id: "dev".into(), name: "開發".into(), items, icon: None }, Settings::default()));
        window.fan.set_running(running, 0.0);
        window
    }

    const DIGITS: [VIRTUAL_KEY; 10] = [VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9, VK_0];
    const NUMPAD: [VIRTUAL_KEY; 10] =
        [VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_NUMPAD0];

    #[test]
    fn digits_choose_the_first_ten_items_like_a_click() {
        for (keys, held) in [(DIGITS, &[][..]), (NUMPAD, &[]), (DIGITS, &[VK_SHIFT])] {
            for (index, key) in keys.into_iter().enumerate() {
                let mut window = numbered(12);
                let item = window.fan.group.items[index].clone();
                // 第 2 個開著：直接按是切換過去，加 Shift 是再啟動一次。
                let switched = (index == 1 && held.is_empty()).then_some(22);
                assert_eq!(press_key(&mut window, key, held, false), [Outcome::Do(Action::Choose { item, window: switched })], "{key:?} {held:?}");
                assert!(window.fan.is_closing());
            }
        }
    }

    #[test]
    fn digits_do_nothing_with_other_modifiers_when_repeated_or_out_of_range() {
        for key in [VK_1, VK_NUMPAD1] {
            for held in [&[VK_CONTROL][..], &[VK_MENU], &[VK_LWIN], &[VK_RWIN], &[VK_CONTROL, VK_SHIFT]] {
                let mut window = numbered(3);
                assert_eq!((press_key(&mut window, key, held, false), window.fan.is_closing()), (vec![], false), "{key:?} {held:?}");
            }
            let mut window = numbered(3);
            assert_eq!((press_key(&mut window, key, &[], true), window.fan.is_closing()), (vec![], false), "{key:?}");
        }
        // 只有三個項目。
        for key in [VK_4, VK_9, VK_0, VK_NUMPAD4, VK_NUMPAD0] {
            let mut window = numbered(3);
            assert_eq!((press_key(&mut window, key, &[], false), window.fan.is_closing()), (vec![], false), "{key:?}");
        }
    }

    #[test]
    fn digits_and_open_all_do_nothing_while_collapsing_or_dragging() {
        for (key, held) in [(VK_1, &[][..]), (VK_RETURN, &[VK_CONTROL])] {
            let mut window = draggable(Settings::default(), true);
            window.fan.set_running(Default::default(), 0.0);
            window.collapse();
            assert_eq!((press_key(&mut window, key, held, false), window.fan.phase()), (vec![], Phase::Closing), "{key:?}");

            let mut window = draggable(Settings::default(), false);
            window.fan.set_running(Default::default(), 0.0);
            let there = slot(&window, 2);
            carry_to(&mut window, 0, there);
            assert_eq!((press_key(&mut window, key, held, false), window.fan.is_closing()), (vec![], false), "{key:?}");
            assert_eq!(window.drag.carrying().map(|carrying| carrying.to), Some(2), "{key:?}");
        }
    }

    #[test]
    fn ctrl_enter_opens_all_instead_of_the_focused_item() {
        let mut window = numbered(3);
        window.fan.view.focus(Some(1));
        assert_eq!((press_key(&mut window, VK_RETURN, &[VK_CONTROL], true), window.fan.is_closing()), (vec![], false));
        let items = window.fan.group.items.clone();
        let rest = vec![items[0].clone(), items[2].clone()];
        assert_eq!(press_key(&mut window, VK_RETURN, &[VK_CONTROL], false), [Outcome::Do(Action::LaunchAll(rest))]);
        assert!(window.fan.is_closing());

        // 只有一個項目時不動作，也不會變成選有焦點的那一個。
        let mut window = numbered(1);
        window.fan.view.focus(Some(0));
        assert_eq!((press_key(&mut window, VK_RETURN, &[VK_CONTROL], false), window.fan.is_closing()), (vec![], false));
    }

    fn release_space(window: &mut FanWindow) -> Vec<Outcome> {
        HELD.set(&[]);
        window.message(WM_KEYUP, WPARAM(VK_SPACE.0 as usize), LPARAM(0xC002_0001), false)
    }

    #[test]
    fn space_opens_the_focused_item_only_when_pressed_and_released_here() {
        let focused = || {
            let mut window = numbered(3);
            window.fan.view.focus(Some(0));
            window
        };
        // 在別的視窗按下的：只收到放開，或先收到按住不放重複送出的。
        let mut window = focused();
        assert_eq!((release_space(&mut window), window.fan.is_closing()), (vec![], false));
        assert_eq!(press_key(&mut window, VK_SPACE, &[], true), []);
        assert_eq!((release_space(&mut window), window.fan.is_closing()), (vec![], false));

        for held in [&[VK_CONTROL][..], &[VK_MENU], &[VK_LWIN], &[VK_RWIN]] {
            let mut window = focused();
            assert_eq!(press_key(&mut window, VK_SPACE, held, false), []);
            assert_eq!((release_space(&mut window), window.fan.is_closing()), (vec![], false), "{held:?}");
        }

        // 按下後失去焦點；選單開著時的失焦也算。
        for menu_open in [false, true] {
            let mut window = focused();
            assert_eq!(press_key(&mut window, VK_SPACE, &[], false), []);
            // 按在桌面上時不會收合，才看得出放開有沒有作用。
            UNDER.set((OTHERS, "Progman"));
            BUTTONS.set([-0x8000, 0, 0]);
            assert_eq!(window.message(WM_ACTIVATE, WPARAM(WA_INACTIVE as usize), LPARAM(0), menu_open), []);
            assert_eq!((release_space(&mut window), window.fan.is_closing()), (vec![], false), "{menu_open}");
        }

        // 按住不放重複送出的不影響。
        for repeated in [false, true] {
            let mut window = focused();
            assert_eq!(press_key(&mut window, VK_SPACE, &[], false), []);
            if repeated {
                assert_eq!(press_key(&mut window, VK_SPACE, &[], true), []);
            }
            let item = window.fan.group.items[0].clone();
            assert_eq!(release_space(&mut window), [Outcome::Do(Action::Choose { item, window: None })]);
            assert!(window.fan.is_closing());
        }
    }

    #[test]
    fn typing_never_goes_to_an_input_method() {
        #[link(name = "imm32")]
        unsafe extern "system" {
            fn ImmGetContext(window: HWND) -> *mut core::ffi::c_void;
        }
        let window = numbered(1);
        assert!(unsafe { ImmGetContext(window.window) }.is_null());
    }

    #[test]
    fn losing_the_focus_or_collapsing_ends_the_drag() {
        for by_message in [true, false] {
            let mut window = draggable(Settings::default(), true);
            window.frame(0.0);
            window.frame(5.0);
            window.had_foreground = true;
            let there = slot(&window, 2);
            carry_to(&mut window, 0, there);
            assert_eq!(press(&mut window, "", [DOWN, 0, 0], by_message), [Outcome::Dismissed]);
            assert_eq!((window.fan.phase(), window.drag.carrying(), window.said()), (Phase::Closing, None, None));
            assert_eq!(mouse(&mut window, WM_LBUTTONUP, there), []);
        }
    }

    #[test]
    fn the_pointer_may_leave_while_dragging_an_icon() {
        let mut window = watched_window(CollapseOnLeave::On, 0);
        window.escape = || 0;
        assert_eq!(poll_for(&mut window, false, 0.0), None);
        let (start, there) = (slot(&window, 0), slot(&window, 1));
        mouse(&mut window, WM_LBUTTONDOWN, start);
        mouse(&mut window, WM_MOUSEMOVE, there);
        assert!(window.drag.carrying().is_some());
        POINTER.set(AWAY);
        assert_eq!(poll_for(&mut window, false, 0.8), None);
        // 在外面放開之後重新算。
        assert_eq!(mouse(&mut window, WM_LBUTTONUP, FAR), []);
        assert_leaves(&mut window);
    }

    #[test]
    fn saved_order_is_shown_with_the_same_focus_and_works_as_before() {
        let _ole = Ole::enter();
        let temp = TempFolder::new();
        let groups = temp.file("groups.json");
        let items = [
            r#"{"name":"甲","appId":"甲","icon":"i.png","admin":true,"mine":2.0}"#,
            r#"{"appId":"乙"}"#,
            r#"{"appId":"丙"}"#,
            r#"{"appId":"丁"}"#,
            r#"{"appId":"戊"}"#,
        ];
        let other = r#"{"id":"other","items":[{"appId":"B","note":[1,3.0]}]}"#;
        std::fs::write(&groups, format!(r#"{{"groups":[{{"id":"dev","name":"開發","items":[{}]}},{other}]}}"#, items.join(","))).unwrap();
        let before = GroupDocument::load(&groups);
        let mut window = with_fakes(window_of(before.group("dev").unwrap(), Settings::default()));
        window.fan.view.focus(Some(0));
        let there = slot(&window, 2);
        carry_to(&mut window, 0, there);
        let outcomes = mouse(&mut window, WM_LBUTTONUP, there);
        let [Outcome::Reorder { from, to }] = outcomes[..] else { panic!("{outcomes:?}") };
        let log = |error: &std::io::Error| panic!("{error}");
        let saved = save::reorder(&groups, &window.fan.shown_group(), from, to, &mut DayBackup::default(), log).unwrap();
        let after = GroupDocument::load(&groups);
        let first = Item { admin: true, icon: Some("i.png".into()), ..Item::app("甲", "甲") };
        assert_eq!(after.group("dev").unwrap().items, [Item::app("乙", "乙"), Item::app("丙", "丙"), first, Item::app("丁", "丁"), Item::app("戊", "戊")]);
        assert_eq!(after.group("other"), before.group("other"));
        let text = std::fs::read_to_string(&groups).unwrap();
        assert!(text.contains(r#""mine": 2.0"#) && text.contains("3.0"), "{text}");

        let poster = || Poster::new(channel().0, HWND::default());
        let new = || with_fakes(window.reordered(2, saved.group.clone(), from, to, poster()).unwrap());
        let mut fan = new();
        // 換上去的那一刻，每個項目都在讓位後的地方。
        assert_eq!(fan.fan.frame, window.fan.frame);
        assert_eq!((places(&fan), fan.fan.phase()), (at_home(), Phase::Open));
        assert_eq!(fan.fan.view.focused(), Some(2), "焦點跟著甲");
        // 方向鍵、右鍵選單、點擊與 Esc 照舊。
        fan.message(WM_KEYDOWN, WPARAM(VK_RIGHT.0 as usize), LPARAM(0), false);
        assert_eq!((fan.fan.view.focused(), fan.fan.view.keyboard()), (Some(3), true));
        let at = slot(&fan, 1);
        mouse(&mut fan, WM_RBUTTONDOWN, at);
        let pixels = fan.fan.frame.pixels;
        assert_eq!(mouse(&mut fan, WM_RBUTTONUP, at), [Outcome::Menu { index: 1, x: pixels.x + at.0, y: pixels.y + at.1 }]);
        mouse(&mut fan, WM_LBUTTONDOWN, at);
        let chosen = Action::Choose { item: Item::app("丙", "丙"), window: None };
        assert_eq!(mouse(&mut fan, WM_LBUTTONUP, at), [Outcome::Do(chosen)]);
        let mut fan = new();
        fan.message(WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0), false);
        assert!(fan.fan.is_closing());

        // 排序之後接著有焦點；從桌面拖入之後只顯示，不取得焦點。
        new().open(poster());
        assert_eq!(SHOWN.take(), [Some(SW_SHOW), None]);
        with_fakes(window.replaced(3, saved.group.clone(), poster()).unwrap()).open_quietly(poster());
        assert_eq!(SHOWN.take(), [Some(SW_SHOWNOACTIVATE)]);
    }

    /// 「開發」有 names 這些 App，「聊天」有 chat 這些；甲帶著不認得的屬性。
    fn two_groups(names: &[&str], chat: &[&str]) -> String {
        let item = |name: &&str| {
            let more = if *name == "甲" { r#","icon":"i.png","admin":true,"mine":2.0"# } else { "" };
            format!(r#"{{"name":"{name}","appId":"{name}"{more}}}"#)
        };
        let items = |names: &[&str]| names.iter().map(item).collect::<Vec<_>>().join(",");
        format!(r#"{{"groups":[{{"id":"dev","name":"開發","items":[{}]}},{{"id":"chat","name":"聊天","items":[{}]}}]}}"#, items(names), items(chat))
    }

    /// 展開的視窗下方、工作列上的按鈕，與按鈕的中心在視窗裡的像素。
    fn chat_button(window: &FanWindow) -> (Rect, (i32, i32)) {
        let pixels = window.fan.frame.pixels;
        let (x, y) = (pixels.width / 2 + 200, pixels.height + 24);
        let (left, top) = ((pixels.x + x - 20) as f64, (pixels.y + y - 20) as f64);
        (Rect { left, top, right: left + 40.0, bottom: top + 40.0 }, (x, y))
    }

    /// 拿起第 index 個，查好落點；按鈕的位置是假的，found 是有沒有查到。
    fn lift_and_find(window: &mut FanWindow, groups: &std::path::Path, index: usize, found: bool) -> (i32, i32) {
        let (button, at) = chat_button(window);
        carry_to(window, index, FAR);
        assert_eq!((window.take_lifted(), window.take_lifted()), (Some(index), None));
        let locate = |ids: &[String]| {
            assert_eq!(ids, ["chat"]);
            if found { vec![("chat".to_string(), button)] } else { Vec::new() }
        };
        let targets = drag::targets(groups, &window.fan.shown_group(), index, locate);
        window.set_targets(index, targets);
        at
    }

    #[test]
    fn icon_dropped_on_the_button_of_another_group_moves_there() {
        let log = |error: &std::io::Error| panic!("{error}");
        for (names, focused, after) in [(&["甲", "乙", "丙"][..], 2, Some(1)), (&["甲", "乙"], 0, Some(0)), (&["甲"], 0, None)] {
            let temp = TempFolder::new();
            let groups = temp.file("groups.json");
            std::fs::write(&groups, two_groups(names, &["丁"])).unwrap();
            let mut window = with_fakes(window_of(GroupDocument::load(&groups).group("dev").unwrap(), Settings::default()));
            window.fan.view.focus(Some(focused));
            let at = lift_and_find(&mut window, &groups, 0, true);
            assert_eq!(window.said().unwrap().text, PUT_BACK);
            mouse(&mut window, WM_MOUSEMOVE, at);
            assert_eq!(window.said().unwrap().text, "移到「聊天」");
            let outcomes = mouse(&mut window, WM_LBUTTONUP, at);
            assert_eq!(outcomes, [Outcome::MoveTo { index: 0, group: "chat".into() }]);
            assert_eq!((window.said(), window.fan.is_closing()), (None, false));

            let saved = save::move_to(&groups, &window.fan.shown_group(), 0, "chat", &mut DayBackup::default(), log).unwrap();
            // 和照新的樣子手寫的相同，不認得的屬性也是。
            let value = |text: &str| taskbarpop_core::json::parse_lenient(text).unwrap().to_pretty();
            assert_eq!(value(&std::fs::read_to_string(&groups).unwrap()), value(&two_groups(&names[1..], &["丁", "甲"])));
            assert_eq!(saved.group.items.len(), names.len() - 1);
            let Some(after) = after else { continue };
            let new = window.without(2, saved.group.clone(), 0, Poster::new(channel().0, HWND::default())).unwrap();
            assert_eq!((&new.fan.group, new.fan.phase(), new.fan.view.focused()), (&saved.group, Phase::Open, Some(after)));
        }
    }

    #[test]
    fn icon_goes_back_when_the_other_group_cannot_take_it_or_has_no_button() {
        let full: Vec<String> = (0..12).map(|i| format!("n{i}")).collect();
        let full: Vec<&str> = full.iter().map(String::as_str).collect();
        for (chat, found, text) in [
            (&["甲"][..], true, "「聊天」裡已經有了"),
            (&full, true, "已經放滿 12 個"),
            (&["丁"], false, PUT_BACK),
        ] {
            let temp = TempFolder::new();
            let (groups, content) = (temp.file("groups.json"), two_groups(&["甲", "乙"], chat));
            std::fs::write(&groups, &content).unwrap();
            let mut window = with_fakes(window_of(GroupDocument::load(&groups).group("dev").unwrap(), Settings::default()));
            let at = lift_and_find(&mut window, &groups, 0, found);
            mouse(&mut window, WM_MOUSEMOVE, at);
            assert_eq!(window.said().unwrap().text, text);
            assert_eq!(mouse(&mut window, WM_LBUTTONUP, at), [], "{text}");
            assert_eq!((window.said(), window.fan.is_closing(), places(&window)), (None, false, vec![Some(0), Some(1)]), "{text}");
            assert_eq!(std::fs::read_to_string(&groups).unwrap(), content);
        }
    }

    #[test]
    fn escape_over_the_button_of_another_group_cancels_and_late_results_are_ignored() {
        let temp = TempFolder::new();
        let groups = temp.file("groups.json");
        std::fs::write(&groups, two_groups(&["甲", "乙"], &["丁"])).unwrap();
        let mut window = with_fakes(window_of(GroupDocument::load(&groups).group("dev").unwrap(), Settings::default()));
        let at = lift_and_find(&mut window, &groups, 0, true);
        mouse(&mut window, WM_MOUSEMOVE, at);
        ESCAPE.set(DOWN);
        assert_eq!(window.poll_at(Foreground::Other, false, 1.0), []);
        let (button, _) = chat_button(&window);
        window.set_targets(0, drag::targets(&groups, &window.fan.shown_group(), 0, |_| vec![("chat".into(), button)]));
        assert_eq!((window.said(), mouse(&mut window, WM_LBUTTONUP, at)), (None, vec![]));
        assert_eq!(places(&window), [Some(0), Some(1)]);
    }

    #[test]
    fn expanding_uses_the_language_that_was_just_chosen() {
        // 目前的語言整個程序共用，所以在另一個只跑這個測試的程序裡換。
        const ALONE: &str = "TASKBARPOP_TEST_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let name = "fan_window::tests::expanding_uses_the_language_that_was_just_chosen";
            let mut test = std::process::Command::new(std::env::current_exe().unwrap());
            let result = test.args([name, "--exact", "--nocapture"]).env(ALONE, "1").output().unwrap();
            let said = String::from_utf8_lossy(&result.stdout) + String::from_utf8_lossy(&result.stderr);
            assert!(result.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let temp = TempFolder::new();
        let file = temp.file("settings.json");
        std::fs::write(&file, r#"{ "language": "en" }"#).unwrap();
        // 用讀到的設定建立視窗，回傳第一個項目的狀態；原本的語言是繁體中文。
        let expanded = || {
            Texts::use_language(LanguageChoice::Set(Language::ZhHant));
            let mut window = hidden_window(crate::resident::load_settings(&file));
            let first = window.fan.group.items[0].clone();
            window.fan.set_running([(first, 11)].into(), 0.0);
            window.state().items[0].status.clone()
        };
        assert_eq!(expanded(), "Running");
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert_eq!(expanded(), "執行中");
        drop(held);
        assert_eq!(expanded(), "Running");
    }

    #[test]
    fn status_tells_how_many_windows_are_open() {
        let texts = Texts(Language::ZhHant);
        let said = [0, 1, 2, 3, 12].map(|windows| status(texts, windows));
        assert_eq!(said, ["", "執行中", "執行中，2 個視窗", "執行中，3 個視窗", "執行中，12 個視窗"]);
        assert_eq!(status(Texts(Language::En), 3), "Running, 3 windows");
        // 每種語言都有自己的這一句：以「執行中」開頭，後面帶數量。
        for language in Language::ALL {
            let texts = Texts(language);
            let (one, three) = (status(texts, 1), status(texts, 3));
            assert!(three.starts_with(&one) && three[one.len()..].contains('3'), "{language:?}：{three}");
            assert!(language == Language::En || three != status(Texts(Language::En), 3), "{language:?}：{three}");
        }
    }
}
