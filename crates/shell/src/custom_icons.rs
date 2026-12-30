//! 使用者自己選的圖示：複製成正方形的 PNG 存在 custom-icons，原本的圖片之後可以移動或刪除。

use std::io::{self, ErrorKind};
use std::path::Path;

use taskbarpop_core::{paths, safe_file};
use taskbarpop_pop::raster::Bitmap;
use windows::Win32::System::Com::CoCreateGuid;

use crate::target::has_extension;
use crate::{com, image_file, shell_icon};

/// 存檔的大小，和 .ico 最大的那一張相同。
pub const SIDE: usize = 256;

/// 選檔案的對話框列出的類型。
pub const PATTERNS: &str = "*.png;*.jpg;*.jpeg;*.bmp;*.ico;*.exe;*.lnk;*.url";

/// 複製一份並回傳檔名，要寫進 groups.json。每次都是新的檔名：再選一次同一張圖，各處暫存的圖示才會換掉。
/// 要在 STA 執行緒呼叫。
pub fn import(file: &Path) -> io::Result<String> {
    let path = file.to_string_lossy();
    // 這些檔案用 Windows 顯示的圖示，其他的都當成圖片打開。
    let picture = if ["exe", "lnk", "url"].iter().any(|e| has_extension(&path, e)) {
        shell_icon::from_shell(&paths::absolute(file).to_string_lossy(), SIDE)?
    } else {
        image_file::decode(&std::fs::read(file)?)?
    };
    let content = image_file::encode_png(&picture.fitted(SIDE))?;
    let id = unsafe { CoCreateGuid() }.map_err(com::to_io)?;
    let name = format!("{:032x}.png", id.to_u128());
    safe_file::write_new(&paths::custom_icons_folder().join(&name), &content)?;
    Ok(name)
}

/// 匯出用：這些圖示的檔名與內容，讀不到的不在裡面。
pub fn read(names: Vec<String>) -> Vec<(String, Vec<u8>)> {
    let folder = paths::custom_icons_folder();
    names.into_iter().filter_map(|name| Some((std::fs::read(folder.join(&name)).ok()?, name))).map(|(content, name)| (name, content)).collect()
}

/// 匯入用：照原本的檔名存回去，已經有同名的檔案時不動它。內容不是圖片，或 name 不只是檔名時是錯誤，什麼都不寫。
/// 要在 STA 執行緒呼叫。
pub fn restore(name: &str, content: &[u8]) -> io::Result<()> {
    if Path::new(name).file_name() != Some(name.as_ref()) || name.contains(':') {
        return Err(ErrorKind::InvalidInput.into());
    }
    image_file::decode(content)?;
    match safe_file::write_new(&paths::custom_icons_folder().join(name), content) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        written => written,
    }
}

/// 沒有自訂、檔案不見或壞掉時是 None，這時改用原本的圖示。name 是 groups.json 裡的檔名。
pub fn load(name: Option<&str>, size: usize) -> Option<Bitmap> {
    let content = std::fs::read(paths::custom_icons_folder().join(name?)).ok()?;
    Some(image_file::decode(&content).ok()?.fitted(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::image_file::{encode_png, tests::solid};
    use crate::testing::TestHome;

    #[test]
    fn broken_copy_is_ignored_and_choosing_again_makes_a_new_one() {
        let home = TestHome::new();
        in_sta(|| {
            let file = home.0.file("a.png");
            std::fs::write(&file, encode_png(&solid(0xFFFF0000, 64)).unwrap()).unwrap();
            let icon = import(&file).unwrap();
            assert_eq!(load(Some(&icon), 32).unwrap().at(16, 16), 0xFFFF0000);
            std::fs::write(paths::custom_icons_folder().join(&icon), "壞掉").unwrap();
            assert!(load(Some(&icon), 32).is_none() && load(Some("沒有.png"), 32).is_none() && load(None, 32).is_none());
            let again = import(&file).unwrap();
            assert_ne!(icon, again);
            assert!(load(Some(&again), 32).is_some());
        });
    }

    #[test]
    fn restored_icons_are_pictures_inside_the_folder_and_never_overwrite() {
        let home = TestHome::new();
        in_sta(|| {
            let folder = paths::custom_icons_folder();
            let (red, blue) = (encode_png(&solid(0xFFFF0000, 8)).unwrap(), encode_png(&solid(0xFF0000FF, 8)).unwrap());
            for (name, content) in [(r"..\a.png", &red[..]), ("../a.png", &red), (r"C:\a.png", &red), ("b.png:x", &red), ("..", &red), ("a.png", b"text")] {
                assert!(restore(name, content).is_err(), "{name}");
            }
            assert!(!folder.exists() && !home.0.file("a.png").exists());
            restore("a.png", &red).unwrap();
            restore("a.png", &blue).unwrap();
            let names = ["a.png", "missing.png"].map(String::from).to_vec();
            assert!(read(names) == [("a.png".to_string(), red)]);
            assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
        });
    }

    #[test]
    fn wide_picture_is_centered_without_cropping() {
        let home = TestHome::new();
        in_sta(|| {
            let mut wide = Bitmap::new(200, 100);
            wide.pixels.fill(0xFF0000FF);
            std::fs::write(home.0.file("a.png"), encode_png(&wide).unwrap()).unwrap();
            let icon = load(Some(&import(&home.0.file("a.png")).unwrap()), 100).unwrap();
            let blue = |x, y| icon.at(x, y) == 0xFF0000FF;
            assert!(blue(3, 50) && blue(96, 50) && blue(50, 30) && blue(50, 70));
            assert_eq!((icon.at(50, 10), icon.at(50, 90)), (0, 0));
        });
    }

    #[test]
    fn files_that_cannot_be_used_leave_nothing_behind() {
        let home = TestHome::new();
        in_sta(|| {
            for (name, content) in [("text.png", Some("text")), ("empty.jpg", Some("")), ("missing.png", None), ("missing.exe", None)] {
                if let Some(content) = content {
                    std::fs::write(home.0.file(name), content).unwrap();
                }
                assert!(import(&home.0.file(name)).is_err(), "{name}");
            }
            assert!(!paths::custom_icons_folder().exists());
        });
    }
}
