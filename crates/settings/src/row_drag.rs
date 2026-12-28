//! 拖曳排序時的位置計算；每一列的高度都相同。

/// 滑鼠最靠近哪兩列之間：0 是第一列上方，count 是最後一列下方。
pub fn gap_at(y: f32, row_height: f32, count: usize) -> usize {
    (y / row_height).round().clamp(0.0, count as f32) as usize
}

/// 把第 from 列放到那個空隙後，它會是第幾列。
pub fn target(from: usize, gap: usize) -> usize {
    if gap > from { gap - 1 } else { gap }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_is_the_nearest_and_the_row_itself_does_not_count() {
        for (y, gap) in [(-50.0, 0), (0.0, 0), (20.0, 0), (22.0, 1), (62.0, 1), (64.0, 2), (999.0, 3)] {
            assert_eq!(gap_at(y, 42.0, 3), gap, "{y}");
        }
        for (from, gap, to) in [(1, 0, 0), (1, 1, 1), (1, 2, 1), (1, 3, 2), (0, 3, 2)] {
            assert_eq!(target(from, gap), to);
        }
    }
}
