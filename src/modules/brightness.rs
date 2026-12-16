//! Display brightness on a worker thread.
//!
//! Laptop panels are driven through WMI (`root\WMI` / `WmiMonitorBrightness`),
//! external monitors through DDC/CI. Both can take tens of milliseconds, so
//! nothing here ever runs on the UI thread.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use windows::core::{w, BSTR};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrightnessState {
    pub level: f32,
    pub supported: bool,
}

impl Default for BrightnessState {
    fn default() -> Self {
        Self {
            level: 0.75,
            supported: false,
        }
    }
}

pub struct BrightnessWorker {
    tx: Sender<f32>,
    rx: Receiver<BrightnessState>,
}

impl BrightnessWorker {
    pub fn spawn(hwnd: HWND, msg: u32) -> Self {
        let (set_tx, set_rx) = mpsc::channel::<f32>();
        let (st_tx, st_rx) = mpsc::channel::<BrightnessState>();
        let raw = hwnd.0 as isize;
        std::thread::Builder::new()
            .name("notch-brightness".into())
            .spawn(move || worker_main(set_rx, st_tx, raw, msg))
            .ok();
        Self {
            tx: set_tx,
            rx: st_rx,
        }
    }

    /// Requests a new brightness (0..1). Rapid calls are coalesced by the worker.
    pub fn set(&self, level: f32) {
        let _ = self.tx.send(level.clamp(0.0, 1.0));
    }

    pub fn latest(&self) -> Option<BrightnessState> {
        let mut out = None;
        while let Ok(s) = self.rx.try_recv() {
            out = Some(s);
        }
        out
    }
}

fn worker_main(rx: Receiver<f32>, tx: Sender<BrightnessState>, hwnd_raw: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let wmi = Wmi::connect();
    let mut last: Option<BrightnessState> = None;
    loop {
        let mut pending: Option<f32> = None;
        match rx.recv_timeout(Duration::from_millis(1500)) {
            Ok(v) => pending = Some(v),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Coalesce slider drags: only the newest value matters.
        while let Ok(v) = rx.try_recv() {
            pending = Some(v);
        }
        if let Some(v) = pending {
            let pct = (v * 100.0).round() as u8;
            let ok = wmi.as_ref().map(|w| w.set(pct)).unwrap_or(false);
            if !ok {
                ddc_set(v);
            }
        }
        let state = wmi
            .as_ref()
            .and_then(|w| w.get())
            .map(|pct| BrightnessState {
                level: pct as f32 / 100.0,
                supported: true,
            })
            .or_else(ddc_get)
            .unwrap_or_default();
        let changed = last
            .map(|l| (l.level - state.level).abs() > 0.004 || l.supported != state.supported)
            .unwrap_or(true);
        if changed || pending.is_some() {
            last = Some(state);
            let _ = tx.send(state);
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct Wmi {
    svc: IWbemServices,
}

impl Wmi {
    fn connect() -> Option<Self> {
        unsafe {
            let loc: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let svc = loc
                .ConnectServer(
                    &BSTR::from("root\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .ok()?;
            // RPC_C_AUTHN_WINNT = 10, RPC_C_AUTHZ_NONE = 0
            let _ = CoSetProxyBlanket(
                &svc,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            let me = Self { svc };
            // Only keep WMI if this machine actually exposes a controllable panel.
            me.get()?;
            Some(me)
        }
    }

    fn first(&self, query: &str) -> Option<IWbemClassObject> {
        unsafe {
            let en = self
                .svc
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(query),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;
            let mut objs = [None];
            let mut returned = 0u32;
            let _ = en.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if returned == 0 {
                return None;
            }
            objs[0].take()
        }
    }

    fn get(&self) -> Option<u8> {
        let obj = self.first("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
        unsafe {
            let mut v = VARIANT::default();
            obj.Get(w!("CurrentBrightness"), 0, &mut v, None, None).ok()?;
            let n = i32::try_from(&v).ok()?;
            Some(n.clamp(0, 100) as u8)
        }
    }

    fn set(&self, pct: u8) -> bool {
        unsafe {
            let Some(inst) =
                self.first("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")
            else {
                return false;
            };
            let mut path = VARIANT::default();
            if inst.Get(w!("__PATH"), 0, &mut path, None, None).is_err() {
                return false;
            }
            let Ok(path) = BSTR::try_from(&path) else {
                return false;
            };
            let mut class = None;
            if self
                .svc
                .GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    Default::default(),
                    None,
                    Some(&mut class),
                    None,
                )
                .is_err()
            {
                return false;
            }
            let Some(class) = class else {
                return false;
            };
            let mut in_def = None;
            if class
                .GetMethod(w!("WmiSetBrightness"), 0, &mut in_def, std::ptr::null_mut())
                .is_err()
            {
                return false;
            }
            let Some(in_def) = in_def else {
                return false;
            };
            let Ok(params) = in_def.SpawnInstance(0) else {
                return false;
            };
            let timeout = VARIANT::from(1i32);
            let level = VARIANT::from(pct as i32);
            if params.Put(w!("Timeout"), 0, &timeout, 0).is_err()
                || params.Put(w!("Brightness"), 0, &level, 0).is_err()
            {
                return false;
            }
            self.svc
                .ExecMethod(
                    &path,
                    &BSTR::from("WmiSetBrightness"),
                    Default::default(),
                    None,
                    &params,
                    None,
                    None,
                )
                .is_ok()
        }
    }
}

fn with_primary_monitor<T>(f: impl FnOnce(&PHYSICAL_MONITOR) -> Option<T>) -> Option<T> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            return None;
        }
        let out = f(&mons[0]);
        let _ = DestroyPhysicalMonitors(&mons);
        out
    }
}

fn ddc_get() -> Option<BrightnessState> {
    with_primary_monitor(|m| unsafe {
        let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 || hi <= lo {
            return None;
        }
        Some(BrightnessState {
            level: (cur.saturating_sub(lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0),
            supported: true,
        })
    })
}

fn ddc_set(v: f32) {
    let _ = with_primary_monitor(|m| unsafe {
        let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 || hi <= lo {
            return None;
        }
        let target = lo + (v * (hi - lo) as f32).round() as u32;
        Some(SetMonitorBrightness(m.hPhysicalMonitor, target) != 0)
    });
}
