//! 外觀頁的預覽：一小塊桌面與工作列，用展開端的畫面與動畫展開一個群組。

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::*;
use taskbarpop_core::config::{Group, Item};
use taskbarpop_core::layout::{Point as At, Rect as Area};
use taskbarpop_core::settings::Settings;
use taskbarpop_core::spring;
use taskbarpop_pop::frame::{Anchor, Frame, Screen};
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_pop::theme::Theme;
use taskbarpop_pop::view::{Icon, View};
use taskbarpop_shell::{appearance, custom_icons, group_icon, shell_icon};

use crate::icons::to_image;
use crate::worker::Worker;

pub const WIDTH: f32 = 372.;
pub const HEIGHT: f32 = 320.;
/// 視窗寬度扣掉導覽欄、邊界、間距與選項最少要的寬度，剩下的才給預覽。
const OTHERS: f32 = 168. + 40. + 16. + 210.;
const TASKBAR: f32 = 48.;
const BUTTON: f32 = 42.;
const GROUP_ICON: f32 = 28.;
const MAX_APPS: usize = 6;

#[derive(Clone, PartialEq)]
struct Scene {
    group: Option<Group>,
    settings: Settings,
    theme: Theme,
}

impl Scene {
    /// 畫得出來的項目與群組的自訂圖示。
    fn wanted(&self) -> (Vec<Item>, Option<String>) {
        let items = self.group.iter().flat_map(|g| g.items.iter().take(MAX_APPS).cloned()).collect();
        (items, self.group.as_ref().and_then(|g| g.icon.clone()))
    }
}

fn uses_custom(items: &[Item], own_icon: &Option<String>) -> bool {
    own_icon.is_some() || items.iter().any(|item| item.icon.is_some())
}

/// 展開的內容，只在縮放比例或內容改變時重做。
struct Fan {
    view: View,
    frame: Frame,
    picture: Option<Arc<RenderImage>>,
}

pub struct Preview {
    shell: Worker,
    scene: Option<Scene>,
    items: Vec<Item>,
    icons: Vec<Arc<Icon>>,
    own_icon: Option<String>,
    own_image: Option<Bitmap>,
    /// 上面這些用到的圖示檔可能換過了，要重新載入才能再用。
    outdated: bool,
    /// 忘掉之後還沒有再顯示過，內容沒變也要處理。
    forgotten: bool,
    /// 第幾次載入，只採用最後一次的結果。
    loads: usize,
    group_picture: Option<Arc<RenderImage>>,
    fan: Option<Fan>,
    /// 圖示載入好之後要播。
    play_when_ready: bool,
    started: Option<Instant>,
    /// 不再使用的圖片，下次重畫時從顯示卡的記憶體移除。
    old_pictures: Vec<Arc<RenderImage>>,
}

