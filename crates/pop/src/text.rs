//! 用 GDI 把一行文字畫成點陣圖。

use std::sync::OnceLock;

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::raster::{Bitmap, premultiplied};
use crate::theme::Color;

/// Windows 選單與訊息用的字型。
pub fn system_font() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let read = unsafe {
            SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, Some((&raw mut metrics).cast()), Default::default())
        };
        let name = metrics.lfMessageFont.lfFaceName;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        if read.is_ok() && end > 0 { String::from_utf16_lossy(&name[..end]) } else { "Segoe UI".into() }
    })
}

/// 一種字型大小；pixels 是字的高度。family 是 None 時用系統字型。
pub struct Font {
    dc: HDC,
    font: HFONT,
    /// 量的時候選入的點陣圖，以及 DC 原本的那一個。
    canvas: Option<(HBITMAP, HGDIOBJ)>,
}

/// 32 位元、由上往下的點陣圖，以及它的像素。
fn bitmap(dc: HDC, width: usize, height: usize) -> Option<(HBITMAP, *const u32)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    Some((bitmap, bits as *const u32))
}

impl Font {
    pub fn new(family: Option<&str>, pixels: f64) -> Self {
        let mut name = LOGFONTW {
            lfHeight: -(pixels.round() as i32),
            lfWeight: 400,
            lfCharSet: DEFAULT_CHARSET,
            // 只取亮度當作不透明度，所以三個顏色的平均就是一般的反鋸齒。
            lfQuality: FONT_QUALITY(CLEARTYPE_NATURAL_QUALITY as u8),
            ..Default::default()
        };
        for (to, from) in name.lfFaceName.iter_mut().zip(family.unwrap_or(system_font()).encode_utf16().take(31)) {
            *to = from;
        }
        unsafe {
            let dc = CreateCompatibleDC(None);
            let font = CreateFontIndirectW(&name);
            SelectObject(dc, font.into());
            // DC 預設的點陣圖是單色的，字寬和畫在 32 位元的不同，量與畫要用同一種。
            let canvas = bitmap(dc, 1, 1).map(|(bitmap, _)| (bitmap, SelectObject(dc, bitmap.into())));
            Self { dc, font, canvas }
        }
    }

    /// 需要的寬與高；寬多 1 像素，留給最後一個字超出的筆畫。
    pub fn measure(&self, text: &str) -> (usize, usize) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            if text.is_empty() || !GetTextExtentPoint32W(self.dc, &text, &mut size).as_bool() {
                return (0, 0);
            }
        }
        (size.cx as usize + 1, size.cy as usize)
    }

    /// 比 max_width 長時結尾換成刪節號。
    pub fn draw(&self, text: &str, max_width: usize, color: Color) -> Bitmap {
        let (width, height) = self.measure(text);
        let width = width.min(max_width);
        let mut image = Bitmap::new(width, height);
        if width == 0 || height == 0 {
            return image;
        }
        let Some((target, bits)) = bitmap(self.dc, width, height) else {
            return image;
        };
        let mut text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let previous = SelectObject(self.dc, target.into());
            SetTextColor(self.dc, COLORREF(0xFFFFFF));
            SetBkMode(self.dc, TRANSPARENT);
            let mut area = RECT { right: width as i32, bottom: height as i32, ..Default::default() };
            DrawTextW(self.dc, &mut text, &mut area, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            let _ = GdiFlush();
            let drawn = std::slice::from_raw_parts(bits, width * height);
            for (to, from) in image.pixels.iter_mut().zip(drawn) {
                let [b, g, r, _] = from.to_le_bytes().map(u32::from);
                *to = premultiplied(color, (r + g + b) as f64 / 765.0);
            }
            SelectObject(self.dc, previous);
            let _ = DeleteObject(target.into());
        }
        image
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            if let Some((bitmap, original)) = self.canvas {
                SelectObject(self.dc, original);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.font.into());
        }
    }
}

/// 傳給 Windows 函式的字串，結尾有 0。
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn pointer(text: &[u16]) -> PCWSTR {
    debug_assert_eq!(text.last(), Some(&0));
    PCWSTR(text.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_drawn_and_long_text_is_cut() {
        let font = Font::new(None, 12.0);
        let (width, height) = font.measure("檔案總管 Explorer");
        assert!(width > 60 && height >= 12);
        let whole = font.draw("檔案總管 Explorer", usize::MAX, 0xFFFFFFFF);
        assert_eq!((whole.width, whole.height), (width, height));
        assert!(whole.pixels.iter().any(|&p| p >> 24 > 200));
        assert_eq!(font.draw("檔案總管 Explorer", 40, 0xFFFFFFFF).width, 40);
        assert_eq!(font.measure(""), (0, 0));
    }

    /// 照 draw 的狀態（選入 32 位元的點陣圖）問 Windows 這個寬度會留下什麼字。
    fn fitted(font: &Font, text: &str, width: usize) -> String {
        let mut letters: Vec<u16> = text.encode_utf16().collect();
        let length = letters.len();
        // DT_MODIFYSTRING 最多會多寫 4 個字。
        letters.resize(length + 5, 0);
        let mut area = RECT { right: width as i32, bottom: 100, ..Default::default() };
        unsafe {
            let (target, _) = bitmap(font.dc, 1, 1).unwrap();
            let previous = SelectObject(font.dc, target.into());
            let given = std::slice::from_raw_parts_mut(letters.as_mut_ptr(), length);
            let how = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_CALCRECT | DT_MODIFYSTRING;
            assert_ne!(DrawTextW(font.dc, given, &mut area, how), 0);
            SelectObject(font.dc, previous);
            let _ = DeleteObject(target.into());
        }
        let end = letters.iter().position(|&c| c == 0).unwrap();
        String::from_utf16(&letters[..end]).unwrap()
    }

    #[test]
    fn text_is_cut_only_when_the_width_is_limited() {
        let mut cut = Vec::new();
        for family in [None, Some("Segoe UI"), Some("Microsoft JhengHei UI")] {
            for pixels in [12.0, 11.0, 16.5, 18.0, 24.0] {
                let font = Font::new(family, pixels);
                for text in ["檔案總管 Explorer", "Visual Studio Code", "微信", "AVAToWa"] {
                    let whole = font.draw(text, usize::MAX, 0xFFFFFFFF).width;
                    let shown = fitted(&font, text, whole);
                    if shown != text {
                        cut.push(format!("{family:?} {pixels} {whole}：{shown}"));
                    }
                    let half = whole / 2;
                    assert_eq!(font.draw(text, half, 0xFFFFFFFF).width, half, "{family:?} {pixels} {text}");
                    let shown = fitted(&font, text, half);
                    assert!(shown.ends_with("...") && shown != text, "{family:?} {pixels} {text}：{shown}");
                }
            }
        }
        assert!(cut.is_empty(), "{cut:#?}");
    }
}
