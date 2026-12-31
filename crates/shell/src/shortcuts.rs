//! 產生與讀回群組與設定視窗的捷徑。捷徑是 STA 元件，請在 STA 執行緒呼叫。

use std::collections::{HashMap, HashSet};
use std::io;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};

use taskbarpop_core::config::{Config, Group, Target};
use taskbarpop_core::json::same_text;
use taskbarpop_core::language::Language;
use taskbarpop_core::texts::Texts;
use taskbarpop_core::safe_file::{self, Patience};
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

/// 這次寫好的群組捷徑，用群組 id 找路徑。
pub type Written = HashMap<String, PathBuf>;

/// 會影響捷徑與群組圖示的內容：群組名稱、前四個 App 與自訂的圖示；相同就不用重建。
/// 空群組的捷徑只會留著或刪掉，所以只看 id。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShortcutContent {
    /// id 與名稱。
    names: Vec<(String, String)>,
    icons: Vec<IconContent>,
    empty: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct IconContent {
    group: String,
    own: Option<String>,
    items: Vec<(Target, Option<String>)>,
}

impl ShortcutContent {
    /// groups 照檔案的順序，還沒放 App 的也可以在內。
    pub fn of<'a>(groups: impl IntoIterator<Item = &'a Group>) -> Self {
        let mut content = Self::default();
        for group in groups {
            if group.items.is_empty() {
                content.empty.push(group.id.clone());
                continue;
            }
            content.names.push((group.id.clone(), group.name.clone()));
            let items = group.items.iter().take(4).map(|item| (item.target.clone(), item.icon.clone())).collect();
            content.icons.push(IconContent { group: group.id.clone(), own: group.icon.clone(), items });
        }
        content
    }

    pub fn of_config(config: &Config) -> Self {
        Self::of(config.groups.iter().chain(&config.empty_groups))
    }

    pub fn has_same_icons(&self, other: &Self) -> bool {
        self.icons == other.icons
    }
}

/// 群組捷徑的位置。start_menu 是 None 時不碰開始功能表。
#[derive(Clone, Debug)]
pub struct Places {
    pub exe: PathBuf,
    pub shortcuts: PathBuf,
    pub icons: PathBuf,
    pub start_menu: Option<PathBuf>,
}

/// 照設定檔重建所有群組的捷徑與圖示，再讓開始功能表裡的名稱與內容和它們相同；不碰設定視窗的捷徑。
/// 開始功能表只處理已經在那裡的群組，以及 add 回傳的；add 收到原本在那裡的群組與剛寫好的捷徑。
/// 一個群組失敗時繼續做其他的，最後回第一個錯誤；有任何失敗時舊捷徑都留著，每個群組才至少有一個能用的。
pub fn rebuild_groups(
    config: &Config, places: &Places, patience: &Patience, add: impl FnOnce(&HashSet<String>, &Written) -> Vec<String>,
) -> io::Result<Written> {
    std::fs::create_dir_all(&places.shortcuts)?;
    let mut batch = Batch { config, places, patience, error: None };
    let names = config.groups.iter().zip(file_names::for_groups(&config.groups));
    // 圖示沒有寫成的群組不寫捷徑，原有的也不動。
    let drawn: Vec<(&Group, String)> = names.filter(|(group, _)| batch.draw(group)).collect();
    let written = batch.write_all(&places.shortcuts, &drawn);
    let mut folders = vec![(&places.shortcuts, &written)];
    let in_start_menu = places.start_menu.as_ref().map(|folder| (folder, batch.write_start_menu(folder, &written, add)));
    folders.extend(in_start_menu.as_ref().map(|(folder, written)| (*folder, written)));
    // 設定有錯時，少掉的群組可能只是打錯字，舊捷徑先留著。
    if config.errors.is_empty() {
        batch.remove_old(&folders);
    }
    if let Some(folder) = &places.start_menu {
        remove_if_empty(folder)?;
    }
    batch.error.map_or(Ok(written), Err)
}

/// 一次重建。
struct Batch<'a> {
    config: &'a Config,
    places: &'a Places,
    patience: &'a Patience,
    /// 第一個錯誤。
    error: Option<io::Error>,
}

