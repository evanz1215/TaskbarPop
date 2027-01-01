//! App 的圖示。

use std::io;
use std::time::{Duration, Instant};

use taskbarpop_core::config::Item;
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_pop::view::Icon;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::UI::Shell::*;
use windows_core::{HRESULT, HSTRING};

use crate::com::to_io;
use crate::{custom_icons, image_file, target};

/// 弧形用的大小：最大的圖示 42，300% 縮放也夠清楚。
pub const SIZE_IN_FAN: usize = 96;

const E_PENDING: HRESULT = HRESULT(0x8000000A_u32 as i32);
const PENDING_LIMIT: Duration = Duration::from_secs(1);

/// 弧形上的圖示。
pub struct ForFan {
    pub icon: Icon,
    /// 取不到，先用通用圖示代替，之後再取可能就有。網址本來就用通用圖示，不算。
    pub failed: bool,
}

/// 弧形上的圖示，包含底板要不要配深色。要在 STA 執行緒呼叫。
pub fn for_fan(item: &Item) -> ForFan {
    let found = find(item, SIZE_IN_FAN);
    let failed = found.is_none() && !target::is_url_item(item);
    let image = found.unwrap_or_else(|| generic(SIZE_IN_FAN));
    let pale = is_pale(&image);
    ForFan { icon: Icon { image, pale }, failed }
}

/// 有自訂的就用自訂的，取不到時是通用圖示。要在 STA 執行緒呼叫。
pub fn load(item: &Item, size: usize) -> Bitmap {
    find(item, size).unwrap_or_else(|| generic(size))
}

fn find(item: &Item, size: usize) -> Option<Bitmap> {
    custom_icons::load(item.icon.as_deref(), size).or_else(|| {
        let name = target::shell_name(item).filter(|_| !target::is_url_item(item))?;
        from_shell(&name, size).ok()
    })
}

pub fn from_shell(name: &str, size: usize) -> io::Result<Bitmap> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(name), None).map_err(to_io)?;
        let waiting = Instant::now();
        let bitmap = loop {
            match factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_ICONONLY) {
                // Windows 還在背景取這個圖示，稍後再要一次就有。
                Err(error) if error.code() == E_PENDING && waiting.elapsed() < PENDING_LIMIT => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                result => break result.map_err(to_io)?,
            }
        };
        let image = image_file::from_handle(bitmap);
        let _ = DeleteObject(bitmap.into());
        Ok(image?.fitted(size))
    }
}

/// 內建的通用圖示：藍底圓角方框，中間是一個視窗外框。
pub fn generic(size: usize) -> Bitmap {
    const BLUE: u32 = 0xFF4A78B5;
    const WHITE: u32 = 0xFFFFFFFF;
    let mut image = Bitmap::new(size, size);
    let (k, mut canvas) = (size as f64 / 96.0, image.canvas());
    let area = |left: f64, top: f64, right: f64, bottom: f64| (left * k, top * k, right * k, bottom * k);
    canvas.rounded(area(6.0, 6.0, 90.0, 90.0), 18.0 * k, BLUE);
    // 線寬 6，畫在外框 26,28–70,68 的兩側。
    canvas.rounded(area(23.0, 25.0, 73.0, 71.0), 8.0 * k, WHITE);
    canvas.rounded(area(29.0, 31.0, 67.0, 65.0), 2.0 * k, BLUE);
    canvas.rounded(area(26.0, 38.0, 70.0, 44.0), 0.0, WHITE);
    image
}

