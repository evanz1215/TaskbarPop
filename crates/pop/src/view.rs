//! 視窗裡的內容：底板、項目、名稱，以及把動畫姿勢套上去。三種風格只差在底板與圖示大小。
//! 時間都是秒，由呼叫的人提供。

use std::sync::Arc;

use taskbarpop_core::config::Item;
use taskbarpop_core::layout::{self, Point};
use taskbarpop_core::settings::{Settings, Show, Style, WhenRunning};
use taskbarpop_core::spring::{self, Pose};
use taskbarpop_core::texts::Texts;

use crate::frame::{Frame, Screen, snap};
use crate::parts::{self, DISC_SIDE, RADIUS};
use crate::raster::{Bitmap, Canvas};
use crate::text::Font;
use crate::theme::{Color, PLATE_WIDTH, Palette, Theme};

const HOVER_ZOOM: f64 = 1.12;
const ZOOM_SECONDS: f64 = 0.12;
/// 拖圖示時，其他圖示滑到讓位後的位置要多久。
const SLIDE_SECONDS: f64 = 0.15;
/// 正拿著的圖示留在整組裡的樣子有多淡。
const LIFTED_OPACITY: f64 = 0.35;
const HINT_DELAY: f64 = 0.5;
const DOT_RADIUS: f64 = 2.0;
/// 相鄰兩個小點的中心相隔多遠。
const DOT_SPACING: f64 = 6.0;
/// 視窗再多也只畫這麼多個小點。
const MOST_DOTS: usize = 3;
const RING_WIDTH: f64 = 2.0;
/// 完全透明的像素收不到滑鼠，所以墊一層看不出來的底。
const HIT_AREA: u32 = 0x01000000;

/// 接收拖曳的範圍從項目中心往外多遠。
const ZONE_REACH: f64 = 44.0;

/// 整組的範圍現在能不能接收拖曳；項目之間的空隙平常是透明的，Windows 會直接穿過去。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropZone {
    #[default]
    Off,
    /// 可能要拖進來：空隙墊上看不出來的底。
    Ready,
    /// 正拖在上面：畫出虛線框與淡底。
    Over,
}

/// 用鍵盤移動焦點；數字是往後幾個，負的是往前。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// 照順序，頭尾相接。
    Item(isize),
    /// 上一列或下一列，只有格狀才有作用。
    Row(isize),
}

/// App 的圖示；pale 是幾乎全白，淺色底板上會看不清楚。
#[derive(Debug)]
pub struct Icon {
    pub image: Bitmap,
    pub pale: bool,
}

/// 項目平常與滑過時的底，None 代表沒有底；dot 是開著時的小點在項目中心下方多遠。
struct Back {
    normal: Option<Bitmap>,
    hover: Option<Bitmap>,
    ring: f64,
    dot: f64,
}

struct Sprite {
    name: String,
    palette: Palette,
    icon: Bitmap,
    back: Arc<Back>,
    /// 開著幾個視窗；0 是沒有開著。
    windows: usize,
    hovered: bool,
    zoom: f64,
    zoom_from: f64,
    zoom_started: f64,
    /// 底、圖示、小點與外框疊好的樣子；有變動時才重畫。
    drawn: Option<(bool, Bitmap)>,
}

/// 不擋滑鼠的一行文字；image 是 None 時沒有顯示。座標是像素。
#[derive(Default)]
struct Tag {
    image: Option<Bitmap>,
    left: f64,
    top: f64,
}

pub struct View {
    style: Style,
    feel: taskbarpop_core::settings::Feel,
    click_switches: bool,
    show_names: bool,
    show_dots: bool,
    show_hint: bool,
    theme: Theme,
    frame: Frame,
    animate: bool,
    origins: Vec<Point>,
    poses: Vec<Pose>,
    closing_from: Vec<Pose>,
    plate: Option<Arc<Bitmap>>,
    plate_pose: Pose,
    plate_closing_from: Pose,
    sprites: Vec<Sprite>,
    name: Tag,
    hint: Tag,
    hint_text: String,
    hovered: Option<usize>,
    hovered_since: f64,
    focused: Option<usize>,
    keyboard: bool,
    closing: bool,
    zone: DropZone,
    /// 正拿著的項目。
    lifted: Option<usize>,
    /// 每個項目現在離自己原本的位置多遠；沒有在拖圖示時都是 0。
    shifts: Vec<Point>,
    shifts_from: Vec<Point>,
    shifts_to: Vec<Point>,
    slide_started: f64,
}

