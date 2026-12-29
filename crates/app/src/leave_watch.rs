//! 滑鼠離開展開的群組一段時間後收合。只看時間與位置，由呼叫的人定期來問。

use taskbarpop_core::layout::{Point, Rect};

/// 連續在範圍外這麼多秒才算離開。
const AWAY_SECONDS: f64 = 0.5;

/// 滑鼠要先動過才繼續判斷。
#[derive(Clone, Copy)]
enum Waiting {
    No,
    /// 還不知道滑鼠停在哪裡，下一次 poll 才讀。
    Unread,
    At(Point),
}

pub struct LeaveWatch {
    on: bool,
    areas: [Rect; 2],
    cursor: fn() -> Point,
    /// 進過範圍才有離開可言；用快捷鍵展開時滑鼠可能在別處。
    entered: bool,
    waiting: Waiting,
    away_since: Option<f64>,
    reported: bool,
}

impl LeaveWatch {
    /// on 是 false 時不會呼叫 cursor。areas 是展開的視窗與工作列按鈕，和 cursor 一樣是實體像素。
    pub fn new(on: bool, areas: [Rect; 2], cursor: fn() -> Point) -> Self {
        Self { on, areas, cursor, entered: false, waiting: Waiting::No, away_since: None, reported: false }
    }

    /// 按過移動焦點的鍵，或選單開著：等滑鼠動過才重新算。
    pub fn wait_for_move(&mut self) {
        self.waiting = Waiting::Unread;
        self.restart();
    }

    /// 重新算離開多久，不用等滑鼠動過。
    pub fn restart(&mut self) {
        self.away_since = None;
    }

    /// 測試換成假的滑鼠位置。
    #[cfg(test)]
    pub fn read_from(&mut self, cursor: fn() -> Point) {
        self.cursor = cursor;
    }

    /// 要不要收合，只會回報一次；held 是有滑鼠鍵按著。
    pub fn poll(&mut self, now: f64, held: bool) -> bool {
        if !self.on || self.reported {
            return false;
        }
        let at = (self.cursor)();
        let inside = self.areas.iter().any(|area| contains(area, at));
        self.entered |= inside;
        self.waiting = match self.waiting {
            Waiting::Unread => Waiting::At(at),
            Waiting::At(from) if from != at => Waiting::No,
            same => same,
        };
        if inside || held || !self.entered || !matches!(self.waiting, Waiting::No) {
            self.away_since = None;
            return false;
        }
        self.reported = now - *self.away_since.get_or_insert(now) >= AWAY_SECONDS;
        self.reported
    }
}

