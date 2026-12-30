//! 產生與讀回群組與設定視窗的捷徑。捷徑是 STA 元件，請在 STA 執行緒呼叫。

use std::collections::{HashMap, HashSet};
use std::io;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};

use taskbarpop_core::config::{Config, Group};
use taskbarpop_core::json::same_text;
use taskbarpop_core::language::Language;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::{file_names, paths};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows_core::{GUID, HSTRING, Interface};

use crate::com::{text_in, to_io};
use crate::{custom_icons, group_icon, shell_icon};

pub const EXE_NAME: &str = "TaskbarPop.exe";
const SETTINGS_ARGUMENT: &str = "--settings";
const GROUP_ARGUMENT: &str = "--group ";

pub(crate) const APP_USER_MODEL_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    pub target: String,
    pub arguments: String,
    pub folder: String,
    /// 空的代表用執行檔的圖示。
    pub icon: String,
    pub app_id: Option<String>,
}

/// 每種語言的設定捷徑名稱，不含副檔名。
fn settings_names() -> impl Iterator<Item = String> {
    Language::ALL.into_iter().map(|language| Texts(language).settings_title())
}

pub fn app_id_for(group: &str) -> String {
    format!("{}.Group.{group}", paths::PROGRAM)
}

pub fn settings_app_id() -> String {
    format!("{}.Settings", paths::PROGRAM)
}

/// 已經放在資料夾裡的群組捷徑，用群組 id 找路徑。
pub type Written = HashMap<String, PathBuf>;

/// 這次更新時哪些群組的捷徑不能覆寫或移除。
#[derive(Clone, Copy)]
pub struct Keep<'a> {
    /// 還沒放 App 的群組：不產生捷徑，但是已經有的留著不動。
    pub empty: &'a [Group],
    /// 移除群組已不存在或已改名的舊捷徑；設定檔有錯時要是 false，少掉的群組可能只是打錯字。
    pub remove_old: bool,
}

impl Keep<'_> {
    fn keeps(&self, known: &HashSet<&str>, id: &str) -> bool {
        if self.remove_old { self.empty.iter().any(|g| g.id == id) } else { !known.contains(id) }
    }
}

/// 為每個群組產生圖示與捷徑。
pub fn rebuild(groups: &[Group], keep: Keep, exe: &Path, folder: &Path, icons: &Path) -> io::Result<Written> {
    std::fs::create_dir_all(folder)?;
    let known: HashSet<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    let is_kept = |id: &str| keep.keeps(&known, id);
    let mut written = Written::new();
    for (group, name) in groups.iter().zip(file_names::for_groups(groups)) {
        let icon = icons.join(format!("{}.ico", group.id));
        if let Some(custom) = custom_icons::load(group.icon.as_deref(), custom_icons::SIDE) {
            group_icon::write_custom(&icon, &custom)?;
        } else {
            let images: Vec<_> = group.items.iter().take(4).map(|i| shell_icon::load(i, group_icon::SOURCE_SIZE)).collect();
            group_icon::write(&icon, &images)?;
        }
        let path = available_path(folder, &name, &group.id, &is_kept)?;
        write(&path, &group.id, exe, &icon)?;
        written.insert(group.id.clone(), path);
    }
    if keep.remove_old {
        remove_old(folder, &written, &is_kept)?;
    }
    Ok(written)
}

/// 更新開始功能表的群組捷徑，讓名稱與內容和 shortcuts（rebuild 的結果）裡的相同。
/// 只處理已經在那裡的群組，以及 add 指定的群組。沒有捷徑剩下時連資料夾一起移除。
pub fn update_start_menu(folder: &Path, shortcuts: &Written, keep: Keep, exe: &Path, icons: &Path, add: &[String]) -> io::Result<()> {
    let known: HashSet<&str> = shortcuts.keys().map(String::as_str).collect();
    let is_kept = |id: &str| keep.keeps(&known, id);
    let mut wanted = group_ids(folder)?;
    wanted.extend(add.iter().cloned());
    let mut written = Written::new();
    for id in wanted {
        let Some(shortcut) = shortcuts.get(&id) else { continue };
        std::fs::create_dir_all(folder)?;
        let name = shortcut.file_stem().unwrap_or_default().to_string_lossy();
        let path = available_path(folder, &name, &id, &is_kept)?;
        write(&path, &id, exe, &icons.join(format!("{id}.ico")))?;
        written.insert(id, path);
    }
    if keep.remove_old {
        remove_old(folder, &written, &is_kept)?;
    }
    remove_if_empty(folder)
}

