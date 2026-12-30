//! 拖圖示排順序或搬到另一個群組：從按下、超過門檻到放開。只看位置，要不要存檔由呼叫的人決定。

use std::path::Path;

use taskbarpop_core::config::Group;
use taskbarpop_core::document::{AddResult, GroupDocument};
use taskbarpop_core::layout::{MAX_ITEMS, Rect};
use taskbarpop_core::texts::Texts;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{SM_CXDRAG, SM_CYDRAG};

/// 按下之後要移動超過多少像素才算拖曳：系統的設定，照螢幕縮放。
pub fn threshold(scale: f64) -> (i32, i32) {
    let dpi = (scale * 96.0).round() as u32;
    unsafe { (GetSystemMetricsForDpi(SM_CXDRAG, dpi), GetSystemMetricsForDpi(SM_CYDRAG, dpi)) }
}

/// 另一個群組在工作列上的按鈕，圖示可以拖到上面。
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// 群組的 id。
    pub group: String,
    /// 放開就搬過去；false 時 text 是不能搬的原因。
    pub accepts: bool,
    text: String,
    /// 每條工作列上的按鈕，螢幕上的像素。
    buttons: Vec<Rect>,
}

impl Target {
    fn contains(&self, at: (i32, i32)) -> bool {
        let (x, y) = (at.0 as f64, at.1 as f64);
        self.buttons.iter().any(|area| x >= area.left && x < area.right && y >= area.top && y < area.bottom)
    }
}

/// 可以把 shown 的第 index 個項目拖過去的群組。locate 查群組看得到的按鈕，沒有按鈕的群組就沒有落點。
/// 會讀檔與等工作列回答，要在背景執行緒呼叫。
pub fn targets(file: &Path, shown: &Group, index: usize, locate: impl FnOnce(&[String]) -> Vec<(String, Rect)>) -> Vec<Target> {
    let document = GroupDocument::load(file);
    let groups = document.groups();
    // 在別處改過時照樣可以放，放開時才說明沒有存。
    let is_current = groups.contains(shown);
    let others: Vec<&Group> = groups.iter().filter(|group| group.id != shown.id).collect();
    let ids: Vec<String> = others.iter().map(|group| group.id.clone()).collect();
    let (found, texts) = (locate(&ids), Texts::current());
    let target = |group: &Group| {
        let buttons: Vec<Rect> = found.iter().filter(|(id, _)| *id == group.id).map(|(_, button)| *button).collect();
        if buttons.is_empty() {
            return None;
        }
        let offer = if is_current { document.move_offer(&shown.id, index, &group.id) } else { AddResult::Added };
        let text = match offer {
            AddResult::Added => texts.move_to_group(&group.name),
            AddResult::AlreadyThere => texts.already_in_that_group(&group.name),
            AddResult::Full => texts.group_is_full(MAX_ITEMS as i32),
            AddResult::NoGroup => return None,
        };
        Some(Target { group: group.id.clone(), accepts: offer == AddResult::Added, text, buttons })
    };
    others.into_iter().filter_map(target).collect()
}

/// 正拿著的圖示。
#[derive(Clone, Debug, PartialEq)]
pub struct Carrying {
    /// 原本是第幾個。
    pub index: usize,
    /// 現在放開會是第幾個；和 index 相同就是順序不改。
    pub to: usize,
    /// 滑鼠在螢幕上的像素。
    pub at: (i32, i32),
    /// 查好之前是空的。
    targets: Vec<Target>,
    /// 滑鼠在 targets 的第幾個上面。
    over: Option<usize>,
    move_here: String,
    put_back: String,
}

impl Carrying {
    /// 放開會怎樣。
    pub fn text(&self) -> &str {
        match self.target() {
            Some(target) => &target.text,
            None if self.to == self.index => &self.put_back,
            None => &self.move_here,
        }
    }

    /// 滑鼠在哪個群組的按鈕上。
    pub fn target(&self) -> Option<&Target> {
        self.targets.get(self.over?)
    }

    /// to 是在這一組裡的位置；在別的群組的按鈕上時順序不變。
    fn carry(&mut self, to: usize, at: (i32, i32)) {
        self.over = self.targets.iter().position(|target| target.contains(at));
        (self.to, self.at) = (if self.over.is_some() { self.index } else { to }, at);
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
    /// 剛拿起、還沒有人去查落點的項目。
    lifted: Option<usize>,
}

impl ItemDrag {
    pub fn new(threshold: (i32, i32)) -> Self {
        Self { state: State::Idle, threshold, lifted: None }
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
        self.state = State::Carrying(Carrying { index, to: index, at, targets: Vec::new(), over: None, move_here, put_back });
        self.lifted = Some(index);
        Some(index)
    }

    pub fn carrying(&self) -> Option<&Carrying> {
        if let State::Carrying(carrying) = &self.state { Some(carrying) } else { None }
    }

    /// at 是螢幕上的像素。
    pub fn carry(&mut self, to: usize, at: (i32, i32)) {
        if let State::Carrying(carrying) = &mut self.state {
            carrying.carry(to, at);
        }
    }