/// 含左、上邊，不含右、下邊。
fn contains(area: &Rect, at: Point) -> bool {
    at.x >= area.left && at.x < area.right && at.y >= area.top && at.y < area.bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const WINDOW: Rect = Rect { left: 832.0, top: 1194.0, right: 1168.0, bottom: 1392.0 };
    const BUTTON: Rect = Rect { left: 976.0, top: 1394.0, right: 1020.0, bottom: 1438.0 };
    const INSIDE: (i32, i32) = (1000, 1300);
    const OUTSIDE: (i32, i32) = (500, 500);
    const ELSEWHERE: (i32, i32) = (501, 500);

    thread_local! {
        static CURSOR: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
        static READS: Cell<usize> = const { Cell::new(0) };
    }

    fn cursor() -> Point {
        READS.set(READS.get() + 1);
        let (x, y) = CURSOR.get();
        Point::new(x as f64, y as f64)
    }

    fn create(on: bool) -> LeaveWatch {
        READS.set(0);
        LeaveWatch::new(on, [WINDOW, BUTTON], cursor)
    }

    /// 滑鼠在 at 時問一次。
    fn poll(watch: &mut LeaveWatch, now: f64, at: (i32, i32)) -> bool {
        CURSOR.set(at);
        watch.poll(now, false)
    }

    /// 進過範圍、從第 10 秒開始在外面。
    fn away() -> LeaveWatch {
        let mut watch = create(true);
        assert!(!poll(&mut watch, 9.0, INSIDE));
        assert!(!poll(&mut watch, 10.0, OUTSIDE));
        watch
    }

    #[test]
    fn half_a_second_outside_reports_once() {
        let mut watch = away();
        assert!(!poll(&mut watch, 10.49, OUTSIDE));
        assert!(poll(&mut watch, 10.5, OUTSIDE));
        for now in [10.53, 11.0, 20.0] {
            assert!(!poll(&mut watch, now, OUTSIDE));
        }
        // 在外面移動也算連續。
        let mut watch = away();
        assert!(!poll(&mut watch, 10.25, ELSEWHERE));
        assert!(poll(&mut watch, 10.5, OUTSIDE));
    }

    #[test]
    fn coming_back_starts_over() {
        let mut watch = away();
        assert!(!poll(&mut watch, 10.4, INSIDE));
        assert!(!poll(&mut watch, 10.5, OUTSIDE));
        assert!(!poll(&mut watch, 10.99, OUTSIDE));
        assert!(poll(&mut watch, 11.0, OUTSIDE));
    }

    #[test]
    fn a_pointer_that_never_came_in_does_not_leave() {
        // 用快捷鍵展開，滑鼠在別處。
        let mut watch = create(true);
        for tenth in 0..=100 {
            let at = if tenth % 2 == 0 { OUTSIDE } else { ELSEWHERE };
            assert!(!poll(&mut watch, tenth as f64 / 10.0, at));
        }
        assert!(!poll(&mut watch, 11.0, INSIDE));
        assert!(!poll(&mut watch, 12.0, OUTSIDE));
        assert!(!poll(&mut watch, 12.49, OUTSIDE));
        assert!(poll(&mut watch, 12.5, OUTSIDE));
    }

    #[test]
    fn a_held_button_pauses_and_releasing_starts_over() {
        let mut watch = away();
        for now in [10.25, 10.5, 15.0, 20.0] {
            assert!(!watch.poll(now, true));
        }
        assert!(!watch.poll(20.5, false));
        assert!(!watch.poll(20.99, false));
        assert!(watch.poll(21.0, false));
    }

    #[test]
    fn after_a_focus_key_or_a_menu_the_pointer_has_to_move_first() {
        // 按一次鍵是一次通知；選單開著時每次 poll 都通知，關閉時再一次。
        for notices in [1, 100] {
            let mut watch = away();
            for _ in 0..notices {
                watch.wait_for_move();
            }
            for now in [10.5, 11.0, 15.0, 20.5] {
                assert!(!poll(&mut watch, now, OUTSIDE), "{notices} {now}");
            }
            assert!(!poll(&mut watch, 21.0, ELSEWHERE));
            assert!(!poll(&mut watch, 21.49, ELSEWHERE));
            assert!(poll(&mut watch, 21.5, ELSEWHERE));
        }
        // 通知之後到第一次 poll 之間的移動不算，要和那一次讀到的不同。
        let mut watch = away();
        watch.wait_for_move();
        for now in [10.5, 11.0, 20.5] {
            assert!(!poll(&mut watch, now, ELSEWHERE));
        }
    }

    #[test]
    fn the_window_and_the_button_count_without_their_right_and_bottom_edges() {
        for (at, inside) in [
            ((832, 1194), true),
            ((1167, 1391), true),
            ((976, 1394), true),
            ((1019, 1437), true),
            ((831, 1194), false),
            ((1168, 1300), false),
            ((900, 1392), false),
            ((1020, 1400), false),
            ((1000, 1438), false),
        ] {
            let mut watch = away();
            assert!(!poll(&mut watch, 10.25, at));
            assert_eq!(poll(&mut watch, 10.5, at), !inside, "{at:?}");
        }
    }

    #[test]
    fn turned_off_it_never_asks_where_the_pointer_is() {
        for (on, reads, reports) in [(false, 0, 0), (true, 4, 1)] {
            let mut watch = create(on);
            let times = [(1.0, INSIDE), (2.0, OUTSIDE), (2.25, OUTSIDE), (2.5, OUTSIDE), (9.0, OUTSIDE)];
            let reported = times.into_iter().filter(|&(now, at)| poll(&mut watch, now, at)).count();
            assert_eq!((READS.get(), reported), (reads, reports));
            watch.wait_for_move();
            assert_eq!(READS.get(), reads);
        }
    }
}
