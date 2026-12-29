//! 視窗放在哪裡，以及內容在視窗裡的位置。

use taskbarpop_core::layout::{self, Arc, ITEM_DIAMETER, Layout, Point, Rect};
use taskbarpop_core::settings::LayoutKind;
use taskbarpop_core::spring;

use crate::theme::PLATE_WIDTH;

// 名稱比項目寬，左右要多留；上方要放得下名稱。
const SIDE_PADDING: f64 = 60.0;
const TOP_PADDING: f64 = 24.0;
// 名稱的下緣再往上還要放得下停留提示：名稱 24、提示 19、間隔 2。
const HINT_PADDING: f64 = 45.0;
/// 名稱和項目之間的距離；格狀是和共用底板的邊之間。
const TAG_GAP: f64 = 4.0;
/// 共用底板的邊多寬，畫在底板的範圍外面。
pub const PLATE_EDGE: f64 = 1.0;
const DEFAULT_TASKBAR_HEIGHT: f64 = 48.0;

/// 螢幕資訊，座標都是實體像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
    pub refresh_ms: f64,
}

/// 展開的起點，座標都是實體像素。button 是工作列上的按鈕範圍。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub icon: Point,
    pub taskbar_top: f64,
    pub button: Rect,
    pub screen: Screen,
}

impl Anchor {
    pub fn from_button(button: Rect, screen: Screen) -> Self {
        Self { icon: middle(button), taskbar_top: taskbar_top(&screen), button, screen }
    }

    /// 找不到按鈕時，把滑鼠正下方的工作列當成按鈕，圖示在工作列裡是垂直置中的。
    pub fn from_cursor(cursor: Point, screen: Screen) -> Self {
        let top = taskbar_top(&screen);
        let half = (screen.bounds.bottom - top) / 2.0;
        let button = Rect { left: cursor.x - half, top, right: cursor.x + half, bottom: screen.bounds.bottom };
        Self { icon: Point::new(cursor.x, top + half), taskbar_top: top, button, screen }
    }

    /// 用快捷鍵展開而找不到按鈕時，從這個螢幕的底部中央展開，其餘和 from_cursor 相同。
    pub fn from_screen(screen: Screen) -> Self {
        let centre = (screen.bounds.left + screen.bounds.right) / 2.0;
        Self::from_cursor(Point::new(centre, screen.bounds.bottom), screen)
    }
}

pub fn middle(area: Rect) -> Point {
    Point::new((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0)
}

/// 離滑鼠最近的按鈕；捲到看不見的按鈕沒有範圍，不算。
pub fn nearest(buttons: &[Rect], cursor: Point) -> Option<Rect> {
    let visible = buttons.iter().copied().filter(|b| b.right > b.left && b.bottom > b.top);
    visible.min_by(|a, b| middle(*a).distance(cursor).total_cmp(&middle(*b).distance(cursor)))
}

// 工作列設成自動隱藏時，工作區會一直延伸到螢幕底部。
fn taskbar_top(screen: &Screen) -> f64 {
    if screen.work.bottom < screen.bounds.bottom {
        screen.work.bottom
    } else {
        screen.bounds.bottom - DEFAULT_TASKBAR_HEIGHT * screen.scale
    }
}

/// 實體像素。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// 視窗的實體像素範圍，以及內容在視窗裡的位置（96 DPI 的單位，原點是視窗左上角）。
/// 視窗下緣就是工作列上緣，所以 icon 會落在視窗下方，項目才會像從工作列後方冒出。
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub pixels: PixelRect,
    pub scale: f64,
    pub icon: Point,
    pub centers: Vec<Point>,
    pub arcs: Vec<Arc>,
    /// 格狀的共用底板，不含邊；弧形是 None。
    pub plate: Option<Rect>,
    /// 名稱的下緣在項目的上緣往上多遠；格狀是從最上面一列的項目算，每個項目都一樣高。
    pub name_gap: f64,
}

