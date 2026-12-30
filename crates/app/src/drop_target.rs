//! 讓展開的視窗接收從桌面與檔案總管拖來的檔案。Windows 可能在任何時候呼叫，所以只排隊，由主迴圈處理。

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use taskbarpop_core::config::Item;
use taskbarpop_core::dropped::{self, Offer};
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper};
use windows_core::{Ref, Result, implement};

use crate::events::{Event, Poster};

/// 在這裡放開會怎樣。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Group(Offer),
    /// 用第幾個項目的 App 開啟。
    App(usize),
}

impl Landing {
    pub fn is_accepted(self) -> bool {
        matches!(self, Self::Group(Offer::Add) | Self::App(_))
    }
}

/// 拖到視窗上的經過；at 是滑鼠在螢幕上的像素。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Entered { landing: Landing, at: (i32, i32) },
    /// 滑鼠移動了，或沒有移動但是放開的結果變了。
    Moved { landing: Landing, at: (i32, i32) },
    Left,
    /// 放下的檔案，照來源的順序；不接受時是空的。
    Dropped { landing: Landing, files: Vec<String> },
}

/// 一個項目的圓形範圍，螢幕上的像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub reach: f64,
    /// 可以用它開啟檔案。
    pub is_app: bool,
}

/// 每個項目現在在哪裡；視窗每次畫的時候更新，Windows 問的時候才能馬上回答。
#[derive(Clone, Default)]
pub struct Spots(Arc<Mutex<Vec<Spot>>>);

impl Spots {
    pub fn set(&self, spots: Vec<Spot>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = spots;
    }

    /// 這個位置上的 App；其他的項目當成空位。
    fn app_at(&self, at: (i32, i32)) -> Option<usize> {
        let spots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // 後面的項目畫在上面。
        let found = spots.iter().rposition(|spot| (at.0 as f64 - spot.x).hypot(at.1 as f64 - spot.y) <= spot.reach)?;
        spots[found].is_app.then_some(found)
    }
}

/// 登記接收拖曳，丟掉時取消登記；要在視窗關閉之前丟掉。
pub struct Registration(HWND);

