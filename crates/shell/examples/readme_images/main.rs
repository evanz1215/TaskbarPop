//! 產生 README 的圖片：demo.gif、before-after.png 與 styles.png。不開視窗，也不截使用者的畫面。
//!
//! ```powershell
//! cargo run --release -p taskbarpop-shell --example readme_images
//! ```
//!
//! 展開的群組、拖曳的說明與群組的圖示都由程式真正的繪圖程式畫，其他的是示意。
//! 圖示取自這台電腦上 Windows 內建的 App，少了哪一個就會停下來。加一個參數可以換輸出的資料夾。

mod gif;
mod scene;

use std::path::{Path, PathBuf};

use taskbarpop_core::config::Item;
use taskbarpop_core::language::Language;
use taskbarpop_core::layout::Point;
use taskbarpop_core::settings::{LayoutKind, Settings, Show, Style};
use taskbarpop_core::spring;
use taskbarpop_core::texts::Texts;
use taskbarpop_pop::frame::{Anchor, Frame, Screen};
use taskbarpop_pop::raster::{Bitmap, Canvas};
use taskbarpop_pop::theme::Theme;
use taskbarpop_pop::view::{self, Carried, DropZone, Icon, View};
use taskbarpop_shell::com::in_sta;
use taskbarpop_shell::image_file::encode_png;

use gif::Gif;
use scene::*;

const THEME: Theme = Theme { light: false, accent: 0xFF4CC2FF };
/// 文字都用英文，九種語言的說明共用同一張圖。
const TEXTS: Texts = Texts(Language::En);

fn main() -> std::io::Result<()> {
    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    let folder = folder.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/images"));
    in_sta(|| {
        std::fs::write(folder.join("styles.png"), encode_png(&styles())?)?;
        std::fs::write(folder.join("before-after.png"), encode_png(&before_after())?)?;
        let demo = demo();
        let content = demo.encode();
        println!("demo.gif：{:.1} 秒，{} 位元組", demo.seconds(), content.len());
        std::fs::write(folder.join("demo.gif"), content)
    })
}

/// 展開好的群組。
struct Open {
    view: View,
    frame: Frame,
}

impl Open {
    fn new(apps: &[App], x: f64, layout: LayoutKind, style: Style, screen: &Screen) -> Self {
        // 停留提示的語言跟著使用者的設定，所以不顯示。
        let settings = Settings { layout, style, show_hint: Show::Off, ..Default::default() };
        let frame = Frame::compute(layout, apps.len(), &Anchor::from_button(button(x, screen), *screen));
        let items: Vec<Item> = apps.iter().map(|app| app.item.clone()).collect();
        let icons: Vec<_> = apps.iter().map(|app| app.icon.clone()).collect();
        Self { view: View::new(&items, &icons, &settings, THEME, &frame, true), frame }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        let pixels = self.frame.pixels;
        let mut image = Bitmap::new(pixels.width as usize, pixels.height as usize);
        self.view.render(&mut image.canvas());
        canvas.copy(&image, pixels.x, pixels.y, 256);
    }

    /// 螢幕上的位置換成視窗裡的。
    fn local(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x - self.frame.pixels.x as f64, y - self.frame.pixels.y as f64)
    }

    /// 第 index 個項目的中心在螢幕上的位置。
    fn item(&self, index: usize) -> (f64, f64) {
        let (center, scale, pixels) = (self.frame.centers[index], self.frame.scale, self.frame.pixels);
        (center.x * scale + pixels.x as f64, center.y * scale + pixels.y as f64)
    }
}

/// 由上到下或由左到右排在一起，中間隔著透明的縫。
fn joined(panels: &[Bitmap], gap: usize, across: bool) -> Bitmap {
    let total = |length: fn(&Bitmap) -> usize| panels.iter().map(length).sum::<usize>() + gap * (panels.len() - 1);
    let mut image = if across { Bitmap::new(total(|p| p.width), panels[0].height) } else { Bitmap::new(panels[0].width, total(|p| p.height)) };
    let mut at = 0;
    for panel in panels {
        let (left, top) = if across { (at, 0) } else { (0, at) };
        image.canvas().copy(panel, left as i32, top as i32, 256);
        at += gap + if across { panel.width } else { panel.height };
    }
    image
}

