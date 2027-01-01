//! 解除安裝前清掉 TaskbarPop 自己產生的東西。
//! 群組、設定、備份、自訂的圖片與使用者放進來的檔案都留著，執行檔由安裝工具刪除。

use std::io;
use std::path::{Path, PathBuf};

use taskbarpop_core::paths;
use taskbarpop_pop::raster::Bitmap;

use crate::auto_start::{self, AutoStart};
use crate::shortcuts::remove_if_empty;
use crate::update_files::UpdateFiles;
use crate::{error_log, folders, group_icon, image_file, shortcuts};

// 和 group_icon 畫的底板與邊相同；那邊改了顏色，測試會失敗。舊的顏色要留著，才認得舊版產生的圖示。
const PLATE: u32 = 0xFF2C2C2C;
const EDGE: u32 = 0xFF4A4A4A;

pub struct Places {
    /// 要解除安裝的執行檔，指向別的位置的捷徑與啟動項目都不動。
    pub exe: PathBuf,
    pub shortcuts: PathBuf,
    pub icons: PathBuf,
    /// 捷徑還沒重建完的記號。
    pub pending: PathBuf,
    pub updates: UpdateFiles,
    /// None 時不碰開始功能表。
    pub start_menu: Option<PathBuf>,
    pub desktop: PathBuf,
    /// None 時不碰開機自動啟動。
    pub auto_start: Option<AutoStart>,
}

impl Places {
    pub fn for_current_user(exe: &Path) -> Self {
        Self {
            exe: exe.into(),
            shortcuts: paths::shortcuts_folder(),
            icons: paths::icons_folder(),
            pending: paths::pending_file(&paths::groups_file()),
            updates: UpdateFiles::for_current_user(),
            start_menu: folders::start_menu(),
            desktop: folders::desktop(),
            auto_start: auto_start::can_change().then(|| AutoStart::for_current_user(exe)),
        }
    }
}

/// 要在 STA 執行緒呼叫；不顯示訊息，問題都寫進 error.log。
/// 回傳程式的結束碼：1 只代表程式結束不了，這時什麼都沒有移除；有東西清不掉時仍然是 0。
/// exit 請執行中的程式結束，等到真的結束才回來；結束不了時回 false。
pub fn run(exit: impl FnOnce() -> io::Result<bool>, exe: &Path) -> i32 {
    remove(exit, &Places::for_current_user(exe), &mut |problem| error_log::write(problem))
}

// 先請程式結束才移除，否則執行中的程式可能又產生捷徑。問不到程式有沒有在執行，也當成結束不了。
fn remove(exit: impl FnOnce() -> io::Result<bool>, places: &Places, log: &mut dyn FnMut(String)) -> i32 {
    match exit() {
        Ok(true) => {}
        Ok(false) => {
            log("TaskbarPop 沒有結束，所以什麼都沒有移除。".into());
            return 1;
        }
        Err(error) => {
            log(error.to_string());
            return 1;
        }
    }
    let exe = &places.exe;
    // 其中一樣清不掉時，其他的照樣要清。
    let results = [
        places.auto_start.as_ref().map_or(Ok(()), AutoStart::remove_own),
        shortcuts::remove_own(&places.shortcuts, exe, log),
        places.start_menu.as_ref().map_or(Ok(()), |folder| shortcuts::remove_own(folder, exe, log)),
        shortcuts::remove_from_desktop(&places.desktop, exe),
        remove_files(&places.icons, group_icons(&places.icons, log), log),
        remove_if_exists(&places.pending),
        places.updates.own().and_then(|own| remove_files(&places.updates.folder, own, log)),
    ];
    for error in results.into_iter().filter_map(Result::err) {
        log(error.to_string());
    }
    0
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn remove_files(folder: &Path, files: Vec<PathBuf>, log: &mut dyn FnMut(String)) -> io::Result<()> {
    for path in files {
        if let Err(error) = std::fs::remove_file(&path) {
            log(format!("{}: {error}", path.display()));
        }
    }
    remove_if_empty(folder)
}

fn group_icons(folder: &Path, log: &mut dyn FnMut(String)) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
    let icons = files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico")));
    icons
        .filter(|path| match std::fs::read(path) {
            Ok(content) => is_group_icon(&content),
            Err(error) => {
                log(format!("{}: {error}", path.display()));
                false
            }
        })
        .collect()
}

