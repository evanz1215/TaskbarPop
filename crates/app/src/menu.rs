//! 展開的群組與右下角圖示的右鍵選單。用 Windows 自己的選單，輔助工具與鍵盤操作都由它處理。

use taskbarpop_pop::fan::{Command, Entry};
use taskbarpop_pop::raster::Bitmap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCSTR, PCWSTR, w};

/// 選單與訊息用深色或淺色。這是 uxtheme 沒有公開的函式，沒有它時選單是淺色的，其他都正常。
pub fn use_theme(light: bool) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let find = |number: usize| GetProcAddress(library, PCSTR(number as *const u8));
        if let (Some(set), Some(flush)) = (find(SET_PREFERRED_APP_MODE), find(FLUSH_MENU_THEMES)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(if light { FORCE_LIGHT } else { FORCE_DARK });
            flush();
        }
    }
}

/// 選單項目前面的圖，選單關閉後跟著釋放。
struct Picture(HBITMAP);

impl Picture {
    /// 選單要的是由上到下、32 位元、預乘透明度的點陣圖，和 Bitmap 的像素相同。
    fn new(image: &Bitmap) -> Option<Self> {
        if image.pixels.is_empty() || image.pixels.len() != image.width * image.height {
            return None;
        }
        let info = header(image.width, image.height);
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let picture = Self(bitmap);
            if bits.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(image.pixels.as_ptr(), bits.cast::<u32>(), image.pixels.len());
            Some(picture)
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

fn header(width: usize, height: usize) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // 負的代表由上到下。
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 系統的小圖示在這個縮放比例下是幾個像素：100% 是 16，150% 是 24。
fn small_icon_side(scale: f64) -> usize {
    let dpi = (96.0 * scale).round().max(1.0) as u32;
    match unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) } {
        side if side > 0 => side as usize,
        _ => (16.0 * scale).round().max(1.0) as usize,
    }
}

/// 縮成選單用的大小，不變形；圖是空的就沒有。
fn small_icon(image: &Bitmap, side: usize) -> Option<Bitmap> {
    let whole = !image.pixels.is_empty() && image.pixels.len() == image.width * image.height;
    whole.then(|| image.fitted(side.max(1)))
}

/// 在這個位置打開選單，關閉後才回來；沒有選就是 None。owner 要在前景，點別處時選單才會收起。
/// scale 是選單所在螢幕的縮放比例，帶圖示的項目照它縮成系統小圖示的大小。
pub fn show(owner: HWND, entries: &[Entry], scale: f64, x: i32, y: i32) -> Option<Command> {
    let labels: Vec<(MENU_ITEM_FLAGS, String)> = entries.iter().map(label).collect();
    let side = small_icon_side(scale);
    // 做不出來的就只是沒有圖，選單照常打開。
    let pictures: Vec<Option<Picture>> = entries.iter().map(|entry| Picture::new(&small_icon(icon(entry)?, side)?)).collect();
    let chosen = show_labels(owner, &labels, &pictures, x, y)?;
    match &entries[chosen] {
        Entry::Item { command, .. } => Some(*command),
        Entry::Line => None,
    }
}

/// 傳回選了第幾項。
pub fn show_texts(owner: HWND, texts: &[String], x: i32, y: i32) -> Option<usize> {
    let labels: Vec<_> = texts.iter().map(|text| (MF_STRING, escape(text))).collect();
    show_labels(owner, &labels, &[], x, y)
}

/// pictures 和 labels 一一對應，比較短時後面的都沒有圖；選單關閉前不能釋放。
fn show_labels(owner: HWND, labels: &[(MENU_ITEM_FLAGS, String)], pictures: &[Option<Picture>], x: i32, y: i32) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        // 沒有可以打勾的項目時，左邊不留打勾用的空位。
        if labels.iter().all(|(flags, _)| !flags.contains(MF_CHECKED)) {
            let info = MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_STYLE, dwStyle: MNS_NOCHECK, ..Default::default() };
            let _ = SetMenuInfo(menu, &info);
        }
        for (index, (flags, text)) in labels.iter().enumerate() {
            let text = HSTRING::from(text);
            let text = if flags.contains(MF_SEPARATOR) { PCWSTR::null() } else { PCWSTR(text.as_ptr()) };
            let _ = AppendMenuW(menu, *flags, index + 1, text);
            if let Some(Some(picture)) = pictures.get(index) {
                let info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_BITMAP,
                    hbmpItem: picture.0,
                    ..Default::default()
                };
                let _ = SetMenuItemInfoW(menu, index as u32, true, &info);
            }
        }
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN;
        let chosen = TrackPopupMenuEx(menu, flags.0, x, y, owner, None).0;
        let _ = DestroyMenu(menu);
        (chosen as usize).checked_sub(1)
    }
}

fn icon(entry: &Entry) -> Option<&Bitmap> {
    match entry {
        Entry::Item { icon, .. } => icon.as_deref(),
        Entry::Line => None,
    }
}

