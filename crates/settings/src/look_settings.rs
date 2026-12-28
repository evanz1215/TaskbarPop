//! settings.json 目前的內容；別處改了檔案也會跟上。

use std::io;
use std::path::PathBuf;

use gpui_kit::{Context, EventEmitter};
use taskbarpop_core::settings::{self, Change, Settings};
use taskbarpop_shell::error_log;

use crate::watch::Watch;

/// 第一次讀到，或內容和之前不同。
pub struct LookChanged;

pub struct LookSettings {
    path: PathBuf,
    loaded: Option<Settings>,
    watch: Option<Watch>,
}

impl EventEmitter<LookChanged> for LookSettings {}

impl LookSettings {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let watch = Watch::file(&path, cx, move |cx| {
            let _ = this.update(cx, |look, cx| look.reload(cx));
        });
        let mut look = Self { path, loaded: None, watch: watch.inspect_err(|error| error_log::write(error)).ok() };
        look.reload(cx);
        look
    }

    pub fn current(&self) -> Settings {
        self.loaded.unwrap_or_default()
    }

    /// 暫時讀不到時維持原本的內容，稍後再讀。
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(now) = settings::try_load(&self.path) else {
            if let Some(watch) = &self.watch {
                watch.try_again_later();
            }
            return;
        };
        if self.loaded != Some(now) {
            self.loaded = Some(now);
            cx.emit(LookChanged);
            cx.notify();
        }
    }

    /// 存一欄並重讀。沒存成時，畫面要照 current 回到原本的樣子。
    pub fn save(&mut self, change: Change, cx: &mut Context<Self>) -> io::Result<()> {
        let result = settings::save(&self.path, change);
        self.reload(cx);
        cx.notify();
        result
    }

    /// 關閉視窗時呼叫，不再看檔案。
    pub fn close(&mut self) {
        self.watch = None;
    }
}