/// 群組捷徑的位置。start_menu 是 None 時不碰開始功能表。
#[derive(Clone, Debug)]
pub struct Places {
    pub exe: PathBuf,
    pub shortcuts: PathBuf,
    pub icons: PathBuf,
    pub start_menu: Option<PathBuf>,
}

/// 照設定檔重建所有群組的捷徑與圖示，開始功能表裡已經有的也更新；不碰設定視窗的捷徑。
pub fn rebuild_groups(config: &Config, places: &Places) -> io::Result<Written> {
    // 設定有錯時，少掉的群組可能只是打錯字，舊捷徑先留著。
    let keep = Keep { empty: &config.empty_groups, remove_old: config.errors.is_empty() };
    let written = rebuild(&config.groups, keep, &places.exe, &places.shortcuts, &places.icons)?;
    if let Some(folder) = &places.start_menu {
        update_start_menu(folder, &written, keep, &places.exe, &places.icons, &[])?;
    }
    Ok(written)
}

/// 把一個群組的捷徑從開始功能表移除，別的檔案不動。
pub fn remove_from_start_menu(folder: &Path, group: &str) -> io::Result<()> {
    for (path, id) in own_groups(folder)? {
        if id == group {
            std::fs::remove_file(path)?;
        }
    }
    remove_if_empty(folder)
}

/// 解除安裝時用：移除所有指向 exe 的群組與設定捷徑，沒有東西剩下時連資料夾一起移除。
/// 目標是別的位置的、或使用者自己的檔案都不動。其中一個刪不掉時記下原因，其他的照樣要刪。
pub fn remove_own(folder: &Path, exe: &Path, log: &mut dyn FnMut(String)) -> io::Result<()> {
    for path in links(folder)? {
        if (own_group_id(&path).is_some() || is_settings(&path)) && points_to(&path, exe)
            && let Err(error) = std::fs::remove_file(&path)
        {
            log(format!("{}: {error}", path.display()));
        }
    }
    remove_if_empty(folder)
}

// 和安裝檔放在開始功能表的那一個相同，不跟著語言。
fn desktop_file(desktop: &Path) -> PathBuf {
    desktop.join(format!("{}.lnk", paths::PROGRAM))
}

/// 在桌面放一個打開 TaskbarPop 的捷徑。同名的檔案指向別的程式就算失敗，不覆寫。
pub fn write_desktop(desktop: &Path, exe: &Path) -> io::Result<()> {
    std::fs::create_dir_all(desktop)?;
    let path = desktop_file(desktop);
    if path.exists() && own_arguments(&path).is_none() {
        return Err(already_taken(&path));
    }
    save(&path, exe, "", Path::new(""), &settings_app_id())
}

