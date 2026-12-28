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

pub struct Icons {
    worker: Worker,
    known: HashMap<String, AppIcon>,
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

impl Icons {
    pub fn new(worker: Worker) -> Self {
        Self { worker, known: HashMap::new(), admin: HashMap::new() }
    }

    pub fn of(&mut self, item: &Item, cx: &mut Context<Self>) -> AppIcon {
        let target = match &item.target {
            Target::AppId(id) => id.to_lowercase(),
            Target::Path(path) => format!("path:{}", path.to_lowercase()),
        };
        let wanted = item.clone();
        self.get(format!("{target}\n{:?}", item.icon), move || Some(shell_icon::load(&wanted, SIZE)), cx)
    }

    /// 群組的自訂圖示；沒有自訂或圖片不能用時一直是空的，要改顯示前四個 App。
    fn own(&mut self, group: &Group, cx: &mut Context<Self>) -> AppIcon {
        let Some(name) = group.icon.clone() else { return AppIcon::default() };
        self.get(format!("group\n{name}"), move || custom_icons::load(Some(&name), SIZE), cx)
    }

    fn get(&mut self, key: String, load: impl FnOnce() -> Option<Bitmap> + Send + 'static, cx: &mut Context<Self>) -> AppIcon {
        if let Some(icon) = self.known.get(&key) {
            return icon.clone();
        }
        self.known.insert(key.clone(), AppIcon::default());
        let loaded = self.worker.run(move || load().map(|bitmap| (to_image(&bitmap), shell_icon::is_pale(&bitmap))));
        cx.spawn(async move |this, cx| {
            if let Ok(Some((image, is_pale))) = loaded.await {
                let _ = this.update(cx, |icons, cx| {
                    icons.known.insert(key, AppIcon { image: Some(image), is_pale });
                    cx.notify();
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
