//! x.y.z 的版本號，逐段比數字。

/// 執行中的程式的版本。
pub const CURRENT: &str = match test_version() {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// 測試版可以在建置時指定版本，才能檢查從一版更新到下一版。
const fn test_version() -> Option<&'static str> {
    if cfg!(feature = "update-test") { option_env!("TASKBARPOP_VERSION") } else { None }
}

/// 兩個都是 x.y.z，而且 candidate 比較新。
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let current = current.split('+').next().unwrap_or_default();
    parse(candidate).zip(parse(current)).is_some_and(|(a, b)| a > b)
}

pub fn is_valid(version: &str) -> bool {
    parse(version).is_some()
}

fn parse(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(number).collect();
    parts?.try_into().ok()
}

// 版本會放進檔名與網址，同一個版本只能有一種寫法，所以不接受開頭多的 0、正負號與空白。
fn number(part: &str) -> Option<u32> {
    let plain = (1..=9).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) && (part.len() == 1 || !part.starts_with('0'));
    plain.then(|| part.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_number() {
        for (candidate, current, newer) in [
            ("1.0.1", "1.0.0", true),
            ("1.10.0", "1.9.9", true),
            ("2.0.0", "1.99.99", true),
            ("1.0.0", "1.0.0", false),
            ("1.0.0", "1.0.1", false),
            ("1.1.0", "1.0.0+abc", true),
            ("1.0", "0.9.0", false),
            ("1.1.0", "x", false),
        ] {
            assert_eq!(is_newer(candidate, current), newer, "{candidate} {current}");
        }
        assert!(is_valid(CURRENT) && is_valid("0.0.0") && is_valid("999999999.0.1"));
        for bad in ["", "1", "1.2", "1.2.3.4", "01.2.3", "1.02.3", "+1.2.3", "1.2.-3", " 1.2.3", "1.2.3+a", "1.2.1234567890", "1..3", "１.2.3"] {
            assert!(!is_valid(bad), "{bad}");
        }
    }
}
