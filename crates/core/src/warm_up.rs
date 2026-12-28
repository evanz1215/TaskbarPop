//! 剛開始要求畫面更新的前幾格間隔忽長忽短，等間隔穩定了才開始移動。時間單位是毫秒，從開始暖機起算。

pub const LIMIT_MS: f64 = 60.0;

const STEADY_INTERVALS: u32 = 3;
const TOLERANCE: f64 = 1.5;

pub struct WarmUp {
    refresh_ms: f64,
    last: Option<f64>,
    steady: u32,
}

impl WarmUp {
    pub fn new(refresh_ms: f64) -> Self {
        Self { refresh_ms, last: None, steady: 0 }
    }

    /// 每一格呼叫一次；回 true 代表這一格就可以開始移動。
    pub fn frame(&mut self, elapsed_ms: f64) -> bool {
        // 移動的時間從前一格起算，所以至少要先有一格。
        let Some(last) = self.last.replace(elapsed_ms) else { return false };
        self.steady = if elapsed_ms - last <= self.refresh_ms * TOLERANCE { self.steady + 1 } else { 0 };
        self.steady >= STEADY_INTERVALS || elapsed_ms >= LIMIT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts_at(frames: &[f64]) -> Option<usize> {
        let mut warm_up = WarmUp::new(10.0);
        frames.iter().position(|&at| warm_up.frame(at))
    }

    #[test]
    fn starts_after_three_steady_intervals() {
        assert_eq!(starts_at(&[5.0, 15.0, 30.0, 40.0]), Some(3));
        assert_eq!(starts_at(&[5.0, 15.0, 31.0, 41.0, 51.0, 59.0]), Some(5));
    }

    #[test]
    fn never_waits_longer_than_the_limit_but_needs_two_frames() {
        assert_eq!(starts_at(&[0.0, 20.0, 40.0, 60.0]), Some(3));
        assert_eq!(starts_at(&[100.0, 130.0]), Some(1));
    }
}
