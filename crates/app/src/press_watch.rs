//! 定期查詢滑鼠鍵，找出「新按下」的那一次；建立時已經按著的不算。

const BUTTONS: [i32; 3] = [0x01, 0x02, 0x04];

pub struct PressWatch {
    read: fn(i32) -> i16,
    down: [bool; 3],
    /// 上一次 poll 時新按下的。
    pressed: [bool; 3],
}

impl PressWatch {
    pub fn new(read: fn(i32) -> i16) -> Self {
        let mut watch = Self { read, down: [false; 3], pressed: [false; 3] };
        watch.poll();
        watch
    }

    pub fn poll(&mut self) -> bool {
        for ((button, was_down), pressed) in BUTTONS.into_iter().zip(&mut self.down).zip(&mut self.pressed) {
            let state = (self.read)(button);
            let down = state < 0;
            // 最低位元代表上次查詢之後按過，兩次查詢之間就放開的點擊要靠它。
            *pressed = state & 1 != 0 || (down && !*was_down);
            *was_down = down;
        }
        self.pressed.contains(&true)
    }

    /// 上一次 poll 時有沒有滑鼠鍵按著。要從這裡問，另外讀一次會清掉 poll 要用的最低位元。
    pub fn is_down(&self) -> bool {
        self.down.contains(&true)
    }

    /// 上一次 poll 時左鍵有沒有按著。
    pub fn is_left_down(&self) -> bool {
        self.down[0]
    }

    /// 上一次 poll 時新按下的只有左鍵。
    pub fn pressed_only_left(&self) -> bool {
        self.pressed == [true, false, false]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local!(static STATE: Cell<(i32, i16)> = const { Cell::new((0, 0)) });

    fn read(button: i32) -> i16 {
        let (which, state) = STATE.get();
        if which == button { state } else { 0 }
    }

    #[test]
    fn only_new_presses_count() {
        for button in BUTTONS {
            STATE.set((button, i16::MIN));
            let mut watch = PressWatch::new(read);
            assert!(watch.is_down());
            assert!(!watch.poll());
            for (state, pressed) in [(0, false), (i16::MIN, true), (i16::MIN, false), (0, false), (1, true), (0, false)] {
                STATE.set((button, state));
                assert_eq!(watch.poll(), pressed);
                assert_eq!(watch.is_down(), state < 0);
            }
        }
    }

    #[test]
    fn tells_the_left_button_from_the_others() {
        for button in BUTTONS {
            STATE.set((button, 0));
            let mut watch = PressWatch::new(read);
            for (state, pressed) in [(i16::MIN, true), (i16::MIN, false), (1, true), (0, false)] {
                STATE.set((button, state));
                watch.poll();
                let left = button == BUTTONS[0];
                assert_eq!((watch.pressed_only_left(), watch.is_left_down()), (left && pressed, left && state < 0), "{button} {state}");
            }
        }
    }
}