/// 把第 from 個移到第 to 個之後，原本第 index 個在第幾個。
pub fn slot_after(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

impl View {
    pub fn new(items: &[Item], icons: &[Arc<Icon>], settings: &Settings, theme: Theme, frame: &Frame, animate: bool) -> Self {
        let (style, scale) = (settings.style, frame.scale);
        let backs = [false, true].map(|pale| {
            icons.iter().any(|i| i.pale == pale).then(|| Arc::new(back_for(style, &theme, pale, scale)))
        });
        let sprites = items.iter().zip(icons).map(|(item, icon)| Sprite {
            name: item.name.clone(),
            palette: theme.palette_for(icon.pale),
            icon: parts::icon(&icon.image, style, scale),
            back: backs[icon.pale as usize].clone().expect("made for every tone in use"),
            windows: 0,
            hovered: false,
            zoom: 1.0,
            zoom_from: 1.0,
            zoom_started: f64::NEG_INFINITY,
            drawn: None,
        });
        let mut view = Self {
            style,
            feel: settings.feel,
            click_switches: settings.when_running == WhenRunning::Switch,
            show_names: settings.show_names == Show::On,
            show_dots: settings.show_dots == Show::On,
            show_hint: settings.show_hint == Show::On,
            theme,
            animate,
            origins: frame.centers.iter().map(|&c| frame.icon - c).collect(),
            poses: vec![Pose::REST; frame.centers.len()],
            closing_from: Vec::new(),
            plate: (style == Style::Fan).then(|| Arc::new(parts::plate(frame, &theme.palette()))),
            plate_pose: Pose::REST,
            plate_closing_from: Pose::REST,
            sprites: sprites.collect(),
            name: Tag::default(),
            hint: Tag::default(),
            hint_text: String::new(),
            hovered: None,
            hovered_since: 0.0,
            focused: None,
            keyboard: false,
            closing: false,
            zone: DropZone::Off,
            lifted: None,
            shifts: vec![Point::default(); frame.centers.len()],
            shifts_from: Vec::new(),
            shifts_to: vec![Point::default(); frame.centers.len()],
            slide_started: 0.0,
            frame: frame.clone(),
        };
        view.settle();
        view
    }

    pub fn len(&self) -> usize {
        self.sprites.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    pub fn is_running(&self, index: usize) -> bool {
        self.sprites[index].windows > 0
    }

    /// 這個項目開著幾個視窗。
    pub fn windows(&self, index: usize) -> usize {
        self.sprites[index].windows
    }

    /// 用鍵盤操作時才顯示焦點框。
    pub fn keyboard(&self) -> bool {
        self.keyboard
    }

    pub fn set_keyboard(&mut self, on: bool) {
        self.keyboard = on;
        self.update_name();
    }

    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    pub fn focus(&mut self, index: Option<usize>) {
        self.focused = index;
        self.update_name();
    }

    pub fn move_focus(&mut self, to: Move) {
        let count = self.len() as isize;
        let next = match (to, self.focused) {
            (Move::Row(_), _) if self.frame.plate.is_none() => return,
            (Move::Item(step) | Move::Row(step), None) => if step > 0 { 0 } else { count as usize - 1 },
            (Move::Item(step), Some(from)) => (from as isize + step).rem_euclid(count) as usize,
            (Move::Row(step), Some(from)) => self.in_row(from, step),
        };
        self.keyboard = true;
        self.focus(Some(next));
    }

    /// 往下 step 列中離 from 水平最近的項目，一樣近選左邊；沒有那一列就是 from 自己。
    /// 用欄列算，不用對齊過像素的位置，縮放比例才不會影響結果。
    fn in_row(&self, from: usize, step: isize) -> usize {
        let cells = layout::grid_cells(self.len());
        let row = cells[from].row.checked_add_signed(step);
        let there = (0..cells.len()).filter(|&i| Some(cells[i].row) == row);
        // 一樣近時 min_by_key 取先遇到的，也就是左邊的。
        there.min_by_key(|&i| cells[i].x.abs_diff(cells[from].x)).unwrap_or(from)
    }

    pub fn pose_opening(&mut self, elapsed: f64) {
        let count = self.poses.len();
        for (i, pose) in self.poses.iter_mut().enumerate() {
            *pose = spring::open_item(self.style, i, count, self.origins[i], elapsed, self.feel);
        }
        self.plate_pose = spring::open_plate(elapsed, self.feel);
        self.place_name();
    }

    pub fn settle(&mut self) {
        self.pose_opening(spring::open_seconds(self.feel));
    }

    /// 從現在的位置與大小開始收，展開到一半或圖示正放大時也不會跳動。
    pub fn begin_closing(&mut self, now: f64) {
        // 正在讓位的也從現在的位置收。
        for (pose, shift) in self.poses.iter_mut().zip(&mut self.shifts) {
            (pose.x, pose.y) = (pose.x + shift.x, pose.y + shift.y);
            *shift = Point::default();
        }
        self.shifts_to.fill(Point::default());
        self.lifted = None;
        self.closing_from = self.poses.clone();
        self.plate_closing_from = self.plate_pose;
        self.hover(None, now);
        self.closing = true;
        self.zone = DropZone::Off;
        self.name.image = None;
    }

    pub fn pose_closing(&mut self, elapsed: f64) {
        let end = spring::close_end_scale(self.style);
        for (i, pose) in self.poses.iter_mut().enumerate() {
            *pose = spring::close(self.closing_from[i], self.origins[i], end, elapsed);
        }
        self.plate_pose = spring::close(self.plate_closing_from, Point::default(), end, elapsed);
    }

    /// 這個位置（像素）上的項目；項目是圓的，也跟著動畫移動。
    pub fn item_at(&self, x: f64, y: f64) -> Option<usize> {
        let point = Point::new(x / self.frame.scale, y / self.frame.scale);
        // 後面的項目畫在上面。
        (0..self.len()).rev().find(|&i| point.distance(self.center(i)) <= RADIUS * self.poses[i].scale)
    }

    /// 項目現在的範圍，像素：左、上、邊長。
    pub fn area(&self, index: usize) -> (f64, f64, f64) {
        let (center, reach) = (self.center(index), RADIUS * self.poses[index].scale);
        let scale = self.frame.scale;
        ((center.x - reach) * scale, (center.y - reach) * scale, 2.0 * reach * scale)
    }

    fn center(&self, index: usize) -> Point {
        let (center, pose) = (self.frame.centers[index] + self.shifts[index], self.poses[index]);
        Point::new(center.x + pose.x, center.y + pose.y)
    }

    /// 這個位置（像素）最近的是第幾個項目的位置；在整組的範圍外是 None。不受讓位影響。
    pub fn slot_at(&self, x: f64, y: f64) -> Option<usize> {
        let (left, top, right, bottom) = self.zone_area();
        if x < left as f64 || x >= right as f64 || y < top as f64 || y >= bottom as f64 {
            return None;
        }
        let point = Point::new(x / self.frame.scale, y / self.frame.scale);
        let distance = |i: &usize| point.distance(self.frame.centers[*i]);
        (0..self.len()).min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    /// 拿起一個項目：它變淡，不再顯示名稱、停留提示與放大，直到 put_down。
    pub fn lift(&mut self, index: usize, now: f64) {
        if self.closing {
            return;
        }
        self.hover(None, now);
        self.lifted = Some(index);
        self.update_name();
    }

    /// 其他項目讓出第 to 個位置，拿著的（淡的）排到那裡。
    pub fn make_room(&mut self, to: usize, now: f64) {
        if let Some(from) = self.lifted {
            let centers = &self.frame.centers;
            self.slide(centers.iter().enumerate().map(|(i, &center)| centers[slot_after(i, from, to)] - center).collect(), now);
        }
    }

    /// 不拖了：全部回到原位。
    pub fn put_down(&mut self, now: f64) {
        if self.lifted.take().is_some() {
            self.slide(vec![Point::default(); self.len()], now);
            self.update_name();
        }
    }

    fn slide(&mut self, to: Vec<Point>, now: f64) {
        if self.shifts_to == to {
            return;
        }
        (self.shifts_from, self.shifts_to, self.slide_started) = (self.shifts.clone(), to, now);
        if !self.animate {
            self.shifts = self.shifts_to.clone();
        }
    }

    /// 讓位還有沒有要繼續動；順便更新到現在的位置。
    pub fn sliding(&mut self, now: f64) -> bool {
        if self.shifts == self.shifts_to {
            return false;
        }
        let part = ((now - self.slide_started) / SLIDE_SECONDS).clamp(0.0, 1.0);
        let eased = part * (2.0 - part);
        for ((shift, &from), &to) in self.shifts.iter_mut().zip(&self.shifts_from).zip(&self.shifts_to) {
            let way = to - from;
            *shift = if part >= 1.0 { to } else { Point::new(from.x + way.x * eased, from.y + way.y * eased) };
        }
        true
    }

    /// 滑鼠移到哪個項目上。
    pub fn hover(&mut self, index: Option<usize>, now: f64) {
        if self.closing || self.lifted.is_some() || index == self.hovered {
            return;
        }
        for (i, sprite) in self.sprites.iter_mut().enumerate() {
            let hovered = Some(i) == index;
            if hovered != sprite.hovered {
                sprite.hovered = hovered;
                (sprite.zoom_from, sprite.zoom_started) = (sprite.zoom, now);
                sprite.drawn = None;
                if !self.animate {
                    sprite.zoom = if hovered { HOVER_ZOOM } else { 1.0 };
                    sprite.zoom_from = sprite.zoom;
                }
            }
        }
        (self.hovered, self.hovered_since) = (index, now);
        self.hint.image = None;
        self.update_name();
    }

    /// 開著的 App 下方畫小點，幾個視窗就幾個，最多 MOST_DOTS 個；輔助工具也讀得到。windows 是每個項目的視窗數量，0 是沒有開著。
    /// 展開後才知道結果，所以隨時可以改。
    pub fn set_running(&mut self, windows: &[usize], now: f64) {
        for (sprite, &windows) in self.sprites.iter_mut().zip(windows) {
            if sprite.windows != windows {
                sprite.windows = windows;
                sprite.drawn = None;
            }
        }
        self.update_hint(now);
    }

    /// 停留夠久而且直接點會切換視窗時，在整組正上方提示怎麼開新視窗；放不下就不顯示。回傳有沒有改變。
    pub fn update_hint(&mut self, now: f64) -> bool {
        let shown = self.hint.image.is_some();
        let wanted = self.show_hint
            && self.click_switches
            && now - self.hovered_since >= HINT_DELAY
            && self.hovered.is_some_and(|i| self.sprites[i].windows > 0);
        if wanted == shown {
            return false;
        }
        self.hint.image = None;
        if wanted {
            // 展開群組時不會重讀語言，所以顯示前才讀。
            let texts = Texts::reload();
            let scale = self.frame.scale;
            let palette = self.theme.palette();
            let text = texts.open_new_window_hint();
            let image = tag(&text, texts.0.font(), 11.0, 15.0, 1.0, &palette, f64::INFINITY, scale);
            let right = self.frame.pixels.width as f64 - image.width as f64;
            let name_height = 24.0 * scale;
            let highest = self.frame.highest();
            if right >= 0.0 && (highest - RADIUS - self.frame.name_gap) * scale - name_height >= image.height as f64 {
                let middle = self.frame.middle_x() * scale;
                self.hint.left = (middle - image.width as f64 / 2.0).clamp(0.0, right).round();
                self.hint.image = Some(image);
                self.hint_text = text;
            }
        }
        shown != self.hint.image.is_some()
    }

    /// 顯示中的名稱與提示的範圍，像素：左、上、寬、高。
    pub fn tags(&self) -> [Option<(f64, f64, f64, f64)>; 2] {
        [&self.name, &self.hint].map(|tag| {
            tag.image.as_ref().map(|i| (tag.left, tag.top, i.width as f64, i.height as f64))
        })
    }

    /// 顯示中的提示文字。
    pub fn hint_text(&self) -> Option<&str> {
        self.hint.image.is_some().then_some(&self.hint_text)
    }

    /// 圖示比視窗晚載入好時換上去，其他的都不變。
    pub fn set_icon(&mut self, index: usize, icon: &Icon) {
        let sprite = &mut self.sprites[index];
        sprite.palette = self.theme.palette_for(icon.pale);
        sprite.icon = parts::icon(&icon.image, self.style, self.frame.scale);
        sprite.back = Arc::new(back_for(self.style, &self.theme, icon.pale, self.frame.scale));
        sprite.drawn = None;
        self.update_name();
    }

    /// 還有沒有滑過時的放大要繼續動；順便更新到現在的大小。
    pub fn zooming(&mut self, now: f64) -> bool {
        let mut moving = false;
        for sprite in &mut self.sprites {
            let target = if sprite.hovered { HOVER_ZOOM } else { 1.0 };
            if sprite.zoom == target {
                continue;
            }
            let part = ((now - sprite.zoom_started) / ZOOM_SECONDS).clamp(0.0, 1.0);
            sprite.zoom = if part >= 1.0 { target } else { sprite.zoom_from + (target - sprite.zoom_from) * part };
            sprite.drawn = None;
            moving = true;
        }
        moving
    }

    pub fn drop_zone(&self) -> DropZone {
        self.zone
    }

    /// 回傳有沒有改變；收合中一律是 Off。
    pub fn set_drop_zone(&mut self, zone: DropZone) -> bool {
        let zone = if self.closing { DropZone::Off } else { zone };
        std::mem::replace(&mut self.zone, zone) != zone
    }

    /// 接收拖曳的範圍，整數像素，不超出視窗：左、上、右、下。
    fn zone_area(&self) -> (usize, usize, usize, usize) {
        let area = layout::bounds_of(&self.frame.centers, ZONE_REACH);
        let pixels = self.frame.pixels;
        let limit = |value: f64, max: i32| (value * self.frame.scale).round().clamp(0.0, max as f64) as usize;
        (limit(area.left, pixels.width), limit(area.top, pixels.height), limit(area.right, pixels.width), limit(area.bottom, pixels.height))
    }

    pub fn render(&mut self, canvas: &mut Canvas) {
        canvas.clear();
        let scale = self.frame.scale;
        if self.zone == DropZone::Over {
            let (left, top, right, bottom) = self.zone_area();
            parts::drop_zone(canvas, (left as f64, top as f64, right as f64, bottom as f64), self.theme.accent, scale);
        }
        if let Some(plate) = &self.plate {
            let (k, icon) = (self.plate_pose.scale, self.frame.icon);
            let (x, y) = (icon.x * (1.0 - k) * scale, icon.y * (1.0 - k) * scale);
            canvas.draw(plate, x, y, k, self.plate_pose.opacity);
        }
        for i in 0..self.sprites.len() {
            let (center, pose) = (self.center(i), self.poses[i]);
            let ring = self.keyboard && self.focused == Some(i);
            let image = self.sprites[i].drawing(ring, self.show_dots, self.theme.accent, scale);
            let half = image.width as f64 * pose.scale / 2.0;
            let opacity = if self.lifted == Some(i) { pose.opacity * LIFTED_OPACITY } else { pose.opacity };
            canvas.draw(image, center.x * scale - half, center.y * scale - half, pose.scale, opacity);
        }
        for tag in [&self.name, &self.hint] {
            if let Some(image) = &tag.image {
                canvas.copy(image, tag.left as i32, tag.top as i32, 256);
            }
        }
        if self.zone != DropZone::Off {
            // 最後才補還是透明的像素，看得到的部分才會和平常完全相同。
            let (left, top, right, bottom) = self.zone_area();
            for row in canvas.pixels.chunks_exact_mut(canvas.width).take(bottom).skip(top) {
                row[left..right].iter_mut().filter(|pixel| **pixel == 0).for_each(|pixel| *pixel = HIT_AREA);
            }
        }
    }

    /// 名稱要顯示在哪個項目上：滑鼠下的，沒有就是用鍵盤選到的。
    fn owner(&self) -> Option<usize> {
        self.hovered.or(self.focused.filter(|_| self.keyboard)).filter(|_| !self.closing && self.lifted.is_none())
    }

    fn update_name(&mut self) {
        self.name.image = self.owner().filter(|_| self.show_names).map(|i| {
            let sprite = &self.sprites[i];
            tag(&sprite.name, None, 12.0, 18.0, 2.0, &sprite.palette, self.frame.width(), self.frame.scale)
        });
        self.place_name();
    }

    fn place_name(&mut self) {
        let (Some(owner), Some(image)) = (self.owner(), &self.name.image) else { return };
        let (center, pose, scale) = (self.frame.centers[owner], self.poses[owner], self.frame.scale);
        let (width, height) = (image.width as f64 / scale, image.height as f64 / scale);
        let left = (center.x - width / 2.0).clamp(0.0, (self.frame.width() - width).max(0.0));
        // 格狀時放在整組的上方，才不會蓋住上一列；項目上下移動時不跟著動。
        let (from, moved) = if self.frame.plate.is_some() { (self.frame.highest(), 0.0) } else { (center.y, pose.y) };
        let top = (from - RADIUS - self.frame.name_gap - height).max(0.0);
        self.name.left = snap(left + pose.x, scale) * scale;
        self.name.top = snap(top + moved, scale) * scale;
    }
}

impl Sprite {
    fn drawing(&mut self, ring: bool, show_dots: bool, accent: Color, scale: f64) -> &Bitmap {
        if self.drawn.as_ref().is_none_or(|(with_ring, _)| *with_ring != ring) {
            let side = parts::even_pixels(DISC_SIDE, scale);
            let mut image = Bitmap::new(side, side);
            let (middle, mut canvas) = (side as f64 / 2.0, image.canvas());
            canvas.disc(middle, middle, RADIUS * scale - 0.5, HIT_AREA);
            if let Some(back) = if self.hovered { &self.back.hover } else { &self.back.normal } {
                canvas.copy(back, 0, 0, 256);
            }
            let corner = middle - self.icon.width as f64 * self.zoom / 2.0;
            canvas.draw(&self.icon, corner, corner, self.zoom, 1.0);
            // 多個小點以一個小點的位置為中心左右排開。
            let dots = if show_dots { self.windows.min(MOST_DOTS) } else { 0 };
            for dot in 0..dots {
                let aside = ((dot as f64 - (dots - 1) as f64 / 2.0) * DOT_SPACING * scale).round();
                canvas.disc(middle + aside, middle + (self.back.dot * scale).round(), DOT_RADIUS * scale, accent);
            }
            if ring {
                canvas.ring(middle, middle, self.back.ring * scale, RING_WIDTH * scale, accent);
            }
            self.drawn = Some((ring, image));
        }
        &self.drawn.as_ref().expect("just drawn").1
    }
}

fn back_for(style: Style, theme: &Theme, pale: bool, scale: f64) -> Back {
    // 小點放在滑過時放大的圖示與鍵盤外框之間，兩邊都不碰到；有底板的也不超出底板。
    const ON_PLATE: f64 = 21.0;
    const BELOW_BARE_ICON: f64 = 26.0;
    let palette = theme.palette_for(pale);
    match style {
        Style::Circle => Back {
            normal: Some(parts::disc(palette.plate, palette.edge, 1.0, scale)),
            hover: Some(parts::disc(palette.hover, theme.accent, 2.0, scale)),
            ring: RADIUS + 3.0,
            dot: ON_PLATE,
        },
        Style::Fan => Back {
            // 底板本身就是深色時，白色圖示不用再墊一層。
            normal: (pale && theme.light).then(|| parts::flat_disc(palette.plate, scale)),
            hover: Some(parts::flat_disc(palette.hover, scale)),
            ring: PLATE_WIDTH / 2.0 - 3.0,
            dot: ON_PLATE,
        },
        Style::Bare => Back { normal: None, hover: None, ring: RADIUS + 3.0, dot: BELOW_BARE_ICON },
    }
}

/// 拖曳時游標旁的說明，比螢幕寬時才截斷。
pub fn label(text: &str, family: Option<&str>, theme: &Theme, screen: &Screen) -> Bitmap {
    let width = (screen.bounds.right - screen.bounds.left) / screen.scale;
    tag(text, family, 12.0, 18.0, 3.0, &theme.palette(), width, screen.scale)
}

/// 拖曳的檔案圖示最大的邊長；游標在圖示裡的哪裡由來源決定。
const DRAG_IMAGE: f64 = 96.0;

/// 說明的左上角，螢幕上的像素：在游標下方，不超出螢幕，下面放不下就改放上面。
/// 離游標比檔案的圖示還遠，不管圖示怎麼放都不會被蓋住。
pub fn label_at(cursor: Point, width: usize, height: usize, screen: &Screen) -> (i32, i32) {
    label_away(cursor, width, height, DRAG_IMAGE * screen.scale, screen)
}

/// 同 label_at；image 是從游標到圖示邊緣最遠多少像素。
fn label_away(cursor: Point, width: usize, height: usize, image: f64, screen: &Screen) -> (i32, i32) {
    let (bounds, scale) = (screen.bounds, screen.scale);
    let (width, height) = (width as f64, height as f64);
    let away = image + 4.0 * scale;
    let below = cursor.y + away;
    let top = if below + height <= bounds.bottom { below } else { cursor.y - away - height };
    let left = (cursor.x + 16.0 * scale).min(bounds.right - width).max(bounds.left);
    (left.round() as i32, top.min(bounds.bottom - height).max(bounds.top).round() as i32)
}

/// 拖圖示時跟著游標的圖示，和展開的群組裡一樣大。
pub fn carried_icon(icon: &Icon, style: Style, screen: &Screen) -> Bitmap {
    parts::icon(&icon.image, style, screen.scale)
}

/// 跟著游標的整張圖放在哪裡：螢幕上的左上角與大小，以及圖示與說明在圖裡的左上角。都是像素。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carried {
    pub at: (i32, i32),
    pub size: (usize, usize),
    pub icon: (i32, i32),
    pub label: (i32, i32),
}

impl Carried {
    /// 圖示的中心在游標上，說明在圖示下方，不超出螢幕也不碰到圖示。
    pub fn place(cursor: Point, icon: &Bitmap, label: &Bitmap, screen: &Screen) -> Self {
        let half = (icon.width as i32 / 2, icon.height as i32 / 2);
        let icon_at = (cursor.x.round() as i32 - half.0, cursor.y.round() as i32 - half.1);
        let label_at = label_away(cursor, label.width, label.height, icon.height as f64 / 2.0, screen);
        let at = (icon_at.0.min(label_at.0), icon_at.1.min(label_at.1));
        let right = (icon_at.0 + icon.width as i32).max(label_at.0 + label.width as i32);
        let bottom = (icon_at.1 + icon.height as i32).max(label_at.1 + label.height as i32);
        Self {
            at,
            size: ((right - at.0) as usize, (bottom - at.1) as usize),
            icon: (icon_at.0 - at.0, icon_at.1 - at.1),
            label: (label_at.0 - at.0, label_at.1 - at.1),
        }
    }

    pub fn draw(&self, icon: &Bitmap, label: &Bitmap) -> Bitmap {
        let mut image = Bitmap::new(self.size.0, self.size.1);
        let mut canvas = image.canvas();
        canvas.copy(icon, self.icon.0, self.icon.1, 256);
        canvas.copy(label, self.label.0, self.label.1, 256);
        image
    }
}

/// 有邊框的一行文字。尺寸是 96 DPI 的單位。
#[allow(clippy::too_many_arguments)]
fn tag(text: &str, family: Option<&str>, size: f64, line: f64, padding: f64, palette: &Palette, max: f64, scale: f64) -> Bitmap {
    let font = Font::new(family, size * scale);
    let inset = (10.0 * scale).round() as usize;
    let room = ((max * scale) as usize).saturating_sub(2 * inset);
    let text = font.draw(text, room, palette.text);
    let mut image = Bitmap::new(text.width + 2 * inset, ((line + 2.0 * padding + 2.0) * scale).round() as usize);
    let (width, height, edge) = (image.width as f64, image.height as f64, scale.round().max(1.0));
    let top = (image.height as i32 - text.height as i32) / 2;
    let mut canvas = image.canvas();
    canvas.rounded((0.0, 0.0, width, height), 5.0 * scale, palette.edge);
    canvas.rounded((edge, edge, width - edge, height - edge), 5.0 * scale - edge, palette.plate);
    canvas.copy(&text, inset as i32, top, 256);
    image
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::frame::Anchor;
    use crate::raster::over;
    use taskbarpop_core::language::{Language, LanguageChoice};
    use taskbarpop_core::layout::Rect;
    use taskbarpop_core::settings::{Feel, LayoutKind};
    use taskbarpop_core::settings::Theme as Choice;

    const ACCENT: u32 = 0xFF0067C0;
    const DARK: u32 = 0xFF2C2C2C;
    const LIGHT: u32 = 0xFFFBFBFB;
    const RED: u32 = 0xFFFF0000;
    const WHITE: u32 = 0xFFFFFFFF;

    pub(crate) fn frame(count: usize, icon_x: f64, taskbar: f64, scale: f64) -> Frame {
        frame_of(LayoutKind::Arc, count, icon_x * scale, taskbar, scale)
    }

    /// icon_x 是實體像素。
    pub(crate) fn frame_of(kind: LayoutKind, count: usize, icon_x: f64, taskbar: f64, scale: f64) -> Frame {
        let (width, height) = (2560.0 * scale, 1440.0 * scale);
        let bounds = Rect { left: 0.0, top: 0.0, right: width, bottom: height };
        let work = Rect { bottom: height - taskbar * scale, ..bounds };
        let screen = Screen { bounds, work, scale, refresh_ms: 8.33 };
        Frame::compute(kind, count, &Anchor::from_cursor(Point::new(icon_x, height - 40.0), screen))
    }

    pub(crate) fn icon(color: u32) -> Arc<Icon> {
        Arc::new(Icon { image: Bitmap { width: 96, height: 96, pixels: vec![color; 96 * 96] }, pale: color == WHITE })
    }

    /// 三個項目：紅、白、紅。
    fn create(style: Style, light: bool) -> View {
        create_with(Settings { style, ..Default::default() }, light)
    }

    fn create_with(settings: Settings, light: bool) -> View {
        let items = ["甲", "乙", "丙"].map(|n| Item::app(n, n));
        let theme = Theme::new(if light { Choice::Light } else { Choice::Dark }, ACCENT, || unreachable!());
        View::new(&items, &[icon(RED), icon(WHITE), icon(RED)], &settings, theme, &frame(3, 1000.0, 48.0, 1.0), false)
    }

    fn draw(view: &mut View) -> Bitmap {
        let mut image = Bitmap::new(view.frame.pixels.width as usize, view.frame.pixels.height as usize);
        view.render(&mut image.canvas());
        image
    }

    fn at(view: &View, image: &Bitmap, index: usize, dx: i32, dy: i32) -> u32 {
        let center = view.frame.centers[index];
        image.at((center.x as i32 + dx) as usize, (center.y as i32 + dy) as usize)
    }

    fn close(a: u32, b: u32) -> bool {
        a.to_le_bytes().iter().zip(b.to_le_bytes()).all(|(&a, b)| a.abs_diff(b) <= 1)
    }

    macro_rules! assert_color {
        ($a:expr, $b:expr) => {
            let (a, b) = ($a, $b);
            assert!(close(a, b), "{a:08x} != {b:08x}");
        };
    }

    #[test]
    fn styles_differ_in_plate_and_icon_size() {
        let mut view = create(Style::Circle, false);
        let image = draw(&mut view);
        assert_color!(at(&view, &image, 0, 14, 0), RED);
        assert_color!(at(&view, &image, 0, 0, 22), DARK);
        let (a, b) = (view.frame.centers[0], view.frame.centers[1]);
        let between = image.at(((a.x + b.x) / 2.0) as usize, ((a.y + b.y) / 2.0) as usize) >> 24;
        assert!((1..=200).contains(&between), "only the shadow is there: {between}");

        let mut view = create(Style::Fan, false);
        let image = draw(&mut view);
        assert_color!(at(&view, &image, 0, 0, 22), DARK);
        let arc = view.frame.arcs[0];
        let on = arc.at(arc.start / 2.0);
        assert_color!(image.at(on.x as usize, on.y as usize), DARK);

        let mut view = create(Style::Bare, false);
        let image = draw(&mut view);
        assert_color!(at(&view, &image, 0, 19, 0), RED);
        assert!(at(&view, &image, 0, -27, 0) >> 24 <= 100);
    }

    #[test]
    fn in_light_mode_only_the_white_icon_gets_a_dark_disc() {
        for style in [Style::Circle, Style::Fan] {
            let mut view = create(style, true);
            let image = draw(&mut view);
            assert_color!(at(&view, &image, 0, 0, 22), LIGHT);
            assert_color!(at(&view, &image, 1, 0, 22), DARK);
            assert_color!(at(&view, &image, 1, 0, 0), WHITE);
            assert_color!(at(&view, &image, 2, 0, 22), LIGHT);
        }
    }

    #[test]
    fn running_apps_get_an_accent_dot_and_nothing_else_changes() {
        for &style in Style::ALL {
            for light in [false, true] {
                let mut view = create(style, light);
                let offset = if style == Style::Bare { 26 } else { 21 };
                let before = draw(&mut view);
                for i in 0..3 {
                    let mut running = [0; 3];
                    running[i] = 1;
                    view.set_running(&running, 0.0);
                    let after = draw(&mut view);
                    assert_color!(at(&view, &after, i, 0, offset), ACCENT);
                    let center = view.frame.centers[i];
                    let changed: Vec<(i32, i32)> = (0..before.pixels.len())
                        .filter(|&p| before.pixels[p] != after.pixels[p])
                        .map(|p| ((p % before.width) as i32 - center.x as i32, (p / before.width) as i32 - center.y as i32))
                        .collect();
                    let dot: Vec<(i32, i32)> = (offset - 2..offset + 2).flat_map(|y| (-2..2).map(move |x| (x, y))).collect();
                    assert_eq!(changed, dot);
                    if style == Style::Fan {
                        let plate = if light && i != 1 { LIGHT } else { DARK };
                        changed.iter().for_each(|&(x, y)| { assert_color!(at(&view, &before, i, x, y), plate); });
                    }
                    view.set_running(&[0; 3], 0.0);
                    assert!(draw(&mut view) == before);
                }
            }
        }
    }

    #[test]
    fn apps_with_more_windows_get_up_to_three_dots_side_by_side() {
        for &style in Style::ALL {
            for light in [false, true] {
                let mut view = create(style, light);
                let offset = if style == Style::Bare { 26 } else { 21 };
                let before = draw(&mut view);
                // 視窗數量與每個小點的中心離原本的位置多遠。
                for (windows, centers) in [(0, vec![]), (1, vec![0]), (2, vec![-3, 3]), (3, vec![-6, 0, 6]), (5, vec![-6, 0, 6])] {
                    for i in 0..3 {
                        let mut running = [0; 3];
                        running[i] = windows;
                        view.set_running(&running, 0.0);
                        assert_eq!(view.windows(i), windows);
                        let after = draw(&mut view);
                        let center = view.frame.centers[i];
                        let changed: Vec<(i32, i32)> = (0..before.pixels.len())
                            .filter(|&p| before.pixels[p] != after.pixels[p])
                            .map(|p| ((p % before.width) as i32 - center.x as i32, (p / before.width) as i32 - center.y as i32))
                            .collect();
                        let dots: Vec<(i32, i32)> = (offset - 2..offset + 2)
                            .flat_map(|y| centers.iter().flat_map(move |&middle| (middle - 2..middle + 2).map(move |x| (x, y))))
                            .collect();
                        assert_eq!(changed, dots, "{style:?} {light} {windows} {i}");
                        for &middle in &centers {
                            assert_color!(at(&view, &after, i, middle, offset), ACCENT);
                        }
                    }
                }
                view.set_running(&[0; 3], 0.0);
                assert!(draw(&mut view) == before);
            }
        }
    }

    #[test]
    fn fan_keeps_the_ring_and_the_disc_inside_the_plate() {
        let mut view = create(Style::Fan, true);
        let plain = draw(&mut view);
        assert_color!(at(&view, &plain, 1, 0, 22), DARK);
        assert_color!(at(&view, &plain, 1, 0, 26), LIGHT);

        let mut view = create(Style::Fan, false);
        let before = draw(&mut view);
        view.move_focus(Move::Item(1));
        view.move_focus(Move::Item(1));
        view.name.image = None;
        let after = draw(&mut view);
        assert_ne!(at(&view, &before, 1, 0, 25), at(&view, &after, 1, 0, 25));
        for dy in 28..=40 {
            assert_eq!(at(&view, &before, 1, 0, dy), at(&view, &after, 1, 0, dy));
            assert_eq!(at(&view, &before, 1, 0, -dy), at(&view, &after, 1, 0, -dy));
        }
    }

    #[test]
    fn plate_reaches_12_beyond_the_icons_and_rings_leave_no_gap() {
        let palette = crate::theme::DARK;
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for count in [1, 5, 6, 7, 8, 9, 10, 11, 12] {
                let frame = frame(count, 1280.0, 48.0, scale);
                let image = parts::plate(&frame, &palette);
                let on = |arc: &taskbarpop_core::layout::Arc, radius: f64, angle: f64| {
                    let p = taskbarpop_core::layout::Arc { radius, ..*arc }.at(angle);
                    image.at((p.x * scale) as usize, (p.y * scale) as usize)
                };
                let (inner, outer) = (&frame.arcs[0], &frame.arcs[frame.arcs.len() - 1]);
                assert_color!(on(outer, outer.radius + 26.0, 0.0), DARK);
                assert_ne!(on(outer, outer.radius + 31.0, 0.0) >> 24, 255);
                assert_color!(on(inner, inner.radius - 26.0, 0.0), DARK);
                assert_ne!(on(inner, inner.radius - 31.0, 0.0) >> 24, 255);
                if count > 6 {
                    let end = inner.end.min(outer.end) - 0.03;
                    for step in 0..=(outer.radius - inner.radius) as i32 - 48 {
                        for turn in 0..=(2.0 * end / 0.01) as i32 {
                            assert_color!(on(inner, inner.radius + 24.0 + step as f64, turn as f64 * 0.01 - end), DARK);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn grid_plate_is_one_rounded_rectangle_around_every_item() {
        let palette = crate::theme::DARK;
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for count in 1..=12 {
                let frame = frame_of(LayoutKind::Grid, count, 1280.0 * scale, 48.0, scale);
                let image = parts::plate(&frame, &palette);
                let on = |x: f64, y: f64| image.at((x * scale) as usize, (y * scale) as usize);
                let edges = layout::bounds_of(&frame.centers, 0.0);
                // 每一側最外面的項目，以及往外的方向。
                for c in &frame.centers {
                    for (outermost, dx, dy) in [
                        (c.x == edges.left, -1.0, 0.0),
                        (c.x == edges.right, 1.0, 0.0),
                        (c.y == edges.top, 0.0, -1.0),
                        (c.y == edges.bottom, 0.0, 1.0),
                    ] {
                        if outermost {
                            assert_color!(on(c.x + 30.0 * dx, c.y + 30.0 * dy), DARK);
                            assert_ne!(on(c.x + 40.0 * dx, c.y + 40.0 * dy) >> 24, 255);
                            if scale.fract() == 0.0 {
                                assert_color!(on(c.x + 32.5 * dx, c.y + 32.5 * dy), palette.edge);
                            }
                        }
                    }
                }
                // 底板外框的角往內 3 在圓角外面，只有陰影。
                for x in [edges.left - 30.0, edges.right + 30.0] {
                    for y in [edges.top - 30.0, edges.bottom + 30.0] {
                        assert!(on(x, y) >> 24 <= 100, "{count} {scale}: {:08x}", on(x, y));
                    }
                }
                // 相鄰的兩列與兩欄正中間；最後一列置中時，上下兩個差半格。
                for (i, a) in frame.centers.iter().enumerate() {
                    for b in frame.centers[i + 1..].iter().filter(|b| a.distance(**b) < 80.0) {
                        assert_color!(on((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), DARK);
                    }
                }
            }
        }
    }

    #[test]
    fn opening_starts_and_closing_ends_at_the_icon() {
        for &style in Style::ALL {
            let mut view = create(style, false);
            view.pose_opening(0.0);
            assert!((0..3).all(|i| view.center(i).distance(view.frame.icon) < 0.001));
            view.pose_opening(0.12);
            let halfway: Vec<Point> = (0..3).map(|i| view.center(i)).collect();
            view.begin_closing(9.0);
            view.pose_closing(0.0);
            assert!((0..3).all(|i| view.center(i).distance(halfway[i]) < 0.001));
            view.pose_closing(spring::CLOSE_SECONDS);
            assert!((0..3).all(|i| view.center(i).distance(view.frame.icon) < 0.001));
            assert!(draw(&mut view).pixels.iter().all(|&p| p == 0));
        }
    }

    #[test]
    fn only_the_round_area_of_an_app_counts() {
        let view = create(Style::Circle, false);
        let c = view.frame.centers[1];
        assert_eq!(view.item_at(c.x + 28.0, c.y), Some(1));
        assert_eq!(view.item_at(c.x + 22.0, c.y - 22.0), None);
    }

    #[test]
    fn every_item_can_be_hit_even_where_it_looks_empty() {
        let mut view = create(Style::Bare, false);
        view.sprites.iter_mut().for_each(|s| s.icon = Bitmap::new(2, 2));
        let image = draw(&mut view);
        assert_eq!(at(&view, &image, 0, 0, 25) >> 24, 1);
        assert_eq!(over(0, HIT_AREA), HIT_AREA);
    }

    #[test]
    fn drop_zone_fills_only_the_gaps_and_goes_away_again() {
        for (kind, count) in [(LayoutKind::Arc, 5), (LayoutKind::Arc, 9), (LayoutKind::Grid, 5), (LayoutKind::Grid, 11)] {
            for &style in Style::ALL {
                for scale in [1.0, 1.5] {
                    let when = format!("{kind:?} {count} {style:?} {scale}");
                    let frame = frame_of(kind, count, 1280.0 * scale, 48.0, scale);
                    let items: Vec<Item> = (0..count).map(|_| Item::app("App", "x")).collect();
                    let settings = Settings { style, ..Default::default() };
                    let theme = Theme { light: false, accent: ACCENT };
                    let mut view = View::new(&items, &vec![icon(RED); count], &settings, theme, &frame, false);
                    let plain = draw(&mut view);

                    // 所有項目中心外擴 44，裁到視窗內。
                    let edges = layout::bounds_of(&frame.centers, 44.0);
                    let inside = |p: usize| {
                        let (x, y) = ((p % plain.width) as f64 + 0.5, (p / plain.width) as f64 + 0.5);
                        x > edges.left * scale && x < edges.right * scale && y > edges.top * scale && y < edges.bottom * scale
                    };
                    let ready: Vec<u32> = (0..plain.pixels.len())
                        .map(|p| if plain.pixels[p] == 0 && inside(p) { 0x01000000 } else { plain.pixels[p] })
                        .collect();
                    let filled = ready.iter().zip(&plain.pixels).filter(|(a, b)| a != b).count();
                    assert!(filled > 100 && plain.pixels.iter().enumerate().any(|(p, &pixel)| pixel == 0 && !inside(p)), "{when}");

                    assert!(view.set_drop_zone(DropZone::Ready) && !view.set_drop_zone(DropZone::Ready));
                    assert!(draw(&mut view).pixels == ready, "{when}");

                    assert!(view.set_drop_zone(DropZone::Over));
                    let over = draw(&mut view);
                    for (p, &pixel) in over.pixels.iter().enumerate() {
                        assert!(if inside(p) { pixel >> 24 >= 1 } else { pixel == plain.pixels[p] }, "{when} {p}");
                    }
                    // 左右兩邊的線：一段一段的，線上是強調色，中間的空隙是淡底。
                    let (left, right) = ((edges.left * scale).round() as usize, (edges.right * scale).round() as usize);
                    let middle = ((edges.top + edges.bottom) / 2.0 * scale) as usize;
                    for x in [left, right - 1] {
                        let line: Vec<bool> = (middle - 30..middle + 30).map(|y| close(over.at(x, y), ACCENT)).collect();
                        assert!(line.windows(2).filter(|pair| pair[0] != pair[1]).count() >= 4, "{when} {x}: {line:?}");
                    }

                    // 離開後回到 1，結束後回到 0。
                    view.set_drop_zone(DropZone::Ready);
                    assert!(draw(&mut view).pixels == ready, "{when}");
                    view.set_drop_zone(DropZone::Off);
                    assert!(draw(&mut view) == plain, "{when}");
                    view.set_drop_zone(DropZone::Over);
                    view.begin_closing(9.0);
                    assert!(!view.set_drop_zone(DropZone::Ready));
                    assert!(draw(&mut view) == plain, "{when}");
                }
            }
        }
    }

    #[test]
    fn hovering_zooms_the_icon_and_shows_the_name() {
        let mut view = create(Style::Circle, false);
        view.animate = true;
        view.hover(Some(0), 10.0);
        assert!(view.tags()[0].is_some());
        assert!(view.zooming(10.06));
        assert!((view.sprites[0].zoom - 1.06).abs() < 1e-9);
        assert!(view.zooming(10.2));
        assert_eq!(view.sprites[0].zoom, HOVER_ZOOM);
        assert!(!view.zooming(10.3));
        view.hover(None, 11.0);
        assert!(view.tags()[0].is_none());
        assert!(view.zooming(11.2) && !view.zooming(11.3));
        assert_eq!(view.sprites[0].zoom, 1.0);
    }

    #[test]
    fn zoomed_icon_shrinks_smoothly_while_closing() {
        for animate in [true, false] {
            let mut view = create(Style::Circle, false);
            view.animate = animate;
            view.hover(Some(0), 10.0);
            view.zooming(10.2);
            assert_eq!(view.sprites[0].zoom, HOVER_ZOOM);
            view.begin_closing(11.0);
            assert!(view.tags()[0].is_none());
            view.zooming(11.001);
            let zoom = view.sprites[0].zoom;
            if animate {
                assert!(zoom > 1.11 && zoom < HOVER_ZOOM, "{zoom}");
                assert!(view.zooming(11.0 + ZOOM_SECONDS + 0.001));
            }
            assert_eq!(view.sprites[0].zoom, 1.0, "{animate}");
            assert!(!view.zooming(11.3));
        }
    }

    const LONG_NAME: &str = "名稱很長的 App Visual Studio Code Insiders";

    fn row(count: usize, frame: &Frame) -> View {
        let items: Vec<Item> = (0..count).map(|i| Item::app(if i == 0 { LONG_NAME } else { "App" }, "x")).collect();
        let icons = vec![icon(RED); count];
        let mut view = View::new(&items, &icons, &Settings::default(), Theme { light: false, accent: ACCENT }, frame, false);
        view.set_running(&vec![1; count], 0.0);
        view
    }

    /// 提示在視窗裡、沒有截斷，也不碰到任何項目與名稱。
    fn assert_clear(view: &View) {
        let [Some(name), Some(hint)] = view.tags() else { panic!("both tags are shown") };
        let scale = view.frame.scale;
        assert_eq!((hint.1, hint.3), (0.0, (19.0 * scale).round()));
        assert!(hint.0 >= 0.0 && hint.0 + hint.2 <= view.frame.pixels.width as f64);
        assert!(name.1 >= hint.3 + 1.0, "name {} hint {}", name.1, hint.3);
        assert!(view.frame.centers.iter().all(|c| (c.y - 31.0) * scale > hint.3));
    }

    #[test]
    fn hint_fits_above_the_group_in_every_language() {
        // 換語言會影響整個程序，所以和語言有關的檢查都放在這一個測試。
        for language in Language::ALL {
            let texts = Texts(language);
            for count in [1, 3, 5, 6, 8, 12] {
                for (kind, taskbar) in [(LayoutKind::Arc, 32.0), (LayoutKind::Arc, 48.0), (LayoutKind::Grid, 32.0), (LayoutKind::Grid, 48.0)] {
                    for scale in [1.0, 1.5] {
                        let frame = frame_of(kind, count, 1280.0 * scale, taskbar, scale);
                        let room = frame.pixels.width as f64;
                        let palette = crate::theme::DARK;
                        let image = tag(&texts.open_new_window_hint(), language.font(), 11.0, 15.0, 1.0, &palette, f64::INFINITY, scale);
                        assert!(image.width as f64 <= room, "{language:?} {count} {scale}: {} > {room}", image.width);
                    }
                }
            }
        }
        for count in [1, 3, 5, 6, 8, 12] {
            for (taskbar, scale) in [(32.0, 1.0), (48.0, 1.0), (32.0, 1.5), (48.0, 1.5)] {
                let mut view = row(count, &frame(count, 1280.0, taskbar, scale));
                for index in 0..count {
                    view.hover(Some(index), 1.0);
                    assert!(!view.update_hint(1.4));
                    assert!(view.update_hint(1.5));
                    assert_clear(&view);
                    view.hover(None, 2.0);
                    assert_eq!(view.tags(), [None, None]);
                }
            }
        }
    }

    #[test]
    fn drag_labels_stay_on_the_screen_in_every_language() {
        let theme = Theme { light: false, accent: ACCENT };
        for (width, height, scale) in [(1920.0, 1080.0, 1.0), (1920.0, 1080.0, 1.5), (1366.0, 768.0, 1.5)] {
            // 第二個螢幕，原點不在 0。
            let bounds = Rect { left: -width, top: 100.0, right: 0.0, bottom: 100.0 + height };
            let screen = Screen { bounds, work: bounds, scale, refresh_ms: 8.33 };
            for language in Language::ALL {
                let texts = Texts(language);
                // 群組名稱最長 40 個字；全形字最寬，一般的名稱不能截斷。
                let texts_shown = [
                    (texts.drop_into_group(&"開".repeat(40)), scale == 1.0),
                    (texts.drop_into_group("工作與開發"), true),
                    (texts.only_files(), true),
                    (texts.group_is_full(12), true),
                    (texts.already_in_group(), true),
                    (texts.open_with("Visual Studio Code"), true),
                    (texts.open_with(&"長".repeat(200)), false),
                    (texts.move_here(), true),
                    (texts.put_back(), true),
                ];
                for (text, whole) in texts_shown {
                    let image = label(&text, language.font(), &theme, &screen);
                    assert!(image.width as f64 <= width, "{language:?} {scale}：{text}");
                    if whole {
                        let full = Font::new(language.font(), 12.0 * scale).measure(&text).0;
                        let room = image.width as f64 - 2.0 * (10.0 * scale).round();
                        assert!(room >= full as f64, "{language:?} {scale}：{text}");
                    }
                    for x in [bounds.left, bounds.left + width / 2.0, bounds.right - 1.0] {
                        for y in [bounds.top, bounds.top + height / 2.0, bounds.bottom - 1.0] {
                            let (left, top) = label_at(Point::new(x, y), image.width, image.height, &screen);
                            let (right, bottom) = (left as f64 + image.width as f64, top as f64 + image.height as f64);
                            assert!(left as f64 >= bounds.left && right <= bounds.right, "{language:?} {x}：{text}");
                            assert!(top as f64 >= bounds.top && bottom <= bounds.bottom, "{language:?} {y}：{text}");
                            // 不擋住放開的位置，也不被檔案的圖示蓋住。
                            let image = 96.0 * scale;
                            assert!(top as f64 >= y + image || bottom <= y - image, "{language:?} {x} {y}：{text}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn carried_icon_stays_under_the_pointer_and_its_label_beside_it() {
        let theme = Theme { light: false, accent: ACCENT };
        for (width, height, scale) in [(1920.0, 1080.0, 1.0), (1366.0, 768.0, 1.5)] {
            let bounds = Rect { left: -width, top: 100.0, right: 0.0, bottom: 100.0 + height };
            let screen = Screen { bounds, work: bounds, scale, refresh_ms: 8.33 };
            for language in Language::ALL {
                for text in [Texts(language).move_here(), Texts(language).put_back()] {
                    let words = label(&text, language.font(), &theme, &screen);
                    for &style in Style::ALL {
                        let picture = carried_icon(&icon(RED), style, &screen);
                        for x in [bounds.left, bounds.left + width / 2.0, bounds.right - 1.0] {
                            for y in [bounds.top, bounds.top + height / 2.0, bounds.bottom - 1.0] {
                                let when = format!("{language:?} {style:?} {scale} {x} {y}");
                                let place = Carried::place(Point::new(x, y), &picture, &words, &screen);
                                let (icon_x, icon_y) = (place.at.0 + place.icon.0, place.at.1 + place.icon.1);
                                assert_eq!((icon_x + picture.width as i32 / 2, icon_y + picture.height as i32 / 2), (x as i32, y as i32), "{when}");
                                let (left, top) = (place.at.0 + place.label.0, place.at.1 + place.label.1);
                                let (right, bottom) = (left + words.width as i32, top + words.height as i32);
                                assert!(left as f64 >= bounds.left && right as f64 <= bounds.right, "{when}");
                                assert!(top as f64 >= bounds.top && bottom as f64 <= bounds.bottom, "{when}");
                                assert!(top >= icon_y + picture.height as i32 || bottom <= icon_y, "{when}");
                                let image = place.draw(&picture, &words);
                                assert_eq!((image.width, image.height), place.size, "{when}");
                                let middle = image.at((x as i32 - place.at.0) as usize, (y as i32 - place.at.1) as usize);
                                assert_eq!(middle, RED, "{when}");
                                let edge = image.at(place.label.0 as usize + words.width / 2, place.label.1 as usize);
                                assert_eq!(edge, words.at(words.width / 2, 0), "{when}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn slots_are_the_nearest_item_inside_the_group_and_nothing_outside() {
        for (kind, count) in [(LayoutKind::Arc, 5), (LayoutKind::Arc, 9), (LayoutKind::Grid, 5), (LayoutKind::Grid, 11)] {
            for scale in [1.0, 1.5] {
                let mut view = row(count, &frame_of(kind, count, 1280.0 * scale, 48.0, scale));
                let centers = view.frame.centers.clone();
                let at = |view: &View, x: f64, y: f64| view.slot_at(x * scale, y * scale);
                for moved in [false, true] {
                    // 讓位之後位置還是照原本的算。
                    if moved {
                        view.lift(0, 0.0);
                        view.make_room(count - 1, 0.0);
                    }
                    for (i, c) in centers.iter().enumerate() {
                        for (dx, dy) in [(0.0, 0.0), (30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
                            assert_eq!(at(&view, c.x + dx, c.y + dy), Some(i), "{kind:?} {count} {scale} {i} {dx} {dy}");
                        }
                    }
                    let edges = layout::bounds_of(&centers, 44.0);
                    let middle = ((edges.left + edges.right) / 2.0, (edges.top + edges.bottom) / 2.0);
                    assert!(at(&view, middle.0, middle.1).is_some());
                    for (x, y) in [(edges.left - 2.0, middle.1), (edges.right + 2.0, middle.1), (middle.0, edges.top - 2.0), (-500.0, -500.0), (middle.0, 5000.0)] {
                        assert_eq!(at(&view, x, y), None, "{kind:?} {count} {scale} {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn slots_after_a_move_are_the_new_order() {
        for (from, to, expected) in [(0, 2, [2, 0, 1, 3, 4]), (4, 1, [0, 2, 3, 4, 1]), (3, 3, [0, 1, 2, 3, 4]), (0, 4, [4, 0, 1, 2, 3])] {
            assert_eq!([0, 1, 2, 3, 4].map(|index| slot_after(index, from, to)), expected, "{from} {to}");
        }
    }

    /// 每個項目現在在哪一個位置；在半路上的是 None。
    fn places(view: &View) -> Vec<Option<usize>> {
        let at = |i| view.frame.centers.iter().position(|c| c.distance(view.center(i)) < 1e-6);
        (0..view.len()).map(at).collect()
    }

    #[test]
    fn others_make_room_for_the_lifted_item_and_everything_comes_back() {
        for kind in [LayoutKind::Arc, LayoutKind::Grid] {
            for animate in [true, false] {
                let when = format!("{kind:?} {animate}");
                let mut view = row(5, &frame_of(kind, 5, 1280.0, 48.0, 1.0));
                view.animate = animate;
                let before = draw(&mut view);
                view.hover(Some(0), 1.0);
                view.update_hint(2.0);
                assert_eq!(view.tags().map(|tag| tag.is_some()), [true, true]);

                // 拿起來：沒有名稱、提示與放大，之後滑過別的也沒有。
                view.lift(0, 10.0);
                view.hover(Some(1), 10.0);
                view.zooming(11.0);
                assert!(!view.update_hint(20.0));
                assert_eq!((view.tags(), view.hovered), ([None, None], None), "{when}");
                assert!(view.sprites.iter().all(|sprite| sprite.zoom == 1.0));
                view.make_room(0, 20.0);
                assert!(!view.sliding(20.0));
                let lifted = draw(&mut view);
                let (faded, solid) = (at(&view, &lifted, 0, 0, 0), at(&view, &before, 0, 0, 0));
                assert!((85..=95).contains(&(faded >> 24)), "{when}: {faded:08x}");
                assert_eq!((solid, at(&view, &lifted, 1, 0, 0)), (RED, RED), "{when}");

                view.make_room(2, 20.0);
                let there = [Some(2), Some(0), Some(1), Some(3), Some(4)];
                if animate {
                    assert_eq!(places(&view), [0, 1, 2, 3, 4].map(Some));
                    assert!(view.sliding(20.075));
                    assert_eq!(places(&view), [None, None, None, Some(3), Some(4)], "{when}");
                    assert!(view.sliding(20.16));
                }
                assert!(!view.sliding(20.2));
                assert_eq!(places(&view), there, "{when}");

                view.put_down(30.0);
                assert_eq!(view.sliding(30.16), animate);
                assert_eq!(places(&view), [0, 1, 2, 3, 4].map(Some), "{when}");
                assert!(draw(&mut view) == before, "{when}");
                // 放下之後滑過照舊。
                view.hover(Some(1), 31.0);
                assert!(view.tags()[0].is_some());
            }
        }
    }

    #[test]
    fn closing_while_making_room_starts_where_the_items_are() {
        let mut view = row(5, &frame(5, 1280.0, 48.0, 1.0));
        view.animate = true;
        view.lift(4, 1.0);
        view.make_room(0, 1.0);
        view.sliding(1.05);
        let middle: Vec<Point> = (0..5).map(|i| view.center(i)).collect();
        assert_eq!(places(&view), [None; 5]);
        view.begin_closing(9.0);
        view.pose_closing(0.0);
        assert!((0..5).all(|i| view.center(i).distance(middle[i]) < 0.001));
        assert!(!view.sliding(9.0));
        view.pose_closing(spring::CLOSE_SECONDS);
        assert!((0..5).all(|i| view.center(i).distance(view.frame.icon) < 0.001));
    }

    #[test]
    fn late_icon_looks_the_same_as_one_that_was_there_from_the_start() {
        for &style in Style::ALL {
            for light in [false, true] {
                // 第二個原本是白色，換成紅色；第一個反過來。
                let mut view = create(style, light);
                view.set_running(&[1, 2, 0], 0.0);
                view.hover(Some(1), 0.0);
                draw(&mut view);
                view.set_icon(0, &icon(WHITE));
                view.set_icon(1, &icon(RED));
                let items = ["甲", "乙", "丙"].map(|n| Item::app(n, n));
                let settings = Settings { style, ..Default::default() };
                let icons = [icon(WHITE), icon(RED), icon(RED)];
                let mut expected = View::new(&items, &icons, &settings, view.theme, &view.frame, false);
                expected.set_running(&[1, 2, 0], 0.0);
                expected.hover(Some(1), 0.0);
                assert!(draw(&mut view) == draw(&mut expected), "{style:?} {light}");
            }
        }
    }

    #[test]
    fn grid_names_stay_above_the_whole_group_with_the_hint_over_them() {
        for count in [1, 3, 5, 6, 8, 12] {
            for (taskbar, scale) in [(32.0, 1.0), (48.0, 1.0), (32.0, 1.5), (48.0, 1.5)] {
                let mut view = row(count, &frame_of(LayoutKind::Grid, count, 1280.0 * scale, taskbar, scale));
                let highest = view.frame.highest();
                for index in 0..count {
                    let when = format!("{count} {taskbar} {scale} {index}");
                    view.hover(Some(index), 1.0);
                    assert!(!view.update_hint(1.4));
                    assert!(view.update_hint(1.5), "{when}");
                    assert_clear(&view);
                    let [Some((left, top, width, height)), Some(hint)] = view.tags() else { panic!("{when}") };
                    // 底板含邊的上緣再往上 4；不管是哪一列的項目都一樣高。
                    let bottom = top + height;
                    assert!((bottom - (highest - 37.0) * scale).abs() <= 1.0, "{when}: {bottom}");
                    assert!(view.frame.centers.iter().all(|c| bottom <= (c.y - 31.0) * scale), "{when}");
                    // 名稱對齊那個項目，提示在整組正中間。
                    let room = view.frame.pixels.width as f64;
                    assert!(left >= 0.0 && left + width <= room, "{when}");
                    let wanted = (view.frame.centers[index].x * scale - width / 2.0).clamp(0.0, room - width);
                    assert!((left - wanted).abs() <= 1.0, "{when}: {left} != {wanted}");
                    let edges = layout::bounds_of(&view.frame.centers, 0.0);
                    let middle = (edges.left + edges.right) / 2.0 * scale;
                    assert!((hint.0 + hint.2 / 2.0 - middle).abs() <= 1.0, "{when}");
                    view.hover(None, 2.0);
                    assert_eq!(view.tags(), [None, None]);
                }
            }
        }
    }

    #[test]
    fn names_follow_the_item_up_and_down_only_in_the_arc() {
        let mut odd = [false; 2];
        for (kind, index) in [(LayoutKind::Arc, 0), (LayoutKind::Arc, 2), (LayoutKind::Grid, 0), (LayoutKind::Grid, 4)] {
            // 每台電腦的字寬不同，多試幾個名稱，寬度是奇數與偶數都要測到。
            for name in ["App", "Apps", "Apple", "Mail", "Music", "Notes", "iii", "iiii", "WWW", "WWWW"] {
                let mut view = row(5, &frame_of(kind, 5, 1280.0, 48.0, 1.0));
                view.sprites[index].name = name.into();
                view.hover(Some(index), 0.0);
                let (left, top, width, height) = view.tags()[0].unwrap();
                odd[width as usize % 2] = true;
                let center = view.frame.centers[index];
                // 弧形在自己的項目上方 4，格狀在整組的底板上方 4。
                let expected = if kind == LayoutKind::Arc { center.y - 33.0 } else { view.frame.highest() - 37.0 };
                assert_eq!(top + height, expected, "{kind:?} {index} {name}");
                view.pose_opening(0.12);
                let pose = view.poses[index];
                assert!(pose.y > 1.0);
                let moved = view.tags()[0].unwrap();
                // 位置會對齊像素，所以和對齊之前的位置比；不能拿兩個對齊過的相減，誤差會加倍。
                let free = (center.x - width / 2.0).clamp(0.0, view.frame.width() - width);
                assert!((left - free).abs() <= 0.5, "{kind:?} {index} {name}: {left} != {free}");
                assert!((moved.0 - free - pose.x).abs() <= 0.5, "{kind:?} {index} {name}: {}", moved.0);
                let down = if kind == LayoutKind::Arc { pose.y } else { 0.0 };
                assert!((moved.1 - top - down).abs() <= if down == 0.0 { 0.0 } else { 0.5 }, "{kind:?} {index} {name}");
            }
        }
        assert_eq!(odd, [true; 2]);
    }

    /// 從 from 移動一次之後焦點在哪裡；序號從 0 起算。
    fn moved(view: &mut View, from: Option<usize>, to: Move) -> Option<usize> {
        view.focus(from);
        view.move_focus(to);
        view.focused()
    }

    #[test]
    fn arrow_keys_move_between_the_rows_of_a_grid() {
        const UP: Move = Move::Row(-1);
        const DOWN: Move = Move::Row(1);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for icon_x in [1280.0, 1281.0] {
                let mut view = row(5, &frame_of(LayoutKind::Grid, 5, icon_x, 48.0, scale));
                for (from, to, expected) in [
                    (Some(0), DOWN, 3),
                    (Some(1), DOWN, 3),
                    (Some(2), DOWN, 4),
                    (Some(4), UP, 1),
                    (Some(3), UP, 0),
                    (Some(0), UP, 0),
                    (Some(2), UP, 2),
                    (Some(3), DOWN, 3),
                    (Some(4), DOWN, 4),
                    (None, DOWN, 0),
                    (None, UP, 4),
                    (Some(2), Move::Item(1), 3),
                    (Some(4), Move::Item(1), 0),
                    (Some(0), Move::Item(-1), 4),
                    (None, Move::Item(1), 0),
                    (None, Move::Item(-1), 4),
                ] {
                    assert_eq!(moved(&mut view, from, to), Some(expected), "{scale} {icon_x} {from:?} {to:?}");
                    assert!(view.keyboard());
                }
                // 三列時一次只走一列；最後一列只有兩個。
                let mut view = row(10, &frame_of(LayoutKind::Grid, 10, icon_x, 48.0, scale));
                for (from, to, expected) in [(0, DOWN, 4), (4, DOWN, 8), (7, DOWN, 9), (9, UP, 6), (6, UP, 2)] {
                    assert_eq!(moved(&mut view, Some(from), to), Some(expected), "{scale} {icon_x} {from} {to:?}");
                }
            }
        }
        // 弧形時上下鍵沒有作用，也不會讓焦點框出現。
        let mut view = row(5, &frame(5, 1280.0, 48.0, 1.0));
        for from in [None, Some(0), Some(2)] {
            for to in [UP, DOWN] {
                assert_eq!(moved(&mut view, from, to), from);
                assert!(!view.keyboard());
            }
        }
    }

    #[test]
    fn hint_follows_the_dot_and_the_setting() {
        let mut view = create(Style::Circle, false);
        view.hover(Some(0), 1.0);
        assert!(!view.update_hint(2.0));
        // 小點可能比停留還晚到。
        view.set_running(&[1, 0, 0], 2.0);
        assert!(view.tags()[1].is_some());
        view.hover(Some(1), 3.0);
        assert!(view.tags()[1].is_none() && !view.update_hint(4.0));
        view.hover(Some(0), 5.0);
        view.begin_closing(9.0);
        assert!(!view.update_hint(6.0));
        assert_eq!(view.tags(), [None, None]);

        let mut view = create(Style::Circle, false);
        view.click_switches = false;
        view.set_running(&[1; 3], 0.0);
        view.hover(Some(0), 1.0);
        assert!(!view.update_hint(2.0));
    }

    #[test]
    fn without_names_only_the_name_is_missing() {
        for &style in Style::ALL {
            let mut shown = create(style, false);
            let mut hidden = create_with(Settings { style, show_names: Show::Off, ..Default::default() }, false);
            // 滑過：圖示照樣放大，也點得到。
            for view in [&mut shown, &mut hidden] {
                view.hover(Some(0), 1.0);
                assert_eq!((view.sprites[0].zoom, view.sprites[1].zoom), (HOVER_ZOOM, 1.0));
                let c = view.frame.centers[0];
                assert_eq!(view.item_at(c.x, c.y), Some(0));
            }
            assert_eq!((shown.tags()[0].is_some(), hidden.tags()[0]), (true, None));
            // 用鍵盤選到：焦點框照樣有。
            for view in [&mut shown, &mut hidden] {
                view.hover(None, 2.0);
                view.move_focus(Move::Item(1));
                assert_eq!((view.focused(), view.keyboard()), (Some(0), true));
            }
            assert_eq!((shown.tags()[0].is_some(), hidden.tags()[0]), (true, None));
            // 除了名稱，畫面逐像素相同，而且真的畫了焦點框。
            shown.name.image = None;
            let image = draw(&mut hidden);
            assert!(draw(&mut shown) == image, "{style:?}");
            hidden.set_keyboard(false);
            assert!(draw(&mut hidden) != image, "{style:?}");
        }
    }

    #[test]
    fn without_dots_running_apps_look_closed_but_still_count() {
        for &style in Style::ALL {
            for light in [false, true] {
                let mut view = create_with(Settings { style, show_dots: Show::Off, ..Default::default() }, light);
                let before = draw(&mut view);
                for windows in [1, 2, 3] {
                    view.set_running(&[windows, 0, windows], 0.0);
                    assert!(draw(&mut view) == before, "{style:?} {light} {windows}");
                    assert_eq!([0, 1, 2].map(|i| view.windows(i)), [windows, 0, windows]);
                    assert_eq!([0, 1, 2].map(|i| view.is_running(i)), [true, false, true]);
                }
                view.hover(Some(0), 1.0);
                assert!(!view.update_hint(1.4));
                assert!(view.update_hint(1.5) && view.tags()[1].is_some());
            }
        }
    }

    #[test]
    fn names_dots_and_the_hint_are_switched_separately() {
        let show = |on| if on { Show::On } else { Show::Off };
        for names in [true, false] {
            for dots in [true, false] {
                for hint in [true, false] {
                    let settings = Settings { show_names: show(names), show_dots: show(dots), show_hint: show(hint), ..Default::default() };
                    let mut view = create_with(settings, false);
                    view.set_running(&[1; 3], 0.0);
                    view.hover(Some(0), 1.0);
                    assert!(!view.update_hint(1.4));
                    assert_eq!(view.update_hint(1.5), hint);
                    // 停再久也一樣。
                    assert!(!view.update_hint(1000.0));
                    assert_eq!(view.tags().map(|tag| tag.is_some()), [names, hint]);
                    assert_eq!(view.hint_text().is_some(), hint);
                    let image = draw(&mut view);
                    assert_eq!(close(at(&view, &image, 1, 0, 21), ACCENT), dots, "{names} {dots} {hint}");
                }
            }
        }
    }

    #[test]
    fn feel_changes_the_way_it_opens() {
        let pose = |feel| {
            let mut view = create(Style::Fan, false);
            view.feel = feel;
            view.pose_opening(0.1);
            view.plate_pose.scale
        };
        assert!(pose(Feel::Smooth) < pose(Feel::Soft) && pose(Feel::Soft) < pose(Feel::Bouncy));
        let _ = LanguageChoice::System;
    }

    /// 環境變數 TASKBARPOP_SCREENS 是資料夾時，順便存成圖給人看。
    #[test]
    fn save_pictures_when_asked() {
        let Ok(folder) = std::env::var("TASKBARPOP_SCREENS") else { return };
        for &style in Style::ALL {
            for light in [false, true] {
                for (kind, count, scale) in
                    [(LayoutKind::Arc, 5, 1.0), (LayoutKind::Arc, 9, 1.5), (LayoutKind::Grid, 5, 1.0), (LayoutKind::Grid, 11, 1.5)]
                {
                    let frame = frame_of(kind, count, 1280.0 * scale, 48.0, scale);
                    let colors = [RED, WHITE, 0xFF107C41, 0xFF0078D4, 0xFFFFB900];
                    let items: Vec<Item> = (0..count).map(|_| Item::app("檔案總管 Explorer", "x")).collect();
                    let icons: Vec<_> = (0..count).map(|i| icon(colors[i % 5])).collect();
                    let settings = Settings { style, ..Default::default() };
                    let mut view = View::new(&items, &icons, &settings, Theme { light, accent: ACCENT }, &frame, false);
                    view.set_running(&(0..count).map(|i| usize::from(i % 2 == 0)).collect::<Vec<_>>(), 0.0);
                    view.hover(Some(2), 0.0);
                    view.update_hint(1.0);
                    let mut image = Bitmap::new(frame.pixels.width as usize, frame.pixels.height as usize);
                    view.render(&mut image.canvas());
                    let back = if light { 0xFFDDE3EA } else { 0xFF50606E };
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|&p| over(back, p).to_le_bytes()).collect();
                    let name = format!("{}-{}-{}-{count}.{}x{}.bgra", kind.value(), style.value(), if light { "light" } else { "dark" }, image.width, image.height);
                    std::fs::write(std::path::Path::new(&folder).join(name), bytes).unwrap();
                }
            }
        }
    }
}
