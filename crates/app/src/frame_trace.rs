//! 記錄一次動畫的畫面間隔；環境變數 TASKBARPOP_TRACE 是 1 時才會用到。時間都是秒。

use std::io::Write;

use taskbarpop_core::paths;

const START_FRAMES: usize = 10;

pub struct FrameTrace {
    label: String,
    refresh_ms: f64,
    /// 收到開啟要求的時間；收合時沒有。
    requested: Option<f64>,
    /// 使用者點擊後程序建立的時間；不是由點擊開始的動畫沒有。
    launched: Option<f64>,
    frames: Vec<f64>,
}

pub fn enabled() -> bool {
    std::env::var(paths::TRACE_VARIABLE).is_ok_and(|value| value == "1")
}

impl FrameTrace {
    pub fn new(label: String, refresh_ms: f64, requested: Option<f64>, launched: Option<f64>) -> Self {
        Self { label, refresh_ms, requested, launched, frames: Vec::with_capacity(256) }
    }

    pub fn is_closing(&self) -> bool {
        self.requested.is_none()
    }

    pub fn frame(&mut self, now: f64) {
        self.frames.push(now);
    }

    /// 寫檔會拖慢畫面，所以等動完才呼叫。
    pub fn save(self) {
        let Some(line) = self.line() else { return };
        let _ = std::fs::create_dir_all(paths::home());
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(paths::trace_file()) {
            let _ = writeln!(file, "{line}");
        }
    }

    fn line(&self) -> Option<String> {
        let first = *self.frames.first()?;
        let intervals: Vec<f64> = self.frames.windows(2).map(|pair| (pair[1] - pair[0]) * 1000.0).collect();
        let since = |start: Option<f64>| start.map(|start| (first - start) * 1000.0);
        let start_max = intervals.iter().take(START_FRAMES).copied().fold(0.0, f64::max);
        Some(describe(&self.label, since(self.launched), since(self.requested), &intervals, self.refresh_ms, start_max))
    }
}

fn describe(label: &str, response: Option<f64>, latency: Option<f64>, intervals: &[f64], refresh: f64, start_max: f64) -> String {
    let mut sorted = intervals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let optional = |name: &str, value: Option<f64>| value.map(|v| format!(" {name}={v:.2}ms")).unwrap_or_default();
    format!(
        "{label}{}{} 畫面數={} 間隔中位數={:.2}ms p95={:.2}ms 更新週期={refresh:.2}ms 開頭最長間隔={start_max:.2}ms",
        optional("反應時間", response),
        optional("開啟耗時", latency),
        sorted.len() + 1,
        percentile(&sorted, 0.5),
        percentile(&sorted, 0.95),
    )
}

/// 最近排名法：至少有這個比例的值不超過結果。
fn percentile(sorted: &[f64], part: f64) -> f64 {
    let rank = (part * sorted.len() as f64).ceil() as usize;
    sorted.get(rank.saturating_sub(1)).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_is_the_smallest_value_covering_that_share() {
        let values: Vec<f64> = (1..=40).map(f64::from).collect();
        assert_eq!((percentile(&values, 0.5), percentile(&values, 0.95)), (20.0, 38.0));
        assert_eq!((percentile(&[7.0], 0.95), percentile(&[], 0.95)), (7.0, 0.0));
    }

    #[test]
    fn line_lists_every_number() {
        let mut trace = FrameTrace::new("dev Circle 展開".into(), 8.333, Some(1.0), Some(0.9));
        assert_eq!(trace.line(), None);
        for at in [1.0875, 1.1045, 1.1126, 1.1209] {
            trace.frame(at);
        }
        assert_eq!(
            trace.line().unwrap(),
            "dev Circle 展開 反應時間=187.50ms 開啟耗時=87.50ms 畫面數=4 間隔中位數=8.30ms p95=17.00ms 更新週期=8.33ms 開頭最長間隔=17.00ms"
        );
    }
}
