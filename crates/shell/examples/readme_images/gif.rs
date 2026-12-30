//! 動畫 GIF：整份共用 255 色加一個透明色，每一格只存和上一格不同的部分。

use std::collections::HashMap;

use taskbarpop_pop::raster::Bitmap;

const TRANSPARENT: u8 = 255;

/// 和上一格不同的範圍；相同的像素是 0。
struct Change {
    left: usize,
    top: usize,
    image: Bitmap,
    /// 顯示多久，百分之一秒。
    delay: u16,
}

pub struct Gif {
    width: usize,
    height: usize,
    last: Vec<u32>,
    changes: Vec<Change>,
}

impl Gif {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, last: vec![0; width * height], changes: Vec::new() }
    }

    /// 畫面要全部不透明。和上一格相同時只延長上一格。
    pub fn push(&mut self, frame: &Bitmap, delay: u16) {
        assert_eq!((frame.width, frame.height), (self.width, self.height));
        let changed = |i: &usize| frame.pixels[*i] != self.last[*i];
        let Some(area) = bounds((0..self.last.len()).filter(changed), self.width) else {
            self.changes.last_mut().expect("the first frame always differs").delay += delay;
            return;
        };
        let (left, top, right, bottom) = area;
        let mut image = Bitmap::new(right - left, bottom - top);
        for y in top..bottom {
            for x in left..right {
                let i = y * self.width + x;
                if frame.pixels[i] != self.last[i] {
                    image.pixels[(y - top) * (right - left) + x - left] = frame.pixels[i];
                }
            }
        }
        self.last.copy_from_slice(&frame.pixels);
        self.changes.push(Change { left, top, image, delay });
    }

    pub fn seconds(&self) -> f64 {
        self.changes.iter().map(|change| change.delay as f64).sum::<f64>() / 100.0
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut counts = HashMap::new();
        for &pixel in self.changes.iter().flat_map(|change| &change.image.pixels).filter(|&&pixel| pixel != 0) {
            *counts.entry(pixel).or_insert(0u64) += 1;
        }
        let palette = palette(counts.into_iter().collect());
        let mut nearest = HashMap::new();
        let mut index = |pixel: u32| *nearest.entry(pixel).or_insert_with(|| closest(&palette, pixel));

        let mut file = b"GIF89a".to_vec();
        let size = |value: usize| (value as u16).to_le_bytes();
        file.extend([size(self.width), size(self.height)].concat());
        file.extend([0xF7, 0, 0]);
        for entry in 0..256 {
            let [b, g, r, _] = palette.get(entry).copied().unwrap_or(0).to_le_bytes();
            file.extend([r, g, b]);
        }
        file.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0");
        // 換成 255 色之後可能又和畫面上的相同，再比一次。
        let mut shown = vec![TRANSPARENT; self.width * self.height];
        for change in &self.changes {
            let mut next = shown.clone();
            for (i, &pixel) in change.image.pixels.iter().enumerate().filter(|(_, pixel)| **pixel != 0) {
                let (x, y) = (i % change.image.width, i / change.image.width);
                next[(change.top + y) * self.width + change.left + x] = index(pixel);
            }
            let area = bounds((0..next.len()).filter(|&i| next[i] != shown[i]), self.width);
            let (left, top, right, bottom) = area.unwrap_or((0, 0, 1, 1));
            let inside = (top..bottom).flat_map(|y| (left..right).map(move |x| y * self.width + x));
            let indices: Vec<u8> = inside.map(|i| if next[i] == shown[i] { TRANSPARENT } else { next[i] }).collect();
            file.extend([0x21, 0xF9, 4, 0b101]);
            file.extend(change.delay.to_le_bytes());
            file.extend([TRANSPARENT, 0, 0x2C]);
            file.extend([size(left), size(top), size(right - left), size(bottom - top)].concat());
            file.extend([0, 8]);
            for block in compress(&indices).chunks(255) {
                file.push(block.len() as u8);
                file.extend(block);
            }
            file.push(0);
            shown = next;
        }
        file.push(0x3B);
        file
    }
}

