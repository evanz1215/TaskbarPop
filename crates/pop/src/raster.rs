//! 點陣圖。像素是預乘的 0xAARRGGBB，由上到下、由左到右，和 Windows 的 32 位元點陣圖相同。

use crate::theme::Color;

#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// 可以畫上去的範圍；視窗的點陣圖由 Windows 配置，所以不一定是 Bitmap。
pub struct Canvas<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a mut [u32],
}

impl Bitmap {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, pixels: vec![0; width * height] }
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        Canvas { width: self.width, height: self.height, pixels: &mut self.pixels }
    }

    pub fn at(&self, x: usize, y: usize) -> u32 {
        self.pixels[y * self.width + x]
    }

    /// 縮放成指定的大小。縮小時每個像素取涵蓋範圍的平均，細線才不會斷掉。
    pub fn resized(&self, width: usize, height: usize) -> Bitmap {
        if (width, height) == (self.width, self.height) || self.pixels.is_empty() {
            return self.clone();
        }
        let (across, down) = (weights(self.width, width), weights(self.height, height));
        // 先橫向再縱向，中間結果用浮點數才不會累積誤差。
        let mut middle = vec![[0f32; 4]; width * self.height];
        for y in 0..self.height {
            let row = &self.pixels[y * self.width..][..self.width];
            for (x, (start, parts)) in across.iter().enumerate() {
                let sum = &mut middle[y * width + x];
                for (pixel, weight) in row[*start..].iter().zip(parts) {
                    for (channel, value) in sum.iter_mut().zip(pixel.to_le_bytes()) {
                        *channel += value as f32 * weight;
                    }
                }
            }
        }
        let mut out = Bitmap::new(width, height);
        for (y, (start, parts)) in down.iter().enumerate() {
            for x in 0..width {
                let mut sum = [0.5f32; 4];
                for (i, weight) in parts.iter().enumerate() {
                    let from = &middle[(start + i) * width + x];
                    for (channel, value) in sum.iter_mut().zip(from) {
                        *channel += value * weight;
                    }
                }
                out.pixels[y * width + x] = u32::from_le_bytes(sum.map(|c| c as u8));
            }
        }
        out
    }

    /// 完整放進正方形的中間，不變形也不裁切，空的地方透明。
    pub fn fitted(&self, side: usize) -> Bitmap {
        let scale = side as f64 / self.width.max(self.height) as f64;
        let part = |length: usize| ((length as f64 * scale).round() as usize).clamp(1, side);
        let small = self.resized(part(self.width), part(self.height));
        if (small.width, small.height) == (side, side) {
            return small;
        }
        let mut out = Bitmap::new(side, side);
        out.canvas().copy(&small, (side - small.width) as i32 / 2, (side - small.height) as i32 / 2, 256);
        out
    }

    /// 在下方加上往下偏移的模糊陰影。長度都是像素。
    pub fn with_shadow(&self, depth: f64, blur: f64, opacity: f64) -> Bitmap {
        let depth = depth.round() as usize;
        let mut alpha = vec![0f32; self.pixels.len()];
        for (i, pixel) in self.pixels.iter().enumerate().take(self.pixels.len().saturating_sub(depth * self.width)) {
            alpha[i + depth * self.width] = (pixel >> 24) as f32 * opacity as f32;
        }
        // 三次方塊模糊接近高斯模糊，時間和半徑無關。WPF 的模糊半徑約是標準差的三倍。
        let radius = (((4.0 * (blur / 3.0).powi(2) + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
        for _ in 0..3 {
            blur_rows(&mut alpha, self.width, radius);
            blur_columns(&mut alpha, self.width, radius);
        }
        let mut out = Bitmap::new(self.width, self.height);
        for ((out, &pixel), shade) in out.pixels.iter_mut().zip(&self.pixels).zip(alpha) {
            *out = over(((shade + 0.5) as u32).min(255) << 24, pixel);
        }
        out
    }
}

/// 每個輸出像素要從哪一個輸入像素開始、各占多少。
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            if ratio > 1.0 {
                let (start, end) = (i as f64 * ratio, (i + 1) as f64 * ratio);
                let (first, last) = (start as usize, (end.ceil() as usize).min(from));
                let part = |p: usize| ((end.min((p + 1) as f64) - start.max(p as f64)) / ratio) as f32;
                (first, (first..last).map(part).collect())
            } else {
                // 放大時在兩個像素之間取中間值。
                let at = ((i as f64 + 0.5) * ratio - 0.5).clamp(0.0, (from - 1) as f64);
                let first = (at as usize).min(from.saturating_sub(2));
                let part = (at - first as f64) as f32;
                (first, if from == 1 { vec![1.0] } else { vec![1.0 - part, part] })
            }
        })
        .collect()
}