fn styles() -> Bitmap {
    let apps = apps(&[NOTEPAD, PAINT, EXPLORER, CALCULATOR, TERMINAL, CLOCK]);
    let screen = screen(480, 300, 1.25);
    let panels = [Style::Circle, Style::Fan, Style::Bare].map(|style| {
        let mut image = desktop(&screen);
        let mut canvas = image.canvas();
        taskbar(&mut canvas, &screen);
        draw_button(&mut canvas, 240.0, &group_image(&apps, 1.25), true, &screen);
        Open::new(&apps, 240.0, LayoutKind::Arc, style, &screen).draw(&mut canvas);
        image
    });
    joined(&panels, 12, true)
}

/// 上面是十二個 App 各占一個圖示，下面是同樣的 App 收成三組。
fn before_after() -> Bitmap {
    const SCALE: f64 = 2.0;
    let groups = [[EXPLORER, SETTINGS, TERMINAL, CLOCK], [NOTEPAD, PAINT, CALCULATOR, SNIPPING], [MEDIA, CAMERA, RECORDER, NOTES]].map(|g| apps(&g));
    let middle = 732.0;
    let small = screen(1464, 200, SCALE);
    let mut before = desktop(&small);
    let mut canvas = before.canvas();
    taskbar(&mut canvas, &small);
    for (i, app) in groups.iter().flatten().enumerate() {
        let x = middle + (i as f64 - 5.5) * 48.0 * SCALE;
        draw_button(&mut canvas, x, &app.icon.image.resized(56, 56), false, &small);
    }

    let large = screen(1464, 480, SCALE);
    let mut after = desktop(&large);
    let mut canvas = after.canvas();
    taskbar(&mut canvas, &large);
    for (i, group) in groups.iter().enumerate() {
        draw_button(&mut canvas, middle + (i as f64 - 1.0) * 48.0 * SCALE, &group_image(group, SCALE), i == 1, &large);
    }
    Open::new(&groups[1], middle, LayoutKind::Arc, Style::Circle, &large).draw(&mut canvas);
    joined(&[before, after], 24, false)
}

const WIDTH: usize = 720;
const HEIGHT: usize = 450;
const SCALE: f64 = 1.25;
/// 每一格百分之幾秒。
const DELAY: u16 = 4;
const SYSTEM: usize = 0;
const TOOLS: usize = 1;
const REPORT: usize = 0;
const PHOTO: usize = 1;

struct File {
    name: &'static str,
    image: Bitmap,
    at: (f64, f64),
}

struct Window {
    image: Bitmap,
    at: (i32, i32),
    opacity: f64,
}

/// 游標拿著的東西。
enum Held {
    Nothing,
    File(usize),
    /// 群組的第幾個圖示。
    Icon(usize, std::sync::Arc<Icon>),
}

/// 拍動畫的地方。
struct Stage {
    screen: Screen,
    now: f64,
    groups: Vec<Vec<App>>,
    /// 展開的是哪一組。
    open: Option<(usize, Open)>,
    files: Vec<File>,
    windows: Vec<Window>,
    pointer: (f64, f64),
    /// 剛按下的時間，畫出一圈提示。
    clicked: f64,
    held: Held,
    gif: Gif,
}

fn group_x(group: usize) -> f64 {
    WIDTH as f64 / 2.0 + (group as f64 - 1.0) * 62.0
}

impl Stage {
    /// 播 seconds 秒，each 拿到 0 到 1 的進度。
    fn play(&mut self, seconds: f64, mut each: impl FnMut(&mut Self, f64)) {
        let step = DELAY as f64 / 100.0;
        let count = (seconds / step).round().max(1.0) as usize;
        for i in 1..=count {
            self.now += step;
            each(self, i as f64 / count as f64);
            self.follow();
            let image = self.draw();
            self.gif.push(&image, DELAY);
        }
    }

    fn wait(&mut self, seconds: f64) {
        self.play(seconds, |_, _| {});
    }

    fn move_to(&mut self, to: (f64, f64), seconds: f64) {
        let from = self.pointer;
        self.play(seconds, |stage, part| {
            let eased = part * part * (3.0 - 2.0 * part);
            stage.pointer = (from.0 + (to.0 - from.0) * eased, from.1 + (to.1 - from.1) * eased);
        });
    }

    fn click(&mut self) {
        self.clicked = self.now;
    }

    /// 點工作列上的群組，展開。
    fn open(&mut self, group: usize, layout: LayoutKind) {
        let button = button(group_x(group), &self.screen);
        self.move_to((group_x(group) + 6.0, (button.top + button.bottom) / 2.0 + 4.0), 0.7);
        self.click();
        let mut open = Open::new(&self.groups[group], group_x(group), layout, Style::Circle, &self.screen);
        if group == TOOLS && !self.windows.is_empty() {
            let running: Vec<usize> = self.groups[group].iter().map(|app| [PAINT.0, NOTEPAD.0].contains(&&*app.item.name) as usize).collect();
            open.view.set_running(&running, self.now);
        }
        open.view.pose_opening(0.0);
        self.open = Some((group, open));
        let whole = spring::open_seconds(Settings::default().feel);
        self.play(whole, |stage, part| stage.view().pose_opening(whole * part));
        self.view().settle();
    }