impl Frame {
    pub fn compute(kind: LayoutKind, count: usize, anchor: &Anchor) -> Self {
        let (icon, screen, scale) = (anchor.icon, anchor.screen, anchor.screen.scale);
        let layout = layout::compute(kind, count, icon.x / scale, screen.work.left / scale, screen.work.right / scale);

        // 靠邊平移後，圖示可能在整組的範圍外，視窗仍要包含彈出的起點。
        let reach = ITEM_DIAMETER / 2.0;
        let farthest = farthest(&layout, (icon.y - anchor.taskbar_top) / scale);
        let left = (layout.bounds.left.min(-reach) - SIDE_PADDING).min(farthest.left);
        let right = (layout.bounds.right.max(reach) + SIDE_PADDING).max(farthest.right);
        let top = (layout.bounds.top - TOP_PADDING).min(farthest.top);
        let pixel_left = (icon.x + left * scale).floor().max(screen.bounds.left) as i32;
        let pixel_right = (icon.x + right * scale).ceil().min(screen.bounds.right) as i32;
        let pixel_bottom = anchor.taskbar_top.round_ties_even() as i32;
        let body_top = (pixel_bottom as f64 - (-top * scale).ceil()).max(screen.bounds.top) as i32;
        let highest = layout.items.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let name_gap = TAG_GAP + layout.plate.map_or(0.0, |plate| highest - reach - (plate.top - PLATE_EDGE));
        let hint_top = pixel_bottom as f64 - ((HINT_PADDING + name_gap + reach - highest) * scale).ceil();
        let pixel_top = hint_top.min(body_top as f64).max(screen.bounds.top) as i32;

        let icon_x = (icon.x - pixel_left as f64) / scale;
        let taskbar_y = (pixel_bottom - pixel_top) as f64 / scale;
        // 先照加高前的高度對齊像素再往下移，加高才不會讓項目在螢幕上差 1 像素。
        let (body_y, raised) = ((pixel_bottom - body_top) as f64 / scale, (body_top - pixel_top) as f64 / scale);
        let center = |p: &Point| Point::new(snap(icon_x + p.x, scale), snap(body_y + p.y, scale) + raised);
        Self {
            pixels: PixelRect {
                x: pixel_left,
                y: pixel_top,
                width: pixel_right - pixel_left,
                height: pixel_bottom - pixel_top,
            },
            scale,
            icon: Point::new(icon_x, (icon.y - pixel_top as f64) / scale),
            centers: layout.items.iter().map(center).collect(),
            arcs: layout
                .arcs
                .iter()
                .map(|a| Arc { center: Point::new(icon_x + a.center.x, taskbar_y + a.center.y), ..*a })
                .collect(),
            // 和項目用同一種方式對齊像素，四邊到項目的距離才會一樣。
            plate: layout.plate.map(|plate| {
                let (first, last) = (Point::new(plate.left, plate.top), Point::new(plate.right, plate.bottom));
                let (first, last) = (center(&first), center(&last));
                Rect { left: first.x, top: first.y, right: last.x, bottom: last.y }
            }),
            name_gap,
        }
    }

    /// 整組正中間的 x。
    pub fn middle_x(&self) -> f64 {
        self.plate.map_or_else(|| self.arcs[0].center.x, |plate| middle(plate).x)
    }

    /// 最上面的項目中心的 y。
    pub fn highest(&self) -> f64 {
        self.centers.iter().map(|c| c.y).fold(f64::INFINITY, f64::min)
    }

    pub fn width(&self) -> f64 {
        self.pixels.width as f64 / self.scale
    }

    pub fn height(&self) -> f64 {
        self.pixels.height as f64 / self.scale
    }
}

/// 共用底板與項目（都含邊）彈得最遠時的範圍，座標同 Layout。
/// 不管目前的手感與風格都用同一個範圍，展開時換風格才不用改視窗大小。
fn farthest(layout: &Layout, icon_y: f64) -> Rect {
    let area = match layout.plate {
        // 格狀的底板含邊比每一種項目都寬。
        Some(plate) => expanded(plate, PLATE_EDGE),
        None => {
            // 圓形底滑過時有 2 的邊，比共用底板還寬。
            let half = (PLATE_WIDTH / 2.0 + PLATE_EDGE).max(ITEM_DIAMETER / 2.0 + 2.0);
            // 個數是偶數時，弧的最高點在兩個項目中間，比項目還高。
            let top = layout.arcs.iter().map(|a| a.center.y - a.radius).fold(f64::INFINITY, f64::min) - half;
            Rect { top, ..layout::bounds_of(&layout.items, half) }
        }
    };
    let k = spring::farthest();
    let y = |value: f64| icon_y + (value - icon_y) * k;
    Rect { left: area.left * k, top: y(area.top), right: area.right * k, bottom: y(0.0) }
}

