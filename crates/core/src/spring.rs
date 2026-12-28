//! 展開與收合的動畫。時間單位都是秒；origin 是圖示中心減去該項目展開後的位置。

use crate::layout::Point;
use crate::settings::{Feel, Style};

pub const CLOSE_SECONDS: f64 = 0.21;
pub const PLATE_MIN_SCALE: f64 = 0.02;
pub const ITEM_MIN_SCALE: f64 = 0.35;

const W: f64 = 17.0;
const BOUNCY_DAMPING: f64 = 0.52;
const STAGGER_SECONDS: f64 = 0.016;
const FADE_IN_SECONDS: f64 = 0.05;
const FADE_OUT_PART: f64 = 0.2;

/// 某一瞬間相對於展開後位置的位移、縮放與不透明度。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub opacity: f64,
}

impl Pose {
    pub const REST: Pose = Pose::new(0.0, 0.0, 1.0, 1.0);

    pub const fn new(x: f64, y: f64, scale: f64, opacity: f64) -> Self {
        Self { x, y, scale, opacity }
    }
}

/// 項目與底板離圖示中心最遠時，是展開後距離的幾倍：Q 彈彈到最高點，又剛好在那時收合而再往外一點。
pub fn farthest() -> f64 {
    let overshoot = (-std::f64::consts::PI * BOUNCY_DAMPING / (1.0 - BOUNCY_DAMPING * BOUNCY_DAMPING).sqrt()).exp();
    (1.0 + overshoot) * (1.0 - ease_in(4.0 / 11.0))
}

/// 展開全長；彈得越久的手感越長，停下時才不會跳一下。
pub fn open_seconds(feel: Feel) -> f64 {
    match feel {
        Feel::Smooth => 0.70,
        Feel::Soft => 0.62,
        Feel::Bouncy => 0.95,
    }
}

pub fn spring(t: f64, feel: Feel) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= open_seconds(feel) {
        return 1.0;
    }
    let damping = match feel {
        // 臨界阻尼時 d 是 0，欠阻尼公式會除以零。
        Feel::Smooth => return 1.0 - (-W * t).exp() * (1.0 + W * t),
        Feel::Soft => 0.74,
        Feel::Bouncy => BOUNCY_DAMPING,
    };
    let d = W * (1.0 - damping * damping).sqrt();
    1.0 - (-damping * W * t).exp() * ((d * t).cos() + damping * W / d * (d * t).sin())
}

pub fn ease_in(u: f64) -> f64 {
    u * u * (2.2 * u - 1.2)
}

pub fn delay(index: usize, count: usize) -> f64 {
    (index as f64 - (count as f64 - 1.0) / 2.0).abs() * STAGGER_SECONDS
}

pub fn open_item(style: Style, index: usize, count: usize, origin: Point, elapsed: f64, feel: Feel) -> Pose {
    // 有延遲的項目這時還差一點點，直接落定才不會停在半路。
    if elapsed >= open_seconds(feel) {
        return Pose::REST;
    }
    if style == Style::Fan {
        let p = spring(elapsed, feel);
        return Pose::new(origin.x * (1.0 - p), origin.y * (1.0 - p), p, fade_in(elapsed));
    }
    let t = elapsed - delay(index, count);
    let y = spring(t, feel);
    let x = spring(t * 0.9, feel);
    Pose::new(origin.x * (1.0 - x), origin.y * (1.0 - y), ITEM_MIN_SCALE + (1.0 - ITEM_MIN_SCALE) * y, fade_in(t))
}

/// 底板以圖示中心為縮放原點，所以沒有位移。
pub fn open_plate(elapsed: f64, feel: Feel) -> Pose {
    if elapsed >= open_seconds(feel) {
        return Pose::REST;
    }
    Pose::new(0.0, 0.0, spring(elapsed, feel).max(PLATE_MIN_SCALE), fade_in(elapsed))
}

/// 從 from 走到圖示中心；底板的 origin 傳 (0, 0)。
pub fn close(from: Pose, origin: Point, end_scale: f64, elapsed: f64) -> Pose {
    let u = (elapsed / CLOSE_SECONDS).clamp(0.0, 1.0);
    let q = ease_in(u);
    let fade = ((1.0 - u) / FADE_OUT_PART).min(1.0);
    Pose::new(
        from.x + (origin.x - from.x) * q,
        from.y + (origin.y - from.y) * q,
        (from.scale + (end_scale - from.scale) * q).max(0.0),
        from.opacity * fade,
    )
}

pub fn close_end_scale(style: Style) -> f64 {
    if style == Style::Fan { PLATE_MIN_SCALE } else { ITEM_MIN_SCALE }
}

