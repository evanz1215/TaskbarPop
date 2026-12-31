//! 群組圖示：深色圓角底加上前四個 App 的 2×2 圖示，或是使用者自己選的圖片。

use std::io;
use std::path::Path;

use taskbarpop_core::safe_file;
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_pop::theme::DARK;

use crate::image_file::encode_png;

/// 來源圖示的建議大小：256px 圖示裡每一格約 100px。
pub const SOURCE_SIZE: usize = 128;
pub const SIZES: [usize; 8] = [256, 64, 48, 40, 32, 24, 20, 16];

/// 接在檔案最後面，讀圖示的程式不會看到。自訂的圖片看不出是誰做的，解除安裝時靠它分辨。
const MARK: &[u8] = b"TaskbarPop group icon";

pub fn write(path: &Path, icons: &[Bitmap]) -> io::Result<()> {
    safe_file::write_replaceable(path, &content(icons)?)
}

/// 用使用者選的圖片，不加底板。
pub fn write_custom(path: &Path, image: &Bitmap) -> io::Result<()> {
    safe_file::write_replaceable(path, &custom_content(image)?)
}

/// write 寫的內容；檔案被占用而要再試時，不用每次都重畫。
pub fn content(icons: &[Bitmap]) -> io::Result<Vec<u8>> {
    all_sizes(|size| render(icons, size))
}

/// write_custom 寫的內容。
pub fn custom_content(image: &Bitmap) -> io::Result<Vec<u8>> {
    all_sizes(|size| image.fitted(size))
}

/// 內容是這裡產生的；1.2.0 以前的檔案沒有記號，會是 false。
pub fn is_marked(content: &[u8]) -> bool {
    content.ends_with(MARK)
}

fn all_sizes(render: impl Fn(usize) -> Bitmap) -> io::Result<Vec<u8>> {
    let images = SIZES.iter().map(|&size| encode_png(&render(size))).collect::<io::Result<Vec<_>>>()?;
    let mut file = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = 6 + 16 * images.len();
    for (image, size) in images.iter().zip(SIZES) {
        let side = (size % 256) as u8; // 格式規定 256 寫成 0
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend((image.len() as u32).to_le_bytes());
        file.extend((offset as u32).to_le_bytes());
        offset += image.len();
    }
    file.extend(images.concat());
    file.extend(MARK);
    Ok(file)
}

pub fn render(icons: &[Bitmap], size: usize) -> Bitmap {
    // 格子對齊整數像素，小尺寸才不會糊；剩餘寬度是奇數時加寬中間的縫，讓左右留白相同。
    let padding = ((size as f64 * 2.5 / 28.0).round_ties_even() as usize).max(2);
    let mut gap = ((size as f64 / 28.0).round_ties_even() as usize).max(1);
    gap += (size - 2 * padding - gap) % 2;
    let cell = (size - 2 * padding - gap) / 2;
    let (side, radius) = (size as f64, size as f64 * 6.0 / 28.0);

    let mut image = Bitmap::new(size, size);
    let mut canvas = image.canvas();
    canvas.rounded((0.0, 0.0, side, side), radius + 0.5, DARK.edge);
    canvas.rounded((1.0, 1.0, side - 1.0, side - 1.0), radius - 0.5, DARK.plate);
    for (i, icon) in icons.iter().take(4).enumerate() {
        let at = |place: usize| (padding + place * (cell + gap)) as i32;
        canvas.copy(&icon.resized(cell, cell), at(i % 2), at(i / 2), 256);
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::image_file::{decode_all, tests::solid};
    use crate::shell_icon::from_shell;
    use std::time::{Duration, Instant};
    use taskbarpop_core::testing::TempFolder;

    const COLORS: [u32; 5] = [0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFF00, 0xFFFF00FF];

    fn icons(count: usize) -> Vec<Bitmap> {
        COLORS[..count].iter().map(|&c| solid(c, 96)).collect()
    }

    fn quadrants(image: &Bitmap) -> [u32; 4] {
        let (near, far) = (image.width * 3 / 10, image.width * 7 / 10);
        [image.at(near, near), image.at(far, near), image.at(near, far), image.at(far, far)]
    }

    #[test]
    fn file_contains_every_size() {
        in_sta(|| {
            let temp = TempFolder::new();
            let path = temp.file("icons/dev.ico");
            write(&path, &icons(4)).unwrap();
            let content = std::fs::read(&path).unwrap();
            assert!(content.starts_with(&[0, 0, 1, 0, 8, 0]) && is_marked(&content));
            let frames = decode_all(&content).unwrap();
            // Windows 讀出來時由小到大。
            assert!(frames.iter().map(|f| f.width).eq(SIZES.into_iter().rev()));
            frames.iter().for_each(|f| assert_eq!(quadrants(f), COLORS[..4]));
            assert_eq!(std::fs::read_dir(temp.file("icons")).unwrap().count(), 1);
        });
    }

    #[test]
    fn plate_is_dark_with_one_pixel_edge_and_transparent_corners() {
        for size in [16, 32, 256] {
            let image = render(&icons(4), size);
            assert_eq!(image.at(0, 0) >> 24, 0);
            assert_eq!((image.at(0, size / 2), image.at(size - 1, size / 2)), (DARK.edge, DARK.edge));
            assert_eq!((image.at(1, size / 2), image.at(size / 2, size / 2)), (DARK.plate, DARK.plate));
        }
    }

    #[test]
    fn icons_fill_in_order_and_only_four_are_used() {
        assert_eq!(quadrants(&render(&icons(1), 64)), [COLORS[0], DARK.plate, DARK.plate, DARK.plate]);
        assert_eq!(quadrants(&render(&icons(3), 64)), [COLORS[0], COLORS[1], COLORS[2], DARK.plate]);
        assert_eq!(quadrants(&render(&icons(5), 64)), COLORS[..4]);
    }

    #[test]
    fn windows_can_read_the_marked_file() {
        in_sta(|| {
            let temp = TempFolder::new();
            // Windows 偶爾在同一個程序裡把剛寫好的 .ico 記成通用圖示，同一個路徑重讀大多不會恢復；
            // 檔案沒有壞，換一個新路徑就讀得到。檔案真的壞掉時，每個檔名都會讀錯。
            let started = Instant::now();
            for attempt in 0.. {
                let path = temp.file(&format!("own-{attempt}.ico"));
                write_custom(&path, &solid(COLORS[0], 256)).unwrap();
                let read = [16, 48, 256].map(|size| from_shell(path.to_str().unwrap(), size).unwrap().at(size / 2, size / 2));
                if read == [COLORS[0]; 3] {
                    break;
                }
                assert!(started.elapsed() < Duration::from_secs(5), "換了 {} 個檔名仍讀錯，16、48、256 讀到 {read:08X?}", attempt + 1);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
}
