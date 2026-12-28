//! 在背景重建群組的捷徑與圖示，開始功能表的捷徑也一起更新；設定捷徑的名稱也在這裡換。

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures::channel::oneshot::Receiver;
use taskbarpop_core::config::Group;
use taskbarpop_shell::shortcuts::{self, Keep, Written};
use taskbarpop_shell::{app_catalog, custom_icons};

use crate::files::Files;
use crate::worker::Worker;

struct Work {
    groups: Vec<Group>,
    icons_changed: bool,
    /// 這次要放進開始功能表的群組。
    pins: Vec<String>,
}

#[derive(Default)]
struct Inner {
    next: Option<Work>,
    /// 已經存檔的所有群組；設定檔有錯時是 None。
    groups: Option<Vec<Group>>,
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
    inner: Arc<Mutex<Inner>>,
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
        Self { worker: Worker::start("TaskbarPop 捷徑"), files, inner: Default::default(), background: Default::default() }
    }

    /// groups 是所有群組，還沒放 App 的也要在內。pin 是要釘選的群組，它的捷徑會放進開始功能表。
    pub fn update(&self, groups: Vec<Group>, icons_changed: bool, pin: Option<&str>) -> Receiver<io::Result<()>> {
        // 連續改名時，還沒開始做的那一次直接換成最新的。
        {
            let mut inner = lock(&self.inner);
            let before = inner.next.take();
            let icons_changed = icons_changed || before.as_ref().is_some_and(|work| work.icons_changed);
            let mut pins = before.map(|work| work.pins).unwrap_or_default();
            pins.extend(pin.map(str::to_string));
            inner.groups = Some(groups.clone());
            inner.next = Some(Work { groups, icons_changed, pins });
        }
        let (files, inner, background) = (self.files.clone(), self.inner.clone(), self.background.clone());
        self.worker.run(move || {
            let mut background = lock(&background);
            let next = lock(&inner).next.take();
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
    /// groups 是已經存檔的所有群組；設定檔有錯時是 None，這時不能動群組的捷徑。
    pub fn rename_settings(&self, groups: Option<Vec<Group>>) -> Receiver<io::Result<()>> {
        lock(&self.inner).groups = groups;
        let (files, inner, background) = (self.files.clone(), self.inner.clone(), self.background.clone());
        self.worker.run(move || {
            let rename = || shortcuts::rename_settings(&files.shortcuts, &files.exe).map(drop);
            rename().or_else(|error| {
                // 可能是舊版的群組捷徑占用了這個名稱，重建群組捷徑就會讓出來。不是的話，下面會再失敗一次。
                // 等待時可能又存了檔，用舊的重建會蓋掉後來的結果，所以現在才讀。
                let Some(groups) = lock(&inner).groups.clone() else { return Err(error) };
                lock(&background).rebuild(&files, &Work { groups, icons_changed: false, pins: Vec::new() })?;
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
        let (empty, used): (Vec<_>, Vec<_>) = work.groups.iter().cloned().partition(|g| g.items.is_empty());
        let keep = Keep { empty: &empty, remove_old: true };
        let written = shortcuts::rebuild(&used, keep, &files.exe, &files.shortcuts, &files.icons)?;
        if let Some(folder) = &files.start_menu {
            self.update_start_menu(folder, files, work, &written, keep)?;
        }
        if work.icons_changed {
            app_catalog::refresh_icons();
        }
        Ok(())
    }

    fn update_start_menu(&mut self, folder: &Path, files: &Files, work: &Work, written: &Written, keep: Keep) -> io::Result<()> {
        let before = shortcuts::group_ids(folder)?;
        // 因為群組刪除而移除的先記著，復原群組時才補得回來。
        self.removed.extend(before.iter().filter(|id| !work.groups.iter().any(|g| g.id == **id)).cloned());
        // 先記下來，中途失敗時才知道要收回哪些。
        self.placed.extend(work.pins.iter().filter(|id| written.contains_key(*id) && !before.contains(*id)).cloned());
        let add: Vec<String> = work.pins.iter().chain(&self.removed).cloned().collect();
        shortcuts::update_start_menu(folder, written, keep, &files.exe, &files.icons, &add)?;
        self.removed.retain(|id| !written.contains_key(id));
        Ok(())
    }
}

/// 剩下的時間；已經過了就是 0。
pub fn left(total: Duration, since: Instant) -> Duration {
    total.saturating_sub(since.elapsed())
}
