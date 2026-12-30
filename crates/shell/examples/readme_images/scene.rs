//! 示意的桌面、工作列、檔案與視窗。展開的群組不在這裡，那是真正的繪圖程式畫的。

use taskbarpop_core::config::Item;
use taskbarpop_core::layout::Rect;
use taskbarpop_pop::frame::Screen;
use taskbarpop_pop::raster::{Bitmap, Canvas};
use taskbarpop_pop::text::Font;
use taskbarpop_pop::view::Icon;
use taskbarpop_shell::{group_icon, shell_icon};

pub const DESKTOP: u32 = 0xFF1F4E82;
const TASKBAR: u32 = 0xFF202020;
const TASKBAR_EDGE: u32 = 0xFF3A3A3A;
const PRESSED: u32 = 0xFF3D3D3D;
pub const TASKBAR_HEIGHT: f64 = 48.0;
const FONT: Option<&str> = Some("Segoe UI");

/// Windows 內建的 App，不用別家的商標。
pub const NOTEPAD: (&str, &str) = ("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App");
pub const PAINT: (&str, &str) = ("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App");
pub const CALCULATOR: (&str, &str) = ("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
pub const SNIPPING: (&str, &str) = ("Snipping Tool", "Microsoft.ScreenSketch_8wekyb3d8bbwe!App");
pub const EXPLORER: (&str, &str) = ("File Explorer", "Microsoft.Windows.Explorer");
pub const SETTINGS: (&str, &str) =
    ("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel");
pub const TERMINAL: (&str, &str) = ("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App");
pub const CLOCK: (&str, &str) = ("Clock", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App");
pub const CAMERA: (&str, &str) = ("Camera", "Microsoft.WindowsCamera_8wekyb3d8bbwe!App");
pub const MEDIA: (&str, &str) = ("Media Player", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic");
pub const RECORDER: (&str, &str) = ("Sound Recorder", "Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe!App");
pub const NOTES: (&str, &str) = ("Sticky Notes", "Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App");

/// 項目與它的圖示。
#[derive(Clone)]
pub struct App {
    pub item: Item,
    pub icon: std::sync::Arc<Icon>,
}

/// 這台電腦沒有的 App 會停下來，不用通用圖示代替。
pub fn app((name, id): (&str, &str)) -> App {
    let item = Item::app(name, id);
    let icon = shell_icon::for_fan(&item);
    assert!(icon.image != shell_icon::generic(shell_icon::SIZE_IN_FAN), "找不到 {name} 的圖示");
    App { item, icon: icon.into() }
}

pub fn apps(all: &[(&str, &str)]) -> Vec<App> {
    all.iter().map(|&one| app(one)).collect()
}

pub fn screen(width: usize, height: usize, scale: f64) -> Screen {
    let bounds = Rect { left: 0.0, top: 0.0, right: width as f64, bottom: height as f64 };
    let work = Rect { bottom: bounds.bottom - TASKBAR_HEIGHT * scale, ..bounds };
    Screen { bounds, work, scale, refresh_ms: 16.67 }
}

pub fn desktop(screen: &Screen) -> Bitmap {
    let (width, height) = (screen.bounds.right as usize, screen.bounds.bottom as usize);
    Bitmap { width, height, pixels: vec![DESKTOP; width * height] }
}

pub fn taskbar(canvas: &mut Canvas, screen: &Screen) {
    let (right, bottom, top) = (screen.bounds.right, screen.bounds.bottom, screen.work.bottom);
    canvas.fill((0.0, top, right, bottom), TASKBAR, |_, _| 1.0);
    canvas.fill((0.0, top, right, top + screen.scale.round()), TASKBAR_EDGE, |_, _| 1.0);
}

/// 工作列上以 x 為中心的按鈕，寬與高都是像素。
pub fn button(x: f64, screen: &Screen) -> Rect {
    let half = 22.0 * screen.scale;
    let middle = (screen.work.bottom + screen.bounds.bottom) / 2.0;
    Rect { left: x - half, top: middle - half, right: x + half, bottom: middle + half }
}

pub fn draw_button(canvas: &mut Canvas, x: f64, image: &Bitmap, pressed: bool, screen: &Screen) {
    let area = button(x, screen);
    if pressed {
        canvas.rounded((area.left, area.top + 1.0, area.right, area.bottom - 1.0), 5.0 * screen.scale, PRESSED);
    }
    let middle = (area.top + area.bottom) / 2.0;
    canvas.copy(image, (x - image.width as f64 / 2.0).round() as i32, (middle - image.height as f64 / 2.0).round() as i32, 256);
}

/// 群組在工作列上的圖示，和程式產生的相同。
pub fn group_image(apps: &[App], scale: f64) -> Bitmap {
    let icons: Vec<Bitmap> = apps.iter().take(4).map(|app| app.icon.image.clone()).collect();
    group_icon::render(&icons, (32.0 * scale).round() as usize)
}

fn text(canvas: &mut Canvas, words: &str, size: f64, color: u32, x: f64, y: f64, centred: bool) {
    let image = Font::new(FONT, size).draw(words, usize::MAX, color);
    let left = if centred { x - image.width as f64 / 2.0 } else { x };
    canvas.copy(&image, left.round() as i32, (y - image.height as f64 / 2.0).round() as i32, 256);
}

/// 一張紙，右上角折起來；96x96。
pub fn document() -> Bitmap {
    let mut image = Bitmap::new(96, 96);
    let mut canvas = image.canvas();
    canvas.rounded((16.0, 4.0, 80.0, 92.0), 6.0, 0xFFB9C2CC);
    canvas.rounded((18.0, 6.0, 78.0, 90.0), 4.0, 0xFFFFFFFF);
    canvas.rounded((58.0, 4.0, 80.0, 26.0), 3.0, 0xFFCBD5DF);
    for (y, right) in [(36.0, 68.0), (48.0, 68.0), (60.0, 68.0), (72.0, 52.0)] {
        canvas.line((28.0, y), (right, y), 4.0, 0xFF3C82C8);
    }
    image
}

/// 風景：天空、太陽與兩座山。
fn landscape(canvas: &mut Canvas, (left, top, right, bottom): (f64, f64, f64, f64)) {
    let (width, height) = (right - left, bottom - top);
    canvas.fill((left, top, right, bottom), 0xFF9BD3F2, |_, _| 1.0);
    canvas.disc(left + width * 0.76, top + height * 0.27, height * 0.12, 0xFFFFD257);
    for (peak, at, spread, color) in [(0.38, 0.34, 0.46, 0xFF4E9A6B), (0.55, 0.72, 0.4, 0xFF357A55)] {
        let (x, y) = (left + width * at, top + height * peak);
        let slope = width * spread / (bottom - y);
        canvas.fill((left, y, right, bottom), color, |px, py| 0.5 + ((py - y) * slope - (px - x).abs()) / slope.max(1.0));
    }
}

/// 一張相片；96x96。
pub fn photo() -> Bitmap {
    let mut image = Bitmap::new(96, 96);
    let mut canvas = image.canvas();
    canvas.rounded((4.0, 16.0, 92.0, 80.0), 4.0, 0xFFFFFFFF);
    landscape(&mut canvas, (9.0, 21.0, 87.0, 75.0));
    image
}

/// 桌面上的檔案，圖示的中心在 at。
pub fn draw_file(canvas: &mut Canvas, image: &Bitmap, name: &str, at: (f64, f64), scale: f64) {
    let small = image.resized((48.0 * scale) as usize, (48.0 * scale) as usize);
    let half = small.width as f64 / 2.0;
    canvas.copy(&small, (at.0 - half).round() as i32, (at.1 - half).round() as i32, 256);
    text(canvas, name, 12.0 * scale, 0xFFFFFFFF, at.0, at.1 + half + 9.0 * scale, true);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Content {
    Picture,
    Words,
}

/// 示意的視窗，含陰影；回傳的圖四邊各多 24。
pub fn window(app: &App, title: &str, content: Content, width: f64, height: f64) -> Bitmap {
    const AROUND: f64 = 24.0;
    const BAR: f64 = 34.0;
    let mut image = Bitmap::new((width + 2.0 * AROUND) as usize, (height + 2.0 * AROUND) as usize);
    let mut canvas = image.canvas();
    let (left, top, right, bottom) = (AROUND, AROUND, AROUND + width, AROUND + height);
    canvas.rounded((left, top, right, bottom), 9.0, 0xFF8A929A);
    canvas.rounded((left + 1.0, top + 1.0, right - 1.0, bottom - 1.0), 8.0, 0xFFF3F3F3);
    canvas.copy(&app.icon.image.resized(18, 18), left as i32 + 10, top as i32 + 8, 256);
    text(&mut canvas, title, 14.0, 0xFF1B1B1B, left + 36.0, top + BAR / 2.0, false);
    let (x, y) = (right - 20.0, top + BAR / 2.0);
    canvas.line((x - 4.0, y - 4.0), (x + 4.0, y + 4.0), 1.2, 0xFF1B1B1B);
    canvas.line((x - 4.0, y + 4.0), (x + 4.0, y - 4.0), 1.2, 0xFF1B1B1B);
    let inside = (left + 1.0, top + BAR, right - 1.0, bottom - 9.0);
    match content {
        Content::Picture => {
            canvas.fill(inside, 0xFFD5DBE1, |_, _| 1.0);
            landscape(&mut canvas, (inside.0 + 40.0, inside.1 + 14.0, inside.2 - 40.0, inside.3 - 14.0));
        }
        Content::Words => {
            canvas.fill(inside, 0xFFFFFFFF, |_, _| 1.0);
            for (row, part) in [0.82, 0.9, 0.64, 0.0, 0.86, 0.74, 0.4].into_iter().enumerate().filter(|(_, part)| *part > 0.0) {
                let y = inside.1 + 22.0 + row as f64 * 20.0;
                canvas.line((inside.0 + 18.0, y), (inside.0 + 18.0 + (width - 40.0) * part, y), 5.0, 0xFFBFC5CB);
            }
        }
    }
    image.with_shadow(5.0, 18.0, 0.4)
}

/// 滑鼠指標，尖端在 (x, y)。
pub fn pointer(canvas: &mut Canvas, x: f64, y: f64, scale: f64) {
    const SHAPE: [(f64, f64); 7] = [(0.0, 0.0), (0.0, 17.0), (4.0, 13.4), (6.7, 19.6), (9.6, 18.3), (6.9, 12.3), (12.2, 12.0)];
    let points = SHAPE.map(|(px, py)| (x + px * scale, y + py * scale));
    let edges = || points.iter().zip(points.iter().cycle().skip(1));
    for (&from, &to) in edges() {
        canvas.line(from, to, 2.4 * scale, 0xFF101010);
    }
    let is_inside = |px: f64, py: f64| {
        let crossings = edges().filter(|(a, b)| (a.1 > py) != (b.1 > py) && px < (b.0 - a.0) * (py - a.1) / (b.1 - a.1) + a.0);
        crossings.count() % 2 == 1
    };
    canvas.fill((x, y, x + 13.0 * scale, y + 20.0 * scale), 0xFFFFFFFF, |px, py| {
        let hits = (0..16).filter(|i| is_inside(px + (i % 4) as f64 / 4.0 - 0.375, py + (i / 4) as f64 / 4.0 - 0.375));
        hits.count() as f64 / 16.0
    });
}