/// 包含這些像素的範圍：左、上、右、下。
fn bounds(pixels: impl Iterator<Item = usize>, width: usize) -> Option<(usize, usize, usize, usize)> {
    pixels.fold(None, |area, i| {
        let (x, y) = (i % width, i / width);
        let (left, top, right, bottom) = area.unwrap_or((x, y, x, y));
        Some((left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)))
    })
}

fn channels(pixel: u32) -> [i32; 3] {
    let [b, g, r, _] = pixel.to_le_bytes();
    [r, g, b].map(i32::from)
}

/// 中位切割：一直把最值得分的一堆顏色分成兩半，最後每一堆取平均。
fn palette(colors: Vec<(u32, u64)>) -> Vec<u32> {
    let widest = |group: &[(u32, u64)]| {
        let range = |c: usize| {
            let values = group.iter().map(|&(pixel, _)| channels(pixel)[c]);
            values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
        };
        (0..3).map(|c| (range(c), c)).max().expect("three channels")
    };
    let score = |group: &[(u32, u64)]| {
        let total: u64 = group.iter().map(|&(_, count)| count).sum();
        widest(group).0 as f64 * (total as f64).powf(0.4)
    };
    let mut groups = vec![(score(&colors), colors)];
    while groups.len() < TRANSPARENT as usize {
        let most = (0..groups.len()).max_by(|&a, &b| groups[a].0.total_cmp(&groups[b].0)).expect("never empty");
        if groups[most].0 == 0.0 {
            break;
        }
        let (_, mut group) = groups.swap_remove(most);
        let channel = widest(&group).1;
        group.sort_by_key(|&(pixel, _)| (channels(pixel)[channel], pixel));
        let half = group.iter().map(|&(_, count)| count).sum::<u64>() / 2;
        let mut sum = 0;
        let middle = group.iter().position(|&(_, count)| {
            sum += count;
            sum > half
        });
        let rest = group.split_off(middle.unwrap_or(0).clamp(1, group.len() - 1));
        groups.extend([group, rest].map(|group| (score(&group), group)));
    }
    let average = |group: &[(u32, u64)]| {
        let total: u64 = group.iter().map(|&(_, count)| count).sum();
        let [r, g, b] = [0, 1, 2].map(|c| {
            let sum: u64 = group.iter().map(|&(pixel, count)| channels(pixel)[c] as u64 * count).sum();
            ((sum + total / 2) / total) as u32
        });
        0xFF000000 | r << 16 | g << 8 | b
    };
    groups.iter().map(|(_, group)| average(group)).collect()
}

fn closest(palette: &[u32], pixel: u32) -> u8 {
    let wanted = channels(pixel);
    let distance = |&i: &usize| channels(palette[i]).iter().zip(wanted).map(|(a, b)| (a - b).pow(2)).sum::<i32>();
    (0..palette.len()).min_by_key(distance).expect("never empty") as u8
}

/// GIF 用的 LZW。
fn compress(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const END: u16 = 257;
    let (mut out, mut buffer, mut filled) = (Vec::new(), 0u32, 0);
    let mut write = |code: u16, bits: u32| {
        buffer |= (code as u32) << filled;
        filled += bits;
        while filled >= 8 {
            out.push(buffer as u8);
            buffer >>= 8;
            filled -= 8;
        }
    };
    let (mut known, mut next, mut bits) = (HashMap::new(), END + 1, 9);
    write(CLEAR, bits);
    let mut current = indices[0] as u16;
    for &index in &indices[1..] {
        if let Some(&code) = known.get(&(current, index)) {
            current = code;
            continue;
        }
        write(current, bits);
        if next == 4096 {
            write(CLEAR, bits);
            known.clear();
            (next, bits) = (END + 1, 9);
        } else {
            known.insert((current, index), next);
            if next == 1 << bits {
                bits += 1;
            }
            next += 1;
        }
        current = index as u16;
    }
    write(current, bits);
    // 讀的那一邊收到最後一個代碼後也會多記一個，位數可能因此加 1。
    if next == 1 << bits && bits < 12 {
        bits += 1;
    }
    write(END, bits);
    write(0, 7);
    out
}