fn blur_rows(alpha: &mut [f32], width: usize, radius: usize) {
    let mut line = vec![0f32; width];
    let part = 1.0 / (2 * radius + 1) as f32;
    for row in alpha.chunks_exact_mut(width) {
        line.copy_from_slice(row);
        let mut sum: f32 = line[..radius.min(width)].iter().sum();
        for x in 0..width {
            sum += line.get(x + radius).copied().unwrap_or(0.0);
            row[x] = sum * part;
            if x >= radius {
                sum -= line[x - radius];
            }
        }
    }
}

// 一次處理一整列，比一欄一欄做更少跳來跳去讀記憶體。
fn blur_columns(alpha: &mut [f32], width: usize, radius: usize) {
    let height = alpha.len() / width;
    let source = alpha.to_vec();
    let part = 1.0 / (2 * radius + 1) as f32;
    let mut sums = vec![0f32; width];
    let row = |y: usize| &source[y * width..][..width];
    for y in 0..radius.min(height) {
        sums.iter_mut().zip(row(y)).for_each(|(sum, value)| *sum += value);
    }
    for y in 0..height {
        if y + radius < height {
            sums.iter_mut().zip(row(y + radius)).for_each(|(sum, value)| *sum += value);
        }
        alpha[y * width..][..width].iter_mut().zip(&sums).for_each(|(out, sum)| *out = sum * part);
        if y >= radius {
            sums.iter_mut().zip(row(y - radius)).for_each(|(sum, value)| *sum -= value);
        }
    }
}

/// 兩個通道一起乘，weight 是 0 到 256。
#[inline(always)]
fn scale(pixel: u32, weight: u32) -> u32 {
    let low = ((pixel & 0x00FF00FF) * weight + 0x00800080) >> 8 & 0x00FF00FF;
    let high = ((pixel >> 8 & 0x00FF00FF) * weight + 0x00800080) & 0xFF00FF00;
    low | high
}

#[inline(always)]
fn mix(a: u32, b: u32, weight: u32) -> u32 {
    let low = ((a & 0x00FF00FF) * (256 - weight) + (b & 0x00FF00FF) * weight) >> 8 & 0x00FF00FF;
    let high = ((a >> 8 & 0x00FF00FF) * (256 - weight) + (b >> 8 & 0x00FF00FF) * weight) & 0xFF00FF00;
    low | high
}

/// 把 top 疊在 bottom 上面。
#[inline(always)]
pub fn over(bottom: u32, top: u32) -> u32 {
    match top >> 24 {
        0 => bottom,
        255 => top,
        // 通道各自最多是自己的不透明度，相加不會溢位。
        alpha => top + scale(bottom, 256 - alpha - (alpha >> 7)),
    }
}

