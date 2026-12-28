//! 使用者自己選的圖示：複製成正方形的 PNG 存在 custom-icons，原本的圖片之後可以移動或刪除。

use std::io;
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

/// 沒有自訂、檔案不見或壞掉時是 None，這時改用原本的圖示。name 是 groups.json 裡的檔名。
pub fn load(name: Option<&str>, size: usize) -> Option<Bitmap> {
    let content = std::fs::read(paths::custom_icons_folder().join(name?)).ok()?;
    Some(image_file::decode(&content).ok()?.fitted(size))
}
