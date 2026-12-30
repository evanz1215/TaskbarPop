//! 讓展開的視窗接收從桌面與檔案總管拖來的檔案。Windows 可能在任何時候呼叫，所以只排隊，由主迴圈處理。

use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::{Ref, Result, implement};

use crate::events::{Event, Poster};

/// 拖到視窗上的經過；數字是有幾個檔案，0 是沒有實際檔案。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Entered(usize),
    Left,
    Dropped(usize),
}

/// 登記接收拖曳，丟掉時取消登記；要在視窗關閉之前丟掉。
pub struct Registration(HWND);

impl Registration {
    /// 這個執行緒要先用 Ole 初始化。
    pub fn new(window: HWND, poster: Poster) -> Result<Self> {
        let target: IDropTarget = DropTarget { window: window.0 as isize, poster, files: AtomicUsize::new(0) }.into();
        unsafe { RegisterDragDrop(window, &target)? };
        Ok(Self(window))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

#[implement(IDropTarget)]
struct DropTarget {
    window: isize,
    poster: Poster,
    /// 正拖在視窗上的檔案有幾個。
    files: AtomicUsize,
}

impl DropTarget {
    fn post(&self, drag: Drag) {
        self.poster.post(Event::Dragged { window: self.window, drag });
    }

    /// effect 進來時是來源允許的，出去時是我們的回答。
    fn reply(&self, effect: *mut DROPEFFECT) {
        if let Some(effect) = unsafe { effect.as_mut() } {
            *effect = answer(*effect, self.files.load(Ordering::Relaxed));
        }
    }
}

/// 只回答連結或複製，永遠不回答搬移，來源才不會刪掉使用者的檔案。
fn answer(allowed: DROPEFFECT, files: usize) -> DROPEFFECT {
    let wanted = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|&effect| allowed.contains(effect));
    wanted.filter(|_| files > 0).unwrap_or(DROPEFFECT_NONE)
}

/// 有幾個實際檔案；其他內容（文字、網頁上的圖片）是 0。
fn count_files(data: Option<&IDataObject>) -> usize {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Some(Ok(mut medium)) = data.map(|data| unsafe { data.GetData(&format) }) else { return 0 };
    unsafe {
        let count = DragQueryFileW(HDROP(medium.u.hGlobal.0), u32::MAX, None);
        ReleaseStgMedium(&mut medium);
        count as usize
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.files.store(count_files(data.as_ref()), Ordering::Relaxed);
        self.reply(effect);
        self.post(Drag::Entered(self.files.load(Ordering::Relaxed)));
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.reply(effect);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.files.store(0, Ordering::Relaxed);
        self.post(Drag::Left);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.files.store(count_files(data.as_ref()), Ordering::Relaxed);
        self.reply(effect);
        self.post(Drag::Dropped(self.files.swap(0, Ordering::Relaxed)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use taskbarpop_core::testing::TempFolder;
    use taskbarpop_shell::com::Ole;
    use windows::Win32::Foundation::DRAGDROP_E_ALREADYREGISTERED;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateDataObject, SHCreateItemFromParsingName};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows_core::{HSTRING, w};

    fn drags(events: &Receiver<Event>) -> Vec<(isize, Drag)> {
        let drag = |event| if let Event::Dragged { window, drag } = event { (window, drag) } else { panic!("只會有拖曳") };
        events.try_iter().map(drag).collect()
    }

    #[test]
    fn answers_link_or_copy_and_never_move() {
        let every = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        for (allowed, files, expected) in [
            (every, 1, DROPEFFECT_LINK),
            (DROPEFFECT_COPY | DROPEFFECT_MOVE, 3, DROPEFFECT_COPY),
            (DROPEFFECT_MOVE, 1, DROPEFFECT_NONE),
            (every, 0, DROPEFFECT_NONE),
        ] {
            assert_eq!(answer(allowed, files), expected, "{allowed:?} {files}");
        }
    }

    #[test]
    fn real_files_are_counted_and_anything_else_is_refused() {
        let _ole = Ole::enter();
        let folder = TempFolder::new();
        let path = folder.file("甲.txt");
        std::fs::write(&path, "甲").unwrap();
        let (file, nothing): (IDataObject, IDataObject) = unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None).unwrap();
            (item.BindToHandler(None, &BHID_DataObject).unwrap(), SHCreateDataObject(None, None, None).unwrap())
        };
        let (sender, events) = channel();
        let target: IDropTarget = DropTarget { window: 7, poster: Poster::new(sender, HWND::default()), files: AtomicUsize::new(0) }.into();
        for (data, files, expected) in [(&file, 1, DROPEFFECT_LINK), (&nothing, 0, DROPEFFECT_NONE)] {
            let every = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
            let (keys, at) = (MODIFIERKEYS_FLAGS(1), POINTL::default());
            let mut effects = [every; 4];
            unsafe {
                target.DragEnter(data, keys, at, &mut effects[0]).unwrap();
                target.DragOver(keys, at, &mut effects[1]).unwrap();
                target.DragLeave().unwrap();
                target.DragEnter(data, keys, at, &mut effects[2]).unwrap();
                target.Drop(data, keys, at, &mut effects[3]).unwrap();
            }
            assert_eq!(effects, [expected; 4]);
            let expected = [Drag::Entered(files), Drag::Left, Drag::Entered(files), Drag::Dropped(files)];
            assert_eq!(drags(&events), expected.map(|drag| (7, drag)));
        }
    }

    #[test]
    fn registration_ends_when_it_is_dropped() {
        let _ole = Ole::enter();
        let window = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let register = || Registration::new(window, Poster::new(channel().0, HWND::default()));
        let first = register().unwrap();
        assert_eq!(register().err().map(|error| error.code()), Some(DRAGDROP_E_ALREADYREGISTERED));
        drop(first);
        drop(register().unwrap());
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
