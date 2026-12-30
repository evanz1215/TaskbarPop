//! 讓展開的視窗接收從桌面與檔案總管拖來的檔案。Windows 可能在任何時候呼叫，所以只排隊，由主迴圈處理。

use std::sync::{Mutex, MutexGuard, PoisonError};

use taskbarpop_core::config::Item;
use taskbarpop_core::dropped::{self, Offer};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::{Ref, Result, implement};

use crate::events::{Event, Poster};

/// 拖到視窗上的經過；at 是滑鼠在螢幕上的像素。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Entered { offer: Offer, at: (i32, i32) },
    Moved { at: (i32, i32) },
    Left,
    /// 放下的檔案，照來源的順序；不接受時是空的。
    Dropped(Vec<String>),
}

/// 登記接收拖曳，丟掉時取消登記；要在視窗關閉之前丟掉。
pub struct Registration(HWND);

impl Registration {
    /// items 是群組現在的項目。這個執行緒要先用 Ole 初始化。
    pub fn new(window: HWND, items: &[Item], poster: Poster) -> Result<Self> {
        unsafe { RegisterDragDrop(window, &target(window, items, poster))? };
        Ok(Self(window))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

pub(crate) fn target(window: HWND, items: &[Item], poster: Poster) -> IDropTarget {
    let over = Mutex::new(Over { offer: Offer::NoFiles, at: (0, 0) });
    DropTarget { window: window.0 as isize, items: items.to_vec(), poster, over }.into()
}

/// 正拖在視窗上的東西放開會怎樣，以及滑鼠的位置。
struct Over {
    offer: Offer,
    at: (i32, i32),
}

#[implement(IDropTarget)]
struct DropTarget {
    window: isize,
    items: Vec<Item>,
    poster: Poster,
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
}

/// effect 進來時是來源允許的，出去時是我們的回答；回傳有沒有接受。
fn reply(effect: *mut DROPEFFECT, offer: Offer) -> bool {
    let Some(effect) = (unsafe { effect.as_mut() }) else { return false };
    *effect = answer(*effect, offer);
    *effect != DROPEFFECT_NONE
}

/// 只回答連結或複製，永遠不回答搬移，來源才不會刪掉使用者的檔案。
fn answer(allowed: DROPEFFECT, offer: Offer) -> DROPEFFECT {
    let wanted = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|&effect| allowed.contains(effect));
    wanted.filter(|_| offer == Offer::Add).unwrap_or(DROPEFFECT_NONE)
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
        let (offer, at) = (dropped::offer(&self.items, &files(data.as_ref())), (at.x, at.y));
        *self.over() = Over { offer, at };
        reply(effect, offer);
        self.post(Drag::Entered { offer, at });
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let (mut over, at) = (self.over(), (at.x, at.y));
        reply(effect, over.offer);
        // 滑鼠不動時 Windows 也會一直呼叫。
        if std::mem::replace(&mut over.at, at) != at {
            self.post(Drag::Moved { at });
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.over().offer = Offer::NoFiles;
        self.post(Drag::Left);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let paths = files(data.as_ref());
        let accepted = reply(effect, dropped::offer(&self.items, &paths));
        self.over().offer = Offer::NoFiles;
        self.post(Drag::Dropped(if accepted { paths } else { Vec::new() }));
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
    use windows_core::{HSTRING, w};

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

    pub(crate) fn text(path: &Path) -> String {
        path.to_str().unwrap().into()
    }

    pub(crate) fn drags(events: &Receiver<Event>) -> Vec<(isize, Drag)> {
        let drag = |event| if let Event::Dragged { window, drag } = event { (window, drag) } else { panic!("只會有拖曳") };
        events.try_iter().map(drag).collect()
    }

    #[test]
    fn answers_link_or_copy_and_never_move() {
        for (allowed, offer, expected) in [
            (EVERY, Offer::Add, DROPEFFECT_LINK),
            (DROPEFFECT_COPY | DROPEFFECT_MOVE, Offer::Add, DROPEFFECT_COPY),
            (DROPEFFECT_COPY, Offer::Add, DROPEFFECT_COPY),
            (DROPEFFECT_MOVE, Offer::Add, DROPEFFECT_NONE),
            (EVERY, Offer::NoFiles, DROPEFFECT_NONE),
            (EVERY, Offer::AlreadyThere, DROPEFFECT_NONE),
            (EVERY, Offer::Full, DROPEFFECT_NONE),
        ] {
            assert_eq!(answer(allowed, offer), expected, "{allowed:?} {offer:?}");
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
            let target = target(HWND(7 as _), &items, Poster::new(sender, HWND::default()));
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
            let expected = [
                Drag::Entered { offer, at: (-5, 6) },
                Drag::Moved { at: (-4, 6) },
                Drag::Left,
                Drag::Entered { offer, at: (-4, 6) },
                Drag::Dropped(if offer == Offer::Add { paths.clone() } else { Vec::new() }),
            ];
            assert_eq!(drags(&events), expected.map(|drag| (7, drag)));
        }
        assert!(files.iter().all(|file| file.exists()));
    }

    #[test]
    fn registration_ends_when_it_is_dropped() {
        let _ole = Ole::enter();
        let window = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let register = || Registration::new(window, &[], Poster::new(channel().0, HWND::default()));
        let first = register().unwrap();
        assert_eq!(register().err().map(|error| error.code()), Some(DRAGDROP_E_ALREADYREGISTERED));
        drop(first);
        drop(register().unwrap());
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