    fn collapse(&mut self) {
        let now = self.now;
        self.view().begin_closing(now);
        self.play(spring::CLOSE_SECONDS, |stage, part| stage.view().pose_closing(spring::CLOSE_SECONDS * part));
        self.open = None;
    }

    fn view(&mut self) -> &mut View {
        &mut self.open.as_mut().expect("a group is open").1.view
    }

    /// 群組的內容變了：直接換成展開好的新內容，和程式一樣沒有動畫。
    fn replace(&mut self, change: impl FnOnce(&mut Vec<App>)) {
        change(&mut self.groups[TOOLS]);
        self.open = Some((TOOLS, Open::new(&self.groups[TOOLS], group_x(TOOLS), LayoutKind::Arc, Style::Circle, &self.screen)));
    }

    fn item(&self, name: &str) -> (f64, f64) {
        let (group, open) = self.open.as_ref().expect("a group is open");
        open.item(self.groups[*group].iter().position(|app| app.item.name == name).expect("in the group"))
    }

    /// 項目跟著游標反應：滑過、接收拖曳與讓位。
    fn follow(&mut self) {
        let (pointer, now) = (self.pointer, self.now);
        let Some((_, open)) = &mut self.open else { return };
        let (x, y) = open.local(pointer);
        match self.held {
            Held::Nothing => open.view.hover(open.view.item_at(x, y), now),
            Held::File(_) => {
                let zone = if open.view.slot_at(x, y).is_some() { DropZone::Over } else { DropZone::Ready };
                open.view.set_drop_zone(zone);
            }
            Held::Icon(index, _) => open.view.make_room(open.view.slot_at(x, y).unwrap_or(index), now),
        }
        open.view.zooming(now);
        open.view.sliding(now);
    }

    /// 游標旁的說明，和程式說的一樣。
    fn said(&self) -> Option<String> {
        let (group, open) = self.open.as_ref()?;
        let (x, y) = open.local(self.pointer);
        let slot = open.view.slot_at(x, y);
        match self.held {
            Held::Nothing => None,
            Held::File(_) => {
                let app = open.view.item_at(x, y).map(|index| self.groups[*group][index].item.name.as_str());
                let app = app.filter(|name| *name != self.files[REPORT].name);
                slot.map(|_| app.map_or_else(|| TEXTS.drop_into_group("Tools"), |name| TEXTS.open_with(name)))
            }
            Held::Icon(index, _) => Some(if slot.unwrap_or(index) == index { TEXTS.put_back() } else { TEXTS.move_here() }),
        }
    }

    fn draw(&mut self) -> Bitmap {
        let screen = self.screen;
        let mut image = desktop(&screen);
        let mut canvas = image.canvas();
        for file in &self.files {
            draw_file(&mut canvas, &file.image, file.name, file.at, SCALE);
        }
        for window in &self.windows {
            canvas.copy(&window.image, window.at.0, window.at.1, (window.opacity * 256.0) as u32);
        }
        let said = self.said();
        let pressed = self.open.as_ref().map(|(group, _)| *group);
        if let Some((_, open)) = &mut self.open {
            open.draw(&mut canvas);
        }
        taskbar(&mut canvas, &screen);
        for (i, group) in self.groups.iter().enumerate() {
            draw_button(&mut canvas, group_x(i), &group_image(group, SCALE), pressed == Some(i), &screen);
        }
        let (x, y) = self.pointer;
        let cursor = Point::new(x.round(), y.round());
        let label = said.map(|text| view::label(&text, Some("Segoe UI"), &THEME, &screen));
        match (&self.held, &label) {
            (Held::Icon(_, icon), Some(label)) => {
                let icon = view::carried_icon(icon, Style::Circle, &screen);
                let place = Carried::place(cursor, &icon, label, &screen);
                canvas.copy(&place.draw(&icon, label), place.at.0, place.at.1, 256);
            }
            (Held::File(index), _) => {
                let small = self.files[*index].image.resized(60, 60);
                canvas.copy(&small, cursor.x as i32 - 30, cursor.y as i32 - 30, 190);
                if let Some(label) = &label {
                    let (left, top) = view::label_at(cursor, label.width, label.height, &screen);
                    canvas.copy(label, left, top, 256);
                }
            }
            _ => {}
        }
        let since = self.now - self.clicked;
        if since < 0.3 {
            canvas.ring(x, y, 6.0 + since * 50.0, 2.5, 0x00FFFFFF | (((1.0 - since / 0.3) * 220.0) as u32) << 24);
        }
        pointer(&mut canvas, x, y, SCALE);
        image
    }