fn fade_in(t: f64) -> f64 {
    (t / FADE_IN_SECONDS).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::near;

    const ORIGIN: Point = Point::new(100.0, 200.0);

    #[track_caller]
    fn assert_pose(expected: (f64, f64, f64, f64), actual: Pose) {
        near(expected.0, actual.x, 0.0001);
        near(expected.1, actual.y, 0.0001);
        near(expected.2, actual.scale, 0.0001);
        near(expected.3, actual.opacity, 0.0001);
    }

    #[test]
    fn spring_matches_the_reference_curve() {
        for (t, expected) in [
            (-1.0, 0.0),
            (0.0, 0.0),
            (0.05, 0.2342924),
            (0.1, 0.5976212),
            (0.2, 0.9859796),
            (0.275, 1.0315438),
            (0.4, 1.0080127),
        ] {
            near(expected, spring(t, Feel::Soft), 0.000001);
        }
        assert_eq!(spring(0.62, Feel::Soft), 1.0);
    }

    #[test]
    fn each_feel_has_its_own_curve_and_length() {
        for (feel, at_tenth, seconds) in
            [(Feel::Smooth, 0.50675, 0.70), (Feel::Soft, 0.59762, 0.62), (Feel::Bouncy, 0.70134, 0.95)]
        {
            assert_eq!(spring(0.0, feel), 0.0);
            near(at_tenth, spring(0.1, feel), 0.0001);
            assert_ne!(spring(seconds - 0.001, feel), 1.0);
            assert_eq!(spring(seconds, feel), 1.0);
        }
    }

    #[test]
    fn delay_grows_from_the_middle_outwards() {
        for (k, expected) in [0.024, 0.008, 0.008, 0.024].into_iter().enumerate() {
            near(expected, delay(k, 4), 1e-9);
        }
    }

    #[test]
    fn separate_items_move_faster_up_than_sideways() {
        for style in [Style::Circle, Style::Bare] {
            // spring(0.1) = 0.5976212、spring(0.09) = 0.5299619
            assert_pose((47.00381, 80.47575, 0.7384538, 1.0), open_item(style, 1, 3, ORIGIN, 0.1, Feel::Soft));
            assert_pose((47.00381, 80.47575, 0.7384538, 1.0), open_item(style, 0, 3, ORIGIN, 0.116, Feel::Soft));
            assert_pose((100.0, 200.0, 0.35, 0.0), open_item(style, 0, 3, ORIGIN, 0.016, Feel::Soft));
        }
    }

    #[test]
    fn fan_items_follow_the_plate_without_delay() {
        assert_pose((40.23788, 80.47575, 0.5976212, 1.0), open_item(Style::Fan, 0, 6, ORIGIN, 0.1, Feel::Soft));
        assert_pose((0.0, 0.0, 0.5976212, 1.0), open_plate(0.1, Feel::Soft));
        assert_pose((0.0, 0.0, 0.02, 0.2), open_plate(0.01, Feel::Soft));
        assert_pose((0.0, 0.0, 0.02, 0.0), open_plate(0.0, Feel::Soft));
    }

    #[test]
    fn opening_ends_exactly_in_place_even_for_the_most_delayed_item() {
        for style in [Style::Circle, Style::Fan, Style::Bare] {
            assert_eq!(open_item(style, 0, 12, ORIGIN, 0.62, Feel::Soft), Pose::REST);
        }
        assert_eq!(open_plate(0.62, Feel::Soft), Pose::REST);
    }

    #[test]
    fn closing_starts_where_the_item_is_and_ends_at_the_icon() {
        let from = Pose::new(10.0, 20.0, 0.8, 0.5);
        assert_pose((10.0, 20.0, 0.8, 0.5), close(from, ORIGIN, 0.35, 0.0));
        // u = 0.5：ease_in = 0.25 × (1.1 − 1.2) = −0.025，先微微往外再收
        assert_pose((7.75, 15.5, 0.81125, 0.5), close(from, ORIGIN, 0.35, 0.105));
        // u = 0.9：ease_in = 0.81 × 0.78 = 0.6318，淡出剩一半
        assert_pose((66.862, 133.724, 0.51569, 0.25), close(from, ORIGIN, 0.35, 0.189));
        assert_pose((100.0, 200.0, 0.35, 0.0), close(from, ORIGIN, 0.35, 0.21));
        assert_pose((100.0, 200.0, 0.35, 0.0), close(from, ORIGIN, 0.35, 1.0));
    }

    #[test]
    fn fan_closes_into_the_icon_and_the_others_shrink_to_their_start_size() {
        assert_eq!(close_end_scale(Style::Fan), 0.02);
        assert_eq!(close_end_scale(Style::Circle), 0.35);
        assert_eq!(close_end_scale(Style::Bare), 0.35);
    }
}