/// 看得見的部分幾乎都是白色或很淺的顏色，放在淺色底板上會看不清楚。
pub fn is_pale(icon: &Bitmap) -> bool {
    let (mut visible, mut dark) = (0, 0);
    for pixel in icon.resized(24, 24).pixels {
        // 還原成沒有預乘的，半透明像素的亮度才不會被透明度拉低。
        let [b, g, r, a] = image_file::straight(pixel).to_le_bytes().map(f64::from);
        if a > 60.0 {
            visible += 1;
            dark += (0.114 * b + 0.587 * g + 0.299 * r < 190.0) as i32;
        }
    }
    visible > 0 && (dark as f64) < visible as f64 * 0.04
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::image_file::tests::solid;
    use taskbarpop_core::testing::TempFolder;
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GetGuiResources};

    fn explorer() -> String {
        format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap())
    }

    #[test]
    fn real_icons_come_from_app_ids_and_both_kinds_of_paths() {
        in_sta(|| {
            let icon = from_shell(&explorer(), 128).unwrap();
            assert_eq!((icon.width, icon.height, icon.at(0, 0) >> 24, icon.at(64, 64) >> 24), (128, 128, 0, 255));
            assert!(icon != generic(128));
            assert!(load(&Item::app("檔案總管", "Microsoft.Windows.Explorer"), 96) != generic(96));
            assert!(load(&Item::path("a", &explorer().replace('\\', "/")), 128) == icon);
        });
    }

    #[test]
    fn missing_items_and_urls_use_the_generic_icon() {
        in_sta(|| {
            for item in [
                Item::app("a", "TaskbarPop.Tests.NoSuchApp"),
                Item::path("a", r"C:\taskbarpop-no-such-file.exe"),
                Item::path("a", "https://example.com/"),
                Item::path("a", "steam://rungameid/1"),
                Item::path("a", "bad\0path"),
            ] {
                assert!(load(&item, 96) == generic(96), "{item:?}");
            }
        });
    }

    #[test]
    fn only_icons_that_could_not_be_loaded_count_as_failed() {
        in_sta(|| {
            for (item, failed, is_generic) in [
                (Item::path("a", r"C:\taskbarpop-no-such-file.exe"), true, true),
                (Item::app("a", "TaskbarPop.Tests.NoSuchApp"), true, true),
                (Item::path("a", "https://example.com/"), false, true),
                (Item::path("a", &explorer()), false, false),
            ] {
                let found = for_fan(&item);
                assert_eq!((found.failed, found.icon.image == generic(SIZE_IN_FAN)), (failed, is_generic), "{item:?}");
            }
        });
    }

    #[test]
    fn generic_icon_is_a_blue_box_with_a_white_window() {
        let icon = generic(96);
        assert_eq!((icon.at(0, 0), icon.at(14, 48), icon.at(48, 41)), (0, 0xFF4A78B5, 0xFFFFFFFF));
        assert!(!is_pale(&icon));
    }

    // 預乘弄錯時，半透明邊緣會變亮或變暗。
    #[test]
    fn half_transparent_pixels_keep_their_colour() {
        in_sta(|| {
            let temp = TempFolder::new();
            let path = temp.file("half.ico");
            let png = image_file::encode_png(&solid(0x80643C14, 256)).unwrap();
            let mut file = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
            file.extend((png.len() as u32).to_le_bytes());
            file.extend(22u32.to_le_bytes());
            file.extend(png);
            std::fs::write(&path, file).unwrap();
            let pixel = image_file::straight(load(&Item::path("半透明", path.to_str().unwrap()), 96).at(48, 48));
            for (found, expected) in pixel.to_le_bytes().into_iter().zip([20u8, 60, 100, 128]) {
                assert!(found.abs_diff(expected) <= 3, "{pixel:08x}");
            }
        });
    }

    // 剛寫好就讀，不能拿到通用圖示。
    #[test]
    fn icon_file_written_just_now_shows_its_own_picture() {
        in_sta(|| {
            let temp = TempFolder::new();
            let png = image_file::encode_png(&solid(0xFFFF0000, 256)).unwrap();
            let mut file = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
            file.extend((png.len() as u32).to_le_bytes());
            file.extend(22u32.to_le_bytes());
            file.extend(png);
            let not_red = (0..200).filter(|i| {
                let path = temp.file(&format!("{i}.ico"));
                std::fs::write(&path, &file).unwrap();
                load(&Item::path("紅色", path.to_str().unwrap()), 96).at(48, 48) != 0xFFFF0000
            });
            let not_red = not_red.count();
            eprintln!("不是紅色的有 {not_red} 次，共 200 次");
            assert_eq!(not_red, 0);
        });
    }

    #[test]
    fn loading_icons_releases_bitmap_handles() {
        in_sta(|| {
            let item = Item::path("檔案總管", &explorer());
            load(&item, 96);
            let handles = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
            let before = handles();
            for _ in 0..200 {
                load(&item, 96);
            }
            assert!(handles().abs_diff(before) < 100);
        });
    }

    #[test]
    fn brightness_decides_what_is_pale() {
        let gray = |v: u32| solid(0xFF000000 | v * 0x010101, 96);
        assert!(is_pale(&gray(191)) && !is_pale(&gray(189)));
        for (color, expected) in [(0xFF00FF00, false), (0xFFFF0000, false), (0xFFFFFF00, true), (0xFF00FFFF, false), (0x80FFFFFF, true), (0, false)] {
            assert_eq!(is_pale(&solid(color, 24)), expected, "{color:08x}");
        }
        // 24×24 共 576 像素，4% 是 23.04 個。
        for (dark, expected) in [(23, true), (24, false)] {
            let mut image = solid(0xFFFFFFFF, 24);
            image.pixels[..dark].fill(0xFF000000);
            assert_eq!(is_pale(&image), expected);
        }
        for (color, expected) in [(0x3C000000, true), (0x3D000000, false)] {
            let mut image = solid(0xFFFFFFFF, 24);
            image.pixels[..288].fill(color);
            assert_eq!(is_pale(&image), expected);
        }
    }
}