impl Preview {
    pub fn new(shell: Worker) -> Self {
        Self {
            shell,
            scene: None,
            items: Vec::new(),
            icons: Vec::new(),
            own_icon: None,
            own_image: None,
            outdated: false,
            forgotten: false,
            loads: 0,
            group_picture: None,
            fan: None,
            play_when_ready: false,
            started: None,
            old_pictures: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn shown(&self) -> Option<(Option<String>, Settings, bool)> {
        self.scene.as_ref().map(|s| (s.group.as_ref().map(|g| g.name.clone()), s.settings, s.theme.light))
    }

    /// 群組的自訂圖示與各項目的圖示正中央的顏色；沒有自訂或不能用的是 None。
    #[cfg(test)]
    pub fn centers(&self) -> (Option<u32>, Vec<u32>) {
        let center = |picture: &Bitmap| picture.at(picture.width / 2, picture.height / 2);
        (self.own_image.as_ref().map(center), self.icons.iter().map(|icon| center(&icon.image)).collect())
    }

    /// 忘掉用到自訂圖示的內容，下次顯示時重新載入；圖示檔可能剛放回來。載入好之前畫面維持原本的樣子。
    pub fn forget_custom(&mut self) {
        self.outdated |= uses_custom(&self.items, &self.own_icon);
        let shown = self.scene.as_ref().map(Scene::wanted);
        if shown.is_some_and(|(items, own_icon)| uses_custom(&items, &own_icon)) {
            self.forgotten = true;
            // 還在載入的可能是舊的，回來時不採用。
            self.loads += 1;
        }
    }

    /// group 是 None 時沒有任何群組有 App，只顯示工作列。play 是 false 時直接顯示結果，內容沒變就什麼都不做。
    pub fn show(&mut self, group: Option<Group>, settings: Settings, play: bool, cx: &mut Context<Self>) {
        let scene = Scene { theme: appearance::theme(settings.theme), group, settings };
        if !play && !self.forgotten && self.scene.as_ref() == Some(&scene) {
            return;
        }
        self.scene = Some(scene.clone());
        self.forgotten = false;
        self.play_when_ready |= play;
        let (items, own_icon) = scene.wanted();
        if !self.outdated && items == self.items && own_icon == self.own_icon {
            self.redo(cx);
            return;
        }
        self.loads += 1;
        let number = self.loads;
        let (wanted, own) = (items.clone(), own_icon.clone());
        let loaded = self.shell.run(move || {
            let icons: Vec<_> = wanted.iter().map(|item| Arc::new(shell_icon::for_fan(item).icon)).collect();
            (icons, custom_icons::load(own.as_deref(), custom_icons::SIDE))
        });
        cx.spawn(async move |this, cx| {
            let Ok((icons, own_image)) = loaded.await else { return };
            let _ = this.update(cx, |preview, cx| {
                // 載入時又要顯示別的內容或忘掉過，由之後那一次處理。
                if preview.loads == number && preview.scene.as_ref() == Some(&scene) {
                    (preview.items, preview.icons, preview.own_icon, preview.own_image) = (items, icons, own_icon, own_image);
                    preview.outdated = false;
                    preview.redo(cx);
                }
            });
        })
        .detach();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.started = None;
        self.drop_fan();
        cx.notify();
    }

    fn drop_fan(&mut self) {
        self.old_pictures.extend(self.fan.take().and_then(|fan| fan.picture));
        self.old_pictures.extend(self.group_picture.take());
    }

    fn build(&mut self, scale: f64) {
        let Some(Scene { settings, theme, .. }) = self.scene.clone() else { return };
        if self.icons.is_empty() {
            return;
        }
        let pixels = taskbarpop_pop::parts::even_pixels(GROUP_ICON as f64, scale);
        let picture = match &self.own_image {
            Some(own) => own.fitted(pixels),
            None => group_icon::render(&self.icons.iter().map(|icon| icon.image.clone()).collect::<Vec<_>>(), pixels),
        };
        self.group_picture = Some(to_image(&picture));
        // 把這塊畫面當成一個螢幕，位置就由展開端的程式算。
        let (width, height) = (WIDTH as f64 * scale, HEIGHT as f64 * scale);
        let area = |bottom| Area { left: 0., top: 0., right: width, bottom };
        let screen = Screen { bounds: area(height), work: area(height - TASKBAR as f64 * scale), scale, refresh_ms: 0. };
        let frame = Frame::compute(settings.layout, self.icons.len(), &Anchor::from_cursor(At::new(width / 2., 0.), screen));
        let animates = appearance::animates();
        let mut view = View::new(&self.items, &self.icons, &settings, theme, &frame, animates);
        if std::mem::take(&mut self.play_when_ready) && animates {
            self.started = Some(Instant::now());
        } else {
            view.settle();
        }
        self.fan = Some(Fan { view, frame, picture: None });
    }

    /// 動畫的下一個畫面；播完就不再重畫。
    fn step(&mut self, window: &mut Window) {
        let Some(fan) = &mut self.fan else { return };
        if let Some(started) = self.started {
            let elapsed = started.elapsed().as_secs_f64();
            fan.view.pose_opening(elapsed);
            if elapsed >= self.scene.as_ref().map_or(0., |scene| spring::open_seconds(scene.settings.feel)) {
                self.started = None;
            } else {
                window.request_animation_frame();
            }
        } else if fan.picture.is_some() {
            return;
        }
        let mut bitmap = Bitmap::new(fan.frame.pixels.width as usize, fan.frame.pixels.height as usize);
        fan.view.render(&mut bitmap.canvas());
        self.old_pictures.extend(fan.picture.replace(to_image(&bitmap)));
    }
}

/// 視窗太窄時預覽跟著縮小，不會放大。
pub fn zoom(window: &Window) -> f32 {
    ((window.viewport_size().width.as_f32() - OTHERS) / WIDTH).clamp(0.1, 1.)
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = zoom(window);
        // 畫面的一個像素對應預覽原本大小的多少。
        let scale = window.scale_factor() as f64 * zoom as f64;
        let px = |size: f32| px(size * zoom);
        if self.fan.as_ref().is_some_and(|fan| fan.frame.scale != scale) {
            self.drop_fan();
        }
        if self.fan.is_none() {
            self.build(scale);
        }
        self.step(window);
        for picture in self.old_pictures.drain(..) {
            cx.drop_image(picture, Some(window));
        }
        let light = self.scene.as_ref().is_some_and(|scene| scene.theme.light);
        let (bar, line) = if light { (0xEEEEEE, 0xD6D6D6) } else { (0x202020, 0x383838) };
        let fan = self.fan.as_ref().and_then(|fan| {
            let (at, px_of) = (fan.frame.pixels, |value: i32| px((value as f64 / scale) as f32));
            let picture = img(ImageSource::Render(fan.picture.clone()?)).w(px_of(at.width)).h(px_of(at.height));
            Some(div().absolute().left(px_of(at.x)).top(px_of(at.y)).child(picture))
        });
        let hover = self.scene.as_ref().map_or(0, |scene| scene.theme.palette().hover) & 0xFF_FFFF;
        let button = self.group_picture.clone().map(|picture| {
            let icon = img(ImageSource::Render(picture)).size(px(GROUP_ICON));
            div().size(px(BUTTON)).rounded(px(5.)).bg(rgb(hover)).flex().items_center().justify_center().child(icon)
        });
        // 只是示範，所以裡面都沒有給輔助工具的名稱。
        div()
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(linear_gradient(160., linear_color_stop(rgb(0x0B3A75), 0.), linear_color_stop(rgb(0x8CC4EE), 1.)))
            .children(fan)
            // 展開的內容要像從工作列後方冒出來。
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(TASKBAR))
                    .rounded_b(px(8.))
                    .bg(rgb(bar))
                    .border_t_1()
                    .border_color(rgb(line))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(button),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use gpui_kit::{AppContext, TestAppContext};
    use taskbarpop_core::document::GroupDocument;
    use taskbarpop_core::settings::Settings;
    use taskbarpop_shell::testing::TestHome;

    use super::Preview;
    use crate::testing::red_png;
    use crate::worker::Worker;

    const RED: u32 = 0xFFFF0000;
    const LIMIT: Duration = Duration::from_secs(10);

    /// 之後排入的工作要等到送出通知才開始。
    fn block(worker: &Worker) -> Sender<()> {
        let (go, wait) = channel();
        drop(worker.run(move || {
            let _ = wait.recv_timeout(LIMIT);
        }));
        go
    }

    #[gpui_kit::test]
    fn forgotten_icons_are_loaded_again_without_blanking_or_using_old_results(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let home = TestHome::new();
        let file = home.0.file("groups.json");
        let text = r#"{"groups":[
            {"id":"a","name":"a","icon":"g.png","items":[{"name":"甲","path":"D:\\x\\a.exe","icon":"i.png"}]},
            {"id":"b","name":"b","items":[{"name":"乙","path":"D:\\x\\b.exe"}]}]}"#;
        std::fs::write(&file, text).unwrap();
        let groups = GroupDocument::load(&file).groups().to_vec();
        let folder = home.0.file("custom-icons");
        let worker = Worker::start("測試的預覽");
        let preview = cx.new(|_| Preview::new(worker.clone()));
        let show = |at: usize, cx: &mut TestAppContext| {
            preview.update(cx, |preview, cx| preview.show(Some(groups[at].clone()), Settings::default(), false, cx));
        };
        let forget = |cx: &mut TestAppContext| preview.update(cx, |preview, _| preview.forget_custom());
        let finish = |cx: &mut TestAppContext| {
            assert!(worker.wait(LIMIT));
            cx.run_until_parked();
        };

