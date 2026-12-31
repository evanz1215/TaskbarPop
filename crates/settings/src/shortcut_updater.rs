//! 在背景重建群組的捷徑與圖示，開始功能表的捷徑也一起更新；設定捷徑的名稱也在這裡換。

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures::channel::oneshot::Receiver;
use taskbarpop_core::config::{self, Config};
use taskbarpop_shell::shortcuts::{self, Written};
use taskbarpop_shell::{app_catalog, custom_icons, error_log, rebuild_lock};

use crate::files::Files;
use crate::worker::Worker;

struct Work {
    icons_changed: bool,
    /// 這次要放進開始功能表的群組。
    pins: Vec<String>,
}

/// 只在背景執行緒使用。
#[derive(Default)]
struct Background {
    removed: HashSet<String>,
    placed: HashSet<String>,
    failure: Option<io::Error>,
}

pub struct ShortcutUpdater {
    worker: Worker,
    files: Files,
    next: Arc<Mutex<Option<Work>>>,
    background: Arc<Mutex<Background>>,
}

/// 正在複製的圖示；可以非同步等，也可以在關閉視窗時直接等。
#[derive(Clone, Default)]
pub struct Import(Arc<(Mutex<Option<io::Result<String>>>, Condvar)>);

impl Import {
    /// 複製好之後的檔名，只能拿一次；時間到了還沒好時是 None。
    pub fn take(&self, timeout: Duration) -> Option<io::Result<String>> {
        let (result, done) = &*self.0;
        let guard = lock(result);
        let (mut guard, _) = done.wait_timeout_while(guard, timeout, |r| r.is_none()).unwrap_or_else(|e| e.into_inner());
        guard.take()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn copy(error: &io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(error.kind(), error.to_string()),
    }
}

impl ShortcutUpdater {
    pub fn new(files: Files) -> Self {
        Self { worker: Worker::start("TaskbarPop 捷徑"), files, next: Default::default(), background: Default::default() }
    }

    /// 照 groups.json 重建，所以要先存檔。輪到這裡做時才讀檔：等待時常駐程式可能又改過了。
    /// pin 是要釘選的群組，它的捷徑會放進開始功能表。
    pub fn update(&self, icons_changed: bool, pin: Option<&str>) -> Receiver<io::Result<()>> {
        // 沒有記號只是中途關閉時不會補做，所以照常重建。
        if let Err(error) = rebuild_lock::mark(&self.files.groups) {
            error_log::write(error);
        }
        self.queue(icons_changed, pin)
    }

    /// 上次沒有做完時再做一次；沒有就什麼都不做。
    pub fn resume(&self) -> Option<Receiver<io::Result<()>>> {
        rebuild_lock::is_pending(&self.files.groups).then(|| self.queue(true, None))
    }

    fn queue(&self, icons_changed: bool, pin: Option<&str>) -> Receiver<io::Result<()>> {
        // 連續改名時，還沒開始做的那一次直接換成最新的。
        {
            let mut next = lock(&self.next);
            let before = next.take();
            let icons_changed = icons_changed || before.as_ref().is_some_and(|work| work.icons_changed);
            let mut pins = before.map(|work| work.pins).unwrap_or_default();
            pins.extend(pin.map(str::to_string));
            *next = Some(Work { icons_changed, pins });
        }
        let (files, next, background) = (self.files.clone(), self.next.clone(), self.background.clone());
        self.worker.run(move || {
            let mut background = lock(&background);
            let next = lock(&next).take();
            let Some(work) = next else {
                // 已經和上一次併在一起做完了，結果也相同。
                return background.failure.as_ref().map_or(Ok(()), |error| Err(copy(error)));
            };
            let result = background.rebuild(&files, &work);
            background.failure = result.as_ref().err().map(copy);
            result
        })
    }

    /// 設定捷徑是其他語言的名稱時，改成目前的語言；使用者刪掉的不重新產生。
    pub fn rename_settings(&self) -> Receiver<io::Result<()>> {
        let (files, background) = (self.files.clone(), self.background.clone());
        self.worker.run(move || {
            let rename = || shortcuts::rename_settings(&files.shortcuts, &files.exe).map(drop);
            rename().or_else(|error| {
                // 可能是舊版的群組捷徑占用了這個名稱，重建群組捷徑就會讓出來。不是的話，下面會再失敗一次。
                // 設定檔有錯時不能動群組的捷徑。
                if !config::load(&files.groups).errors.is_empty() {
                    return Err(error);
                }
                lock(&background).rebuild(&files, &Work { icons_changed: false, pins: Vec::new() })?;
                rename()
            })
        })
    }

    /// 複製使用者選的圖片。Receiver 只是通知，結果在 Import。Shell 的圖示要在 STA 執行緒讀。
    pub fn import_icon(&self, file: &Path) -> (Import, Receiver<()>) {
        let import = Import::default();
        let (done, file) = (import.clone(), file.to_path_buf());
        let notice = self.worker.run(move || {
            let result = custom_icons::import(&file);
            *lock(&done.0.0) = Some(result);
            done.0.1.notify_all();
        });
        (import, notice)
    }

    pub fn has_shortcut(&self, group: &str) -> Receiver<bool> {
        let (folder, group) = (self.files.shortcuts.clone(), group.to_string());
        self.worker.run(move || shortcuts::find(&folder, &group).ok().flatten().is_some())
    }

    /// 沒有釘選成功：把上次 update 新放進開始功能表的捷徑移除，原本就有的留著。
    pub fn take_back(&self, group: &str) -> Receiver<io::Result<()>> {
        let (folder, group, background) = (self.files.start_menu.clone(), group.to_string(), self.background.clone());
        self.worker.run(move || {
            let mut background = lock(&background);
            let (true, Some(folder)) = (background.placed.remove(&group), folder) else { return Ok(()) };
            background.removed.remove(&group);
            shortcuts::remove_from_start_menu(&folder, &group)
        })
    }