/// 指向別的位置時不動。桌面的其他檔案與桌面資料夾本身也都不動。
pub fn remove_from_desktop(desktop: &Path, exe: &Path) -> io::Result<()> {
    let path = desktop_file(desktop);
    if path.exists() && own_arguments(&path).is_some() && points_to(&path, exe) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn points_to(path: &Path, exe: &Path) -> bool {
    read(path).is_ok_and(|shortcut| same_text(&shortcut.target, &exe.to_string_lossy()))
}

/// 群組捷徑的路徑，不管檔名。
pub fn find(folder: &Path, group: &str) -> io::Result<Option<PathBuf>> {
    Ok(own_groups(folder)?.into_iter().find(|(_, id)| id == group).map(|(path, _)| path))
}

/// 資料夾裡有 TaskbarPop 產生的捷徑的群組，不管檔名；資料夾不存在時是空的。
pub fn group_ids(folder: &Path) -> io::Result<HashSet<String>> {
    Ok(own_groups(folder)?.into_iter().map(|(_, id)| id).collect())
}

/// 產生打開設定視窗的捷徑，檔名用目前的語言，再移除其他語言名稱的；回傳路徑。
/// 同名的檔案不是設定捷徑就算失敗，原本的都留著。
pub fn write_settings(folder: &Path, exe: &Path) -> io::Result<PathBuf> {
    let name = Texts::current().settings_title();
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{name}.lnk"));
    if path.exists() && !is_settings(&path) {
        return Err(already_taken(&path));
    }
    save(&path, exe, SETTINGS_ARGUMENT, Path::new(""), &settings_app_id())?;
    // 新的寫好才移除，失敗時至少還有一個可以用。
    for other in other_settings(folder, &name) {
        std::fs::remove_file(other)?;
    }
    Ok(path)
}

/// 設定捷徑的檔名不是目前的語言時改名，回傳有沒有改。沒有找到其他語言名稱的就什麼都不做：使用者可能自己刪掉了。
/// 群組占用新名稱時要先呼叫 rebuild 把名稱讓出來。
pub fn rename_settings(folder: &Path, exe: &Path) -> io::Result<bool> {
    let found = !other_settings(folder, &Texts::current().settings_title()).is_empty();
    if found {
        write_settings(folder, exe)?;
    }
    Ok(found)
}

/// 檔名是其他語言的設定捷徑。
fn other_settings(folder: &Path, name: &str) -> Vec<PathBuf> {
    let others = settings_names().filter(|other| other != name).map(|other| folder.join(format!("{other}.lnk")));
    let mut found: Vec<PathBuf> = others.filter(|path| is_settings(path)).collect();
    found.dedup();
    found
}

/// 群組的捷徑。
pub fn write(path: &Path, group: &str, exe: &Path, icon: &Path) -> io::Result<()> {
    save(path, exe, &format!("{GROUP_ARGUMENT}{group}"), icon, &app_id_for(group))
}

fn save(path: &Path, exe: &Path, arguments: &str, icon: &Path, app_id: &str) -> io::Result<()> {
    let save = || unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetArguments(&HSTRING::from(arguments))?;
        link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(Path::new("")).as_os_str()))?;
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&APP_USER_MODEL_ID, &text_value(app_id)?)?;
        store.Commit()?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(path.as_os_str()), true)
    };
    save().map_err(to_io)
}

/// 工作列只認得 VT_LPWSTR；丟掉時會自己釋放字串。
pub(crate) fn text_value(text: &str) -> windows_core::Result<PROPVARIANT> {
    let copy = unsafe { SHStrDupW(&HSTRING::from(text)) }?;
    Ok(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                Anonymous: PROPVARIANT_0_0_0 { pwszVal: copy },
                ..Default::default()
            }),
        },
    })
}

pub(crate) fn text_of(value: &PROPVARIANT) -> Option<String> {
    unsafe {
        let value = &value.Anonymous.Anonymous;
        (value.vt == VT_LPWSTR).then(|| String::from_utf16_lossy(value.Anonymous.pwszVal.as_wide()))
    }
}

pub fn read(path: &Path) -> io::Result<Shortcut> {
    let read = || unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        let mut buffer = [0u16; 1024];
        let mut text = |get: &dyn Fn(&mut [u16]) -> windows_core::Result<()>| {
            buffer.fill(0);
            get(&mut buffer).map(|_| text_in(&buffer))
        };
        Ok(Shortcut {
            target: text(&|b| link.GetPath(b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32))?,
            arguments: text(&|b| link.GetArguments(b))?,
            folder: text(&|b| link.GetWorkingDirectory(b))?,
            icon: text(&|b| link.GetIconLocation(b, &mut 0))?,
            app_id: text_of(&link.cast::<IPropertyStore>()?.GetValue(&APP_USER_MODEL_ID)?),
        })
    };
    read().map_err(to_io)
}

// 同名的檔案若是使用者自己放的，或屬於還沒放 App 的群組，就不能蓋掉；設定捷徑的名稱不管哪種語言也都要讓出來。改用加上 id 的檔名。
fn available_path(folder: &Path, name: &str, group: &str, is_kept: &dyn Fn(&str) -> bool) -> io::Result<PathBuf> {
    for candidate in [name.to_string(), format!("{name} ({group})")] {
        if settings_names().any(|taken| same_text(&taken, &candidate)) {
            continue;
        }
        let path = folder.join(format!("{candidate}.lnk"));
        if !path.exists() || own_group_id(&path).is_some_and(|owner| !is_kept(&owner)) {
            return Ok(path);
        }
    }
    Err(already_taken(&folder.join(format!("{name}.lnk"))))
}

