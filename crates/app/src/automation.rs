//! 讓輔助工具讀得到展開的群組：視窗裡的每個 App 是一個可以按的按鈕。

#![allow(non_upper_case_globals)] // Windows 的常數名稱

use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Accessibility::*;
use windows_core::{BSTR, ComObject, Error, IUnknown, Interface, Result, implement};

use crate::events::{Event, Poster};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    /// 螢幕上的範圍，實體像素：左、上、寬、高。
    pub area: [f64; 4],
    /// 「執行中」，沒有開著時是空的。
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub title: String,
    pub area: [f64; 4],
    pub items: Vec<Item>,
    pub focused: Option<usize>,
}

pub struct Automation {
    shared: Arc<Shared>,
    root: IRawElementProviderSimple,
}

struct Shared {
    window: isize,
    poster: Poster,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }
}

impl Automation {
    pub fn new(window: HWND, poster: Poster, state: State) -> Self {
        let shared = Arc::new(Shared { window: window.0 as isize, poster, state: Mutex::new(state) });
        Self { root: root(&shared).into_interface(), shared }
    }

    /// 回答 WM_GETOBJECT；不是問我們的時候是 None。
    pub fn answer(&self, window: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        (lparam.0 as i32 == UiaRootObjectId).then(|| unsafe { UiaReturnRawElementProvider(window, wparam, lparam, &self.root) })
    }

    /// 換成現在的樣子，並通知正在聽的輔助工具。
    pub fn update(&self, state: State) {
        let before = std::mem::replace(&mut *self.shared.state(), state.clone());
        if before == state || !unsafe { UiaClientsAreListening() }.as_bool() {
            return;
        }
        for (index, (old, new)) in before.items.iter().zip(&state.items).enumerate() {
            if old.status != new.status {
                let (old, new) = (text(&old.status), text(&new.status));
                let _ = unsafe { UiaRaiseAutomationPropertyChangedEvent(&self.simple(index), UIA_ItemStatusPropertyId, &old, &new) };
            }
        }
        if let Some(index) = state.focused.filter(|_| before.focused != state.focused) {
            let _ = unsafe { UiaRaiseAutomationEvent(&self.simple(index), UIA_AutomationFocusChangedEventId) };
        }
    }

    fn simple(&self, index: usize) -> IRawElementProviderSimple {
        button(&self.shared, index).into_interface()
    }
}

impl Drop for Automation {
    fn drop(&mut self) {
        let _ = unsafe { UiaDisconnectProvider(&self.root) };
    }
}

fn text(text: &str) -> VARIANT {
    VARIANT::from(BSTR::from(text))
}

/// 沒有這一項：S_OK，而且結果是空的。
fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}

fn rect(area: [f64; 4]) -> UiaRect {
    UiaRect { left: area[0], top: area[1], width: area[2], height: area[3] }
}

fn contains(area: [f64; 4], x: f64, y: f64) -> bool {
    x >= area[0] && y >= area[1] && x < area[0] + area[2] && y < area[1] + area[3]
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root(Arc<Shared>);

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider)]
struct Button {
    shared: Arc<Shared>,
    index: usize,
}

fn root(shared: &Arc<Shared>) -> ComObject<Root> {
    ComObject::new(Root(shared.clone()))
}

fn button(shared: &Arc<Shared>, index: usize) -> ComObject<Button> {
    ComObject::new(Button { shared: shared.clone(), index })
}

fn child(shared: &Arc<Shared>, index: usize) -> Result<IRawElementProviderFragment> {
    if index < shared.state().items.len() { Ok(button(shared, index).into_interface()) } else { nothing() }
}

fn options() -> ProviderOptions {
    ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0)
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(options())
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        nothing()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match property {
            UIA_NamePropertyId => text(&self.0.state().title),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_WindowControlTypeId.0),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.0.window()) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let count = self.0.state().items.len();
        match direction {
            NavigateDirection_FirstChild => child(&self.0, 0),
            NavigateDirection_LastChild if count > 0 => child(&self.0, count - 1),
            _ => nothing(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        nothing()
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(rect(self.0.state().area))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        nothing()
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(&self.0).into_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        // 後面的項目畫在上面。
        let found = self.0.state().items.iter().rposition(|item| contains(item.area, x, y));
        found.map_or_else(nothing, |index| child(&self.0, index))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let focused = self.0.state().focused;
        focused.map_or_else(nothing, |index| child(&self.0, index))
    }
}

impl Button_Impl {
    fn item(&self) -> Result<Item> {
        // 項目不會變少，除非視窗已經換了一個。
        self.shared.state().items.get(self.index).cloned().ok_or_else(|| Error::from_hresult(windows_core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)))
    }
}

impl IRawElementProviderSimple_Impl for Button_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(options())
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if pattern == UIA_InvokePatternId {
            return button(&self.shared, self.index).into_interface::<IInvokeProvider>().cast();
        }
        nothing()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let item = self.item()?;
        Ok(match property {
            UIA_NamePropertyId => text(&item.name),
            UIA_ItemStatusPropertyId => text(&item.status),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_ButtonControlTypeId.0),
            UIA_IsKeyboardFocusablePropertyId | UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => {
                VARIANT::from(true)
            }
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(self.shared.state().focused == Some(self.index)),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}

impl IRawElementProviderFragment_Impl for Button_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        match direction {
            NavigateDirection_Parent => Ok(root(&self.shared).into_interface()),
            NavigateDirection_NextSibling => child(&self.shared, self.index + 1),
            NavigateDirection_PreviousSibling if self.index > 0 => child(&self.shared, self.index - 1),
            _ => nothing(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 2);
            for (at, value) in [UiaAppendRuntimeId as i32, self.index as i32 + 1].into_iter().enumerate() {
                SafeArrayPutElement(id, &(at as i32), (&raw const value).cast())?;
            }
            Ok(id)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(rect(self.item()?.area))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        nothing()
    }

    fn SetFocus(&self) -> Result<()> {
        self.shared.poster.post(Event::Focus { window: self.shared.window, index: self.index });
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(&self.shared).into_interface())
    }
}

impl IInvokeProvider_Impl for Button_Impl {
    // 規定要馬上回來，所以只排隊。
    fn Invoke(&self) -> Result<()> {
        self.shared.poster.post(Event::Invoke { window: self.shared.window, index: self.index });
        Ok(())
    }
}