    /// 等到已經排入的工作都做完；時間到了還沒做完時回 false。
    pub fn wait(&self, timeout: Duration) -> bool {
        self.worker.wait(timeout)
    }
}

impl Background {
    fn rebuild(&mut self, files: &Files, work: &Work) -> io::Result<()> {
        self.placed.retain(|id| !work.pins.contains(id));
        let (places, mut drawn) = (files.places(), false);
        let written = rebuild_lock::run(&files.groups, |turn| {
            drawn = true;
            shortcuts::rebuild_groups(turn.config, &places, turn.patience, |before, written| {
                self.to_add(turn.config, before, written, &work.pins)
            })
        });
        // 有一組失敗時，其他的圖示仍然換過了。
        if work.icons_changed && drawn {
            app_catalog::refresh_icons();
        }
        let written = written?;
        self.removed.retain(|id| !written.contains_key(id));
        Ok(())
    }

    /// 除了原本就在開始功能表的 before，還要放進去的群組。
    fn to_add(&mut self, config: &Config, before: &HashSet<String>, written: &Written, pins: &[String]) -> Vec<String> {
        // 因為群組刪除而移除的先記著，復原群組時才補得回來。存檔之後別處可能改壞了，這時少掉的群組不算刪除。
        let exists = |id: &String| config.groups.iter().chain(&config.empty_groups).any(|g| g.id == *id);
        self.removed.extend(before.iter().filter(|id| config.errors.is_empty() && !exists(id)).cloned());
        // 先記下來，中途失敗時才知道要收回哪些。
        self.placed.extend(pins.iter().filter(|id| written.contains_key(*id) && !before.contains(*id)).cloned());
        pins.iter().chain(&self.removed).cloned().collect()
    }
}

/// 剩下的時間；已經過了就是 0。
pub fn left(total: Duration, since: Instant) -> Duration {
    total.saturating_sub(since.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Entity, TestAppContext};
    use taskbarpop_core::config::Item;
    use taskbarpop_core::suggestions;
    use taskbarpop_shell::com::in_sta;
    use taskbarpop_shell::{group_icon, shell_icon};

    use crate::session::Session;
    use crate::testing::Bench;

    /// 圖示各不相同的四個程式。
    fn item(name: &str) -> Item {
        let file = match name {
            "甲" => r"explorer.exe",
            "乙" => r"regedit.exe",
            "丙" => r"System32\notepad.exe",
            _ => r"System32\cmd.exe",
        };
        Item::path(name, &format!(r"{}\{file}", std::env::var("SystemRoot").unwrap()))
    }

    fn content(names: [&str; 4]) -> String {
        let group = config::Group { id: "dev".into(), name: "開發".into(), items: names.map(item).to_vec(), icon: None };
        suggestions::file_content(&[group])
    }

    /// 這個順序的群組圖示檔的內容。
    fn icon(bench: &Bench, names: [&str; 4]) -> Vec<u8> {
        let path = bench.home.0.file("expected.ico");
        in_sta(|| {
            let images: Vec<_> = names.iter().map(|name| shell_icon::load(&item(name), group_icon::SOURCE_SIZE)).collect();
            group_icon::write(&path, &images).unwrap();
        });
        std::fs::read(path).unwrap()
    }

    fn move_first(bench: &mut Bench, session: &Entity<Session>, to: usize) {
        bench.cx.update(|cx| {
            session.update(cx, |session, cx| {
                assert!(session.move_item(0, to, cx));
                assert!(session.save_now(cx));
            })
        });
    }

    #[gpui_kit::test]
    fn order_restored_after_a_change_elsewhere_is_drawn_again(cx: &mut TestAppContext) {
        let mut bench = Bench::new(cx, Some(&content(["乙", "甲", "丙", "丁"])));
        let (file, drawn) = (bench.files.groups.clone(), bench.files.icons.join("dev.ico"));
        let (first, second) = (icon(&bench, ["甲", "乙", "丙", "丁"]), icon(&bench, ["乙", "甲", "丙", "丁"]));
        assert!(first != second);
        let session = bench.open();
        move_first(&mut bench, &session, 1);
        bench.built(&session);
        assert!(std::fs::read(&drawn).unwrap() == first);

        // 常駐程式改了順序並重畫。
        std::fs::write(&file, content(["乙", "甲", "丙", "丁"])).unwrap();
        std::fs::write(&drawn, &second).unwrap();
        bench.cx.update(|cx| session.update(cx, Session::check_file));
        move_first(&mut bench, &session, 1);
        bench.built(&session);
        assert!(std::fs::read(&drawn).unwrap() == first);
    }

    #[gpui_kit::test]
    fn queued_rebuild_uses_what_the_resident_saved_later(cx: &mut TestAppContext) {
        let mut bench = Bench::new(cx, Some(&content(["甲", "乙", "丙", "丁"])));
        let (file, drawn) = (bench.files.groups.clone(), bench.files.icons.join("dev.ico"));
        let session = bench.open();
        let held = rebuild_lock::Held::wait(&file, Duration::from_secs(5)).unwrap();
        move_first(&mut bench, &session, 1);
        let latest = ["丁", "丙", "乙", "甲"];
        std::fs::write(&file, content(latest)).unwrap();
        assert!(!drawn.exists());
        drop(held);
        bench.built(&session);
        assert!(std::fs::read(&drawn).unwrap() == icon(&bench, latest));
    }
}
