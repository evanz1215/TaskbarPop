//! 按在桌面或檔案總管上時先不收合，放開才決定：使用者可能正要把檔案拖進展開的群組。
//! 只看按鍵、視窗類別與時間，由呼叫的人定期來問。

use taskbarpop_pop::view::DropZone;
use taskbarpop_shell::com::text_in;
use taskbarpop_shell::screens;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 可以拖出檔案的地方：桌面（兩種）與檔案總管。
const SOURCES: [&str; 3] = ["Progman", "WorkerW", "CabinetWClass"];
/// 在我們的視窗上放開後，最多等 Windows 這麼多秒。
const PATIENCE_SECONDS: f64 = 2.0;

/// 滑鼠下方的視窗。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Under {
    pub window: isize,
    /// 是這個程式自己的視窗，例如右鍵選單。
    pub is_own: bool,
    /// 最上層視窗的類別。
    pub class: String,
}

pub fn under_cursor() -> Under {
    let cursor = screens::cursor();
    unsafe {
        let window = WindowFromPoint(POINT { x: cursor.x as i32, y: cursor.y as i32 });
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let mut class = [0; 64];
        GetClassNameW(GetAncestor(window, GA_ROOT), &mut class);
        Under { window: window.0 as isize, is_own: process == GetCurrentProcessId(), class: text_in(&class) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    /// 左鍵還按著。
    Held,
    /// 在這個時間放開，等 Drop 或 DragLeave。
    Released(f64),
}

pub struct PressHold {
    state: State,
    /// 最近一次按下的是左鍵，而且按在可以拖出檔案的地方。
    from_source: bool,
    /// 正拖在我們的視窗上的檔案有幾個；0 是拖著不接受的東西。
    dragging: Option<usize>,
}

impl PressHold {
    pub fn new() -> Self {
        Self { state: State::Idle, from_source: false, dragging: None }
    }

    /// 有滑鼠鍵新按下；class 是按下的位置的最上層視窗。
    pub fn pressed(&mut self, only_left: bool, class: &str) {
        self.from_source = only_left && SOURCES.contains(&class);
    }

    /// 原本要收合時先問；回傳 true 代表先不收。
    pub fn begin(&mut self, left_down: bool) -> bool {
        if !self.is_holding() && left_down && self.from_source {
            self.state = State::Held;
        }
        self.is_holding()
    }

    pub fn is_holding(&self) -> bool {
        self.state != State::Idle
    }

    /// 先不收的期間定期呼叫，回傳要不要收合。over 是滑鼠在我們的視窗上，
    /// 拖得很快時放開比 DragEnter 還早知道，所以不能只看 DragEnter。
    pub fn poll(&mut self, now: f64, left_down: bool, pressed_elsewhere: bool, over: bool) -> bool {
        let collapses = match self.state {
            State::Idle => false,
            _ if pressed_elsewhere => true,
            State::Held if left_down => false,
            State::Held if self.dragging.is_some() || over => {
                self.state = State::Released(now);
                false
            }
            State::Held => true,
            State::Released(at) => now - at >= PATIENCE_SECONDS,
        };
        if collapses {
            self.finish();
        }
        collapses
    }

    pub fn entered(&mut self, files: usize) {
        self.dragging = Some(files);
    }

    /// 拖曳離開或取消了，回傳要不要收合；還按著時可能再拖回來。
    pub fn left(&mut self, left_down: bool) -> bool {
        self.dragging = None;
        let collapses = match self.state {
            State::Idle => false,
            State::Held => !left_down,
            State::Released(_) => true,
        };
        if collapses {
            self.finish();
        }
        collapses
    }

    /// 放下了或不再等了，回到平常。
    pub fn finish(&mut self) {
        *self = Self::new();
    }

    pub fn zone(&self) -> DropZone {
        match self.dragging {
            Some(1..) => DropZone::Over,
            _ if self.is_holding() => DropZone::Ready,
            _ => DropZone::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held() -> PressHold {
        let mut hold = PressHold::new();
        hold.pressed(true, "Progman");
        assert!(hold.begin(true));
        hold
    }

    #[test]
    fn only_the_left_button_on_the_desktop_or_explorer_holds() {
        for (only_left, class, down, expected) in [
            (true, "Progman", true, true),
            (true, "WorkerW", true, true),
            (true, "CabinetWClass", true, true),
            (true, "CabinetWClass", false, false),
            (false, "Progman", true, false),
            (true, "Chrome_WidgetWin_1", true, false),
            (true, "Shell_TrayWnd", true, false),
            (true, "", true, false),
        ] {
            let mut hold = PressHold::new();
            hold.pressed(only_left, class);
            assert_eq!(hold.begin(down), expected, "{only_left} {class} {down}");
            assert_eq!(hold.zone(), if expected { DropZone::Ready } else { DropZone::Off });
        }
        // 沒看到按在哪裡，或之後又按了別的地方，都不算。
        assert!(!PressHold::new().begin(true));
        let mut hold = PressHold::new();
        hold.pressed(true, "Progman");
        hold.pressed(false, "Progman");
        assert!(!hold.begin(true));
    }

    #[test]
    fn released_elsewhere_collapses_at_once_and_over_us_waits_two_seconds() {
        let mut hold = held();
        assert!(!hold.poll(100.0, true, false, false));
        assert!(hold.poll(100.1, false, false, false));
        assert_eq!(hold.zone(), DropZone::Off);
        // 有沒有先收到 DragEnter 都要等。
        for entered in [true, false] {
            let mut hold = held();
            if entered {
                hold.entered(1);
            }
            let reports = [1.0, 2.99, 3.0].map(|now| hold.poll(now, false, false, !entered));
            assert_eq!(reports, [false, false, true], "{entered}");
        }
        // 等的期間又按了別的地方。
        let mut hold = held();
        assert!(!hold.poll(1.0, false, false, true));
        assert!(hold.poll(1.1, true, true, false));
    }

    #[test]
    fn leaving_with_the_button_down_keeps_holding() {
        let mut hold = held();
        hold.entered(2);
        assert_eq!(hold.zone(), DropZone::Over);
        assert!(!hold.left(true));
        assert_eq!(hold.zone(), DropZone::Ready);
        // 不接受的東西沒有虛線框，但一樣要等 DragLeave。
        hold.entered(0);
        assert_eq!(hold.zone(), DropZone::Ready);
        assert!(!hold.poll(5.0, false, false, false));
        assert!(hold.left(false));
        assert_eq!(hold.zone(), DropZone::Off);
        // 還沒問過按鍵就先收到 DragLeave，放開了就收。
        let mut hold = held();
        hold.entered(1);
        assert!(hold.left(false));
        // 沒有先不收的群組（例如拖著檔案時才展開）不會因為拖曳離開而收合。
        let mut hold = PressHold::new();
        hold.entered(1);
        assert_eq!(hold.zone(), DropZone::Over);
        assert!(!hold.left(false));
        assert_eq!(hold.zone(), DropZone::Off);
    }
}