/// 沒有預乘的顏色乘上 0 到 1 的不透明度，變成預乘的像素。
pub fn premultiplied(color: Color, opacity: f64) -> u32 {
    let alpha = (color >> 24) as f64 * opacity.clamp(0.0, 1.0);
    let channel = |shift: u32| ((color >> shift & 255) as f64 * alpha / 255.0).round() as u32;
    (alpha.round() as u32) << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

impl Canvas<'_> {
    pub fn clear(&mut self) {
        self.pixels.fill(0);
    }

    /// 用顏色填滿。coverage 傳回像素中心在形狀裡的程度，0 是外面、1 是裡面。
    pub fn fill(&mut self, area: (f64, f64, f64, f64), color: Color, coverage: impl Fn(f64, f64) -> f64) {
        let limit = |value: f64, max: usize| value.clamp(0.0, max as f64) as usize;
        let (left, top) = (limit(area.0.floor(), self.width), limit(area.1.floor(), self.height));
        let (right, bottom) = (limit(area.2.ceil(), self.width), limit(area.3.ceil(), self.height));
        let solid = premultiplied(color, 1.0);
        for y in top..bottom {
            for x in left..right {
                let part = coverage(x as f64 + 0.5, y as f64 + 0.5);
                if part > 0.0 {
                    let pixel = &mut self.pixels[y * self.width + x];
                    *pixel = over(*pixel, if part >= 1.0 { solid } else { premultiplied(color, part) });
                }
            }
        }
    }

    pub fn disc(&mut self, x: f64, y: f64, radius: f64, color: Color) {
        let reach = radius + 1.0;
        self.fill((x - reach, y - reach, x + reach, y + reach), color, |px, py| radius + 0.5 - (px - x).hypot(py - y));
    }

    pub fn ring(&mut self, x: f64, y: f64, radius: f64, width: f64, color: Color) {
        let reach = radius + width / 2.0 + 1.0;
        self.fill((x - reach, y - reach, x + reach, y + reach), color, |px, py| {
            width / 2.0 + 0.5 - ((px - x).hypot(py - y) - radius).abs()
        });
    }

    pub fn rounded(&mut self, area: (f64, f64, f64, f64), radius: f64, color: Color) {
        let (left, top, right, bottom) = area;
        self.fill(area, color, |x, y| {
            let dx = (left + radius - x).max(x - right + radius);
            let dy = (top + radius - y).max(y - bottom + radius);
            radius + 0.5 - if dx > 0.0 && dy > 0.0 { dx.hypot(dy) } else { dx.max(dy) }
        });
    }

    /// 一條線，兩端是圓的。
    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, color: Color) {
        let ((ax, ay), (bx, by)) = (from, to);
        let (dx, dy) = (bx - ax, by - ay);
        let length = (dx * dx + dy * dy).max(f64::MIN_POSITIVE);
        let reach = width / 2.0 + 1.0;
        let area = (ax.min(bx) - reach, ay.min(by) - reach, ax.max(bx) + reach, ay.max(by) + reach);
        self.fill(area, color, |x, y| {
            let along = (((x - ax) * dx + (y - ay) * dy) / length).clamp(0.0, 1.0);
            width / 2.0 + 0.5 - (x - ax - dx * along).hypot(y - ay - dy * along)
        });
    }

    /// 照原本的大小疊上去；opacity 是 0 到 256。
    pub fn copy(&mut self, image: &Bitmap, left: i32, top: i32, opacity: u32) {
        let first = (-left).max(0) as usize;
        let last = (self.width as i32 - left).clamp(0, image.width as i32) as usize;
        if first >= last {
            return;
        }
        for (y, row) in image.pixels.chunks_exact(image.width).enumerate() {
            let at = top + y as i32;
            if at < 0 || at as usize >= self.height {
                continue;
            }
            let start = at as usize * self.width + (left + first as i32) as usize;
            for (pixel, &new) in self.pixels[start..].iter_mut().zip(&row[first..last]) {
                if new != 0 {
                    *pixel = over(*pixel, if opacity < 256 { scale(new, opacity) } else { new });
                }
            }
        }
    }

    /// 縮放後疊上去；(x, y) 是圖片左上角落在哪裡，可以不是整數。
    pub fn draw(&mut self, image: &Bitmap, x: f64, y: f64, zoom: f64, opacity: f64) {
        let opacity = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
        if opacity == 0 || zoom <= 0.0 {
            return;
        }
        if zoom == 1.0 && (x - x.round()).abs() < 1e-6 && (y - y.round()).abs() < 1e-6 {
            return self.copy(image, x.round() as i32, y.round() as i32, opacity);
        }
        let (width, height) = (image.width as f64, image.height as f64);
        let limit = |value: f64, max: usize| value.clamp(0.0, max as f64) as usize;
        let (left, right) = (limit(x.floor(), self.width), limit((x + width * zoom).ceil(), self.width));
        let (top, bottom) = (limit(y.floor(), self.height), limit((y + height * zoom).ceil(), self.height));
        let step = (65536.0 / zoom) as i64;
        let from = |pixel: usize, origin: f64| (((pixel as f64 + 0.5 - origin) / zoom - 0.5) * 65536.0) as i64;
        let (across, down) = (image.width as i64, image.height as i64);
        for row in top..bottom {
            let v = from(row, y);
            let (line, part_y) = (v >> 16, (v >> 8 & 255) as u32);
            if line < 0 || line + 1 >= down {
                continue;
            }
            let upper = &image.pixels[line as usize * image.width..][..image.width];
            let lower = &image.pixels[(line as usize + 1) * image.width..][..image.width];
            let mut u = from(left, x);
            for pixel in &mut self.pixels[row * self.width + left..row * self.width + right.max(left)] {
                let (column, part_x) = (u >> 16, (u >> 8 & 255) as u32);
                u += step;
                if column < 0 || column + 1 >= across {
                    continue;
                }
                let i = column as usize;
                let (a, b, c, d) = (upper[i], upper[i + 1], lower[i], lower[i + 1]);
                if a | b | c | d == 0 {
                    continue;
                }
                let new = mix(mix(a, b, part_x), mix(c, d, part_x), part_y);
                *pixel = over(*pixel, if opacity < 256 { scale(new, opacity) } else { new });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacking_keeps_opaque_pixels_and_never_overflows() {
        assert_eq!(over(0xFF123456, 0), 0xFF123456);
        assert_eq!(over(0xFF123456, 0xFF654321), 0xFF654321);
        for alpha in 0..=255u32 {
            let top = premultiplied(alpha << 24 | 0xFFFFFF, 1.0);
            let result = over(0xFFFFFFFF, top);
            assert!(result.to_le_bytes().iter().all(|&c| c >= 253), "{alpha}: {result:08x}");
        }
    }

    #[test]
    fn resizing_keeps_a_flat_colour_and_the_average() {
        let flat = Bitmap { width: 96, height: 96, pixels: vec![0xFF336699; 96 * 96] };
        for side in [16, 32, 48, 96, 256] {
            assert!(flat.resized(side, side).pixels.iter().all(|&p| p == 0xFF336699), "{side}");
        }
        let pair = Bitmap { width: 2, height: 1, pixels: vec![0xFF000000, 0xFFFFFFFF] };
        assert_eq!(pair.resized(1, 1).pixels, [0xFF808080]);
    }

    #[test]
    fn fitting_centres_without_stretching() {
        let wide = Bitmap { width: 40, height: 20, pixels: vec![0xFFFF0000; 800] };
        let fitted = wide.fitted(20);
        assert_eq!((fitted.at(10, 4), fitted.at(0, 5), fitted.at(19, 14), fitted.at(10, 15)), (0, 0xFFFF0000, 0xFFFF0000, 0));
    }

    #[test]
    fn unscaled_and_scaled_drawing_agree_at_whole_pixels() {
        let mut image = Bitmap::new(20, 20);
        image.canvas().disc(10.0, 10.0, 7.0, 0xFF2080C0);
        let (mut plain, mut nearly) = (Bitmap::new(30, 30), Bitmap::new(30, 30));
        plain.canvas().draw(&image, 5.0, 5.0, 1.0, 1.0);
        nearly.canvas().draw(&image, 5.00001, 5.0, 1.0, 1.0);
        let close = |a: u32, b: u32| a.to_le_bytes().iter().zip(b.to_le_bytes()).all(|(&x, y)| x.abs_diff(y) <= 2);
        assert!(plain.pixels.iter().zip(&nearly.pixels).all(|(&a, &b)| close(a, b)));
        // 超出畫布的部分只是不畫。
        plain.canvas().draw(&image, -10.0, 25.0, 1.0, 0.5);
        plain.canvas().draw(&image, 25.5, -10.0, 1.3, 0.5);
    }

    #[test]
    fn shadow_falls_below_and_fades_out() {
        let mut image = Bitmap::new(60, 60);
        image.canvas().disc(30.0, 30.0, 10.0, 0xFFFFFFFF);
        let shaded = image.with_shadow(4.0, 12.0, 0.4);
        assert_eq!(shaded.at(30, 30), 0xFFFFFFFF);
        assert!(shaded.at(30, 45) >> 24 > shaded.at(30, 15) >> 24);
        assert_eq!(shaded.at(0, 0), 0);
    }
}
