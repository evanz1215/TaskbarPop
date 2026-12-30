//! 拖圖示排順序：從按下、超過門檻到放開。只看位置，要不要存檔由呼叫的人決定。

use taskbarpop_core::texts::Texts;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{SM_CXDRAG, SM_CYDRAG};

/// 按下之後要移動超過多少像素才算拖曳：系統的設定，照螢幕縮放。
pub fn threshold(scale: f64) -> (i32, i32) {
    let dpi = (scale * 96.0).round() as u32;
    unsafe { (GetSystemMetricsForDpi(SM_CXDRAG, dpi), GetSystemMetricsForDpi(SM_CYDRAG, dpi)) }
}

/// 正拿著的圖示。
#[derive(Clone, Debug, PartialEq)]
pub struct Carrying {
    /// 原本是第幾個。
    pub index: usize,
    /// 現在放開會是第幾個；和 index 相同就是什麼都不改。
    pub to: usize,
    /// 滑鼠在螢幕上的像素。
    pub at: (i32, i32),
    move_here: String,
    put_back: String,
}

impl Carrying {
    /// 放開會怎樣。
    pub fn text(&self) -> &str {
        if self.to == self.index { &self.put_back } else { &self.move_here }
    }
}

#[derive(Debug, PartialEq)]
enum State {
    Idle,
    /// 左鍵按在這個項目上，還沒移動超過門檻。
    Pressed { index: usize, at: (i32, i32) },
    Carrying(Carrying),
}

pub struct ItemDrag {
    state: State,
    threshold: (i32, i32),
}

impl ItemDrag {
    pub fn new(threshold: (i32, i32)) -> Self {
        Self { state: State::Idle, threshold }
    }

    /// 按下了左鍵；at 是視窗裡的像素。None 是沒有按在項目上，或按的是別的鍵。
    pub fn press(&mut self, on: Option<usize>, at: (i32, i32)) {
        self.state = on.map_or(State::Idle, |index| State::Pressed { index, at });
    }

    /// 左鍵按著移動到 at；剛好超過門檻時開始拖曳，回傳拿起的是第幾個。
    pub fn start(&mut self, at: (i32, i32)) -> Option<usize> {
        let State::Pressed { index, at: from } = self.state else { return None };
        if (at.0 - from.0).abs() <= self.threshold.0 && (at.1 - from.1).abs() <= self.threshold.1 {
            return None;
        }
        // 拖曳中不會換語言，開始時讀一次就好。
        let texts = Texts::reload();
        let (move_here, put_back) = (texts.move_here(), texts.put_back());
        self.state = State::Carrying(Carrying { index, to: index, at, move_here, put_back });
        Some(index)
    }

    pub fn carrying(&self) -> Option<&Carrying> {
        if let State::Carrying(carrying) = &self.state { Some(carrying) } else { None }
    }

    /// at 是螢幕上的像素。
    pub fn carry(&mut self, to: usize, at: (i32, i32)) {
        if let State::Carrying(carrying) = &mut self.state {
            (carrying.to, carrying.at) = (to, at);
        }
    }

    /// 結束拖曳，回傳最後的樣子；沒有在拖曳時不影響按下的項目。
    pub fn finish(&mut self) -> Option<Carrying> {
        let carrying = self.carrying().cloned();
        if carrying.is_some() {
            self.state = State::Idle;
        }
        carrying
    }

    /// 沒有拖曳就放開了，回傳按下的是第幾個。
    pub fn release(&mut self) -> Option<usize> {
        let State::Pressed { index, .. } = self.state else { return None };
        self.state = State::Idle;
        Some(index)
    }

    #[cfg(test)]
    pub fn set_threshold(&mut self, threshold: (i32, i32)) {
        self.threshold = threshold;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_moving_farther_than_the_threshold_starts() {
        for (at, starts) in [
            ((100, 100), false),
            ((105, 103), false),
            ((95, 97), false),
            ((106, 100), true),
            ((94, 100), true),
            ((100, 104), true),
            ((100, 96), true),
        ] {
            let mut drag = ItemDrag::new((5, 3));
            assert_eq!(drag.start(at), None, "沒有按下");
            drag.press(Some(2), (100, 100));
            assert_eq!(drag.start(at), starts.then_some(2), "{at:?}");
            assert_eq!(drag.carrying().is_some(), starts);
            assert_eq!(drag.release(), (!starts).then_some(2), "{at:?}");
        }
    }

    #[test]
    fn text_says_what_releasing_would_do() {
        let mut drag = ItemDrag::new((0, 0));
        drag.press(Some(1), (0, 0));
        drag.start((9, 9));
        for (to, text) in [(1, "放回原位"), (0, "移到這裡"), (3, "移到這裡"), (1, "放回原位")] {
            drag.carry(to, (7, 8));
            let carrying = drag.carrying().unwrap();
            assert_eq!((carrying.text(), carrying.index, carrying.to, carrying.at), (text, 1, to, (7, 8)));
        }
        assert_eq!(drag.finish().map(|carrying| (carrying.index, carrying.to)), Some((1, 1)));
        assert_eq!((drag.finish(), drag.release()), (None, None));
    }

    #[test]
    fn system_threshold_grows_with_the_screen_scale() {
        let ((x, y), (wide, high)) = (threshold(1.0), threshold(2.0));
        assert!(x > 0 && y > 0 && wide >= x && high >= y, "{x} {y} {wide} {high}");
    }
}
