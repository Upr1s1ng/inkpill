//! Event-driven peeks for devices and networks: USB plug/unplug, Bluetooth
//! connect/disconnect, and Wi-Fi / Ethernet / VPN changes.
//!
//! Nothing here polls:
//! * USB arrives as `WM_DEVICECHANGE` on the island window itself.
//! * Bluetooth uses a WinRT `DeviceWatcher`, which sleeps until Windows reports a change.
//! * The network uses `NetworkInformation.NetworkStatusChanged`, debounced because
//!   Windows fires a burst of events for one real change.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{IInspectable, GUID, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::TypedEventHandler;
use windows::Networking::Connectivity::{
    ConnectionProfile, NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_PHANTOM, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName, DEVPROPTYPE,
    DEVPROP_TYPE_STRING,
};
use windows::Win32::Foundation::{DEVPROPKEY, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, RegisterDeviceNotificationW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_DEVICEINTERFACE,
    DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, DEV_BROADCAST_HDR,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetKind {
    Wifi,
    Wired,
    Vpn,
    Offline,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeviceEvent {
    Usb { connected: bool, name: String },
    Bluetooth { connected: bool, name: String },
    Network { kind: NetKind, up: bool, name: String },
}

impl DeviceEvent {
    /// Peek (title, subtitle).
    pub fn text(&self) -> (String, String) {
        let (title, sub) = match self {
            Self::Usb { connected, name } => (if *connected { "USB device connected" } else { "USB device removed" }, name.as_str()),
            Self::Bluetooth { connected, name } => (if *connected { "Bluetooth connected" } else { "Bluetooth disconnected" }, name.as_str()),
            Self::Network { kind, up, name } => match (kind, up) {
                (NetKind::Wifi, true) => ("Wi-Fi connected", name.as_str()),
                (NetKind::Wired, true) => ("Ethernet connected", name.as_str()),
                (NetKind::Vpn, true) => ("VPN connected", name.as_str()),
                (NetKind::Vpn, false) => ("VPN disconnected", name.as_str()),
                _ => ("No internet", "Connection lost"),
            },
        };
        (title.to_string(), sub.to_string())
    }
}

/// Bluetooth + network watchers on background threads. USB is handled in the
/// window procedure (see [`register_usb_notifications`] and [`usb_event`]).
pub struct DeviceMonitor {
    rx: Receiver<DeviceEvent>,
}

impl DeviceMonitor {
    pub fn spawn(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        let raw = hwnd.0 as isize;
        let bt_tx = tx.clone();
        std::thread::Builder::new().name("inkpill-bluetooth".into()).spawn(move || bluetooth_watch(bt_tx, raw, msg)).ok();
        std::thread::Builder::new().name("inkpill-network".into()).spawn(move || network_watch(tx, raw, msg)).ok();
        Self { rx }
    }

    /// Events since the last call (oldest first).
    pub fn drain(&self) -> Vec<DeviceEvent> {
        self.rx.try_iter().collect()
    }
}

fn notify(tx: &Sender<DeviceEvent>, hwnd: isize, msg: u32, ev: DeviceEvent) {
    if tx.send(ev).is_ok() {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------------------
// USB (WM_DEVICECHANGE)
// ---------------------------------------------------------------------------

/// GUID_DEVINTERFACE_USB_DEVICE: one notification per USB device, not per interface.
const USB_DEVICE_INTERFACE: GUID = GUID::from_u128(0xA5DCBF10_6530_11D2_901F_00C04FB951ED);

/// Asks Windows to send `WM_DEVICECHANGE` to `hwnd` when a USB device comes or goes.
pub fn register_usb_notifications(hwnd: HWND) {
    let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
        dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
        dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
        dbcc_reserved: 0,
        dbcc_classguid: USB_DEVICE_INTERFACE,
        dbcc_name: [0],
    };
    unsafe {
        let _ = RegisterDeviceNotificationW(HANDLE(hwnd.0), &filter as *const _ as *const c_void, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
}

/// `\\?\USB#VID_046D&PID_C52B#5&2d4e5f6&0&2#{guid}` -> `USB\VID_046D&PID_C52B\5&2D4E5F6&0&2`.
pub fn instance_id_from_path(path: &str) -> Option<String> {
    let p = path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix(r"\\.\")).unwrap_or(path);
    let mut parts = p.split('#');
    let (bus, hw, inst) = (parts.next()?, parts.next()?, parts.next()?);
    if bus.is_empty() || hw.is_empty() || inst.is_empty() {
        return None;
    }
    Some(format!("{bus}\\{hw}\\{inst}").to_ascii_uppercase())
}

/// Hubs come and go with the devices behind them; naming them is just noise.
fn is_noise(name: &str) -> bool {
    name.to_ascii_lowercase().contains("hub")
}

/// Turns a `WM_DEVICECHANGE` into a USB event, or `None` for anything else.
///
/// # Safety
/// `lparam` must be the value Windows delivered with that `WM_DEVICECHANGE`.
pub unsafe fn usb_event(wparam: usize, lparam: isize) -> Option<DeviceEvent> {
    let connected = match wparam as u32 {
        DBT_DEVICEARRIVAL => true,
        DBT_DEVICEREMOVECOMPLETE => false,
        _ => return None,
    };
    if lparam == 0 {
        return None;
    }
    let hdr = unsafe { &*(lparam as *const DEV_BROADCAST_HDR) };
    let name_off = std::mem::offset_of!(DEV_BROADCAST_DEVICEINTERFACE_W, dbcc_name);
    if hdr.dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE || (hdr.dbch_size as usize) <= name_off {
        return None;
    }
    let max_units = (hdr.dbch_size as usize - name_off) / 2;
    let units = unsafe {
        let base = (lparam as *const u8).add(name_off) as *const u16;
        std::slice::from_raw_parts(base, max_units)
    };
    let len = units.iter().position(|&c| c == 0).unwrap_or(max_units);
    let path = String::from_utf16_lossy(&units[..len]);
    let inst = instance_id_from_path(&path)?;
    let name = friendly_name(&inst).unwrap_or_else(|| "USB device".to_string());
    if is_noise(&name) {
        return None;
    }
    Some(DeviceEvent::Usb { connected, name })
}

/// The name Windows shows for a device. Works for unplugged ("phantom") devices too,
/// which is what a removal notification needs.
fn friendly_name(instance_id: &str) -> Option<String> {
    let wide: Vec<u16> = instance_id.encode_utf16().chain(Some(0)).collect();
    let mut dev = 0u32;
    if unsafe { CM_Locate_DevNodeW(&mut dev, PCWSTR(wide.as_ptr()), CM_LOCATE_DEVNODE_PHANTOM) } != CR_SUCCESS {
        return None;
    }
    [&DEVPKEY_Device_BusReportedDeviceDesc, &DEVPKEY_Device_FriendlyName, &DEVPKEY_Device_DeviceDesc]
        .into_iter()
        .filter_map(|key| devnode_string(dev, key))
        .map(|s| s.trim().to_string())
        .find(|s| !s.is_empty())
}

fn devnode_string(dev: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut ptype = DEVPROPTYPE(0);
    let mut size = 0u32;
    // The first call only reports how large the value is.
    if unsafe { CM_Get_DevNode_PropertyW(dev, key, &mut ptype, None, &mut size, 0) } != CR_BUFFER_SMALL || size < 2 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let r = unsafe { CM_Get_DevNode_PropertyW(dev, key, &mut ptype, Some(buf.as_mut_ptr()), &mut size, 0) };
    if r != CR_SUCCESS || ptype != DEVPROP_TYPE_STRING {
        return None;
    }
    let units: Vec<u16> = buf[..size as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

// ---------------------------------------------------------------------------
// Bluetooth (WinRT DeviceWatcher)
// ---------------------------------------------------------------------------

/// Reports devices as they enter or leave the "connected" set. The initial
/// enumeration (devices already connected at launch) is remembered silently.
fn bluetooth_watch(tx: Sender<DeviceEvent>, hwnd: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected) else {
        return;
    };
    let Ok(watcher) = DeviceInformation::CreateWatcherAqsFilter(&selector) else {
        return;
    };
    let names: Arc<Mutex<HashMap<String, String>>> = Arc::default();
    let ready = Arc::new(AtomicBool::new(false));

    let (names_a, ready_a, tx_a) = (names.clone(), ready.clone(), tx.clone());
    let added = TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, info| {
        let info = info.ok()?;
        let (id, name) = (info.Id()?.to_string(), info.Name()?.to_string());
        if let Ok(mut m) = names_a.lock() {
            m.insert(id, name.clone());
        }
        if ready_a.load(Ordering::Relaxed) && !name.is_empty() {
            notify(&tx_a, hwnd, msg, DeviceEvent::Bluetooth { connected: true, name });
        }
        Ok(())
    });
    let (names_r, ready_r, tx_r) = (names, ready.clone(), tx);
    let removed = TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, update| {
        let id = update.ok()?.Id()?.to_string();
        let name = names_r.lock().ok().and_then(|mut m| m.remove(&id));
        if let (true, Some(name)) = (ready_r.load(Ordering::Relaxed), name) {
            if !name.is_empty() {
                notify(&tx_r, hwnd, msg, DeviceEvent::Bluetooth { connected: false, name });
            }
        }
        Ok(())
    });
    let done = TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
        ready.store(true, Ordering::Relaxed);
        Ok(())
    });
    if watcher.Added(&added).is_err() || watcher.Removed(&removed).is_err() || watcher.EnumerationCompleted(&done).is_err() {
        return;
    }
    if watcher.Start().is_err() {
        return;
    }
    // The watcher and its handlers live on this frame; just keep the thread parked.
    loop {
        std::thread::park();
    }
}

// ---------------------------------------------------------------------------
// Network (Wi-Fi / Ethernet / VPN)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NetState {
    /// The physical connection that carries traffic.
    pub primary: Option<(NetKind, String)>,
    /// A VPN / tunnel adapter with connectivity.
    pub vpn: Option<String>,
}

/// What changed between two snapshots, as peek events.
pub fn net_diff(prev: &NetState, cur: &NetState) -> Vec<DeviceEvent> {
    let mut out = Vec::new();
    if prev.primary != cur.primary {
        match (&prev.primary, &cur.primary) {
            (_, Some((kind, name))) => out.push(DeviceEvent::Network { kind: *kind, up: true, name: name.clone() }),
            (Some(_), None) => out.push(DeviceEvent::Network { kind: NetKind::Offline, up: false, name: String::new() }),
            (None, None) => {}
        }
    }
    if prev.vpn != cur.vpn {
        match (&prev.vpn, &cur.vpn) {
            (_, Some(name)) => out.push(DeviceEvent::Network { kind: NetKind::Vpn, up: true, name: name.clone() }),
            (Some(name), None) => out.push(DeviceEvent::Network { kind: NetKind::Vpn, up: false, name: name.clone() }),
            (None, None) => {}
        }
    }
    out
}

/// PPP, "proprietary virtual" and tunnel adapters: where VPN clients live.
fn is_tunnel_type(iana: u32) -> bool {
    matches!(iana, 23 | 53 | 131)
}

fn has_internet(p: &ConnectionProfile) -> bool {
    matches!(
        p.GetNetworkConnectivityLevel(),
        Ok(NetworkConnectivityLevel::InternetAccess | NetworkConnectivityLevel::ConstrainedInternetAccess)
    )
}

fn profile_kind(p: &ConnectionProfile) -> (bool, NetKind, String) {
    let iana = p.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).unwrap_or(0);
    let name = p.ProfileName().map(|n| n.to_string()).unwrap_or_default();
    let kind = if p.IsWlanConnectionProfile().unwrap_or(false) { NetKind::Wifi } else { NetKind::Wired };
    (is_tunnel_type(iana), kind, name)
}

pub fn net_snapshot() -> NetState {
    let mut st = NetState::default();
    // Start from the profile Windows routes the internet through.
    if let Ok(p) = NetworkInformation::GetInternetConnectionProfile() {
        if has_internet(&p) {
            let (tunnel, kind, name) = profile_kind(&p);
            if tunnel {
                st.vpn = Some(name);
            } else {
                st.primary = Some((kind, name));
            }
        }
    }
    // Then look at every other connected profile for the half that is still missing.
    if let Ok(list) = NetworkInformation::GetConnectionProfiles() {
        for p in list {
            if !has_internet(&p) {
                continue;
            }
            let (tunnel, kind, name) = profile_kind(&p);
            if tunnel {
                st.vpn.get_or_insert(name);
            } else if st.primary.is_none() {
                st.primary = Some((kind, name));
            }
        }
    }
    st
}

fn network_watch(tx: Sender<DeviceEvent>, hwnd: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (sig_tx, sig_rx) = mpsc::channel::<()>();
    let handler = NetworkStatusChangedEventHandler::new(move |_| {
        let _ = sig_tx.send(());
        Ok(())
    });
    if NetworkInformation::NetworkStatusChanged(&handler).is_err() {
        return;
    }
    let mut last = net_snapshot();
    while sig_rx.recv().is_ok() {
        // One real change produces a burst of events: wait until it goes quiet.
        while sig_rx.recv_timeout(Duration::from_millis(1200)).is_ok() {}
        let cur = net_snapshot();
        for ev in net_diff(&last, &cur) {
            notify(&tx, hwnd, msg, ev);
        }
        last = cur;
    }
    drop(handler);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wifi(name: &str) -> NetState {
        NetState { primary: Some((NetKind::Wifi, name.into())), vpn: None }
    }

    #[test]
    fn usb_paths_become_instance_ids() {
        assert_eq!(
            instance_id_from_path(r"\\?\USB#VID_046D&PID_C52B#5&2d4e5f6&0&2#{a5dcbf10-6530-11d2-901f-00c04fb951ed}").as_deref(),
            Some(r"USB\VID_046D&PID_C52B\5&2D4E5F6&0&2")
        );
        assert_eq!(instance_id_from_path(r"\\?\USB#VID_1&PID_2#SER#{x}").as_deref(), Some(r"USB\VID_1&PID_2\SER"));
        assert!(instance_id_from_path("nonsense").is_none());
        assert!(instance_id_from_path(r"\\?\USB##x#{y}").is_none());
    }

    /// A `DEV_BROADCAST_DEVICEINTERFACE_W` as Windows would hand it to the window procedure.
    fn broadcast(path: &str, devtype: u32) -> Vec<u32> {
        let name: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let name_off = std::mem::offset_of!(DEV_BROADCAST_DEVICEINTERFACE_W, dbcc_name);
        let size = name_off + name.len() * 2;
        let mut buf = vec![0u32; size.div_ceil(4)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 4) };
        bytes[0..4].copy_from_slice(&(size as u32).to_le_bytes());
        bytes[4..8].copy_from_slice(&devtype.to_le_bytes());
        for (i, u) in name.iter().enumerate() {
            bytes[name_off + i * 2..name_off + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        buf
    }

    fn usb_event_for(path: &str, wparam: u32, devtype: u32) -> Option<DeviceEvent> {
        let buf = broadcast(path, devtype);
        unsafe { usb_event(wparam as usize, buf.as_ptr() as isize) }
    }

    #[test]
    fn device_change_messages_become_usb_events() {
        let path = r"\\?\USB#VID_DEAD&PID_BEEF#NOSUCHSERIAL#{a5dcbf10-6530-11d2-901f-00c04fb951ed}";
        let t = DBT_DEVTYP_DEVICEINTERFACE.0;
        // Unknown device: still reported, under a generic name.
        let on = usb_event_for(path, DBT_DEVICEARRIVAL, t);
        assert_eq!(on, Some(DeviceEvent::Usb { connected: true, name: "USB device".into() }));
        let off = usb_event_for(path, DBT_DEVICEREMOVECOMPLETE, t);
        assert_eq!(off, Some(DeviceEvent::Usb { connected: false, name: "USB device".into() }));
        // Other WM_DEVICECHANGE flavours, other device types and null payloads are ignored.
        assert_eq!(usb_event_for(path, 0x0007, t), None); // DBT_DEVNODES_CHANGED
        assert_eq!(usb_event_for(path, DBT_DEVICEARRIVAL, 3), None); // DBT_DEVTYP_VOLUME
        assert_eq!(unsafe { usb_event(DBT_DEVICEARRIVAL as usize, 0) }, None);
        // A path that is not a device interface path.
        assert_eq!(usb_event_for("garbage", DBT_DEVICEARRIVAL, t), None);
    }

    #[test]
    fn hubs_are_noise() {
        assert!(is_noise("Generic USB Hub"));
        assert!(is_noise("USB Root Hub (USB 3.0)"));
        assert!(!is_noise("Logitech USB Receiver"));
    }

    #[test]
    fn peek_text() {
        let usb = DeviceEvent::Usb { connected: true, name: "Razer Viper".into() };
        assert_eq!(usb.text(), ("USB device connected".into(), "Razer Viper".into()));
        let bt = DeviceEvent::Bluetooth { connected: false, name: "WH-1000XM5".into() };
        assert_eq!(bt.text().0, "Bluetooth disconnected");
        let off = DeviceEvent::Network { kind: NetKind::Offline, up: false, name: String::new() };
        assert_eq!(off.text(), ("No internet".into(), "Connection lost".into()));
        let vpn = DeviceEvent::Network { kind: NetKind::Vpn, up: false, name: "Work".into() };
        assert_eq!(vpn.text(), ("VPN disconnected".into(), "Work".into()));
    }

    #[test]
    fn no_change_no_event() {
        assert!(net_diff(&wifi("Home"), &wifi("Home")).is_empty());
        assert!(net_diff(&NetState::default(), &NetState::default()).is_empty());
    }

    #[test]
    fn connecting_dropping_and_roaming() {
        let up = net_diff(&NetState::default(), &wifi("Home"));
        assert_eq!(up, vec![DeviceEvent::Network { kind: NetKind::Wifi, up: true, name: "Home".into() }]);
        let down = net_diff(&wifi("Home"), &NetState::default());
        assert_eq!(down, vec![DeviceEvent::Network { kind: NetKind::Offline, up: false, name: String::new() }]);
        // Switching network reports the new one.
        let hop = net_diff(&wifi("Home"), &wifi("Cafe"));
        assert_eq!(hop.len(), 1);
        assert_eq!(hop[0].text().1, "Cafe");
    }

    #[test]
    fn vpn_comes_and_goes_independently() {
        let mut with_vpn = wifi("Home");
        with_vpn.vpn = Some("Work VPN".into());
        let on = net_diff(&wifi("Home"), &with_vpn);
        assert_eq!(on, vec![DeviceEvent::Network { kind: NetKind::Vpn, up: true, name: "Work VPN".into() }]);
        let off = net_diff(&with_vpn, &wifi("Home"));
        assert_eq!(off, vec![DeviceEvent::Network { kind: NetKind::Vpn, up: false, name: "Work VPN".into() }]);
    }

    #[test]
    fn tunnel_types() {
        assert!(is_tunnel_type(23) && is_tunnel_type(53) && is_tunnel_type(131));
        assert!(!is_tunnel_type(6) && !is_tunnel_type(71));
    }

    /// Reads the real network state: `cargo test -- --ignored --nocapture net_snapshot_live`.
    #[test]
    #[ignore = "reads this machine's network state"]
    fn net_snapshot_live() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let s = net_snapshot();
        println!("network snapshot: {s:?}");
    }

    /// `INKPILL_TEST_USB_ID='USB\VID_..&PID_..\serial' cargo test -- --ignored --nocapture usb_name_live`.
    #[test]
    #[ignore = "needs INKPILL_TEST_USB_ID of a real device"]
    fn usb_name_live() {
        let id = std::env::var("INKPILL_TEST_USB_ID").expect("set INKPILL_TEST_USB_ID");
        let name = friendly_name(&id);
        println!("{id} -> {name:?}");
        assert!(name.is_some());
    }

    /// Starts the Bluetooth watcher and waits for the initial enumeration to finish.
    #[test]
    #[ignore = "talks to the Bluetooth stack"]
    fn bluetooth_watcher_starts_live() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let selector = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).unwrap();
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector).unwrap();
        let (tx, rx) = mpsc::channel::<()>();
        let done = TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
            let _ = tx.send(());
            Ok(())
        });
        let found = Arc::new(Mutex::new(Vec::<String>::new()));
        let found2 = found.clone();
        let added = TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, info| {
            let n = info.ok()?.Name()?.to_string();
            found2.lock().unwrap().push(n);
            Ok(())
        });
        watcher.Added(&added).unwrap();
        watcher.EnumerationCompleted(&done).unwrap();
        watcher.Start().unwrap();
        rx.recv_timeout(Duration::from_secs(15)).expect("enumeration should complete");
        println!("already-connected Bluetooth devices: {:?}", found.lock().unwrap());
        watcher.Stop().unwrap();
    }
}
