//! 拖曳時跟著游標的說明。不接收滑鼠，也不取得焦點。
//! 從桌面拖入時檔案的圖示由 Windows 自己畫；拖群組裡的圖示時，圖示也畫在這裡。

use std::sync::Arc;

use taskbarpop_core::layout::Point;
use taskbarpop_core::settings::Style;
use taskbarpop_core::texts::Texts;
use taskbarpop_pop::frame::Screen;
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_pop::theme::Theme;
use taskbarpop_pop::view::{self, Carried, Icon};
use taskbarpop_shell::com::to_io;
use taskbarpop_shell::{error_log, screens};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{PCWSTR, w};

use crate::fan_window::Surface;

const CLASS: PCWSTR = w!("TaskbarPop.DragLabel");

/// 要說的話。
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    /// 滑鼠在螢幕上的像素。
    pub at: (i32, i32),
    pub theme: Theme,
    /// 拿著的圖示；從桌面拖入時是 None。
    pub held: Option<Held>,
}

/// 拿著的圖示與它的風格。
#[derive(Clone, Debug)]
pub struct Held {
    pub icon: Arc<Icon>,
    pub style: Style,
}

impl PartialEq for Held {
    /// 同一張圖示才算相同，不用逐像素比。
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.icon, &other.icon) && self.style == other.style
    }
}

/// 畫好的樣子由這些決定，都沒變時只要移動。
type Look = (String, Theme, f64, Option<Held>);

/// 畫好的說明與圖示，以及它們排在哪裡。
#[derive(Debug, PartialEq)]
struct Shown {
    look: Look,
    label: Bitmap,
    icon: Option<Bitmap>,
    place: Carried,
}

/// 只有說明時，整張圖就是說明。
fn place(cursor: Point, icon: Option<&Bitmap>, label: &Bitmap, screen: &Screen) -> Carried {
    match icon {
        Some(icon) => Carried::place(cursor, icon, label, screen),
        None => {
            let at = view::label_at(cursor, label.width, label.height, screen);
            Carried { at, size: (label.width, label.height), icon: (0, 0), label: (0, 0) }
        }
    }
}

/// 整個程式只有一個；第一次要說話時才建立視窗。
#[derive(Default)]
pub struct DragLabel {
    window: Option<HWND>,
    shown: Option<Shown>,
}

impl DragLabel {
    /// 每一輪都呼叫；None 是沒有要說的，藏起來。
    pub fn show(&mut self, said: Option<&Said>) {
        let Some(said) = said else {
            if self.shown.take().is_some()
                && let Some(window) = self.window
            {
                let _ = unsafe { ShowWindow(window, SW_HIDE) };
            }
            return;
        };
        if let Err(error) = self.update(said) {
            error_log::write(error);
        }
    }

    fn update(&mut self, said: &Said) -> std::io::Result<()> {
        let cursor = Point::new(said.at.0 as f64, said.at.1 as f64);
        let screen = screens::at(cursor);
        let look = (said.text.clone(), said.theme, screen.scale, said.held.clone());
        let window = match self.window {
            Some(window) => window,
            None => *self.window.insert(create()?),
        };
        let is_new = self.shown.is_none();
        let (label, icon, before) = match self.shown.take() {
            Some(shown) if shown.look == look => (shown.label, shown.icon, Some(shown.place)),
            _ => {
                let label = view::label(&said.text, Texts::current().0.font(), &said.theme, &screen);
                (label, said.held.as_ref().map(|held| view::carried_icon(&held.icon, held.style, &screen)), None)
            }
        };
        let place = place(cursor, icon.as_ref(), &label, &screen);
        // 先記住：後面失敗時不用每一輪都再試一次。
        let shown = self.shown.insert(Shown { look, label, icon, place });
        if let Some(before) = before {
            if before == place {
                return Ok(());
            }
            // 靠近螢幕邊緣時說明會換到圖示的另一邊，才要重畫。
            if (Carried { at: place.at, ..before }) == place {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                return unsafe { SetWindowPos(window, None, place.at.0, place.at.1, 0, 0, flags) }.map_err(to_io);
            }
        }
        let mut surface = Surface::new(place.size.0, place.size.1).map_err(to_io)?;
        match &shown.icon {
            Some(icon) => surface.canvas().pixels.copy_from_slice(&place.draw(icon, &shown.label).pixels),
            None => surface.canvas().pixels.copy_from_slice(&shown.label.pixels),
        }
        surface.present(window, Some(POINT { x: place.at.0, y: place.at.1 }));
        if !is_new {
            return Ok(());
        }
        // 展開的視窗也在最上層，要排到它前面。
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) }.map_err(to_io)
    }
}

