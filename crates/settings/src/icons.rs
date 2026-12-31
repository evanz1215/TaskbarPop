//! App 與群組的圖示。畫面第一次用到時才在背景載入，載入前是空的；同一個只載入一次，重畫時才不會閃。

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::*;
use image::{Frame, RgbaImage};
use taskbarpop_core::config::{Group, Item, Target};
use taskbarpop_pop::raster::Bitmap;
use taskbarpop_shell::{custom_icons, open_windows, shell_icon};

use crate::style::{self, Colors};
use crate::worker::Worker;

/// 畫面上最大 24，這個大小在 200% 縮放時仍然清楚。
const SIZE: usize = 48;

#[derive(Clone, Default)]
pub struct AppIcon {
    image: Option<Arc<RenderImage>>,
    /// 圖示幾乎都是白色或很淺的顏色；載入前是 false。
    is_pale: bool,
}

/// 目標與自訂圖示的檔名；群組的圖示沒有目標。
type Key = (Option<String>, Option<String>);

pub struct Icons {
    worker: Worker,
    /// 圖示與它是第幾次載入的。
    known: HashMap<Key, (usize, AppIcon)>,
    loads: usize,
    admin: HashMap<Target, bool>,
}

/// GPUI 要沒有預乘的 BGRA。
pub fn to_image(bitmap: &Bitmap) -> Arc<RenderImage> {
    let bytes = bitmap.pixels.iter().flat_map(|pixel| {
        let [b, g, r, a] = pixel.to_le_bytes();
        let straight = |value: u8| if a == 0 { 0 } else { ((value as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
        [straight(b), straight(g), straight(r), a]
    });
    let image = RgbaImage::from_raw(bitmap.width as u32, bitmap.height as u32, bytes.collect()).expect("大小和像素數相同");
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

fn name_of(target: &Target) -> String {
    match target {
        Target::AppId(id) => id.to_lowercase(),
        Target::Path(path) => format!("path:{}", path.to_lowercase()),
    }
}

impl Icons {
    pub fn new(worker: Worker) -> Self {
        Self { worker, known: HashMap::new(), loads: 0, admin: HashMap::new() }
    }

    pub fn of(&mut self, item: &Item, cx: &mut Context<Self>) -> AppIcon {
        let wanted = item.clone();
        self.get((Some(name_of(&item.target)), item.icon.clone()), move || Some(shell_icon::load(&wanted, SIZE)), cx)
    }

    /// 群組的自訂圖示；沒有自訂或圖片不能用時一直是空的，要改顯示前四個 App。
    fn own(&mut self, group: &Group, cx: &mut Context<Self>) -> AppIcon {
        let Some(name) = group.icon.clone() else { return AppIcon::default() };
        self.get((None, Some(name.clone())), move || custom_icons::load(Some(&name), SIZE), cx)
    }

    /// 忘掉用到自訂圖示的，下次顯示時重新載入；圖示檔可能剛放回來。其他的留著，畫面才不會整個閃一下。
    pub fn forget_custom(&mut self, cx: &mut Context<Self>) {
        self.known.retain(|(_, custom), _| custom.is_none());
        cx.notify();
    }

    /// 忘掉這些目標的圖示與能不能用系統管理員身分啟動，下次顯示時重新查；檔案可能剛放回來。其他的留著。
    pub fn forget(&mut self, targets: &[Target], cx: &mut Context<Self>) {
        let names: Vec<String> = targets.iter().map(name_of).collect();
        self.known.retain(|(name, _), _| !name.as_ref().is_some_and(|name| names.contains(name)));
        self.admin.retain(|target, _| !targets.contains(target));
        cx.notify();
    }

    /// 群組的自訂圖示與各項目的圖示，還沒載入或不能用的是 None。
    #[cfg(test)]
    pub fn pictures(&mut self, group: &Group, cx: &mut Context<Self>) -> Vec<Option<Arc<RenderImage>>> {
        let own = self.own(group, cx).image;
        std::iter::once(own).chain(group.items.iter().map(|item| self.of(item, cx).image)).collect()
    }

    fn get(&mut self, key: Key, load: impl FnOnce() -> Option<Bitmap> + Send + 'static, cx: &mut Context<Self>) -> AppIcon {
        if let Some((_, icon)) = self.known.get(&key) {
            return icon.clone();
        }
        self.loads += 1;
        let number = self.loads;
        self.known.insert(key.clone(), (number, AppIcon::default()));
        let loaded = self.worker.run(move || load().map(|bitmap| (to_image(&bitmap), shell_icon::is_pale(&bitmap))));
        cx.spawn(async move |this, cx| {
            if let Ok(Some((image, is_pale))) = loaded.await {
                let _ = this.update(cx, |icons, cx| {
                    // 等待時忘掉過的話，這是舊的結果。
                    if let Some((_, icon)) = icons.known.get_mut(&key).filter(|(now, _)| *now == number) {
                        *icon = AppIcon { image: Some(image), is_pale };
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        AppIcon::default()
    }

    /// 可以用系統管理員身分啟動；查到之前是 false。
    pub fn can_run_as_admin(&mut self, item: &Item, cx: &mut Context<Self>) -> bool {
        if let Some(can) = self.admin.get(&item.target) {
            return *can;
        }
        self.admin.insert(item.target.clone(), false);
        let wanted = item.clone();
        let found = self.worker.run(move || open_windows::can_run_as_admin(&wanted));
        let target = item.target.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(true) = found.await {
                let _ = this.update(cx, |icons, cx| {
                    icons.admin.insert(target, true);
                    cx.notify();
                });
            }
        })
        .detach();
        false
    }
}

fn picture(icon: &AppIcon, side: f32) -> AnyElement {
    match &icon.image {
        Some(image) => img(ImageSource::Render(image.clone())).size(px(side)).into_any_element(),
        None => div().size(px(side)).into_any_element(),
    }
}

/// 24 的圖示。淺色模式時，淺色的圖示後面放深色圓角底；底畫在外面，不佔用版面。
pub fn app_picture(icons: &Entity<Icons>, item: &Item, cx: &mut App) -> Div {
    let icon = icons.update(cx, |icons, cx| icons.of(item, cx));
    let plate = icon.is_pale && Colors::of(cx).text.l < 0.5;
    div()
        .relative()
        .flex_none()
        .size(px(24.))
        .when(plate, |this| this.child(div().absolute().inset(px(-3.)).rounded(px(6.)).bg(rgb(style::TILE))))
        .child(div().relative().child(picture(&icon, 24.)))
}

/// 群組的圖示，和工作列上的相同：有自訂的就只顯示那張圖，沒有時是前四個 App。
pub fn group_tile(icons: &Entity<Icons>, group: &Group, cx: &mut App) -> AnyElement {
    let (own, apps) = icons.update(cx, |icons, cx| {
        let own = icons.own(group, cx);
        let apps: Vec<_> = group.items.iter().take(4).map(|item| icons.of(item, cx)).collect();
        (own, apps)
    });
    if own.image.is_some() {
        return picture(&own, 30.).into_any_element();
    }
    let border = Colors::of(cx).panel_border;
    let tile = div().flex_none().size(px(30.)).p(px(2.)).rounded(px(6.)).border_1().border_color(border).bg(rgb(style::TILE));
    // 上下兩列各兩格，圖示在格子中間。
    let row = |icons: &[AppIcon]| {
        div().flex().h(px(12.)).children((0..2).map(|at| {
            let cell = div().size(px(12.)).flex().items_center().justify_center();
            cell.children(icons.get(at).map(|icon| picture(icon, 11.)))
        }))
    };
    let (top, bottom) = apps.split_at(apps.len().min(2));
    tile.child(row(top)).child(row(bottom)).into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use gpui_kit::{AppContext, Entity, TestAppContext};
    use taskbarpop_core::config::Item;
    use taskbarpop_pop::raster::Bitmap;

    use super::{Icons, Key};
    use crate::worker::Worker;

    const RED: u32 = 0xFFFF0000;
    const BLUE: u32 = 0xFF0000FF;

    fn solid(color: u32) -> Option<Bitmap> {
        let mut picture = Bitmap::new(1, 1);
        picture.pixels.fill(color);
        Some(picture)
    }

    /// 記住的圖示的顏色，還沒載入時是 None。
    fn color(icons: &Entity<Icons>, key: &Key, cx: &TestAppContext) -> Option<u32> {
        let image = icons.read_with(cx, |icons, _| icons.known.get(key).and_then(|(_, icon)| icon.image.clone()))?;
        Some(u32::from_le_bytes(image.as_bytes(0).unwrap().try_into().unwrap()))
    }

    #[gpui_kit::test]
    fn only_forgotten_targets_are_loaded_again_and_only_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let worker = Worker::start("測試的圖示");
        let icons = cx.new(|_| Icons::new(worker.clone()));
        let (back, other) = (Item::path("甲", r"D:\X\a.exe"), Item::path("乙", r"D:\X\b.exe"));
        // 顯示兩次，回傳到目前為止載入過幾次。
        let show = |cx: &mut TestAppContext| {
            for _ in 0..2 {
                icons.update(cx, |icons, cx| {
                    for item in [&back, &other] {
                        icons.of(item, cx);
                        icons.can_run_as_admin(item, cx);
                    }
                });
                assert!(worker.wait(Duration::from_secs(10)));
                cx.run_until_parked();
            }
            icons.read_with(cx, |icons, _| icons.loads)
        };
        assert_eq!(show(cx), 2);
        icons.update(cx, |icons, _| icons.admin.insert(back.target.clone(), false));
        icons.update(cx, |icons, _| icons.admin.insert(other.target.clone(), false));
        icons.update(cx, |icons, cx| icons.forget(std::slice::from_ref(&back.target), cx));
        assert_eq!(show(cx), 3, "只有回來的那一個，而且只有一次");
        // 重新查過，.exe 是 true；另一個沒有重查，維持放進去的 false。
        let admin = icons.read_with(cx, |icons, _| [&back, &other].map(|item| icons.admin[&item.target]));
        assert_eq!(admin, [true, false]);
    }

    #[gpui_kit::test]
    fn picture_loaded_before_forgetting_does_not_come_back(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let worker = Worker::start("測試的圖示");
        let icons = cx.new(|_| Icons::new(worker.clone()));
        let custom: Key = (Some("a".into()), Some("a.png".into()));
        let usual: Key = (Some("b".into()), None);
        icons.update(cx, |icons, cx| {
            icons.get(custom.clone(), || solid(BLUE), cx);
            icons.get(usual.clone(), || solid(BLUE), cx);
        });
        // 兩個都載入好了，但是結果還沒送到畫面。
        assert!(worker.wait(Duration::from_secs(10)));
        icons.update(cx, |icons, cx| icons.forget_custom(cx));
        let (go, wait) = channel::<()>();
        icons.update(cx, |icons, cx| {
            let load = move || {
                let _ = wait.recv_timeout(Duration::from_secs(10));
                solid(RED)
            };
            icons.get(custom.clone(), load, cx);
            icons.get(usual.clone(), || solid(RED), cx);
        });
        cx.run_until_parked();
        assert_eq!((color(&icons, &custom, cx), color(&icons, &usual, cx)), (None, Some(BLUE)));
        go.send(()).unwrap();
        assert!(worker.wait(Duration::from_secs(10)));
        cx.run_until_parked();
        assert_eq!((color(&icons, &custom, cx), color(&icons, &usual, cx)), (Some(RED), Some(BLUE)));
    }
}
