//! 顏色與尺寸。

use taskbarpop_core::settings::{Style, Theme as Choice};

/// 0xAARRGGBB，沒有預乘。
pub type Color = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub plate: Color,
    pub edge: Color,
    pub text: Color,
    pub hover: Color,
}

const fn gray(value: u32) -> Color {
    0xFF000000 | value * 0x010101
}

pub const DARK: Palette = Palette { plate: gray(0x2C), edge: gray(0x4A), text: gray(0xFF), hover: gray(0x3D) };
pub const LIGHT: Palette = Palette { plate: gray(0xFB), edge: gray(0xC9), text: gray(0x1B), hover: gray(0xE6) };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub light: bool,
    pub accent: Color,
}

impl Theme {
    /// system_light 是 Windows 目前的設定，只有跟隨系統時才會呼叫。
    pub fn new(choice: Choice, accent: Color, system_light: impl FnOnce() -> bool) -> Self {
        let light = match choice {
            Choice::Light => true,
            Choice::Dark => false,
            Choice::System => system_light(),
        };
        Self { light, accent: accent | 0xFF000000 }
    }

    pub fn palette(&self) -> Palette {
        if self.light { LIGHT } else { DARK }
    }

    /// 白色圖示一律配深色，淺色模式下才看得清楚。
    pub fn palette_for(&self, pale_icon: bool) -> Palette {
        if pale_icon { DARK } else { self.palette() }
    }
}

pub fn icon_size(style: Style) -> f64 {
    if style == Style::Bare { 42.0 } else { 32.0 }
}

/// 共用底板在弧形時的寬度；圖示 32，上下各留 12。
pub const PLATE_WIDTH: f64 = 56.0;
