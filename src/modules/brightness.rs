//! Display brightness on a worker thread.
//!
//! Laptop panels are driven through WMI (`root\WMI` / `WmiMonitorBrightness`),
//! external monitors through DDC/CI. Both can take tens of milliseconds, so
//! nothing here ever runs on the UI thread.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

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
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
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
            .name("inkpill-brightness".into())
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
    // DDC/CI handles are slow to enumerate, so keep them for the life of the worker.
    let mut ddc: Option<Ddc> = None;
    let mut ddc_tried = false;
    let mut last: Option<BrightnessState> = None;
    let publish = |state: BrightnessState| {
        let _ = tx.send(state);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    };
    let has_events = wmi.as_ref().is_some_and(|w| w.events.is_some());
    // Without push events (DDC monitors, odd drivers) fall back to polling.
    let poll_every = if has_events { Duration::from_millis(2500) } else { Duration::from_millis(500) };
    let mut next_poll = Instant::now();
    loop {
        let mut pending: Option<f32> = None;
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(v) => pending = Some(v),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Coalesce slider drags: only the newest value matters.
        while let Ok(v) = rx.try_recv() {
            pending = Some(v);
        }
        if let Some(v) = pending {
            let ok = wmi.as_ref().map(|w| w.set((v * 100.0).round() as u8)).unwrap_or(false);
            let ok = ok || {
                if !ddc_tried {
                    ddc = Ddc::open();
                    ddc_tried = true;
                }
                ddc.as_ref().map(|d| d.set(v)).unwrap_or(false)
            };
            // No read-back after a write: the UI already knows the value it asked for.
            let state = BrightnessState { level: v, supported: ok || last.map(|l| l.supported).unwrap_or(false) };
            last = Some(state);
            // Our own write also fires an event; drop it so it doesn't pop a HUD.
            if let Some(w) = wmi.as_ref() {
                let _ = w.poll_events();
            }
            publish(state);
            next_poll = Instant::now() + poll_every;
            continue;
        }
        // Push path: a brightness key / Windows slider fired a WMI event.
        let mut fresh: Option<BrightnessState> = wmi
            .as_ref()
            .and_then(|w| w.poll_events())
            .map(|pct| BrightnessState { level: pct as f32 / 100.0, supported: true });
        if fresh.is_none() && Instant::now() >= next_poll {
            next_poll = Instant::now() + poll_every;
            fresh = wmi
                .as_ref()
                .and_then(|w| w.get())
                .map(|pct| BrightnessState { level: pct as f32 / 100.0, supported: true })
                .or_else(|| {
                    if !ddc_tried {
                        ddc = Ddc::open();
                        ddc_tried = true;
                    }
                    ddc.as_ref().and_then(|d| d.get())
                })
                .or(if last.is_none() { Some(BrightnessState::default()) } else { None });
        }
        if let Some(state) = fresh {
            let changed = last
                .map(|l| (l.level - state.level).abs() > 0.004 || l.supported != state.supported)
                .unwrap_or(true);
            if changed {
                last = Some(state);
                publish(state);
            }
        }
    }
}

struct Wmi {
    svc: IWbemServices,
    /// Instance path and input-parameter template for WmiSetBrightness, resolved once.
    method: Option<(BSTR, IWbemClassObject)>,
    /// Push notifications for brightness changes (Fn keys, Windows slider): near-instant HUD.
    events: Option<IEnumWbemClassObject>,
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
            let mut me = Self { svc, method: None, events: None };
            // Only keep WMI if this machine actually exposes a controllable panel.
            me.get()?;
            me.method = me.prepare_set();
            me.events = me
                .svc
                .ExecNotificationQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok();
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

    /// Drains pending brightness events without blocking; returns the newest level (0..100).
    fn poll_events(&self) -> Option<u8> {
        let en = self.events.as_ref()?;
        let mut latest = None;
        for _ in 0..8 {
            let mut objs = [None];
            let mut returned = 0u32;
            unsafe {
                let _ = en.Next(0, &mut objs, &mut returned);
            }
            if returned == 0 {
                break;
            }
            if let Some(obj) = objs[0].take() {
                let mut v = VARIANT::default();
                if unsafe { obj.Get(w!("Brightness"), 0, &mut v, None, None) }.is_ok() {
                    if let Ok(n) = i32::try_from(&v) {
                        latest = Some(n.clamp(0, 100) as u8);
                    }
                }
            }
        }
        latest
    }

    fn prepare_set(&self) -> Option<(BSTR, IWbemClassObject)> {
        unsafe {
            let inst = self.first("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")?;
            let mut path = VARIANT::default();
            inst.Get(w!("__PATH"), 0, &mut path, None, None).ok()?;
            let path = BSTR::try_from(&path).ok()?;
            let mut class = None;
            self.svc
                .GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), Default::default(), None, Some(&mut class), None)
                .ok()?;
            let class = class?;
            let mut in_def = None;
            class.GetMethod(w!("WmiSetBrightness"), 0, &mut in_def, std::ptr::null_mut()).ok()?;
            Some((path, in_def?))
        }
    }

    fn set(&self, pct: u8) -> bool {
        let Some((path, in_def)) = &self.method else {
            return false;
        };
        unsafe {
            let Ok(params) = in_def.SpawnInstance(0) else {
                return false;
            };
            let timeout = VARIANT::from(1i32);
            let level = VARIANT::from(pct as i32);
            if params.Put(w!("Timeout"), 0, &timeout, 0).is_err() || params.Put(w!("Brightness"), 0, &level, 0).is_err() {
                return false;
            }
            self.svc
                .ExecMethod(path, &BSTR::from("WmiSetBrightness"), Default::default(), None, &params, None, None)
                .is_ok()
        }
    }
}

/// A DDC/CI-capable monitor kept open between calls.
struct Ddc {
    mons: Vec<PHYSICAL_MONITOR>,
    lo: u32,
    hi: u32,
}

impl Ddc {
    fn open() -> Option<Self> {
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
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(mons[0].hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 || hi <= lo {
                let _ = DestroyPhysicalMonitors(&mons);
                return None;
            }
            Some(Self { mons, lo, hi })
        }
    }

    fn get(&self) -> Option<BrightnessState> {
        unsafe {
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(self.mons[0].hPhysicalMonitor, &mut lo, &mut cur, &mut hi) == 0 || hi <= lo {
                return None;
            }
            Some(BrightnessState { level: (cur.saturating_sub(lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0), supported: true })
        }
    }

    fn set(&self, v: f32) -> bool {
        let target = self.lo + (v * (self.hi - self.lo) as f32).round() as u32;
        unsafe { SetMonitorBrightness(self.mons[0].hPhysicalMonitor, target) != 0 }
    }
}

impl Drop for Ddc {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyPhysicalMonitors(&self.mons);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live probe: `cargo test brightness_events -- --ignored --nocapture`, then change brightness elsewhere.
    #[test]
    #[ignore]
    fn brightness_events() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let w = Wmi::connect().expect("wmi");
        println!("events subscribed: {}", w.events.is_some());
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(8) {
            if let Some(p) = w.poll_events() {
                println!("event after {:?}: {p}%", t0.elapsed());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