fn label(entry: &Entry) -> (MENU_ITEM_FLAGS, String) {
    match entry {
        Entry::Line => (MF_SEPARATOR, String::new()),
        Entry::Item { text, keys, checked, .. } => {
            let keys = keys.as_ref().map(|keys| format!("\t{}", escape(keys))).unwrap_or_default();
            let check = if *checked == Some(true) { MF_CHECKED } else { MF_UNCHECKED };
            (MF_STRING | check, escape(text) + &keys)
        }
    }
}

// 單獨的 & 會變成底線。
fn escape(text: &str) -> String {
    text.replace('&', "&&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_show_keys_and_checks() {
        let entry = |keys: Option<&str>, checked| Entry::Item {
            command: Command::Settings,
            text: "A & B".into(),
            keys: keys.map(str::to_string),
            checked,
            icon: None,
        };
        assert_eq!(label(&entry(Some("Shift+左鍵"), None)), (MF_STRING, "A && B\tShift+左鍵".into()));
        assert_eq!(label(&entry(None, Some(true))), (MF_CHECKED, "A && B".into()));
        assert_eq!(label(&entry(None, Some(false))), (MF_UNCHECKED, "A && B".into()));
        assert!(label(&Entry::Line).0.contains(MF_SEPARATOR));
    }

    const RED: u32 = 0xFFFF0000;
    /// 幾乎不透明的紅，已經預乘；240 的一半與四分之三都是整數。
    const NEARLY_RED: u32 = 0xF0F00000;
    /// 一半透明的藍，已經預乘。
    const FAINT_BLUE: u32 = 0x80000080;

    /// 96×96：最左邊 3 欄是幾乎不透明的紅，接著到中間是透明的，右半邊是半透明的藍。
    fn sample() -> Bitmap {
        let column = |x: usize| match x {
            0..3 => NEARLY_RED,
            3..48 => 0,
            _ => FAINT_BLUE,
        };
        Bitmap { width: 96, height: 96, pixels: (0..96 * 96).map(|i| column(i % 96)).collect() }
    }

    /// 選單實際拿到的點陣圖，由上到下讀回來。
    fn read_back(picture: &Picture) -> Bitmap {
        unsafe {
            let mut described = BITMAP::default();
            let size = size_of::<BITMAP>() as i32;
            assert_eq!(GetObjectW(picture.0.into(), size, Some((&raw mut described).cast())), size);
            assert_eq!(described.bmBitsPixel, 32);
            let (width, height) = (described.bmWidth as usize, described.bmHeight.unsigned_abs() as usize);
            let mut out = Bitmap::new(width, height);
            let mut info = header(width, height);
            let context = CreateCompatibleDC(None);
            let lines = GetDIBits(context, picture.0, 0, height as u32, Some(out.pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(context);
            assert_eq!(lines, height as i32);
            out
        }
    }

    #[test]
    fn small_icon_is_16_at_100_percent_and_24_at_150_percent() {
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(small_icon_side), [16, 20, 24, 32]);
    }

    #[test]
    fn menu_picture_is_the_icon_shrunk_with_its_transparency_kept() {
        // 縮成 16 時一格是原本的 6 欄，第一格有一半是紅的，其餘透明；縮成 24 時是 4 欄，有四分之三。
        for (scale, side, edge) in [(1.0, 16, 0x78780000u32), (1.5, 24, 0xB4B40000)] {
            assert_eq!(small_icon_side(scale), side);
            let small = small_icon(&sample(), side).expect("the sample has pixels");
            let picture = Picture::new(&small).expect("a small bitmap can be made");
            let shown = read_back(&picture);
            assert_eq!((shown.width, shown.height), (side, side));
            assert_eq!(shown, small, "{side}：the menu gets exactly these pixels");
            for y in [0, side / 2, side - 1] {
                let row = [shown.at(0, y), shown.at(1, y), shown.at(side / 2 - 1, y), shown.at(side / 2, y), shown.at(side - 1, y)];
                assert_eq!(row, [edge, 0, 0, FAINT_BLUE, FAINT_BLUE], "{side}，第 {y} 列");
            }
        }
        // 不是正方形的不變形，放在中間。
        let wide = Bitmap { width: 96, height: 48, pixels: vec![RED; 96 * 48] };
        let shown = read_back(&Picture::new(&small_icon(&wide, 16).unwrap()).unwrap());
        assert_eq!((shown.at(8, 3), shown.at(0, 4), shown.at(15, 11), shown.at(8, 12)), (0, RED, RED, 0));
    }

    #[test]
    fn an_empty_icon_gives_no_picture() {
        assert_eq!(small_icon(&Bitmap::new(0, 0), 16), None);
        assert!(Picture::new(&Bitmap::new(0, 0)).is_none());
        let broken = Bitmap { width: 4, height: 4, pixels: vec![RED; 3] };
        assert_eq!(small_icon(&broken, 16), None);
        assert!(Picture::new(&broken).is_none());
    }

    #[test]
    fn only_entries_with_an_icon_get_a_picture() {
        let entry = |icon: Option<Bitmap>| Entry::Item {
            command: Command::Settings,
            text: "甲".into(),
            keys: None,
            checked: None,
            icon: icon.map(std::sync::Arc::new),
        };
        assert_eq!(icon(&entry(Some(sample()))), Some(&sample()));
        assert_eq!(icon(&entry(None)), None);
        assert_eq!(icon(&Entry::Line), None);
    }
}