    /// 每次拿起只回報一次是第幾個，要去查它可以拖到哪些群組。
    pub fn take_lifted(&mut self) -> Option<usize> {
        self.lifted.take()
    }

    /// 第 index 個項目的落點查好了；回傳用不用得上，拿著的已經不是它時不用。
    pub fn set_targets(&mut self, index: usize, targets: Vec<Target>) -> bool {
        let State::Carrying(carrying) = &mut self.state else { return false };
        if carrying.index != index {
            return false;
        }
        carrying.targets = targets;
        // 滑鼠可能早就停在按鈕上了。
        carrying.carry(carrying.to, carrying.at);
        true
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
    use taskbarpop_core::testing::TempFolder;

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

    const FIRST: Rect = Rect { left: 100.0, top: 1000.0, right: 140.0, bottom: 1040.0 };
    const SECOND: Rect = Rect { left: 200.0, top: 1000.0, right: 240.0, bottom: 1040.0 };

    fn target(group: &str, text: &str, accepts: bool, button: Rect) -> Target {
        Target { group: group.into(), accepts, text: text.into(), buttons: vec![button] }
    }

    #[test]
    fn groups_with_a_button_are_targets_and_say_why_not() {
        let temp = TempFolder::new();
        let file = temp.file("groups.json");
        let full: Vec<String> = (0..12).map(|i| format!(r#"{{"appId":"n{i}"}}"#)).collect();
        let content = format!(
            r#"{{"groups":[{{"id":"dev","items":[{{"appId":"a"}},{{"appId":"b"}}]}},{{"id":"chat","name":"聊天","items":[{{"appId":"A"}}]}},
            {{"id":"full","items":[{}]}},{{"id":"empty","name":"空的","items":[]}},{{"id":"unpinned","items":[{{"appId":"c"}}]}}]}}"#,
            full.join(",")
        );
        std::fs::write(&file, &content).unwrap();
        let shown = GroupDocument::load(&file).group("dev").unwrap();
        let find = |shown: &Group, index| {
            targets(&file, shown, index, |ids| {
                assert_eq!(ids, ["chat", "full", "empty", "unpinned"]);
                [("chat", FIRST), ("full", SECOND), ("empty", FIRST), ("chat", SECOND)].map(|(id, at)| (id.to_string(), at)).to_vec()
            })
        };
        let chat = |text, accepts| Target { buttons: vec![FIRST, SECOND], ..target("chat", text, accepts, FIRST) };
        let (full, empty) = (target("full", "已經放滿 12 個", false, SECOND), target("empty", "移到「空的」", true, FIRST));
        assert_eq!(find(&shown, 0), [chat("「聊天」裡已經有了", false), full.clone(), empty.clone()]);
        assert_eq!(find(&shown, 1), [chat("移到「聊天」", true), full, empty]);
        // 畫面上的和檔案裡的不同：放開時才說明，所以都可以放。
        let old = Group { name: "舊的".into(), ..shown.clone() };
        assert!(find(&old, 0).iter().all(|target| target.accepts));
        assert_eq!(targets(&file, &shown, 0, |_| Vec::new()), [], "沒查到按鈕");
        std::fs::write(&file, "{").unwrap();
        assert_eq!(targets(&file, &shown, 0, |ids| ids.iter().map(|id| (id.clone(), FIRST)).collect()), []);
    }

    #[test]
    fn button_of_another_group_wins_over_the_place_in_this_one() {
        let mut drag = ItemDrag::new((0, 0));
        drag.press(Some(1), (0, 0));
        assert_eq!((drag.take_lifted(), drag.set_targets(1, Vec::new())), (None, false));
        drag.start((9, 9));
        assert_eq!((drag.take_lifted(), drag.take_lifted()), (Some(1), None));
        drag.carry(1, (120, 1020));
        assert_eq!(drag.carrying().unwrap().text(), "放回原位");
        // 滑鼠沒有動，查好了就換成新的說明；別的項目的結果不用。
        let found = vec![target("chat", "移過去", true, FIRST), target("full", "滿了", false, SECOND)];
        assert!(!drag.set_targets(0, found.clone()));
        assert_eq!(drag.carrying().unwrap().target(), None);
        assert!(drag.set_targets(1, found));
        for (at, group, text, to) in [
            ((120, 1020), Some("chat"), "移過去", 1),
            ((139, 1039), Some("chat"), "移過去", 1),
            ((140, 1020), None, "移到這裡", 3),
            ((200, 1000), Some("full"), "滿了", 1),
            ((200, 999), None, "移到這裡", 3),
        ] {
            drag.carry(3, at);
            let carrying = drag.carrying().unwrap();
            assert_eq!((carrying.target().map(|target| target.group.as_str()), carrying.text(), carrying.to), (group, text, to), "{at:?}");
        }
    }

    #[test]
    fn system_threshold_grows_with_the_screen_scale() {
        let ((x, y), (wide, high)) = (threshold(1.0), threshold(2.0));
        assert!(x > 0 && y > 0 && wide >= x && high >= y, "{x} {y} {wide} {high}");
    }
}
