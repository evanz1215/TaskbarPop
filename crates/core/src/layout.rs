//! 項目排成弧形的位置，單位是 DIP。

pub const MAX_ITEMS: usize = 12;
pub const ITEM_DIAMETER: f64 = 58.0;
pub const MARGIN: f64 = 11.0;
pub const INNER_RADIUS: f64 = 132.0;
pub const OUTER_RADIUS: f64 = 206.0;
pub const CENTER_Y: f64 = -18.0;

const CHORD: f64 = 68.0;
const MAX_IN_SINGLE_RING: usize = 6;
const MAX_IN_INNER_RING: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

impl std::ops::Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point {
        Point::new(self.x + other.x, self.y + other.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        Point::new(self.x - other.x, self.y - other.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// 角度為弧度，0 是正上方，往右為正。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arc {
    pub center: Point,
    pub radius: f64,
    pub start: f64,
    pub end: f64,
}

impl Arc {
    pub fn at(&self, angle: f64) -> Point {
        Point::new(self.center.x + self.radius * angle.sin(), self.center.y - self.radius * angle.cos())
    }
}

/// 座標原點是「圖示中心 X、工作列上緣 Y」，向上為負，已含靠邊時的平移。
/// items 由內圈到外圈、每圈由左到右；arcs 由內到外，只有一個項目時起迄角相同。
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub items: Vec<Point>,
    pub arcs: Vec<Arc>,
    pub bounds: Rect,
    pub shift_x: f64,
}

/// count 不在 1 到 12 之間時會 panic。
pub fn compute(count: usize, icon_x: f64, work_left: f64, work_right: f64) -> Layout {
    assert!((1..=MAX_ITEMS).contains(&count), "count must be 1..=12, got {count}");

    let inner = if count <= MAX_IN_SINGLE_RING { count } else { (count / 2).min(MAX_IN_INNER_RING) };
    let mut items = Vec::with_capacity(count);
    let mut arcs = Vec::with_capacity(2);
    for (in_ring, radius) in [(inner, INNER_RADIUS), (count - inner, OUTER_RADIUS)] {
        if in_ring == 0 {
            continue;
        }
        let step = 2.0 * (CHORD / 2.0 / radius).asin();
        let half = step * (in_ring - 1) as f64 / 2.0;
        let arc = Arc { center: Point::new(0.0, CENTER_Y), radius, start: -half, end: half };
        items.extend((0..in_ring).map(|k| arc.at(step * k as f64 - half)));
        arcs.push(arc);
    }

    let mut bounds = bounds_of(&items, ITEM_DIAMETER / 2.0 + MARGIN);
    let shift = shift_into(icon_x + bounds.left, icon_x + bounds.right, work_left, work_right);
    items.iter_mut().for_each(|p| p.x += shift);
    arcs.iter_mut().for_each(|a| a.center.x += shift);
    bounds.left += shift;
    bounds.right += shift;
    Layout { items, arcs, bounds, shift_x: shift }
}

/// 包住所有點，再往外 reach。
pub fn bounds_of(points: &[Point], reach: f64) -> Rect {
    let min = |of: fn(&Point) -> f64| points.iter().map(of).fold(f64::INFINITY, f64::min);
    let max = |of: fn(&Point) -> f64| points.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
    Rect { left: min(|p| p.x) - reach, top: min(|p| p.y) - reach, right: max(|p| p.x) + reach, bottom: max(|p| p.y) + reach }
}

fn shift_into(left: f64, right: f64, work_left: f64, work_right: f64) -> f64 {
    // 工作區比整組還窄時放中間，兩側超出一樣多。
    if right - left > work_right - work_left {
        (work_left + work_right - left - right) / 2.0
    } else if left < work_left {
        work_left - left
    } else if right > work_right {
        work_right - right
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::near;

    const LEFT: f64 = -1920.0;
    const RIGHT: f64 = 0.0;
    const MIDDLE: f64 = -960.0;

    fn at(count: usize, icon_x: f64) -> Layout {
        compute(count, icon_x, LEFT, RIGHT)
    }

    #[track_caller]
    fn assert_points(expected: &[f64], actual: &[Point]) {
        assert_eq!(expected.len(), actual.len() * 2);
        for (pair, point) in expected.chunks(2).zip(actual) {
            near(pair[0], point.x, 0.001);
            near(pair[1], point.y, 0.001);
        }
    }

    #[test]
    fn one_item_sits_straight_above_the_icon() {
        let layout = at(1, MIDDLE);
        assert_points(&[0.0, -150.0], &layout.items);
        assert_eq!(layout.bounds, Rect { left: -40.0, top: -190.0, right: 40.0, bottom: -110.0 });
        assert_eq!(layout.arcs, [Arc { center: Point::new(0.0, -18.0), radius: 132.0, start: 0.0, end: 0.0 }]);
    }

    #[test]
    fn four_items_form_one_arc() {
        assert_points(&[-92.977, -111.6978, -34.0, -145.5461, 34.0, -145.5461, 92.977, -111.6978], &at(4, MIDDLE).items);
    }

    #[test]
    fn seven_items_are_three_inside_and_four_outside() {
        assert_points(
            &[
                -65.7056, -132.4848, 0.0, -150.0, 65.7056, -132.4848, -98.2952, -199.036, -34.0, -221.1748, 34.0,
                -221.1748, 98.2952, -199.036,
            ],
            &at(7, MIDDLE).items,
        );
    }

    #[test]
    fn twelve_items_are_five_inside_and_seven_outside() {
        assert_points(
            &[
                -113.9741, -84.5876, -65.7056, -132.4848, 0.0, -150.0, 65.7056, -132.4848, 113.9741, -84.5876,
                -172.7668, -130.1947, -126.8269, -180.3297, -67.0674, -212.7767, 0.0, -224.0, 67.0674, -212.7767,
                126.8269, -180.3297, 172.7668, -130.1947,
            ],
            &at(12, MIDDLE).items,
        );
    }

    #[test]
    fn items_never_overlap_and_stay_above_the_taskbar() {
        for count in 1..=12 {
            let items = at(count, MIDDLE).items;
            assert_eq!(items.len(), count);
            for i in 0..count {
                assert!(items[i].y + ITEM_DIAMETER / 2.0 <= 0.0);
                for j in i + 1..count {
                    assert!(items[i].distance(items[j]) >= 62.0, "{count}: {i} and {j}");
                }
            }
        }
    }

    #[test]
    fn icon_at_either_edge_shifts_the_whole_group_into_the_work_area() {
        for count in 1..=12 {
            let middle = at(count, MIDDLE);
            assert_eq!(middle.shift_x, 0.0);
            for icon_x in [LEFT + 24.0, RIGHT - 24.0] {
                let layout = at(count, icon_x);
                // 剛好貼齊那一側的邊界，留白 11 也算在內。
                let edges = bounds_of(&layout.items, 40.0);
                let gap = if icon_x < MIDDLE { icon_x + edges.left - LEFT } else { RIGHT - (icon_x + edges.right) };
                near(0.0, gap, 0.001);
                assert!(icon_x + layout.bounds.left >= LEFT - 0.001);
                assert!(icon_x + layout.bounds.right <= RIGHT + 0.001);
                let expected: Vec<f64> = middle.items.iter().flat_map(|p| [p.x + layout.shift_x, p.y]).collect();
                assert_points(&expected, &layout.items);
            }
        }
    }

    #[test]
    fn arcs_run_through_the_items() {
        for count in 1..=12 {
            let layout = at(count, LEFT + 24.0);
            let ends: Vec<Point> = layout.arcs.iter().flat_map(|a| [a.at(a.start), a.at(a.end)]).collect();
            let inner = if count <= 6 { count } else { (count / 2).min(5) };
            let indexes = if count <= 6 { vec![0, count - 1] } else { vec![0, inner - 1, inner, count - 1] };
            let expected: Vec<f64> = indexes.iter().flat_map(|&i| [layout.items[i].x, layout.items[i].y]).collect();
            assert_points(&expected, &ends);
        }
    }

    #[test]
    fn counts_outside_1_to_12_are_rejected() {
        for count in [0, 13] {
            assert!(std::panic::catch_unwind(|| at(count, MIDDLE)).is_err());
        }
    }
}
