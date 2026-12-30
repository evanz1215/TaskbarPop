//! 拖曳時跟著游標的說明。不接收滑鼠，也不取得焦點；檔案的圖示由 Windows 自己畫。

use taskbarpop_core::layout::Point;
use taskbarpop_core::texts::Texts;
use taskbarpop_pop::theme::Theme;
use taskbarpop_pop::view;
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
}

/// 畫好的樣子由這些決定，都沒變時只要移動。
type Look = (String, Theme, f64);

/// 整個程式只有一個；第一次要說話時才建立視窗。
#[derive(Default)]
pub struct DragLabel {
    window: Option<HWND>,
    shown: Option<(Look, usize, usize)>,
    at: (i32, i32),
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
        let look = (said.text.clone(), said.theme, screen.scale);
        let window = match self.window {
            Some(window) => window,
            None => *self.window.insert(create()?),
        };
        if let Some((before, width, height)) = &self.shown
            && *before == look
        {
            if self.at != said.at {
                self.at = said.at;
                let (x, y) = view::label_at(cursor, *width, *height, &screen);
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                unsafe { SetWindowPos(window, None, x, y, 0, 0, flags) }.map_err(to_io)?;
            }
            return Ok(());
        }
        let image = view::label(&said.text, Texts::current().0.font(), &said.theme, &screen);
        let mut surface = Surface::new(image.width, image.height).map_err(to_io)?;
        surface.canvas().pixels.copy_from_slice(&image.pixels);
        let (x, y) = view::label_at(cursor, image.width, image.height, &screen);
        surface.present(window, Some(POINT { x, y }));
        // 先記住：後面失敗時不用每一輪都再試一次。
        (self.shown, self.at) = (Some((look, image.width, image.height)), said.at);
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

    #[test]
    fn label_never_takes_the_mouse_or_the_focus() {
        let window = create().unwrap();
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32);
        assert!(style.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW), "{style:?}");
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn nothing_to_say_creates_no_window() {
        let mut label = DragLabel::default();
        label.show(None);
        assert_eq!((label.window, &label.shown), (None, &None));
    }
}
