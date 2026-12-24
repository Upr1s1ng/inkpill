//! A minimal UI Automation provider: the island is one text element whose name is what it
//! currently shows, and peeks / keyboard focus are announced as UIA notifications, so Narrator
//! and other screen readers can speak them.

use std::sync::Mutex;

use windows::core::{implement, Result, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

static NAME: Mutex<String> = Mutex::new(String::new());

#[implement(IRawElementProviderSimple)]
struct Provider {
    hwnd: HWND,
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<windows::core::IUnknown> {
        Err(windows::core::Error::empty())
    }

    #[allow(non_upper_case_globals)] // UIA constants
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_NamePropertyId => {
                let n = NAME.lock().unwrap_or_else(|e| e.into_inner());
                VARIANT::from(if n.is_empty() { "Inkpill" } else { n.as_str() })
            }
            UIA_ControlTypePropertyId => VARIANT::from(UIA_TextControlTypeId.0),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

fn provider(hwnd: HWND) -> IRawElementProviderSimple {
    Provider { hwnd }.into()
}

/// Answers `WM_GETOBJECT`; `None` = not a UIA request.
pub fn on_get_object(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    (lparam.0 as i32 == UiaRootObjectId)
        .then(|| unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &provider(hwnd)) })
}

/// Speaks `text` if a screen reader is running.
pub fn announce(hwnd: HWND, text: &str) {
    if text.is_empty() || !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let mut n = NAME.lock().unwrap_or_else(|e| e.into_inner());
    n.clear();
    n.push_str(text);
    drop(n);
    unsafe {
        let _ = UiaRaiseNotificationEvent(
            &provider(hwnd),
            NotificationKind_Other,
            NotificationProcessing_MostRecent,
            &BSTR::from(text),
            &BSTR::from("inkpill"),
        );
    }
}

/// Tells UIA the window is going away.
pub fn shutdown(hwnd: HWND) {
    unsafe {
        let _ = UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;

    #[test]
    fn provider_reports_its_name() {
        *NAME.lock().unwrap() = "Volume 40".into();
        let p = provider(HWND::default());
        let v = unsafe { p.GetPropertyValue(UIA_NamePropertyId) }.unwrap();
        assert_eq!(BSTR::try_from(&v).unwrap().to_string(), "Volume 40");
        assert!(p.cast::<windows::core::IUnknown>().is_ok());
    }
}