/// 內容是 group_icon 產生的：最後面有它的記號；舊版的沒有記號，要尺寸相同，而且最大的那一張有深色底板和它的邊。
/// 看檔名分不出來：刪掉的群組會留下圖示，使用者也可能放了自己的 .ico。只看尺寸也不夠，很多圖示都是這幾種。
fn is_group_icon(content: &[u8]) -> bool {
    if group_icon::is_marked(content) {
        return true;
    }
    // 不是圖示，或是壞掉的檔案：一律當成使用者的。
    let Ok(mut frames) = image_file::decode_all(content) else { return false };
    frames.sort_by_key(|frame: &Bitmap| std::cmp::Reverse(frame.width));
    if !frames.iter().map(|f| f.width).eq(group_icon::SIZES) {
        return false;
    }
    // 上緣中間：第一格是邊，往下兩格是底板，四個 App 的圖示都碰不到這裡。
    let largest = &frames[0];
    largest.at(largest.width / 2, 0) == EDGE && largest.at(largest.width / 2, 2) == PLATE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use crate::image_file::tests::solid;
    use crate::registry::{self, tests::TestKey};
    use crate::testing::without_home;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;
    use taskbarpop_core::config::{Config, Group, Item};
    use taskbarpop_core::safe_file::Patience;
    use taskbarpop_core::testing::TempFolder;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    struct Place {
        temp: TempFolder,
        key: TestKey,
        errors: Vec<String>,
    }

    impl Place {
        fn run(test: impl FnOnce(&mut Place) + Send) {
            let _home = without_home();
            in_sta(|| {
                let mut place = Self { temp: TempFolder::new(), key: TestKey::new(), errors: Vec::new() };
                place.install();
                test(&mut place);
            });
        }
        fn exe(&self) -> PathBuf {
            self.temp.file("app").join("TaskbarPop.exe")
        }
        fn other_exe(&self) -> PathBuf {
            self.temp.file("other").join("TaskbarPop.exe")
        }
        fn auto_start(&self, exe: &Path) -> AutoStart {
            AutoStart::new(&format!(r"{}\Run", self.key.0), &format!(r"{}\Approved", self.key.0), exe)
        }
        fn places(&self) -> Places {
            Places {
                exe: self.exe(),
                shortcuts: self.temp.file("shortcuts"),
                icons: self.temp.file("icons"),
                pending: self.temp.file("shortcuts.pending"),
                updates: UpdateFiles::new(self.temp.file("updates"), self.temp.file("app-old")),
                start_menu: Some(self.temp.file("start")),
                desktop: self.temp.file("desktop"),
                auto_start: Some(self.auto_start(&self.exe())),
            }
        }
        fn install(&self) {
            let items = vec![Item::app("檔案總管", "Microsoft.Windows.Explorer")];
            let groups = vec![Group { id: "dev".into(), name: "開發".into(), items, icon: None }];
            let (p, exe) = (self.places(), self.exe());
            let (config, patience) = (Config { groups, ..Default::default() }, Patience::new(Duration::ZERO));
            let places =
                shortcuts::Places { exe: exe.clone(), shortcuts: p.shortcuts.clone(), icons: p.icons, start_menu: p.start_menu };
            shortcuts::rebuild_groups(&config, &places, &patience, |_, _| vec!["dev".into()]).unwrap();
            shortcuts::write_settings(&p.shortcuts, &exe).unwrap();
            shortcuts::write_desktop(&p.desktop, &exe).unwrap();
            self.auto_start(&exe).turn_on().unwrap();
        }
        fn uninstall(&mut self) -> i32 {
            let places = self.places();
            remove(|| Ok(true), &places, &mut |problem| self.errors.push(problem))
        }
        fn command(&self) -> Option<String> {
            registry::read_text(HKEY_CURRENT_USER, &self.auto_start(&self.exe()).run_key, auto_start::VALUE_NAME).unwrap()
        }
        fn names(&self, folder: &str) -> Vec<String> {
            names(&self.temp.file(folder))
        }
        fn assert_nothing_removed(&self) {
            assert_eq!(self.names("shortcuts"), ["TaskbarPop 設定.lnk", "開發.lnk"]);
            assert_eq!(self.names("start"), ["開發.lnk"]);
            assert_eq!(self.names("desktop").len(), 1);
            assert_eq!(self.names("icons"), ["dev.ico"]);
            assert_eq!(self.command().unwrap(), format!("\"{}\" --background", self.exe().display()));
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// 開著的時候別人不能刪。
    fn hold(path: &Path) -> std::fs::File {
        std::fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap()
    }

    #[test]
    fn everything_it_made_is_removed() {
        Place::run(|place| {
            let icons = place.temp.file("icons");
            // 群組刪除後留下的圖示、用自己的圖片做的，以及 1.2.0 以前最後面沒有記號的。
            std::fs::copy(icons.join("dev.ico"), icons.join("deleted.ico")).unwrap();
            group_icon::write_custom(&icons.join("own.ico"), &solid(0xFFFF0000, 64)).unwrap();
            let content = std::fs::read(icons.join("dev.ico")).unwrap();
            std::fs::write(icons.join("old.ico"), &content[..content.len() - 1]).unwrap();
            std::fs::create_dir(place.temp.file("updates")).unwrap();
            std::fs::write(place.temp.file("shortcuts.pending"), "還沒做完").unwrap();
            for name in ["TaskbarPop-Setup-1.1.0.exe", "state.json", "install.log"] {
                std::fs::write(place.temp.file("updates").join(name), name).unwrap();
            }
            for _ in 0..2 {
                assert_eq!((place.uninstall(), place.errors.as_slice()), (0, [].as_slice()));
                // 桌面資料夾不是我們的，空了也留著。
                assert_eq!(names(place.temp.path()), ["desktop"]);
                assert!(place.names("desktop").is_empty() && place.command().is_none());
            }
        });
    }

    #[test]
    fn files_of_the_user_and_of_another_copy_stay() {
        Place::run(|place| {
            let notepad = PathBuf::from(std::env::var("SystemRoot").unwrap()).join(r"System32\notepad.exe");
            place.auto_start(&place.other_exe()).turn_on().unwrap();
            for folder in ["shortcuts", "start"].map(|name| place.temp.file(name)) {
                shortcuts::write(&folder.join("另一份.lnk"), "dev", &place.other_exe(), Path::new("")).unwrap();
                shortcuts::write(&folder.join("記事本.lnk"), "dev", &notepad, Path::new("")).unwrap();
                std::fs::write(folder.join("筆記.txt"), "keep").unwrap();
            }
            // 使用者自己從 shortcuts 複製過去的，也指向這個執行檔。
            let desktop = place.temp.file("desktop");
            shortcuts::write(&desktop.join("開發.lnk"), "dev", &place.exe(), Path::new("")).unwrap();
            shortcuts::write_desktop(&desktop, &place.other_exe()).unwrap();
            let icons = place.temp.file("icons");
            std::fs::write(icons.join("short.ico"), "mine").unwrap();
            // 尺寸相同，但不是我們畫的。
            group_icon::write_custom(&icons.join("chat.ico"), &solid(0xFFFF0000, 64)).unwrap();
            let content = std::fs::read(icons.join("chat.ico")).unwrap();
            std::fs::write(icons.join("chat.ico"), &content[..content.len() - 1]).unwrap();
            std::fs::create_dir(place.temp.file("updates")).unwrap();
            std::fs::write(place.temp.file("updates").join("note.txt"), "mine").unwrap();

            assert_eq!((place.uninstall(), place.errors.as_slice()), (0, [].as_slice()));

            for folder in ["shortcuts", "start"] {
                assert_eq!(place.names(folder), ["另一份.lnk", "筆記.txt", "記事本.lnk"]);
            }
            assert_eq!(place.names("desktop").len(), 2);
            assert_eq!(place.names("icons"), ["chat.ico", "short.ico"]);
            assert_eq!(place.names("updates"), ["note.txt"]);
            assert!(place.command().unwrap().contains(r"\other\"));
        });
    }

    #[test]
    fn the_program_exits_before_anything_is_removed() {
        Place::run(|place| {
            let places = place.places();
            let mut errors = Vec::new();
            let mut log = |problem| errors.push(problem);
            assert_eq!(remove(|| Ok(false), &places, &mut log), 1);
            assert_eq!(remove(|| Err(io::Error::other("用系統管理員身分在執行")), &places, &mut log), 1);
            place.assert_nothing_removed();
            let check = || {
                place.assert_nothing_removed();
                Ok(true)
            };
            assert_eq!(remove(check, &places, &mut log), 0);
            assert!(!places.shortcuts.exists());
            assert_eq!(errors, ["TaskbarPop 沒有結束，所以什麼都沒有移除。", "用系統管理員身分在執行"]);
        });
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        Place::run(|place| {
            // 依處理的順序，刪不掉的是第一個。
            let held = [place.temp.file("shortcuts").join("TaskbarPop 設定.lnk"), place.temp.file("icons").join("dev.ico")];
            std::fs::copy(&held[1], place.temp.file("icons").join("later.ico")).unwrap();
            let files = held.each_ref().map(|path| hold(path));
            assert_eq!(place.uninstall(), 0);
            assert_eq!(place.errors.len(), 2);
            assert_eq!(place.names("shortcuts"), ["TaskbarPop 設定.lnk"]);
            assert_eq!(place.names("icons"), ["dev.ico"]);
            assert!(!place.temp.file("start").exists() && place.command().is_none());
            // 放開之後再清一次，就什麼都不剩。
            drop(files);
            place.uninstall();
            assert_eq!(place.errors.len(), 2);
            assert_eq!(names(place.temp.path()), ["desktop"]);
        });
    }

    #[test]
    fn start_menu_and_auto_start_are_left_alone_without_a_place() {
        Place::run(|place| {
            let places = Places { start_menu: None, auto_start: None, ..place.places() };
            assert_eq!(remove(|| Ok(true), &places, &mut |problem| panic!("{problem}")), 0);
            assert_eq!(place.names("start"), ["開發.lnk"]);
            assert!(place.command().is_some() && !places.shortcuts.exists());
        });
    }

    #[test]
    fn desktop_file_that_is_not_a_shortcut_stays() {
        Place::run(|place| {
            let file = std::fs::read_dir(place.temp.file("desktop")).unwrap().next().unwrap().unwrap().path();
            std::fs::write(&file, "mine").unwrap();
            place.uninstall();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
        });
    }
}