/// 四邊各往外 by。
pub fn expanded(area: Rect, by: f64) -> Rect {
    Rect { left: area.left - by, top: area.top - by, right: area.right + by, bottom: area.bottom + by }
}

/// 對齊整數像素，靜止時的圖示才不會糊。
pub fn snap(value: f64, scale: f64) -> f64 {
    (value * scale).round_ties_even() / scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskbarpop_core::settings::{Feel, Style};
    use taskbarpop_core::spring::Pose;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { left: x, top: y, right: x + width, bottom: y + height }
    }

    fn anchor(icon_x: f64, scale: f64, taskbar: f64) -> Anchor {
        let screen = Screen {
            bounds: rect(0.0, 0.0, 2560.0, 1440.0),
            work: rect(0.0, 0.0, 2560.0, 1440.0 - taskbar * scale),
            scale,
            refresh_ms: 8.33,
        };
        Anchor::from_cursor(Point::new(icon_x, 1400.0), screen)
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 0.001, "{a} != {b}");
    }

    #[test]
    fn button_gives_its_centre_and_the_work_area_gives_the_taskbar_top() {
        let screen = Screen {
            bounds: rect(-2560.0, 0.0, 2560.0, 1440.0),
            work: rect(-2560.0, 0.0, 2560.0, 1392.0),
            scale: 1.0,
            refresh_ms: 8.33,
        };
        let button = rect(-1300.0, 1394.0, 44.0, 44.0);
        let found = Anchor::from_button(button, screen);
        assert_eq!((found.icon, found.taskbar_top, found.button), (Point::new(-1278.0, 1416.0), 1392.0, button));
        let found = Anchor::from_cursor(Point::new(-500.0, 300.0), screen);
        assert_eq!((found.icon, found.button), (Point::new(-500.0, 1416.0), rect(-524.0, 1392.0, 48.0, 48.0)));
        let bounds = rect(0.0, 0.0, 3840.0, 2160.0);
        let hidden = Screen { bounds, work: bounds, scale: 1.5, refresh_ms: 16.67 };
        let found = Anchor::from_cursor(Point::new(1000.0, 2100.0), hidden);
        assert_eq!((found.icon, found.taskbar_top), (Point::new(1000.0, 2124.0), 2088.0));
    }

    #[test]
    fn hotkey_without_a_button_opens_from_the_bottom_centre_of_the_screen() {
        let bounds = rect(0.0, 0.0, 1920.0, 1080.0);
        let shown = Screen { bounds, work: rect(0.0, 0.0, 1920.0, 1032.0), scale: 1.0, refresh_ms: 16.67 };
        // 工作列自動隱藏：工作區延伸到螢幕底部。
        let hidden = Screen { work: bounds, ..shown };
        for screen in [shown, hidden] {
            let found = Anchor::from_screen(screen);
            assert_eq!((found.icon, found.taskbar_top), (Point::new(960.0, 1056.0), 1032.0));
            assert_eq!((found.button, found.screen), (rect(936.0, 1032.0, 48.0, 48.0), screen));
            // 和滑鼠點工作列而找不到按鈕時一致，只是不看滑鼠在哪裡。
            assert_eq!(found, Anchor::from_cursor(Point::new(960.0, 500.0), screen));
            assert_eq!(Frame::compute(LayoutKind::Arc, 1, &found).pixels, PixelRect { x: 860, y: 804, width: 200, height: 228 });
        }
        // 螢幕不是從 0 開始時，中央照它自己的範圍算。
        let left = Screen { bounds: rect(-2560.0, 0.0, 2560.0, 1440.0), work: rect(-2560.0, 0.0, 2560.0, 1392.0), ..shown };
        let found = Anchor::from_screen(left);
        assert_eq!((found.icon, found.taskbar_top), (Point::new(-1280.0, 1416.0), 1392.0));
        // 找得到按鈕時和點工作列一樣用按鈕的位置。
        let button = rect(300.0, 1034.0, 44.0, 44.0);
        let found = Anchor::from_button(button, shown);
        assert_eq!((found.icon, found.taskbar_top, found.button), (Point::new(322.0, 1056.0), 1032.0, button));
    }

    #[test]
    fn nearest_visible_button_wins() {
        let (left, right) = (rect(-1300.0, 1394.0, 44.0, 44.0), rect(1260.0, 1394.0, 44.0, 44.0));
        assert_eq!(nearest(&[right, left], Point::new(-900.0, 1410.0)), Some(left));
        assert_eq!(nearest(&[left, right], Point::new(900.0, 1410.0)), Some(right));
        assert_eq!(nearest(&[Rect::default(), right], Point::new(0.0, 0.0)), Some(right));
        assert_eq!(nearest(&[Rect::default()], Point::new(0.0, 0.0)), None);
    }

    #[test]
    fn window_ends_at_the_taskbar_and_the_icon_lies_below_it() {
        let frame = Frame::compute(LayoutKind::Arc, 1, &anchor(1000.0, 1.0, 48.0));
        assert_eq!(frame.pixels, PixelRect { x: 900, y: 1164, width: 200, height: 228 });
        assert_eq!((frame.icon, &frame.centers[..]), (Point::new(100.0, 252.0), &[Point::new(100.0, 78.0)][..]));
        assert_eq!(frame.arcs[0].center, Point::new(100.0, 210.0));
    }

    /// 個數、工作列高度、縮放、加高前的視窗高度、視窗高度、最高的項目中心在工作列上緣上方多遠。
    #[test]
    fn room_for_the_hint_only_raises_the_top() {
        for (count, taskbar, scale, before, height, highest) in [
            (1, 32.0, 1.0, 223, 228, 150.0),
            (5, 32.0, 1.0, 223, 228, 150.0),
            (6, 32.0, 1.0, 223, 224, 146.0),
            (8, 32.0, 1.0, 312, 312, 221.0),
            (12, 32.0, 1.0, 312, 312, 224.0),
            (1, 48.0, 1.0, 224, 228, 150.0),
            (6, 48.0, 1.0, 224, 224, 146.0),
            (8, 48.0, 1.0, 314, 314, 221.0),
            (12, 48.0, 1.0, 314, 314, 224.0),
            (1, 32.0, 1.5, 334, 342, 225.0),
            (6, 32.0, 1.5, 334, 336, 218.0),
            (8, 32.0, 1.5, 468, 468, 332.0),
            (12, 48.0, 1.5, 470, 470, 336.0),
            // 125% 時最高的項目剛好落在兩個像素中間，只加高視窗會讓它差 1 像素。
            (1, 32.0, 1.25, 278, 285, 188.0),
            (5, 48.0, 1.25, 280, 285, 188.0),
        ] {
            let anchor = anchor(1280.0, scale, taskbar);
            let frame = Frame::compute(LayoutKind::Arc, count, &anchor);
            assert_eq!(frame.pixels.height, height, "{count} {taskbar} {scale}");
            assert!((0.0..=6.0).contains(&((height - before) as f64 / scale)));
            let y = frame.pixels.y as f64;
            assert_eq!(anchor.taskbar_top, y + height as f64);
            let top = frame.centers.iter().map(|c| c.y).fold(f64::INFINITY, f64::min);
            near(anchor.taskbar_top - highest, y + top * scale);
            near(anchor.icon.y, y + frame.icon.y * scale);
            frame.arcs.iter().for_each(|a| near(anchor.taskbar_top - 18.0 * scale, y + a.center.y * scale));
        }
    }

    #[test]
    fn scaled_screens_use_whole_pixel_centres() {
        for scale in [1.25, 1.5, 2.0] {
            let frame = Frame::compute(LayoutKind::Arc, 4, &anchor(1001.0, scale, 48.0));
            near(1001.0, frame.pixels.x as f64 + frame.icon.x * scale);
            for center in &frame.centers {
                near((center.x * scale).round(), center.x * scale);
                near((center.y * scale).round(), center.y * scale);
            }
            assert!((frame.centers[2].distance(frame.centers[1]) - 68.0).abs() <= 1.001 / scale);
        }
    }

    #[test]
    fn near_an_edge_the_window_stays_on_the_screen_and_contains_the_icon() {
        for icon_x in [24.0, 2536.0] {
            let frame = Frame::compute(LayoutKind::Arc, 6, &anchor(icon_x, 1.0, 48.0));
            assert!(frame.pixels.x >= 0 && frame.pixels.x + frame.pixels.width <= 2560);
            near(icon_x, frame.pixels.x as f64 + frame.icon.x);
            assert!((0.0..=frame.width()).contains(&frame.icon.x));
            assert!(frame.centers.iter().all(|c| c.x >= 39.5 && c.x <= frame.width() - 39.5));
        }
    }

    fn open_poses(frame: &Frame, style: Style, feel: Feel, elapsed: f64) -> (Vec<Pose>, Pose) {
        let count = frame.centers.len();
        let item = |(i, &c): (usize, &Point)| spring::open_item(style, i, count, frame.icon - c, elapsed, feel);
        (frame.centers.iter().enumerate().map(item).collect(), spring::open_plate(elapsed, feel))
    }

    /// 共用底板含邊的範圍。
    fn plate_area(frame: &Frame) -> Rect {
        if let Some(plate) = frame.plate {
            return Rect { left: plate.left - 1.0, top: plate.top - 1.0, right: plate.right + 1.0, bottom: plate.bottom + 1.0 };
        }
        let ends: Vec<f64> = frame.arcs.iter().flat_map(|a| [a.at(a.start).x, a.at(a.end).x]).collect();
        let top = frame.arcs.iter().map(|a| a.center.y - a.radius).fold(f64::INFINITY, f64::min);
        Rect {
            left: ends.iter().copied().fold(f64::INFINITY, f64::min) - 29.0,
            top: top - 29.0,
            right: ends.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 29.0,
            bottom: frame.height(),
        }
    }

    /// 靠邊時左右可以超出，但只限視窗已經貼齊螢幕邊緣的那一側。
    fn assert_inside(frame: &Frame, style: Style, items: &[Pose], plate: Pose, middle: bool, when: &str) {
        let mut areas: Vec<Rect> = items
            .iter()
            .zip(&frame.centers)
            .map(|(p, &c)| layout::bounds_of(&[Point::new(c.x + p.x, c.y + p.y)], 31.0 * p.scale))
            .collect();
        if style == Style::Fan {
            let (area, k, icon) = (plate_area(frame), plate.scale, frame.icon);
            areas.push(Rect {
                left: icon.x + (area.left - icon.x) * k,
                top: icon.y + (area.top - icon.y) * k,
                right: icon.x + (area.right - icon.x) * k,
                bottom: 0.0,
            });
        }
        for area in areas {
            assert!(area.top >= -1e-6, "{when}: top {}", area.top);
            assert!(!(middle || frame.pixels.x > 0) || area.left >= -1e-6, "{when}: left {}", area.left);
            let right = middle || frame.pixels.x + frame.pixels.width < 2560;
            assert!(!right || area.right <= frame.width() + 1e-6, "{when}: right {}", area.right);
        }
    }

    /// 兩種布局的 1 到 12 個。
    fn layouts() -> impl Iterator<Item = (LayoutKind, usize)> {
        LayoutKind::ALL.iter().flat_map(|&kind| (1..=12).map(move |count| (kind, count)))
    }

    #[test]
    fn grid_plate_surrounds_the_items_and_names_go_above_it() {
        // 圖示靠邊時整組平移，底板跟著項目。
        for (icon_x, scale) in [(1280.0, 1.0), (24.0, 1.0), (2536.0, 1.0), (1001.0, 1.25), (1281.0, 1.5), (1281.0, 2.0)] {
            for count in 1..=12 {
                let frame = Frame::compute(LayoutKind::Grid, count, &anchor(icon_x, scale, 48.0));
                assert_eq!((frame.arcs.len(), frame.name_gap), (0, 8.0));
                let (plate, around) = (frame.plate.unwrap(), layout::bounds_of(&frame.centers, 32.0));
                for (a, b) in [(plate.left, around.left), (plate.top, around.top), (plate.right, around.right), (plate.bottom, around.bottom)] {
                    assert!((a - b).abs() <= 1.001 / scale, "{count} {scale}: {a} != {b}");
                    near((a * scale).round(), a * scale);
                }
            }
        }
        // 上 3 下 2：最高的中心在工作列上緣往上 116，再往上 29 + 8 + 45 是視窗上緣。
        let frame = Frame::compute(LayoutKind::Grid, 5, &anchor(1000.0, 1.0, 48.0));
        assert_eq!(frame.pixels, PixelRect { x: 832, y: 1194, width: 336, height: 198 });
        assert_eq!(frame.plate, Some(Rect { left: 68.0, top: 50.0, right: 268.0, bottom: 182.0 }));
        assert_eq!((frame.middle_x(), frame.highest()), (168.0, 82.0));
        let frame = Frame::compute(LayoutKind::Arc, 5, &anchor(1000.0, 1.0, 48.0));
        assert_eq!((frame.plate, frame.name_gap, frame.middle_x()), (None, 4.0, frame.icon.x));
    }

    #[test]
    fn nothing_leaves_the_window_while_opening_and_settling_is_smooth() {
        for &style in Style::ALL {
            for &feel in Feel::ALL {
                for scale in [1.0, 1.5] {
                    for icon_x in [24.0 * scale, 1280.0, 2560.0 - 24.0 * scale] {
                        for (kind, count) in layouts() {
                            let frame = Frame::compute(kind, count, &anchor(icon_x, scale, 48.0));
                            for ms in (0..=1000).step_by(4) {
                                let (items, plate) = open_poses(&frame, style, feel, ms as f64 / 1000.0);
                                let when = format!("{kind:?} {style:?} {feel:?} {scale} {icon_x} {count} {ms}ms");
                                assert_inside(&frame, style, &items, plate, icon_x == 1280.0, &when);
                            }
                            let seconds = spring::open_seconds(feel);
                            let (items, plate) = open_poses(&frame, style, feel, seconds - 0.000001);
                            assert!(items.iter().all(|p| p.x.hypot(p.y) <= 0.5));
                            let area = plate_area(&frame);
                            let corner = |x| Point::new(x, area.top).distance(frame.icon);
                            assert!((1.0 - plate.scale).abs() * corner(area.left).max(corner(area.right)) <= 0.5);
                        }
                    }
                }
            }
        }
    }

    /// 展開到一半開始收合，走完整個收合；every 是相隔幾毫秒看一次。
    fn assert_closing_stays_inside(kind: LayoutKind, count: usize, style: Style, feel: Feel, scale: f64, icon_x: f64, every: usize) {
        let frame = Frame::compute(kind, count, &anchor(icon_x, scale, 48.0));
        let end = spring::close_end_scale(style);
        for from in (100..=400).step_by(every) {
            let (items, plate) = open_poses(&frame, style, feel, from as f64 / 1000.0);
            for ms in (0..=212).step_by(every) {
                let at = ms as f64 / 1000.0;
                let close = |(p, &c): (&Pose, &Point)| spring::close(*p, frame.icon - c, end, at);
                let closing: Vec<Pose> = items.iter().zip(&frame.centers).map(close).collect();
                let plate = spring::close(plate, Point::default(), end, at);
                let when = format!("{kind:?} {style:?} {feel:?} {scale} {icon_x} {count} {from} {ms}");
                assert_inside(&frame, style, &closing, plate, icon_x == 1280.0, &when);
            }
        }
    }

    #[test]
    fn nothing_leaves_the_window_when_closed_at_any_moment() {
        for &style in Style::ALL {
            for (kind, count) in layouts() {
                // 彈得最遠的手感看得最細，其餘的組合看得粗一點，測試才不會太久。
                assert_closing_stays_inside(kind, count, style, Feel::Bouncy, 1.0, 1280.0, 4);
                for &feel in Feel::ALL {
                    for scale in [1.0, 1.5] {
                        for icon_x in [24.0 * scale, 1280.0, 2560.0 - 24.0 * scale] {
                            assert_closing_stays_inside(kind, count, style, feel, scale, icon_x, 20);
                        }
                    }
                }
            }
        }
    }
}
