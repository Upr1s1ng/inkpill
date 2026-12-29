//! OLE drop target: dragging files over the island opens the Shelf, dropping adds them.
//! Callbacks only post messages; the window proc does the real work.

use std::cell::RefCell;

use windows::core::{BOOL, HRESULT};
use windows::Win32::Foundation::{
    DV_E_FORMATETC, E_NOTIMPL, HWND, LPARAM, OLE_E_ADVISENOTSUPPORTED, POINTL, S_OK, WPARAM,
};
use windows::Win32::System::Com::{
    IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, DATADIR_GET, DVASPECT_CONTENT, FORMATETC,
    STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, ReleaseStgMedium, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::{implement, Ref};

const CF_HDROP: u16 = 15;

thread_local! {
    /// Paths from the last drop, taken by the window on `WM_DRAG_DROP`.
    pub static DROPPED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[implement(IDropTarget)]
pub struct DropTarget {
    hwnd: HWND,
    msg_enter: u32,
    msg_leave: u32,
    msg_drop: u32,
    accepts: std::cell::Cell<bool>,
}

impl DropTarget {
    pub fn create(hwnd: HWND, msg_enter: u32, msg_leave: u32, msg_drop: u32) -> IDropTarget {
        DropTarget { hwnd, msg_enter, msg_leave, msg_drop, accepts: std::cell::Cell::new(false) }.into()
    }

    fn post(&self, msg: u32) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn has_files(obj: &IDataObject) -> bool {
    unsafe { obj.QueryGetData(&hdrop_format()).is_ok() }
}

fn read_files(obj: &IDataObject) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mut medium) = obj.GetData(&hdrop_format()) else {
            return out;
        };
        let hdrop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        for i in 0..count.min(64) {
            let len = DragQueryFileW(hdrop, i, None);
            if len > 0 {
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}

fn set_effect(p: *mut DROPEFFECT, e: DROPEFFECT) {
    if !p.is_null() {
        unsafe { *p = e };
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, obj: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        let own = DRAGGING_OUT.with(|d| d.get());
        let ok = !own && obj.as_ref().map(has_files).unwrap_or(false);
        self.accepts.set(ok);
        set_effect(effect, if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE });
        if ok {
            self.post(self.msg_enter);
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        set_effect(effect, if self.accepts.get() { DROPEFFECT_COPY } else { DROPEFFECT_NONE });
        Ok(())
    }

    fn DragLeave(&self) -> windows_core::Result<()> {
        if self.accepts.replace(false) {
            self.post(self.msg_leave);
        }
        Ok(())
    }

    fn Drop(&self, obj: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        let files = obj.as_ref().map(read_files).unwrap_or_default();
        self.accepts.set(false);
        set_effect(effect, if files.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY });
        DROPPED.with(|d| *d.borrow_mut() = files);
        self.post(self.msg_drop);
        Ok(())
    }
}

thread_local! {
    /// True while the island itself is the drag source, so it ignores its own drag.
    pub static DRAGGING_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts a drag of plain text. Blocks like `drag_out`.
pub fn drag_text(hwnd: HWND, text: &str) {
    let obj = text_object(text);
    DRAGGING_OUT.with(|d| d.set(true));
    unsafe {
        let _ = windows::Win32::UI::Shell::SHDoDragDrop(Some(hwnd), &obj, None, DROPEFFECT_COPY);
    }
    DRAGGING_OUT.with(|d| d.set(false));
}

/// Offers one piece of Unicode text, and only that: the shell's own data object claims to hold
/// files too, which sends some programs the wrong way.
#[implement(IDataObject)]
struct TextObject {
    utf16: Vec<u16>,
}

fn text_object(text: &str) -> IDataObject {
    TextObject { utf16: text.encode_utf16().chain(std::iter::once(0)).collect() }.into()
}

fn text_format() -> FORMATETC {
    const CF_UNICODETEXT: u16 = 13;
    FORMATETC { cfFormat: CF_UNICODETEXT, ..hdrop_format() }
}

impl IDataObject_Impl for TextObject_Impl {
    fn GetData(&self, format: *const FORMATETC) -> windows_core::Result<STGMEDIUM> {
        use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
        self.QueryGetData(format).ok()?;
        unsafe {
            // Whoever asked frees it.
            let mem = GlobalAlloc(GMEM_MOVEABLE, self.utf16.len() * 2)?;
            let ptr = GlobalLock(mem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(self.utf16.as_ptr(), ptr, self.utf16.len());
                let _ = GlobalUnlock(mem);
            }
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: mem },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows_core::Result<()> {
        Err(DV_E_FORMATETC.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        let want = text_format();
        let fits = unsafe { format.as_ref() }.is_some_and(|f| f.cfFormat == want.cfFormat && f.tymed & want.tymed != 0);
        if fits { S_OK } else { DV_E_FORMATETC }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        if let Some(o) = unsafe { out.as_mut() } {
            o.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> windows_core::Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { windows::Win32::UI::Shell::SHCreateStdEnumFmtEtc(&[text_format()]) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows_core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> windows_core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> windows_core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Starts a shell drag of `paths` (Explorer, mail, chat apps...). Blocks in a
/// modal loop until the drop finishes, so the caller must not hold any borrow
/// of window state. Files are offered for copy or link, never move, so the
/// shelf's references stay valid.
pub fn drag_out(hwnd: HWND, paths: &[String]) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Ole::DROPEFFECT_LINK;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
    };

    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if unsafe { SHParseDisplayName(&HSTRING::from(p.as_str()), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null() {
            pidls.push(pidl);
        }
    }
    if pidls.is_empty() {
        return false;
    }
    let ok = unsafe {
        let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
        let started = SHCreateShellItemArrayFromIDLists(&consts)
            .and_then(|arr| arr.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
            .map(|obj| {
                DRAGGING_OUT.with(|d| d.set(true));
                let _ = SHDoDragDrop(Some(hwnd), &obj, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
                DRAGGING_OUT.with(|d| d.set(false));
            });
        started.is_ok()
    };
    for p in pidls {
        unsafe { ILFree(Some(p as *const _)) };
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_text_can_be_read_back() {
        use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let obj = text_object("naïve ✓ text");
            assert!(!has_files(&obj));
            let mut m = obj.GetData(&text_format()).unwrap();
            let p = GlobalLock(m.u.hGlobal) as *const u16;
            let len = (0..).take_while(|i| *p.add(*i) != 0).count();
            assert_eq!(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)), "naïve ✓ text");
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
        }
    }
}