impl Registration {
    /// items 是群組現在的項目。這個執行緒要先用 Ole 初始化。
    pub fn new(window: HWND, items: &[Item], spots: Spots, poster: Poster) -> Result<Self> {
        // 建立不了時只是看不到檔案的圖示。
        let images = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
        unsafe { RegisterDragDrop(window, &target(window, items, spots, poster, images))? };
        Ok(Self(window))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

pub(crate) fn target(window: HWND, items: &[Item], spots: Spots, poster: Poster, images: Option<IDropTargetHelper>) -> IDropTarget {
    DropTarget { window: window.0 as isize, items: items.to_vec(), spots, poster, images: Images(images), over: Mutex::new(Over::NOTHING) }.into()
}

/// 正拖在視窗上的東西，以及滑鼠的位置與在那裡放開會怎樣。
#[derive(Clone, Copy)]
struct Over {
    offer: Offer,
    /// 全部都是文件，才可以用 App 開啟。
    documents: bool,
    landing: Landing,
    at: (i32, i32),
}

impl Over {
    const NOTHING: Self = Self { offer: Offer::NoFiles, documents: false, landing: Landing::Group(Offer::NoFiles), at: (0, 0) };
}

/// 由 Windows 畫出跟著游標的檔案圖示。
struct Images(Option<IDropTargetHelper>);

// 建立、使用與丟掉都在登記拖曳的那個執行緒；COM 物件的內容一定要能在執行緒之間共用才能編譯。
unsafe impl Send for Images {}
unsafe impl Sync for Images {}

#[implement(IDropTarget)]
struct DropTarget {
    window: isize,
    items: Vec<Item>,
    spots: Spots,
    poster: Poster,
    images: Images,
    /// 只有主執行緒會用，但是 COM 物件要能在執行緒之間共用。
    over: Mutex<Over>,
}

impl DropTarget {
    fn post(&self, drag: Drag) {
        self.poster.post(Event::Dragged { window: self.window, drag });
    }

    fn over(&self) -> MutexGuard<'_, Over> {
        self.over.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn landing(&self, offer: Offer, documents: bool, at: (i32, i32)) -> Landing {
        self.spots.app_at(at).filter(|_| documents).map_or(Landing::Group(offer), Landing::App)
    }

    /// 這些檔案拖到 at 的樣子。
    fn over_with(&self, files: &[String], at: (i32, i32)) -> Over {
        let (offer, documents) = (dropped::offer(&self.items, files), are_documents(files));
        Over { offer, documents, landing: self.landing(offer, documents, at), at }
    }
}

/// effect 進來時是來源允許的，出去時是我們的回答；回傳回答與要給畫面看的結果。
/// 來源不允許連結也不允許複製時放開沒有作用，畫面和不接受的內容相同。
fn reply(effect: *mut DROPEFFECT, landing: Landing) -> (DROPEFFECT, Landing) {
    let refused = Landing::Group(Offer::NoFiles);
    let Some(effect) = (unsafe { effect.as_mut() }) else { return (DROPEFFECT_NONE, refused) };
    let landing = if wanted(*effect).is_some() { landing } else { refused };
    *effect = answer(*effect, landing);
    (*effect, landing)
}

/// 來源允許的裡面我們要的那一種。
fn wanted(allowed: DROPEFFECT) -> Option<DROPEFFECT> {
    [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|&effect| allowed.contains(effect))
}

/// 只回答連結或複製，永遠不回答搬移，來源才不會刪掉使用者的檔案。
fn answer(allowed: DROPEFFECT, landing: Landing) -> DROPEFFECT {
    wanted(allowed).filter(|_| landing.is_accepted()).unwrap_or(DROPEFFECT_NONE)
}

/// 只要有一個是捷徑、程式或資料夾就不算，整批都加入群組。
fn are_documents(files: &[String]) -> bool {
    let is_document = |file: &String| {
        let path = Path::new(file);
        let is_launcher = path.extension().is_some_and(|own| ["lnk", "url", "exe"].iter().any(|e| own.eq_ignore_ascii_case(e)));
        !is_launcher && !path.is_dir()
    };
    !files.is_empty() && files.iter().all(is_document)
}

/// 實際檔案的路徑；其他內容（文字、網頁上的圖片）是空的。
fn files(data: Option<&IDataObject>) -> Vec<String> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Some(Ok(mut medium)) = data.map(|data| unsafe { data.GetData(&format) }) else { return Vec::new() };
    unsafe {
        let drop = HDROP(medium.u.hGlobal.0);
        let path = |index| {
            // 長度不含結尾的 0。
            let mut text = vec![0; DragQueryFileW(drop, index, None) as usize + 1];
            let length = DragQueryFileW(drop, index, Some(&mut text)) as usize;
            String::from_utf16_lossy(&text[..length])
        };
        let paths = (0..DragQueryFileW(drop, u32::MAX, None)).map(path).filter(|path| !path.is_empty()).collect();
        ReleaseStgMedium(&mut medium);
        paths
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let over = self.over_with(&files(data.as_ref()), (at.x, at.y));
        let (effect, landing) = reply(effect, over.landing);
        *self.over() = Over { landing, ..over };
        if let Some(images) = &self.images.0 {
            let _ = unsafe { images.DragEnter(HWND(self.window as *mut _), data.as_ref(), &POINT { x: at.x, y: at.y }, effect) };
        }
        self.post(Drag::Entered { landing, at: over.at });
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let before = *self.over();
        let now = (at.x, at.y);
        let (effect, landing) = reply(effect, self.landing(before.offer, before.documents, now));
        *self.over() = Over { landing, at: now, ..before };
        if let Some(images) = &self.images.0 {
            let _ = unsafe { images.DragOver(&POINT { x: at.x, y: at.y }, effect) };
        }
        // 滑鼠不動時 Windows 也會一直呼叫。
        if (before.landing, before.at) != (landing, now) {
            self.post(Drag::Moved { landing, at: now });
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        *self.over() = Over::NOTHING;
        if let Some(images) = &self.images.0 {
            let _ = unsafe { images.DragLeave() };
        }
        self.post(Drag::Left);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = files(data.as_ref());
        let (effect, landing) = reply(effect, self.over_with(&files, (at.x, at.y)).landing);
        *self.over() = Over::NOTHING;
        if let Some(images) = &self.images.0 {
            let _ = unsafe { images.Drop(data.as_ref(), &POINT { x: at.x, y: at.y }, effect) };
        }
        self.post(Drag::Dropped { landing, files: if effect == DROPEFFECT_NONE { Vec::new() } else { files } });
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, channel};
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_shell::com::Ole;
    use windows::Win32::Foundation::DRAGDROP_E_ALREADYREGISTERED;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows_core::{BOOL, HSTRING, w};

    pub(crate) const EVERY: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);

    /// 和檔案總管拖出來的相同；沒有檔案時是不含檔案的內容。
    pub(crate) fn data(files: &[PathBuf]) -> IDataObject {
        unsafe {
            if files.is_empty() {
                return SHCreateDataObject(None, None, None).unwrap();
            }
            let id = |file: &PathBuf| {
                let mut id = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(file.as_path()), None, &mut id, 0, None).unwrap();
                id
            };
            let ids: Vec<_> = files.iter().map(id).collect();
            let list: Vec<_> = ids.iter().map(|id| id.cast_const()).collect();
            let items = SHCreateShellItemArrayFromIDLists(&list).unwrap();
            ids.into_iter().for_each(|id| ILFree(Some(id)));
            items.BindToHandler(None, &BHID_DataObject).unwrap()
        }
    }