fn already_taken(path: &Path) -> io::Error {
    io::Error::other(Texts::current().shortcut_name_taken(&path.to_string_lossy()))
}

fn links(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let files = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        files => files?,
    };
    let mut links = Vec::new();
    for file in files {
        let path = file?.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            links.push(path);
        }
    }
    links.sort();
    Ok(links)
}

fn own_groups(folder: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    Ok(links(folder)?.into_iter().filter_map(|path| own_group_id(&path).map(|id| (path, id))).collect())
}

/// 移除群組已不存在或已改名的舊捷徑。
fn remove_old(folder: &Path, written: &Written, is_kept: &dyn Fn(&str) -> bool) -> io::Result<()> {
    for (path, id) in own_groups(folder)? {
        let current = written.get(&id).is_some_and(|new| paths::same_path(new, &path));
        if !is_kept(&id) && !current {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

pub(crate) fn remove_if_empty(folder: &Path) -> io::Result<()> {
    if std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_none()) {
        // 可能正被檔案總管開著。留下空資料夾沒有影響，下次更新時再刪。
        let _ = std::fs::remove_dir(folder);
    }
    Ok(())
}

/// 是 TaskbarPop 產生的群組捷徑時傳回群組 id。
fn own_group_id(path: &Path) -> Option<String> {
    own_arguments(path)?.strip_prefix(GROUP_ARGUMENT).map(|id| id.trim().to_string())
}

/// 群組捷徑與使用者自己的檔案都不算，不能覆寫或移除。
fn is_settings(path: &Path) -> bool {
    path.exists() && own_arguments(path).is_some_and(|arguments| arguments.trim() == SETTINGS_ARGUMENT)
}

/// 捷徑指向 TaskbarPop.exe 時傳回它的參數。讀不懂的檔案一律當成別人的，保留不動。
fn own_arguments(path: &Path) -> Option<String> {
    let shortcut = read(path).ok()?;
    let name = Path::new(&shortcut.target).file_name()?.to_string_lossy().into_owned();
    same_text(&name, EXE_NAME).then_some(shortcut.arguments)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use taskbarpop_core::config::Item;
    use taskbarpop_core::testing::TempFolder;

    struct Place(TempFolder);

    impl Place {
        fn new() -> Self {
            let place = Self(TempFolder::new());
            std::fs::create_dir_all(place.shortcuts()).unwrap();
            place
        }
        fn shortcuts(&self) -> PathBuf {
            self.0.file("shortcuts")
        }
        fn icons(&self) -> PathBuf {
            self.0.file("icons")
        }
        fn exe(&self) -> PathBuf {
            self.0.file("app").join(EXE_NAME)
        }
        fn start(&self) -> PathBuf {
            self.0.file("start")
        }
        fn at(&self, name: &str) -> PathBuf {
            self.shortcuts().join(name)
        }
        fn rebuild_with(&self, groups: &[Group], empty: &[Group], remove_old: bool) -> Written {
            rebuild(groups, Keep { empty, remove_old }, &self.exe(), &self.shortcuts(), &self.icons()).unwrap()
        }
        fn rebuild(&self, groups: &[Group]) -> Written {
            self.rebuild_with(groups, &[], true)
        }
        fn update_start(&self, groups: &[Group], empty: &[Group], add: &[&str], remove_old: bool) {
            let written = self.rebuild_with(groups, empty, remove_old);
            let add: Vec<String> = add.iter().map(|id| id.to_string()).collect();
            update_start_menu(&self.start(), &written, Keep { empty, remove_old }, &self.exe(), &self.icons(), &add).unwrap();
        }
    }

    fn group(id: &str, name: &str) -> Group {
        let items = vec![Item::app("檔案總管", "Microsoft.Windows.Explorer"), Item::path("記事本", &notepad())];
        Group { id: id.into(), name: name.into(), items, icon: None }
    }

    fn empty(id: &str, name: &str) -> Group {
        Group { items: Vec::new(), ..group(id, name) }
    }

    fn notepad() -> String {
        format!(r"{}\System32\notepad.exe", std::env::var("SystemRoot").unwrap())
    }

    #[track_caller]
    fn assert_names(folder: &Path, expected: &[&str]) {
        let mut found: Vec<String> =
            std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        let mut expected = expected.to_vec();
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
    }

    #[test]
    fn each_group_gets_its_own_arguments_and_app_id() {
        in_sta(|| {
            let place = Place::new();
            let written = place.rebuild(&[group("dev", "開發"), group("ai-design", "AI/設計")]);
            assert_eq!((&written["dev"], &written["ai-design"]), (&place.at("開發.lnk"), &place.at("AI_設計.lnk")));
            for id in ["dev", "ai-design"] {
                let expected = Shortcut {
                    target: place.exe().to_str().unwrap().into(),
                    arguments: format!("--group {id}"),
                    folder: place.0.file("app").to_str().unwrap().into(),
                    icon: place.icons().join(format!("{id}.ico")).to_str().unwrap().into(),
                    app_id: Some(app_id_for(id)),
                };
                assert_eq!(read(&written[id]).unwrap(), expected);
            }
            assert!(std::fs::read(place.icons().join("dev.ico")).unwrap().starts_with(&[0, 0, 1, 0, 8, 0]));
        });
    }

    #[test]
    fn only_own_shortcuts_are_removed_or_overwritten() {
        in_sta(|| {
            let place = Place::new();
            place.rebuild(&[group("dev", "開發"), group("chat", "通訊")]);
            write(&place.at("別的程式.lnk"), "chat", Path::new(&notepad()), Path::new("")).unwrap();
            std::fs::write(place.at("壞掉.lnk"), "not a shortcut").unwrap();
            std::fs::write(place.at("筆記.txt"), "keep").unwrap();
            place.rebuild(&[group("dev", "開發")]);
            assert_names(&place.shortcuts(), &["別的程式.lnk", "壞掉.lnk", "筆記.txt", "開發.lnk"]);

            let place = Place::new();
            write(&place.at("開發.lnk"), "dev", Path::new(&notepad()), Path::new("")).unwrap();
            write(&place.at("通訊.lnk"), "chat", Path::new(r"C:\old\TaskbarPop.exe"), Path::new("")).unwrap();
            let written = place.rebuild(&[group("dev", "開發"), group("chat", "通訊")]);
            assert!(same_text(&read(&place.at("開發.lnk")).unwrap().target, &notepad()));
            assert_eq!((&written["dev"], &written["chat"]), (&place.at("開發 (dev).lnk"), &place.at("通訊.lnk")));
            assert_eq!(read(&written["chat"]).unwrap().target, place.exe().to_str().unwrap());
        });
    }

    #[test]
    fn renamed_emptied_and_broken_groups() {
        in_sta(|| {
            let place = Place::new();
            place.rebuild(&[group("dev", "開發"), group("chat", "通訊")]);
            // 設定檔有錯時什麼都不移除。
            place.rebuild_with(&[group("dev", "寫程式")], &[], false);
            assert_names(&place.shortcuts(), &["寫程式.lnk", "通訊.lnk", "開發.lnk"]);
            place.rebuild(&[group("dev", "寫程式"), group("chat", "通訊")]);
            assert_names(&place.shortcuts(), &["寫程式.lnk", "通訊.lnk"]);

            place.rebuild_with(&[group("chat", "通訊")], &[empty("dev", "改過名"), empty("g-1", "新群組")], true);
            assert_names(&place.shortcuts(), &["寫程式.lnk", "通訊.lnk"]);
            // 清空的群組的捷徑不會被同名的群組搶走。
            let written = place.rebuild_with(&[group("g-1", "寫程式")], &[empty("dev", "寫程式")], true);
            assert_eq!(written["g-1"], place.at("寫程式 (g-1).lnk"));
            assert_eq!(read(&place.at("寫程式.lnk")).unwrap().arguments, "--group dev");
        });
    }

    #[test]
    fn shortcut_is_found_by_group_whatever_its_file_name() {
        in_sta(|| {
            let place = Place::new();
            assert_eq!(find(&place.0.file("沒有這個資料夾"), "dev").unwrap(), None);
            place.rebuild(&[group("dev", "開發")]);
            std::fs::rename(place.at("開發.lnk"), place.at("改過檔名.lnk")).unwrap();
            assert_eq!(find(&place.shortcuts(), "dev").unwrap(), Some(place.at("改過檔名.lnk")));
            assert_eq!(find(&place.shortcuts(), "chat").unwrap(), None);
        });
    }

    #[test]
    fn settings_shortcut_survives_and_its_name_is_reserved() {
        in_sta(|| {
            let place = Place::new();
            // 舊版產生的群組捷徑可能已經用了這個名稱。
            write(&place.at("TaskbarPop 設定.lnk"), "dev", &place.exe(), Path::new("")).unwrap();
            let written = place.rebuild(&[group("dev", "taskbarpop 設定")]);
            assert_eq!(written["dev"], place.at("taskbarpop 設定 (dev).lnk"));
            let settings = write_settings(&place.shortcuts(), &place.exe()).unwrap();
            assert_eq!(settings, place.at("TaskbarPop 設定.lnk"));
            place.rebuild(&[]);
            assert_names(&place.shortcuts(), &["TaskbarPop 設定.lnk"]);
            let found = read(&settings).unwrap();
            assert_eq!((found.arguments.as_str(), found.icon.as_str(), found.app_id), ("--settings", "", Some(settings_app_id())));

            std::fs::write(&settings, "mine").unwrap();
            assert!(write_settings(&place.shortcuts(), &place.exe()).is_err());
            assert_eq!(std::fs::read(&settings).unwrap(), b"mine");
        });
    }

    #[test]
    fn settings_shortcut_follows_the_language() {
        in_sta(|| {
            let place = Place::new();
            assert!(!rename_settings(&place.shortcuts(), &place.exe()).unwrap());
            let english = place.at(&format!("{}.lnk", Texts(Language::En).settings_title()));
            save(&english, &place.exe(), SETTINGS_ARGUMENT, Path::new(""), &settings_app_id()).unwrap();
            assert!(rename_settings(&place.shortcuts(), &place.exe()).unwrap());
            assert_names(&place.shortcuts(), &["TaskbarPop 設定.lnk"]);
        });
    }

    #[test]
    fn files_that_only_look_like_the_settings_shortcut_are_not_touched() {
        in_sta(|| {
            let place = Place::new();
            let name = |language| place.at(&format!("{}.lnk", Texts(language).settings_title()));
            // 使用者自己的檔案、群組，以及指定群組的設定捷徑。
            std::fs::write(name(Language::Ja), "mine").unwrap();
            write(&name(Language::De), "dev", &place.exe(), Path::new("")).unwrap();
            save(&name(Language::Fr), &place.exe(), "--settings dev", Path::new(""), &settings_app_id()).unwrap();
            let before: Vec<_> = [Language::Ja, Language::De, Language::Fr].map(|l| std::fs::read(name(l)).unwrap()).into();
            write_settings(&place.shortcuts(), &place.exe()).unwrap();
            assert!(!rename_settings(&place.shortcuts(), &place.exe()).unwrap());
            let after: Vec<_> = [Language::Ja, Language::De, Language::Fr].map(|l| std::fs::read(name(l)).unwrap()).into();
            assert!(before == after);
        });
    }

    #[test]
    fn taken_name_is_left_alone_and_the_old_settings_shortcut_stays() {
        in_sta(|| {
            let place = Place::new();
            let (new, old) = (place.at("TaskbarPop 設定.lnk"), place.at(&format!("{}.lnk", Texts(Language::En).settings_title())));
            save(&old, &place.exe(), SETTINGS_ARGUMENT, Path::new(""), &settings_app_id()).unwrap();
            for taken_by in ["檔案", "群組", "指定群組的設定"] {
                let _ = std::fs::remove_file(&new);
                match taken_by {
                    "檔案" => std::fs::write(&new, "mine").unwrap(),
                    "群組" => write(&new, "dev", &place.exe(), Path::new("")).unwrap(),
                    _ => save(&new, &place.exe(), "--settings dev", Path::new(""), &settings_app_id()).unwrap(),
                }
                let before = (std::fs::read(&new).unwrap(), std::fs::read(&old).unwrap());
                assert!(rename_settings(&place.shortcuts(), &place.exe()).is_err(), "{taken_by}");
                assert!((std::fs::read(&new).unwrap(), std::fs::read(&old).unwrap()) == before, "{taken_by}");
            }
        });
    }

    #[test]
    fn group_never_takes_the_settings_name_of_any_language() {
        in_sta(|| {
            let place = Place::new();
            for language in Language::ALL {
                let title = Texts(language).settings_title().to_uppercase();
                let written = place.rebuild(&[group("dev", &title)]);
                assert_eq!(written["dev"], place.at(&format!("{title} (dev).lnk")));
            }
        });
    }

    #[test]
    fn start_menu_only_has_added_groups_and_follows_them() {
        in_sta(|| {
            let place = Place::new();
            let groups = [group("dev", "開發"), group("chat", "通訊")];
            place.update_start(&groups, &[], &[], true);
            assert!(!place.start().exists());
            place.update_start(&groups, &[], &["dev", "gone"], true);
            place.update_start(&groups, &[], &[], true);
            assert_names(&place.start(), &["開發.lnk"]);
            assert_eq!(read(&place.at("開發.lnk")).unwrap(), read(&place.start().join("開發.lnk")).unwrap());

            place.update_start(&groups, &[], &["chat"], true);
            place.update_start(&[group("dev", "寫程式")], &[empty("chat", "聊天")], &[], true);
            assert_names(&place.start(), &["寫程式.lnk", "通訊.lnk"]);
            // 通訊那一組因為寫錯而讀不到，開發剛好改成它的名稱。
            place.update_start(&[group("dev", "通訊")], &[], &[], false);
            assert_names(&place.start(), &["通訊 (dev).lnk", "通訊.lnk", "寫程式.lnk"]);
            place.update_start(&[], &[], &[], true);
            assert!(!place.start().exists());
        });
    }

    #[test]
    fn foreign_files_in_the_start_menu_stay() {
        in_sta(|| {
            let place = Place::new();
            std::fs::create_dir_all(place.start()).unwrap();
            let foreign = place.start().join("開發.lnk");
            write(&foreign, "dev", Path::new(&notepad()), Path::new("")).unwrap();
            std::fs::write(place.start().join("筆記.txt"), "keep").unwrap();
            let before = std::fs::read(&foreign).unwrap();
            place.update_start(&[group("dev", "開發")], &[], &["dev"], true);
            assert_names(&place.start(), &["開發 (dev).lnk", "開發.lnk", "筆記.txt"]);
            remove_from_start_menu(&place.start(), "dev").unwrap();
            assert_names(&place.start(), &["開發.lnk", "筆記.txt"]);
            assert_eq!(std::fs::read(&foreign).unwrap(), before);
        });
    }

    #[test]
    fn group_icon_uses_the_own_image_or_the_app_images() {
        use crate::image_file::{decode, encode_png, tests::solid};
        let home = crate::testing::TestHome::new();
        in_sta(|| {
            let place = Place::new();
            std::fs::write(home.0.file("red.png"), encode_png(&solid(0xFFFF0000, 64)).unwrap()).unwrap();
            let own = custom_icons::import(&home.0.file("red.png")).unwrap();
            let pixel = |icon: Option<&str>, item_icon: Option<&str>, x| {
                let item = Item { icon: item_icon.map(str::to_string), ..Item::path("App", r"D:\x\1.exe") };
                place.rebuild(&[Group { icon: icon.map(str::to_string), items: vec![item], ..group("dev", "開發") }]);
                decode(&std::fs::read(place.icons().join("dev.ico")).unwrap()).unwrap().at(x, x)
            };
            assert_eq!(pixel(Some(&own), None, 200), 0xFFFF0000);
            assert_eq!(pixel(Some("gone.png"), Some(&own), 76), 0xFFFF0000);
            assert_eq!(pixel(None, Some(&own), 200), 0xFF2C2C2C);
        });
    }
}