impl Drop for DragLabel {
    fn drop(&mut self) {
        if let Some(window) = self.window {
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// 建立視窗，還不顯示。
fn create() -> std::io::Result<HWND> {
    let class = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: CLASS, ..Default::default() };
    // 已經註冊過時會失敗，沿用就好。
    unsafe { RegisterClassW(&class) };
    // WS_EX_TRANSPARENT：滑鼠直接穿過去，拖曳才會繼續送給下面的視窗。
    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    unsafe { CreateWindowExW(style, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.map_err(to_io)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskbarpop_core::language::Language;
    use taskbarpop_core::layout::Rect;

    #[test]
    fn label_never_takes_the_mouse_or_the_focus() {
        let window = create().unwrap();
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32);
        assert!(style.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW), "{style:?}");
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn only_the_same_icon_in_the_same_style_counts_as_unchanged() {
        let icon = || Arc::new(Icon { image: Bitmap::new(96, 96), pale: false });
        let held = Held { icon: icon(), style: Style::Fan };
        assert_eq!(held, held.clone());
        assert_ne!(held, Held { style: Style::Bare, ..held.clone() });
        assert_ne!(held, Held { icon: icon(), ..held.clone() });
    }

    #[test]
    fn labels_for_another_group_stay_on_the_screen_in_every_language() {
        let (theme, icon) = (Theme { light: false, accent: 0xFF0067C0 }, Icon { image: Bitmap::new(96, 96), pale: false });
        for (width, height, scale) in [(1920.0, 1080.0, 1.0), (1920.0, 1080.0, 1.5), (1366.0, 768.0, 1.5)] {
            // 第二個螢幕，原點不在 0。
            let bounds = Rect { left: -width, top: 100.0, right: 0.0, bottom: 100.0 + height };
            let screen = Screen { bounds, work: bounds, scale, refresh_ms: 8.33 };
            let wide = Screen { bounds: Rect { left: -9000.0, ..bounds }, ..screen };
            let picture = view::carried_icon(&icon, Style::Fan, &screen);
            for language in Language::ALL {
                let texts = Texts(language);
                // 群組名稱最長 40 個字，手寫的設定檔可以更長。
                for (name, whole) in [("工作與開發".to_string(), true), ("開".repeat(40), false), ("長".repeat(200), false)] {
                    for text in [texts.move_to_group(&name), texts.already_in_that_group(&name)] {
                        let words = view::label(&text, language.font(), &theme, &screen);
                        // 一般的名稱不能截斷：和放在很寬的螢幕上一樣。
                        assert!(!whole || words == view::label(&text, language.font(), &theme, &wide), "{language:?} {scale}：{text}");
                        // 工作列的按鈕在螢幕最下面。
                        for x in [bounds.left, bounds.left + width / 2.0, bounds.right - 1.0] {
                            for y in [bounds.bottom - 24.0 * scale, bounds.bottom - 1.0] {
                                let place = place(Point::new(x, y), Some(&picture), &words, &screen);
                                let (left, top) = ((place.at.0 + place.label.0) as f64, (place.at.1 + place.label.1) as f64);
                                let (right, bottom) = (left + words.width as f64, top + words.height as f64);
                                assert!(left >= bounds.left && right <= bounds.right, "{language:?} {scale} {x}：{text}");
                                assert!(top >= bounds.top && bottom <= bounds.bottom, "{language:?} {scale} {y}：{text}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_to_say_creates_no_window() {
        let mut label = DragLabel::default();
        label.show(None);
        assert_eq!((label.window, &label.shown), (None, &None));
    }
}