    pub(crate) fn create(folder: &TempFolder, names: &[&str]) -> Vec<PathBuf> {
        let create = |name: &&str| {
            let path = folder.file(name);
            std::fs::write(&path, name).unwrap();
            path
        };
        names.iter().map(create).collect()
    }

    /// 記下 Windows 的圖示元件收到的呼叫：哪一個、位置與回答。
    #[implement(IDropTargetHelper)]
    struct Recorder(Arc<Mutex<Vec<Image>>>);

    type Image = (&'static str, (i32, i32), DROPEFFECT);

    impl IDropTargetHelper_Impl for Recorder_Impl {
        fn DragEnter(&self, window: HWND, data: Ref<IDataObject>, at: *const POINT, effect: DROPEFFECT) -> Result<()> {
            assert!(window == HWND(7 as _) && data.is_some());
            self.record("進入", at, effect)
        }

        fn DragLeave(&self) -> Result<()> {
            self.0.lock().unwrap().push(("離開", (0, 0), DROPEFFECT_NONE));
            Ok(())
        }

        fn DragOver(&self, at: *const POINT, effect: DROPEFFECT) -> Result<()> {
            self.record("移動", at, effect)
        }

        fn Drop(&self, data: Ref<IDataObject>, at: *const POINT, effect: DROPEFFECT) -> Result<()> {
            assert!(data.is_some());
            self.record("放下", at, effect)
        }

        fn Show(&self, _show: BOOL) -> Result<()> {
            Ok(())
        }
    }

    impl Recorder {
        fn record(&self, name: &'static str, at: *const POINT, effect: DROPEFFECT) -> Result<()> {
            let at = unsafe { *at };
            self.0.lock().unwrap().push((name, (at.x, at.y), effect));
            Ok(())
        }
    }

    pub(crate) fn text(path: &Path) -> String {
        path.to_str().unwrap().into()
    }

    pub(crate) fn drags(events: &Receiver<Event>) -> Vec<(isize, Drag)> {
        let drag = |event| if let Event::Dragged { window, drag } = event { (window, drag) } else { panic!("只會有拖曳") };
        events.try_iter().map(drag).collect()
    }

    #[test]
    fn answers_link_or_copy_and_never_move() {
        for landing in [Landing::Group(Offer::Add), Landing::App(0)] {
            for (allowed, expected) in [
                (EVERY, DROPEFFECT_LINK),
                (DROPEFFECT_COPY | DROPEFFECT_MOVE, DROPEFFECT_COPY),
                (DROPEFFECT_COPY, DROPEFFECT_COPY),
                (DROPEFFECT_MOVE, DROPEFFECT_NONE),
            ] {
                assert_eq!(answer(allowed, landing), expected, "{allowed:?} {landing:?}");
            }
        }
        for offer in [Offer::NoFiles, Offer::AlreadyThere, Offer::Full] {
            assert_eq!(answer(EVERY, Landing::Group(offer)), DROPEFFECT_NONE, "{offer:?}");
        }
    }

    #[test]
    fn only_files_that_can_be_added_are_accepted() {
        let _ole = Ole::enter();
        let folder = TempFolder::new();
        let files = create(&folder, &["甲.txt", "乙.txt"]);
        let paths: Vec<String> = files.iter().map(|file| text(file)).collect();
        let others = |count: usize| (0..count).map(|i| Item::app("x", &i.to_string())).collect::<Vec<_>>();
        let both: Vec<Item> = paths.iter().map(|path| Item::path("x", path)).collect();
        for (items, dragged, offer, expected) in [
            (others(2), &files[..], Offer::Add, DROPEFFECT_LINK),
            (others(2), &[], Offer::NoFiles, DROPEFFECT_NONE),
            (both, &files, Offer::AlreadyThere, DROPEFFECT_NONE),
            (others(12), &files, Offer::Full, DROPEFFECT_NONE),
        ] {
            let (sender, events) = channel();
            let images = Arc::new(Mutex::new(Vec::new()));
            let helper = IDropTargetHelper::from(Recorder(images.clone()));
            let target = target(HWND(7 as _), &items, Spots::default(), Poster::new(sender, HWND::default()), Some(helper));
            let (keys, data, mut effects) = (MODIFIERKEYS_FLAGS(1), data(dragged), [EVERY; 5]);
            let (first, second) = (POINTL { x: -5, y: 6 }, POINTL { x: -4, y: 6 });
            unsafe {
                target.DragEnter(&data, keys, first, &mut effects[0]).unwrap();
                target.DragOver(keys, first, &mut effects[1]).unwrap();
                target.DragOver(keys, second, &mut effects[2]).unwrap();
                target.DragLeave().unwrap();
                target.DragEnter(&data, keys, second, &mut effects[3]).unwrap();
                target.Drop(&data, keys, second, &mut effects[4]).unwrap();
            }
            assert_eq!(effects, [expected; 5], "{offer:?}");
            // 檔案的圖示由 Windows 畫，每一步都要轉給它，包括滑鼠沒有動的。
            let expected_images: Vec<Image> = vec![
                ("進入", (-5, 6), expected),
                ("移動", (-5, 6), expected),
                ("移動", (-4, 6), expected),
                ("離開", (0, 0), DROPEFFECT_NONE),
                ("進入", (-4, 6), expected),
                ("放下", (-4, 6), expected),
            ];
            assert_eq!(*images.lock().unwrap(), expected_images, "{offer:?}");
            let landing = Landing::Group(offer);
            let expected = [
                Drag::Entered { landing, at: (-5, 6) },
                Drag::Moved { landing, at: (-4, 6) },
                Drag::Left,
                Drag::Entered { landing, at: (-4, 6) },
                Drag::Dropped { landing, files: if offer == Offer::Add { paths.clone() } else { Vec::new() } },
            ];
            assert_eq!(drags(&events), expected.map(|drag| (7, drag)));
        }
        assert!(files.iter().all(|file| file.exists()));
    }

    /// 第 0 個不是 App，第 1 個是；兩個的範圍重疊在 x = 50。
    fn spots() -> Spots {
        let spots = Spots::default();
        spots.set(vec![Spot { x: 25.0, y: 0.0, reach: 28.0, is_app: false }, Spot { x: 75.0, y: 0.0, reach: 28.0, is_app: true }]);
        spots
    }

    #[test]
    fn only_the_circle_of_an_app_opens() {
        let spots = spots();
        for (at, expected) in [((25, 0), None), ((50, 0), Some(1)), ((75, 28), Some(1)), ((75, 29), None), ((97, 22), None), ((103, 0), Some(1))] {
            assert_eq!(spots.app_at(at), expected, "{at:?}");
        }
        // 上面的不是 App 時，不會穿過去用到下面的。
        spots.set(vec![Spot { x: 0.0, y: 0.0, reach: 28.0, is_app: true }, Spot { x: 0.0, y: 0.0, reach: 28.0, is_app: false }]);
        assert_eq!(spots.app_at((0, 0)), None);
    }

    #[test]
    fn documents_open_with_the_app_and_anything_else_is_added() {
        let _ole = Ole::enter();
        let folder = TempFolder::new();
        std::fs::create_dir(folder.file("資料夾")).unwrap();
        create(&folder, &["甲.png", "乙.txt", "丙.LNK", "丁.url", "戊.exe"]);
        for (names, documents) in [
            (&["甲.png"][..], true),
            (&["甲.png", "乙.txt"], true),
            (&["丙.LNK"], false),
            (&["丁.url"], false),
            (&["戊.exe"], false),
            (&["資料夾"], false),
            (&["甲.png", "丙.LNK"], false),
        ] {
            let paths: Vec<PathBuf> = names.iter().map(|name| folder.file(name)).collect();
            let files: Vec<String> = paths.iter().map(|path| text(path)).collect();
            // 群組放滿了或已經有這些檔案，放在 App 上一樣可以開啟。
            let there = files.iter().map(|file| Item::path("x", file)).collect();
            for (items, offer) in [(Vec::new(), Offer::Add), (there, Offer::AlreadyThere), (vec![Item::app("x", "x"); 12], Offer::Full)] {
                let (sender, events) = channel();
                let target = target(HWND(7 as _), &items, spots(), Poster::new(sender, HWND::default()), None);
                let (keys, data, mut effects) = (MODIFIERKEYS_FLAGS(1), data(&paths), [EVERY; 4]);
                let (blank, app, other) = (POINTL { x: 25, y: 60 }, POINTL { x: 75, y: 0 }, POINTL { x: 25, y: 0 });
                unsafe {
                    target.DragEnter(&data, keys, blank, &mut effects[0]).unwrap();
                    target.DragOver(keys, app, &mut effects[1]).unwrap();
                    target.DragOver(keys, other, &mut effects[2]).unwrap();
                    target.Drop(&data, keys, app, &mut effects[3]).unwrap();
                }
                let on_blank = Landing::Group(offer);
                let on_app = if documents { Landing::App(1) } else { on_blank };
                let effect = |landing: Landing| if landing.is_accepted() { DROPEFFECT_LINK } else { DROPEFFECT_NONE };
                assert_eq!(effects, [on_blank, on_app, on_blank, on_app].map(effect), "{names:?} {offer:?}");
                let expected = [
                    Drag::Entered { landing: on_blank, at: (25, 60) },
                    Drag::Moved { landing: on_app, at: (75, 0) },
                    Drag::Moved { landing: on_blank, at: (25, 0) },
                    Drag::Dropped { landing: on_app, files: if on_app.is_accepted() { files.clone() } else { Vec::new() } },
                ];
                assert_eq!(drags(&events), expected.map(|drag| (7, drag)), "{names:?} {offer:?}");
            }
        }
    }

    #[test]
    fn source_that_only_moves_is_shown_as_not_accepted() {
        let _ole = Ole::enter();
        let folder = TempFolder::new();
        let files = create(&folder, &["甲.png"]);
        let (sender, events) = channel();
        let target = target(HWND(7 as _), &[], spots(), Poster::new(sender, HWND::default()), None);
        let (keys, data, mut effects) = (MODIFIERKEYS_FLAGS(1), data(&files), [DROPEFFECT_MOVE; 5]);
        let (blank, app) = (POINTL { x: 25, y: 60 }, POINTL { x: 75, y: 0 });
        unsafe {
            target.DragEnter(&data, keys, blank, &mut effects[0]).unwrap();
            // 滑鼠沒有動，結果也沒變，不用再通知。
            target.DragOver(keys, blank, &mut effects[1]).unwrap();
            target.DragOver(keys, app, &mut effects[2]).unwrap();
            target.Drop(&data, keys, app, &mut effects[3]).unwrap();
            target.Drop(&data, keys, blank, &mut effects[4]).unwrap();
        }
        assert_eq!(effects, [DROPEFFECT_NONE; 5]);
        let landing = Landing::Group(Offer::NoFiles);
        let expected = [
            Drag::Entered { landing, at: (25, 60) },
            Drag::Moved { landing, at: (75, 0) },
            Drag::Dropped { landing, files: Vec::new() },
            Drag::Dropped { landing, files: Vec::new() },
        ];
        assert_eq!(drags(&events), expected.map(|drag| (7, drag)));
    }

    #[test]
    fn result_changes_when_the_app_becomes_known_under_a_still_mouse() {
        let _ole = Ole::enter();
        let folder = TempFolder::new();
        let files = create(&folder, &["甲.png"]);
        let (sender, events) = channel();
        let shared = Spots::default();
        let target = target(HWND(7 as _), &[], shared.clone(), Poster::new(sender, HWND::default()), None);
        let (keys, at, mut effects) = (MODIFIERKEYS_FLAGS(1), POINTL { x: 75, y: 0 }, [EVERY; 3]);
        unsafe {
            target.DragEnter(&data(&files), keys, at, &mut effects[0]).unwrap();
            shared.set(vec![Spot { x: 75.0, y: 0.0, reach: 28.0, is_app: true }]);
            target.DragOver(keys, at, &mut effects[1]).unwrap();
            target.DragOver(keys, at, &mut effects[2]).unwrap();
        }
        let expected = [
            Drag::Entered { landing: Landing::Group(Offer::Add), at: (75, 0) },
            Drag::Moved { landing: Landing::App(0), at: (75, 0) },
        ];
        assert_eq!(drags(&events), expected.map(|drag| (7, drag)));
    }

    #[test]
    fn registration_ends_when_it_is_dropped() {
        let _ole = Ole::enter();
        let window = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let register = || Registration::new(window, &[], Spots::default(), Poster::new(channel().0, HWND::default()));
        let first = register().unwrap();
        assert_eq!(register().err().map(|error| error.code()), Some(DRAGDROP_E_ALREADYREGISTERED));
        drop(first);
        drop(register().unwrap());
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