    /// 新的視窗在最前面淡入。
    fn show(&mut self, window: Window) {
        self.windows.push(window);
        self.play(0.2, |stage, part| stage.windows.last_mut().expect("just added").opacity = part);
    }

    /// 換到下一段的起點。
    fn cut(&mut self, pointer: (f64, f64)) {
        self.pointer = pointer;
        self.clicked = f64::NEG_INFINITY;
        self.wait(0.4);
    }
}

fn demo() -> Gif {
    let system = [EXPLORER, SETTINGS, TERMINAL, CLOCK, CALCULATOR, CAMERA, MEDIA, RECORDER, NOTES];
    let mut stage = Stage {
        screen: screen(WIDTH, HEIGHT, SCALE),
        now: 0.0,
        groups: vec![apps(&system), apps(&[NOTEPAD, PAINT, CALCULATOR, SNIPPING]), apps(&[MEDIA, CAMERA, RECORDER, NOTES])],
        open: None,
        files: vec![
            File { name: "Report", image: document(), at: (64.0, 60.0) },
            File { name: "Photo", image: photo(), at: (64.0, 168.0) },
        ],
        windows: Vec::new(),
        pointer: (560.0, 250.0),
        clicked: f64::NEG_INFINITY,
        held: Held::Nothing,
        gif: Gif::new(WIDTH, HEIGHT),
    };

    // 一、展開群組。
    stage.wait(0.4);
    stage.open(TOOLS, LayoutKind::Arc);
    stage.wait(0.3);
    stage.move_to(stage.item(CALCULATOR.0), 0.5);
    stage.wait(0.6);

    // 二、從桌面拖入。
    stage.move_to(stage.files[REPORT].at, 0.7);
    stage.click();
    stage.held = Held::File(REPORT);
    stage.wait(0.2);
    stage.move_to((360.0, 300.0), 1.0);
    stage.wait(0.8);
    stage.held = Held::Nothing;
    let report = Icon { image: document(), pale: false };
    stage.replace(|apps| apps.push(App { item: Item::path("Report", r"C:\Report.txt"), icon: report.into() }));
    stage.wait(0.9);

    // 三、拖曳排序：把最後面的移到第二個。
    stage.move_to(stage.item("Report"), 0.5);
    stage.click();
    let icon = stage.groups[TOOLS][4].icon.clone();
    stage.view().lift(4, 0.0);
    stage.held = Held::Icon(4, icon);
    stage.move_to(stage.item(PAINT.0), 1.1);
    stage.wait(0.7);
    stage.held = Held::Nothing;
    stage.replace(|apps| {
        let report = apps.remove(4);
        apps.insert(1, report);
    });
    stage.wait(0.8);

    // 四、把檔案拖到 App 上開啟。
    stage.move_to(stage.files[PHOTO].at, 0.7);
    stage.click();
    stage.held = Held::File(PHOTO);
    stage.wait(0.2);
    stage.move_to(stage.item(PAINT.0), 1.0);
    stage.wait(0.9);
    stage.held = Held::Nothing;
    stage.view().set_drop_zone(DropZone::Off);
    stage.collapse();
    let (paint, notepad) = (app(PAINT), app(NOTEPAD));
    stage.show(Window { image: window(&paint, "Photo - Paint", Content::Picture, 340.0, 220.0), at: (120, 6), opacity: 0.0 });
    stage.wait(1.0);

    // 五、切換到已經開著、被擋住的視窗。
    stage.show(Window { image: window(&notepad, "Notes - Notepad", Content::Words, 340.0, 220.0), at: (230, 66), opacity: 0.0 });
    stage.wait(0.4);
    stage.open(TOOLS, LayoutKind::Arc);
    stage.move_to(stage.item(PAINT.0), 0.5);
    stage.wait(0.6);
    stage.click();
    stage.wait(0.12);
    stage.windows.swap(0, 1);
    stage.collapse();
    stage.wait(1.1);

    // 六、格狀。
    stage.windows.clear();
    stage.cut((500.0, 260.0));
    stage.open(SYSTEM, LayoutKind::Grid);
    stage.move_to(stage.item(CAMERA.0), 0.6);
    stage.wait(1.4);
    stage.collapse();
    stage.gif
}