impl Batch<'_> {
    /// 失敗時記下來，回傳 None。
    fn check<T>(&mut self, result: io::Result<T>) -> Option<T> {
        result.map_err(|error| self.error.get_or_insert(error)).ok()
    }

    fn icon(&self, group: &str) -> PathBuf {
        self.places.icons.join(format!("{group}.ico"))
    }

    /// 產生群組的圖示，回傳有沒有成功。
    fn draw(&mut self, group: &Group) -> bool {
        let content = if let Some(custom) = custom_icons::load(group.icon.as_deref(), custom_icons::SIDE) {
            group_icon::custom_content(&custom)
        } else {
            let images: Vec<_> = group.items.iter().take(4).map(|i| shell_icon::load(i, group_icon::SOURCE_SIZE)).collect();
            group_icon::content(&images)
        };
        let icon = self.icon(&group.id);
        let drawn = content.and_then(|content| self.patience.retry_while_busy(|| safe_file::write_replaceable(&icon, &content)));
        self.check(drawn).is_some()
    }

    /// 在 folder 裡寫好每個群組的捷徑；wanted 是群組與不含副檔名的檔名。
    fn write_all(&mut self, folder: &Path, wanted: &[(&Group, String)]) -> Written {
        let mut written = Written::new();
        // 沒有名稱可以用的，可能等別的群組寫好就讓出來了，所以最後再試一次。
        let blocked: Vec<_> = wanted.iter().filter(|(group, name)| !self.write_one(folder, group, name, &mut written)).collect();
        for (group, name) in blocked {
            if !self.write_one(folder, group, name, &mut written) {
                self.check::<()>(Err(already_taken(&folder.join(format!("{name}.lnk")))));
            }
        }
        // 每一組都有新的捷徑了，暫時加上 id 的才換成正式的檔名。換了一個，另一個的名稱可能才讓出來。
        let mut moved = true;
        while moved && self.error.is_none() {
            moved = false;
            for (group, name) in wanted {
                let now = written[&group.id].clone();
                let better = self.place(folder, &group.id, name, &written).and_then(|place| {
                    let Some(place) = place.filter(|place| !paths::same_path(place, &now)) else { return Ok(None) };
                    self.patience.retry_while_busy(|| std::fs::rename(&now, &place))?;
                    Ok(Some(place))
                });
                if let Some(place) = self.check(better).flatten() {
                    written.insert(group.id.clone(), place);
                    moved = true;
                }
            }
        }
        written
    }

    /// 沒有名稱可以用時回 false；其他的失敗已經記下來了。
    fn write_one(&mut self, folder: &Path, group: &Group, name: &str, written: &mut Written) -> bool {
        let place = self.place(folder, &group.id, name, written);
        let Some(place) = self.check(place) else { return true };
        let Some(path) = place else { return false };
        let icon = self.icon(&group.id);
        let saved = self.patience.retry_while_busy(|| write(&path, &group.id, &self.places.exe, &icon));
        if self.check(saved).is_some() {
            written.insert(group.id.clone(), path);
        }
        true
    }

    /// 群組的捷徑現在可以放在哪裡：正式的檔名，不行時用加上 id 的，都不行時是 None。
    /// 設定捷徑的名稱不管哪種語言都要讓出來。檔案被占用而看不出是誰的時算失敗，不改用另一個檔名。
    fn place(&self, folder: &Path, group: &str, name: &str, written: &Written) -> io::Result<Option<PathBuf>> {
        for candidate in [name.to_string(), format!("{name} ({group})")] {
            if settings_names().any(|taken| same_text(&taken, &candidate)) {
                continue;
            }
            let path = folder.join(format!("{candidate}.lnk"));
            let can_use = match self.owner(&path)? {
                Owner::Nobody => true,
                Owner::Group(owner) => owner == group || self.can_replace(&owner, &path, written),
                Owner::Other => false,
            };
            if can_use {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    /// 可不可以蓋掉 owner 在 path 的捷徑。仍然存在的群組要先在別的檔名寫好新的，才不會一個都沒有。
    fn can_replace(&self, owner: &str, path: &Path, written: &Written) -> bool {
        if self.config.groups.iter().any(|group| group.id == owner) {
            written.get(owner).is_some_and(|new| !paths::same_path(new, path))
        } else {
            self.is_gone(owner)
        }
    }

    /// 群組已經刪掉了。還沒放 App 的不算；設定檔有錯時不能確定，也不算。
    fn is_gone(&self, group: &str) -> bool {
        let known = self.config.groups.iter().chain(&self.config.empty_groups).any(|known| known.id == group);
        !known && self.config.errors.is_empty()
    }

    fn owner(&self, path: &Path) -> io::Result<Owner> {
        self.patience.retry_while_busy(|| if path.exists() { owner_of(read(path)) } else { Ok(Owner::Nobody) })
    }

    fn write_start_menu(
        &mut self, folder: &Path, shortcuts: &Written, add: impl FnOnce(&HashSet<String>, &Written) -> Vec<String>,
    ) -> Written {
        let mut before = HashSet::new();
        let files = links(folder);
        for path in self.check(files).unwrap_or_default() {
            let owner = self.owner(&path);
            if let Some(Owner::Group(id)) = self.check(owner) {
                before.insert(id);
            }
        }
        let added = add(&before, shortcuts);
        let wanted: Vec<(&Group, String)> = self
            .config
            .groups
            .iter()
            .filter(|group| before.contains(&group.id) || added.contains(&group.id))
            .filter_map(|group| Some((group, shortcuts.get(&group.id)?.file_stem()?.to_string_lossy().into_owned())))
            .collect();
        if wanted.is_empty() || self.check(std::fs::create_dir_all(folder)).is_none() {
            return Written::new();
        }
        self.write_all(folder, &wanted)
    }

    /// 移除群組已不存在或已改名的舊捷徑。全部看過、沒有任何失敗才開始刪。
    fn remove_old(&mut self, folders: &[(&PathBuf, &Written)]) {
        let mut old = Vec::new();
        for (folder, written) in folders {
            if self.error.is_some() {
                return;
            }
            let found = self.old_links(folder, written);
            old.extend(self.check(found).unwrap_or_default());
        }
        if self.error.is_some() {
            return;
        }
        for path in old {
            let removed = self.patience.retry_while_busy(|| std::fs::remove_file(&path));
            self.check(removed);
        }
    }

    fn old_links(&self, folder: &Path, written: &Written) -> io::Result<Vec<PathBuf>> {
        let mut old = Vec::new();
        for path in links(folder)? {
            if let Owner::Group(id) = self.owner(&path)? {
                let is_old = written.get(&id).map_or_else(|| self.is_gone(&id), |new| !paths::same_path(new, &path));
                if is_old {
                    old.push(path);
                }
            }
        }
        Ok(old)
    }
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
/// 群組占用新名稱時要先重建群組的捷徑，把名稱讓出來。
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

pub(crate) fn remove_if_empty(folder: &Path) -> io::Result<()> {
    if std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_none()) {
        // 可能正被檔案總管開著。留下空資料夾沒有影響，下次更新時再刪。
        let _ = std::fs::remove_dir(folder);
    }
    Ok(())
}

/// 是 TaskbarPop 產生的群組捷徑時傳回群組 id。
fn own_group_id(path: &Path) -> Option<String> {
    group_in(&own_arguments(path)?)
}

/// 群組捷徑與使用者自己的檔案都不算，不能覆寫或移除。
fn is_settings(path: &Path) -> bool {
    path.exists() && own_arguments(path).is_some_and(|arguments| arguments.trim() == SETTINGS_ARGUMENT)
}

/// 捷徑指向 TaskbarPop.exe 時傳回它的參數。讀不懂的檔案一律當成別人的，保留不動。
fn own_arguments(path: &Path) -> Option<String> {
    arguments_if_own(read(path).ok()?)
}

fn arguments_if_own(shortcut: Shortcut) -> Option<String> {
    let name = Path::new(&shortcut.target).file_name()?.to_string_lossy().into_owned();
    same_text(&name, EXE_NAME).then_some(shortcut.arguments)
}

fn group_in(arguments: &str) -> Option<String> {
    arguments.strip_prefix(GROUP_ARGUMENT).map(|id| id.trim().to_string())
}

/// 一個檔名現在是誰的。
#[derive(Debug, PartialEq)]
enum Owner {
    Nobody,
    Group(String),
    /// 設定捷徑、使用者自己的檔案，或是讀不懂的。
    Other,
}

/// 只有被占用（共用違規、鎖定違規）算錯誤，等一下可能就讀得到。
/// 一直沒有讀取權限的檔案當成別人的，才不會讓每次重建都失敗。
fn owner_of(shortcut: io::Result<Shortcut>) -> io::Result<Owner> {
    match shortcut {
        Err(error) if matches!(error.raw_os_error(), Some(32 | 33)) => Err(error),
        Err(_) => Ok(Owner::Other),
        Ok(shortcut) => Ok(arguments_if_own(shortcut).and_then(|arguments| group_in(&arguments)).map_or(Owner::Other, Owner::Group)),
    }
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
        /// remove_old 是 false 時，當成設定檔有錯。
        fn rebuild_in(&self, start_menu: Option<PathBuf>, groups: &[Group], empty: &[Group], add: &[&str], remove_old: bool) -> Written {
            let errors = if remove_old { Vec::new() } else { vec!["寫錯了".to_string()] };
            let config = Config { groups: groups.to_vec(), empty_groups: empty.to_vec(), errors, ..Default::default() };
            let places = Places { exe: self.exe(), shortcuts: self.shortcuts(), icons: self.icons(), start_menu };
            let add = |_: &HashSet<String>, _: &Written| add.iter().map(|id| id.to_string()).collect();
            rebuild_groups(&config, &places, &Patience::new(std::time::Duration::ZERO), add).unwrap()
        }
        fn rebuild_with(&self, groups: &[Group], empty: &[Group], remove_old: bool) -> Written {
            self.rebuild_in(None, groups, empty, &[], remove_old)
        }
        fn rebuild(&self, groups: &[Group]) -> Written {
            self.rebuild_with(groups, &[], true)
        }
        fn update_start(&self, groups: &[Group], empty: &[Group], add: &[&str], remove_old: bool) {
            self.rebuild_in(Some(self.start()), groups, empty, add, remove_old);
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

    /// 照 groups.json 整批重建，開始功能表裡每一組都有。
    struct Whole(Place);

    impl Whole {
        /// 先照 old 做好一次，再把群組換成 new、留下記號，圖示換成看得出有沒有重做的內容。
        fn new(old: &[(&str, &str)], new: &[(&str, &str)]) -> Self {
            let whole = Self(Place::new());
            whole.set(old);
            for (id, name) in old {
                std::fs::create_dir_all(whole.0.start()).unwrap();
                write(&whole.0.start().join(format!("{name}.lnk")), id, &whole.0.exe(), Path::new("")).unwrap();
            }
            whole.run().unwrap();
            whole.set(new);
            old.iter().for_each(|(id, _)| std::fs::write(whole.icon(id), "舊的").unwrap());
            std::fs::write(whole.pending(), "還沒做完").unwrap();
            whole
        }
        fn set(&self, groups: &[(&str, &str)]) {
            let groups: Vec<Group> = groups.iter().map(|(id, name)| group(id, name)).collect();
            std::fs::write(self.0.0.file("groups.json"), taskbarpop_core::suggestions::file_content(&groups)).unwrap();
        }
        fn icon(&self, id: &str) -> PathBuf {
            self.0.icons().join(format!("{id}.ico"))
        }
        fn pending(&self) -> PathBuf {
            self.0.0.file("shortcuts.pending")
        }
        fn run(&self) -> io::Result<()> {
            let places =
                Places { exe: self.0.exe(), shortcuts: self.0.shortcuts(), icons: self.0.icons(), start_menu: Some(self.0.start()) };
            crate::rebuild_lock::run(&self.0.0.file("groups.json"), |turn| {
                rebuild_groups(turn.config, &places, turn.patience, |_, _| Vec::new()).map(drop)
            })
        }
        /// 每個捷徑的檔名與它的群組，照檔名排序；讀不到的群組是空的。
        fn links(&self, folder: &Path) -> Vec<(String, String)> {
            let name = |path: &Path| path.file_stem().unwrap().to_str().unwrap().to_string();
            let mut found: Vec<_> =
                links(folder).unwrap().iter().map(|path| (name(path), own_group_id(path).unwrap_or_default())).collect();
            found.sort();
            found
        }
        #[track_caller]
        fn assert_links(&self, expected: &[(&str, &str)]) {
            let mut expected: Vec<_> = expected.iter().map(|(name, id)| (name.to_string(), id.to_string())).collect();
            expected.sort();
            for folder in [self.0.shortcuts(), self.0.start()] {
                assert_eq!(self.links(&folder), expected, "{}", folder.display());
            }
        }
        fn is_drawn(&self, id: &str) -> bool {
            std::fs::read(self.icon(id)).unwrap().starts_with(&[0, 0, 1, 0, 8, 0])
        }
        /// 整批成功，而且記號不見了。
        #[track_caller]
        fn assert_done(&self) {
            self.run().unwrap();
            assert!(!self.pending().exists());
        }
        /// 沒有成功，記號還在；原因是檔案被占用。
        #[track_caller]
        fn assert_busy(&self) {
            let code = self.run().unwrap_err().raw_os_error();
            assert!(matches!(code, Some(5 | 32 | 33)), "{code:?}");
            assert_eq!(std::fs::read_to_string(self.pending()).unwrap(), "還沒做完");
        }
    }

    const NOTHING: u32 = 0;
    const READING: u32 = 1;

    /// 開著的時候別人只能做 share 允許的事，都不能刪也不能取代。
    fn hold(path: &Path, share: u32) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(share).open(path).unwrap()
    }

    fn release_soon(file: std::fs::File) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(file);
        });
    }

    #[test]
    fn shortcut_in_use_gives_the_windows_error_code() {
        in_sta(|| {
            let place = Place::new();
            let path = place.at("開發.lnk");
            write(&path, "dev", &place.exe(), Path::new("")).unwrap();
            for share in [NOTHING, READING] {
                let _held = hold(&path, share);
                let code = write(&path, "dev", &place.exe(), Path::new("")).unwrap_err().raw_os_error();
                assert_eq!(code, Some(32), "{share}");
            }
            let _held = hold(&path, NOTHING);
            assert_eq!(read(&path).unwrap_err().raw_os_error(), Some(32));
        });
    }

    #[test]
    fn only_a_file_in_use_counts_as_a_failure_to_read() {
        let failed = |code| owner_of(Err(io::Error::from_raw_os_error(code))).map_err(|error| error.raw_os_error());
        assert_eq!([32, 33].map(failed), [Err(Some(32)), Err(Some(33))]);
        // 沒有權限、已經不在，以及內容不是捷徑。
        assert_eq!([5, 2, windows::Win32::Foundation::E_FAIL.0].map(failed), [Ok(Owner::Other), Ok(Owner::Other), Ok(Owner::Other)]);
        let shortcut = |target: &str, arguments: &str| {
            owner_of(Ok(Shortcut { target: target.into(), arguments: arguments.into(), ..Default::default() })).unwrap()
        };
        assert_eq!(shortcut(r"D:\x\TaskbarPop.exe", "--group dev"), Owner::Group("dev".into()));
        assert_eq!(shortcut(r"D:\x\TaskbarPop.exe", "--settings"), Owner::Other);
        assert_eq!(shortcut(r"D:\x\other.exe", "--group dev"), Owner::Other);
    }

    #[test]
    fn busy_icon_stops_only_its_own_group() {
        in_sta(|| {
            let whole = Whole::new(&[("a", "甲"), ("b", "乙"), ("c", "丙")], &[("a", "甲二"), ("b", "乙二"), ("c", "丙二")]);
            let held = hold(&whole.icon("a"), NOTHING);
            whole.assert_busy();
            whole.assert_links(&[("甲", "a"), ("乙", "b"), ("乙二", "b"), ("丙", "c"), ("丙二", "c")]);
            assert_eq!(["b", "c"].map(|id| whole.is_drawn(id)), [true, true]);
            release_soon(held);
            whole.assert_done();
            whole.assert_links(&[("甲二", "a"), ("乙二", "b"), ("丙二", "c")]);
            assert!(whole.is_drawn("a"));
        });
    }

    #[test]
    fn waiting_for_many_busy_files_is_limited_in_total() {
        in_sta(|| {
            let ids = ["a", "b", "c", "d", "e", "f"];
            let groups = ids.map(|id| (id, id));
            let whole = Whole::new(&groups, &groups);
            for count in [3, 6] {
                let _held = ids[..count].iter().map(|id| hold(&whole.icon(id), NOTHING)).collect::<Vec<_>>();
                let started = std::time::Instant::now();
                whole.assert_busy();
                let time = started.elapsed();
                assert!((2500..5000).contains(&time.as_millis()), "{count} 個：{time:?}");
            }
        });
    }

    /// 每個群組至少有一個指向自己的捷徑。
    #[track_caller]
    fn assert_all_have_one(whole: &Whole) {
        for folder in [whole.0.shortcuts(), whole.0.start()] {
            let found = whole.links(&folder);
            assert!(["dev", "chat"].iter().all(|id| found.iter().any(|(_, owner)| owner == id)), "{found:?}");
        }
    }

    #[test]
    fn group_never_loses_its_shortcut_to_another_that_takes_its_name() {
        in_sta(|| {
            let old = [("dev", "開發"), ("chat", "通訊")];
            for dev_first in [true, false] {
                let (mut before, mut after) = (old, [("dev", "寫程式"), ("chat", "開發")]);
                if !dev_first {
                    before.reverse();
                    after.reverse();
                }
                let whole = Whole::new(&before, &after);
                let held = hold(&whole.icon("dev"), NOTHING);
                whole.assert_busy();
                assert_all_have_one(&whole);
                drop(held);
                whole.assert_done();
                whole.assert_links(&[("寫程式", "dev"), ("開發", "chat")]);
            }

            let swapped = [("dev", "通訊"), ("chat", "開發")];
            for share in [NOTHING, READING] {
                let whole = Whole::new(&old, &swapped);
                let held = [whole.0.shortcuts(), whole.0.start()].map(|folder| hold(&folder.join("通訊.lnk"), share));
                whole.assert_busy();
                drop(held);
                assert_all_have_one(&whole);
                whole.assert_done();
                whole.assert_links(&[("通訊", "dev"), ("開發", "chat")]);
            }

            // 沒有占用時一次就好。
            let whole = Whole::new(&old, &swapped);
            whole.assert_done();
            whole.assert_links(&[("通訊", "dev"), ("開發", "chat")]);
        });
    }

    #[test]
    fn swapped_names_work_even_when_the_name_with_the_id_is_taken() {
        in_sta(|| {
            let whole = Whole::new(&[("dev", "開發"), ("chat", "通訊")], &[("dev", "通訊"), ("chat", "開發")]);
            for folder in [whole.0.shortcuts(), whole.0.start()] {
                std::fs::write(folder.join("通訊 (dev).lnk"), "mine").unwrap();
            }
            whole.assert_done();
            whole.assert_links(&[("通訊", "dev"), ("開發", "chat"), ("通訊 (dev)", "")]);
            assert_eq!(std::fs::read(whole.0.at("通訊 (dev).lnk")).unwrap(), b"mine");
        });
    }

    #[test]
    fn busy_shortcut_is_not_replaced_by_one_with_another_name() {
        in_sta(|| {
            for share in [NOTHING, READING] {
                let groups = [("dev", "開發")];
                let whole = Whole::new(&groups, &groups);
                let path = whole.0.at("開發.lnk");
                let before = std::fs::read(&path).unwrap();
                let held = hold(&path, share);
                whole.assert_busy();
                drop(held);
                assert!(std::fs::read(&path).unwrap() == before, "{share}");
                whole.assert_links(&[("開發", "dev")]);

                release_soon(hold(&path, share));
                whole.assert_done();
                whole.assert_links(&[("開發", "dev")]);
            }
        });
    }

    #[test]
    fn old_shortcut_that_cannot_be_deleted_is_tried_again() {
        in_sta(|| {
            for share in [NOTHING, READING] {
                let whole = Whole::new(&[("dev", "開發"), ("gone", "刪掉的")], &[("dev", "寫程式")]);
                let held = hold(&whole.0.at("開發.lnk"), share);
                whole.assert_busy();
                drop(held);
                assert_eq!(read(&whole.0.at("寫程式.lnk")).unwrap().arguments, "--group dev");
                assert!(whole.0.at("開發.lnk").exists());
                whole.assert_done();
                whole.assert_links(&[("寫程式", "dev")]);
            }
        });
    }
}