        // 圖示檔還不存在時就載入好了，但是結果還沒送到畫面。
        show(0, cx);
        assert!(worker.wait(LIMIT));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["g.png", "i.png"] {
            std::fs::write(folder.join(name), red_png()).unwrap();
        }
        forget(cx);
        let go = block(&worker);
        show(0, cx);
        cx.run_until_parked();
        assert_eq!(preview.read_with(cx, |preview, _| preview.centers()), (None, vec![]), "舊的結果不採用");
        go.send(()).unwrap();
        finish(cx);
        assert_eq!(preview.read_with(cx, |preview, _| preview.centers()), (Some(RED), vec![RED]));

        // 重新載入好之前留著原本的。
        std::fs::remove_dir_all(&folder).unwrap();
        forget(cx);
        let go = block(&worker);
        show(0, cx);
        cx.run_until_parked();
        assert_eq!(preview.read_with(cx, |preview, _| preview.centers()), (Some(RED), vec![RED]));
        go.send(()).unwrap();
        finish(cx);
        let (own, icons) = preview.read_with(cx, |preview, _| preview.centers());
        assert_eq!((own, icons.len(), icons[0] == RED), (None, 1, false));

        // 沒有用到自訂圖示的不重新載入。
        show(1, cx);
        finish(cx);
        let before = preview.read_with(cx, |preview, _| preview.icons[0].clone());
        forget(cx);
        show(1, cx);
        finish(cx);
        assert!(preview.read_with(cx, |preview, _| Arc::ptr_eq(&before, &preview.icons[0])));
    }
}
