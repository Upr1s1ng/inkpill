//! Connected Bluetooth devices (classic and low energy) and how full their batteries are.
//!
//! Two WinRT `DeviceWatcher`s report who is connected. One worker thread keeps the list and reads
//! levels shortly after a device connects, then every few minutes; with nothing connected it
//! sleeps. A level comes from the battery property Windows keeps for the device or, for low
//! energy devices, from the device's own Battery Service. No answer means no level.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use windows::core::{IInspectable, GUID, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicUuids, GattCommunicationStatus, GattDeviceService, GattServiceUuids,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPROPTYPE, DEVPROP_TYPE_BYTE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::devices::DeviceEvent;

/// Warn at this level, once, until the battery has clearly been charged again.
pub const LOW: u8 = 20;
const RECHARGED: u8 = 30;
/// Reads after connecting; headsets take a moment to send their level. Then one every `EVERY`.
const FIRST_READS: [Duration; 3] = [
    Duration::from_millis(1200),
    Duration::from_secs(4),
    Duration::from_secs(30),
];
const EVERY: Duration = Duration::from_secs(180);
/// A level this soon after connecting may still be the one from last time: show it, don't warn on it.
const SETTLED: Duration = Duration::from_secs(20);
/// A connected but sleeping device may not answer; its last level stands for this long.
const KEEP: Duration = Duration::from_secs(30 * 60);
/// Low energy mice and keyboards drop the link whenever they rest. Coming back sooner is not news.
const LE_QUIET: Duration = Duration::from_secs(30 * 60);
const GATT_TIMEOUT: Duration = Duration::from_secs(5);

/// A connected device as shown in Controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDevice {
    pub name: String,
    /// Percent; `None` when the device doesn't say.
    pub level: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Classic,
    Le,
}

enum Raw {
    Added(Link, String, String),
    Removed(Link, String),
    Ready(Link),
}

/// `BluetoothLE#BluetoothLE<adapter>-aa:bb:cc:dd:ee:ff` -> `AABBCCDDEEFF`.
fn address_of(id: &str) -> Option<String> {
    let (_, tail) = id.rsplit_once('-')?;
    let hex: String = tail.chars().filter(|c| *c != ':').collect();
    (hex.len() == 12 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_uppercase())
}

/// Whether a device node (`BTHENUM\..&0&AABBCCDDEEFF_C00000000`, `BTHLE\DEV_AABBCCDDEEFF\..`)
/// belongs to `addr`: the address must stand alone, not sit inside a longer number.
fn node_has_address(node: &str, addr: &str) -> bool {
    node.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(addr))
}

fn valid_level(raw: u8) -> Option<u8> {
    (raw <= 100).then_some(raw)
}

/// Headphones with both radios call the second one "LE_Name".
fn plain_name(name: &str) -> &str {
    name.strip_prefix("LE_")
        .or_else(|| name.strip_prefix("LE-"))
        .unwrap_or(name)
}

struct Conn {
    link: Link,
    id: String,
    addr: String,
    name: String,
    since: Instant,
    reads: usize,
    next_read: Instant,
    level: Option<u8>,
    level_at: Instant,
    /// The connect alert went out without a level.
    owed: bool,
    /// The classic half of this device left first.
    was_classic: bool,
}

impl Conn {
    /// The same gadget, seen through its other radio.
    fn same_device(&self, o: &Conn) -> bool {
        self.addr == o.addr
            || (self.link != o.link && plain_name(&self.name) == plain_name(&o.name))
    }
}

/// Who is connected and what to say about it. No Windows calls, so it can be tested.
#[derive(Default)]
struct Tracker {
    conns: Vec<Conn>,
    ready: [bool; 2],
    /// Addresses already warned about since their last charge.
    warned: HashSet<String>,
    le_left: HashMap<String, Instant>,
    shown: Vec<BtDevice>,
}

impl Tracker {
    fn on_raw(&mut self, raw: Raw, now: Instant) -> Vec<DeviceEvent> {
        match raw {
            Raw::Added(link, id, name) => self.added(link, id, name, now),
            Raw::Removed(link, id) => self.removed(link, &id, now),
            Raw::Ready(link) => {
                self.ready[link as usize] = true;
                Vec::new()
            }
        }
    }

    fn added(&mut self, link: Link, id: String, name: String, now: Instant) -> Vec<DeviceEvent> {
        let Some(addr) = address_of(&id) else {
            return Vec::new();
        };
        if name.is_empty() || self.conns.iter().any(|c| c.id == id) {
            return Vec::new();
        }
        let mut conn = Conn {
            link,
            id,
            addr,
            name,
            since: now,
            reads: 0,
            next_read: now + FIRST_READS[0],
            level: None,
            level_at: now,
            owed: false,
            was_classic: false,
        };
        let known = self.conns.iter().any(|c| c.same_device(&conn));
        let resting = link == Link::Le
            && self
                .le_left
                .get(&conn.addr)
                .is_some_and(|t| now.duration_since(*t) < LE_QUIET);
        let mut out = Vec::new();
        // Devices found while the watcher starts were connected before Inkpill was.
        if self.ready[link as usize] && !known && !resting {
            conn.owed = true;
            out.push(DeviceEvent::Bluetooth {
                connected: true,
                name: plain_name(&conn.name).to_string(),
            });
        }
        self.conns.push(conn);
        self.push_list(&mut out);
        out
    }

    fn removed(&mut self, link: Link, id: &str, now: Instant) -> Vec<DeviceEvent> {
        let Some(i) = self.conns.iter().position(|c| c.link == link && c.id == id) else {
            return Vec::new();
        };
        let gone = self.conns.remove(i);
        if link == Link::Le {
            self.le_left.insert(gone.addr.clone(), now);
        }
        let classic = link == Link::Classic || gone.was_classic;
        let mut out = Vec::new();
        if let Some(twin) = self.conns.iter_mut().find(|c| c.same_device(&gone)) {
            twin.was_classic |= classic;
        } else if classic {
            // A low energy device that leaves is usually only resting.
            out.push(DeviceEvent::Bluetooth {
                connected: false,
                name: plain_name(&gone.name).to_string(),
            });
        }
        self.push_list(&mut out);
        out
    }

    fn next_read(&self) -> Option<Instant> {
        self.conns.iter().map(|c| c.next_read).min()
    }

    fn due(&self, now: Instant) -> Vec<(Link, String, String)> {
        self.conns
            .iter()
            .filter(|c| c.next_read <= now)
            .map(|c| (c.link, c.id.clone(), c.addr.clone()))
            .collect()
    }

    /// Takes in what the devices answered. Ones that left in the meantime are ignored.
    fn on_levels(&mut self, levels: Vec<(String, Option<u8>)>, now: Instant) -> Vec<DeviceEvent> {
        for (id, level) in levels {
            let Some(c) = self.conns.iter_mut().find(|c| c.id == id) else {
                continue;
            };
            c.reads += 1;
            c.next_read = FIRST_READS
                .get(c.reads)
                .map_or(now + EVERY, |d| c.since + *d);
            if level.is_some() {
                (c.level, c.level_at) = (level, now);
            } else if now.duration_since(c.level_at) >= KEEP {
                c.level = None;
            }
        }
        let mut out = Vec::new();
        for group in self.groups() {
            let (dev, addrs) = self.describe(&group);
            let Some(level) = dev.level else { continue };
            for &i in &group {
                if std::mem::take(&mut self.conns[i].owed) {
                    out.push(DeviceEvent::BluetoothLevel {
                        name: dev.name.clone(),
                        level,
                    });
                }
            }
            if level >= RECHARGED {
                addrs.iter().for_each(|a| {
                    self.warned.remove(a);
                });
            }
            let settled = group.iter().any(|&i| {
                self.conns[i].level.is_some() && now.duration_since(self.conns[i].since) >= SETTLED
            });
            if level <= LOW && settled && !addrs.iter().any(|a| self.warned.contains(a)) {
                self.warned.extend(addrs);
                out.push(DeviceEvent::BluetoothLow {
                    name: dev.name,
                    level,
                });
            }
        }
        self.push_list(&mut out);
        out
    }

    /// Indexes into `conns`, one group per gadget.
    fn groups(&self) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = Vec::new();
        for (i, c) in self.conns.iter().enumerate() {
            match out.iter_mut().find(|g| self.conns[g[0]].same_device(c)) {
                Some(g) => g.push(i),
                None => out.push(vec![i]),
            }
        }
        out
    }

    fn describe(&self, group: &[usize]) -> (BtDevice, Vec<String>) {
        let conns = || group.iter().map(|&i| &self.conns[i]);
        let named = conns()
            .find(|c| c.link == Link::Classic)
            .unwrap_or(&self.conns[group[0]]);
        let level = conns()
            .filter(|c| c.level.is_some())
            .max_by_key(|c| c.level_at)
            .and_then(|c| c.level);
        (
            BtDevice {
                name: plain_name(&named.name).to_string(),
                level,
            },
            conns().map(|c| c.addr.clone()).collect(),
        )
    }

    fn push_list(&mut self, out: &mut Vec<DeviceEvent>) {
        let mut list: Vec<BtDevice> = self.groups().iter().map(|g| self.describe(g).0).collect();
        // Emptiest first: there is only room for a few.
        list.sort_by_key(|d| d.level.unwrap_or(u8::MAX));
        if list != self.shown {
            self.shown = list.clone();
            out.push(DeviceEvent::BluetoothList(list));
        }
    }
}

/// Runs until the app ends, handing every event to `emit`.
pub fn watch(emit: impl Fn(DeviceEvent)) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (tx, rx) = mpsc::channel();
    let status = BluetoothConnectionStatus::Connected;
    // The watchers stop when they are dropped, so they live as long as this function.
    let _watchers = [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(status)
            .and_then(|s| start_watcher(Link::Classic, &s, &tx)),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(status)
            .and_then(|s| start_watcher(Link::Le, &s, &tx)),
    ];
    drop(tx);
    let mut tracker = Tracker::default();
    loop {
        let raw = match tracker.next_read() {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match raw {
            Ok(raw) => tracker
                .on_raw(raw, Instant::now())
                .into_iter()
                .for_each(&emit),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let known = property_levels();
                let levels = tracker
                    .due(Instant::now())
                    .into_iter()
                    .map(|(link, id, addr)| {
                        let level = known
                            .iter()
                            .find(|(node, _)| node_has_address(node, &addr))
                            .map(|k| k.1);
                        let level = level.or_else(|| {
                            if link == Link::Le {
                                gatt_level(&id)
                            } else {
                                None
                            }
                        });
                        (id, level)
                    })
                    .collect();
                // Asking can take seconds: first hear who left meanwhile.
                while let Ok(raw) = rx.try_recv() {
                    tracker
                        .on_raw(raw, Instant::now())
                        .into_iter()
                        .for_each(&emit);
                }
                tracker
                    .on_levels(levels, Instant::now())
                    .into_iter()
                    .for_each(&emit);
            }
        }
    }
}

fn start_watcher(
    link: Link,
    selector: &HSTRING,
    tx: &Sender<Raw>,
) -> windows::core::Result<DeviceWatcher> {
    let watcher = DeviceInformation::CreateWatcherAqsFilter(selector)?;
    let t = tx.clone();
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, info| {
            let info = info.ok()?;
            let _ = t.send(Raw::Added(
                link,
                info.Id()?.to_string(),
                info.Name()?.to_string(),
            ));
            Ok(())
        },
    ))?;
    let t = tx.clone();
    watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, update| {
            let _ = t.send(Raw::Removed(link, update.ok()?.Id()?.to_string()));
            Ok(())
        }),
    )?;
    // Windows only keeps a watcher up to date when all of its events are handled.
    watcher.Updated(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| Ok(())),
    )?;
    let t = tx.clone();
    watcher.EnumerationCompleted(&TypedEventHandler::<DeviceWatcher, IInspectable>::new(
        move |_, _| {
            let _ = t.send(Raw::Ready(link));
            Ok(())
        },
    ))?;
    watcher.Start()?;
    Ok(watcher)
}

// ---------------------------------------------------------------------------
// Reading a level
// ---------------------------------------------------------------------------

/// The battery level Windows keeps on a Bluetooth device node (a byte, in percent). It is what
/// Windows' own Settings shows, but it has no name in the SDK headers.
const BATTERY_KEY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

/// (device node, level) for every Bluetooth node that has one.
fn property_levels() -> Vec<(String, u8)> {
    ["BTHENUM", "BTHLE", "BTHLEDevice", "BTHHFENUM"]
        .iter()
        .flat_map(|bus| present_nodes(bus))
        .filter_map(|node| Some((battery_property(&node)?, node)))
        .map(|(level, node)| (node, level))
        .collect()
}

fn present_nodes(enumerator: &str) -> Vec<String> {
    let filter = HSTRING::from(enumerator);
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0u32;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, &filter, flags) } != CR_SUCCESS || len < 2 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(&filter, &mut buf, flags) } != CR_SUCCESS {
        return Vec::new();
    }
    buf.split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn battery_property(node: &str) -> Option<u8> {
    let wide = HSTRING::from(node);
    let mut dev = 0u32;
    if unsafe { CM_Locate_DevNodeW(&mut dev, PCWSTR(wide.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
        != CR_SUCCESS
    {
        return None;
    }
    let (mut kind, mut value, mut size) = (DEVPROPTYPE(0), 0u8, 1u32);
    let r = unsafe {
        CM_Get_DevNode_PropertyW(dev, &BATTERY_KEY, &mut kind, Some(&mut value), &mut size, 0)
    };
    if r != CR_SUCCESS || kind != DEVPROP_TYPE_BYTE || size != 1 {
        return None;
    }
    valid_level(value)
}

/// `join()` waits forever, and a sleeping device can take very long to answer.
macro_rules! answer {
    ($op:expr) => {{
        let op = $op.ok()?;
        let (tx, rx) = mpsc::channel();
        op.when(move |r| {
            let _ = tx.send(r);
        })
        .ok()?;
        match rx.recv_timeout(GATT_TIMEOUT) {
            Ok(r) => r.ok()?,
            Err(_) => {
                let _ = op.Cancel();
                return None;
            }
        }
    }};
}

/// Asks a connected low energy device through its Battery Service (0x180F, level 0x2A19).
fn gatt_level(id: &str) -> Option<u8> {
    let dev = answer!(BluetoothLEDevice::FromIdAsync(&HSTRING::from(id)));
    // Asking a device that has just left would make Windows connect to it again.
    let level = if dev.ConnectionStatus() == Ok(BluetoothConnectionStatus::Connected) {
        battery_service(&dev)
    } else {
        None
    };
    let _ = dev.Close();
    level
}

fn battery_service(dev: &BluetoothLEDevice) -> Option<u8> {
    let found = answer!(dev.GetGattServicesForUuidAsync(GattServiceUuids::Battery().ok()?));
    let service = found.Services().ok()?.into_iter().next()?;
    let level = service_level(&service);
    let _ = service.Close();
    level
}

fn service_level(service: &GattDeviceService) -> Option<u8> {
    let found = answer!(
        service.GetCharacteristicsForUuidAsync(GattCharacteristicUuids::BatteryLevel().ok()?)
    );
    let level = found.Characteristics().ok()?.into_iter().next()?;
    let read = answer!(level.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached));
    if read.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let value = read.Value().ok()?;
    if value.Length().ok()? < 1 {
        return None;
    }
    valid_level(DataReader::FromBuffer(&value).ok()?.ReadByte().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HP: &str = "Bluetooth#Bluetooth11:22:33:44:55:66-aa:bb:cc:dd:ee:ff";
    const HP_LE: &str = "BluetoothLE#BluetoothLE11:22:33:44:55:66-77:bb:cc:dd:ee:01";
    const MOUSE: &str = "BluetoothLE#BluetoothLE11:22:33:44:55:66-01:02:03:04:05:06";

    struct Sim {
        t: Tracker,
        now: Instant,
    }

    impl Sim {
        fn new() -> Self {
            let mut s = Sim {
                t: Tracker::default(),
                now: Instant::now(),
            };
            s.raw(Raw::Ready(Link::Classic));
            s.raw(Raw::Ready(Link::Le));
            s
        }
        fn wait(&mut self, secs: u64) -> &mut Self {
            self.now += Duration::from_secs(secs);
            self
        }
        /// Alerts only; the list is checked through `list`.
        fn raw(&mut self, r: Raw) -> Vec<DeviceEvent> {
            alerts(self.t.on_raw(r, self.now))
        }
        fn add(&mut self, link: Link, id: &str, name: &str) -> Vec<DeviceEvent> {
            self.raw(Raw::Added(link, id.into(), name.into()))
        }
        fn drop(&mut self, link: Link, id: &str) -> Vec<DeviceEvent> {
            self.raw(Raw::Removed(link, id.into()))
        }
        fn read(&mut self, id: &str, level: Option<u8>) -> Vec<DeviceEvent> {
            alerts(self.t.on_levels(vec![(id.into(), level)], self.now))
        }
        fn list(&self) -> Vec<(&str, Option<u8>)> {
            self.t
                .shown
                .iter()
                .map(|d| (d.name.as_str(), d.level))
                .collect()
        }
    }

    fn alerts(ev: Vec<DeviceEvent>) -> Vec<DeviceEvent> {
        ev.into_iter()
            .filter(|e| !matches!(e, DeviceEvent::BluetoothList(_)))
            .collect()
    }
    fn on(name: &str) -> Vec<DeviceEvent> {
        vec![DeviceEvent::Bluetooth {
            connected: true,
            name: name.into(),
        }]
    }
    fn off(name: &str) -> Vec<DeviceEvent> {
        vec![DeviceEvent::Bluetooth {
            connected: false,
            name: name.into(),
        }]
    }
    fn low(name: &str, level: u8) -> Vec<DeviceEvent> {
        vec![DeviceEvent::BluetoothLow {
            name: name.into(),
            level,
        }]
    }

    #[test]
    fn addresses_come_from_watcher_ids() {
        assert_eq!(address_of(HP).as_deref(), Some("AABBCCDDEEFF"));
        assert_eq!(address_of(MOUSE).as_deref(), Some("010203040506"));
        for bad in [
            "",
            "-",
            "nonsense",
            "Bluetooth#x-aa:bb:cc",
            "Bluetooth#x-zz:bb:cc:dd:ee:ff",
            "é-ééé",
        ] {
            assert_eq!(address_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn nodes_match_their_own_address_only() {
        let a = "AABBCCDDEEFF";
        assert!(node_has_address(
            r"BTHENUM\{0000111E-0000-1000-8000-00805F9B34FB}_VID&0001004C_PID&2014\7&1A2B&0&AABBCCDDEEFF_C00000000",
            a
        ));
        assert!(node_has_address(
            r"BTHLE\DEV_aabbccddeeff\7&1A2B&0&AABBCCDDEEFF",
            a
        ));
        assert!(!node_has_address(r"BTHLE\DEV_AABBCCDDEE00\7&1", a));
        assert!(!node_has_address(r"BTHENUM\X\7&1AABBCCDDEEFF9", a));
    }

    #[test]
    fn impossible_levels_are_unknown() {
        assert_eq!(valid_level(0), Some(0));
        assert_eq!(valid_level(100), Some(100));
        assert_eq!(valid_level(101), None);
        assert_eq!(valid_level(255), None);
    }

    #[test]
    fn devices_connected_before_launch_are_listed_quietly() {
        let mut s = Sim {
            t: Tracker::default(),
            now: Instant::now(),
        };
        assert!(s.add(Link::Classic, HP, "WH-1000XM5").is_empty());
        s.raw(Raw::Ready(Link::Classic));
        assert!(s.read(HP, Some(70)).is_empty());
        assert_eq!(s.list(), [("WH-1000XM5", Some(70))]);
    }

    #[test]
    fn the_level_follows_the_connect_alert_once() {
        let mut s = Sim::new();
        assert_eq!(s.add(Link::Classic, HP, "WH-1000XM5"), on("WH-1000XM5"));
        assert_eq!(s.list(), [("WH-1000XM5", None)]);
        assert!(s.wait(1).read(HP, None).is_empty());
        let told = vec![DeviceEvent::BluetoothLevel {
            name: "WH-1000XM5".into(),
            level: 80,
        }];
        assert_eq!(s.wait(3).read(HP, Some(80)), told);
        assert!(s.wait(30).read(HP, Some(80)).is_empty());
    }

    #[test]
    fn low_warns_once_per_discharge() {
        let mut s = Sim::new();
        s.add(Link::Classic, HP, "Buds");
        assert!(s.wait(60).read(HP, Some(21)).len() == 1); // only the owed level
        assert_eq!(s.wait(180).read(HP, Some(20)), low("Buds", 20));
        assert!(s.wait(180).read(HP, Some(10)).is_empty());
        // A small bounce or switching it off and on is still the same discharge.
        assert!(s.wait(180).read(HP, Some(25)).is_empty());
        s.drop(Link::Classic, HP);
        s.wait(60).add(Link::Classic, HP, "Buds");
        assert!(!s
            .wait(60)
            .read(HP, Some(15))
            .iter()
            .any(|e| matches!(e, DeviceEvent::BluetoothLow { .. })));
        s.wait(180).read(HP, Some(90));
        assert_eq!(s.wait(180).read(HP, Some(19)), low("Buds", 19));
    }

    #[test]
    fn a_level_left_over_from_last_time_does_not_warn() {
        let mut s = Sim::new();
        s.add(Link::Classic, HP, "Buds");
        assert!(!s
            .wait(2)
            .read(HP, Some(10))
            .iter()
            .any(|e| matches!(e, DeviceEvent::BluetoothLow { .. })));
        assert!(s.wait(30).read(HP, Some(95)).is_empty());
    }

    #[test]
    fn nothing_is_shown_for_a_device_that_left() {
        let mut s = Sim::new();
        s.add(Link::Classic, HP, "Buds");
        s.wait(30).read(HP, Some(50));
        assert_eq!(s.drop(Link::Classic, HP), off("Buds"));
        assert!(s.list().is_empty() && s.t.next_read().is_none());
        // An answer that arrives too late changes nothing, not even a warning.
        assert!(s.read(HP, Some(5)).is_empty());
        assert!(s.list().is_empty());
        // Back again: the old level is not remembered.
        s.add(Link::Classic, HP, "Buds");
        assert_eq!(s.list(), [("Buds", None)]);
    }

    #[test]
    fn a_silent_device_keeps_its_level_for_a_while_only() {
        let mut s = Sim::new();
        s.add(Link::Le, MOUSE, "MX Master 3");
        s.wait(30).read(MOUSE, Some(60));
        s.wait(180).read(MOUSE, None);
        assert_eq!(s.list(), [("MX Master 3", Some(60))]);
        s.wait(30 * 60).read(MOUSE, None);
        assert_eq!(s.list(), [("MX Master 3", None)]);
    }

    #[test]
    fn a_mouse_that_rests_does_not_nag() {
        let mut s = Sim::new();
        assert_eq!(s.add(Link::Le, MOUSE, "MX Master 3"), on("MX Master 3"));
        assert!(s.wait(600).drop(Link::Le, MOUSE).is_empty());
        assert!(s.list().is_empty());
        assert!(s.wait(60).add(Link::Le, MOUSE, "MX Master 3").is_empty());
        s.drop(Link::Le, MOUSE);
        assert_eq!(
            s.wait(3600).add(Link::Le, MOUSE, "MX Master 3"),
            on("MX Master 3")
        );
    }

    #[test]
    fn headphones_with_two_radios_are_one_device() {
        let mut s = Sim::new();
        assert_eq!(s.add(Link::Le, HP_LE, "LE_WH-1000XM5"), on("WH-1000XM5"));
        assert!(s.add(Link::Classic, HP, "WH-1000XM5").is_empty());
        s.wait(60).read(HP_LE, Some(18));
        assert_eq!(s.list(), [("WH-1000XM5", Some(18))]);
        // Warned through one radio: the other one stays quiet.
        assert!(s.wait(180).read(HP, Some(17)).is_empty());
        assert!(s.drop(Link::Classic, HP).is_empty());
        assert_eq!(s.drop(Link::Le, HP_LE), off("WH-1000XM5"));
    }

    #[test]
    fn two_equal_controllers_stay_two() {
        let mut s = Sim::new();
        s.add(Link::Le, MOUSE, "Xbox Wireless Controller");
        assert_eq!(s.add(Link::Le, HP_LE, "Xbox Wireless Controller").len(), 1);
        s.wait(60).read(MOUSE, Some(15));
        assert_eq!(s.list().len(), 2);
        assert!(s
            .read(HP_LE, Some(12))
            .contains(&low("Xbox Wireless Controller", 12)[0]));
    }

    #[test]
    fn the_emptiest_device_is_listed_first() {
        let mut s = Sim::new();
        s.add(Link::Classic, HP, "Buds");
        s.add(Link::Le, MOUSE, "Mouse");
        s.wait(60).read(MOUSE, Some(30));
        assert_eq!(s.list(), [("Mouse", Some(30)), ("Buds", None)]);
        s.read(HP, Some(10));
        assert_eq!(s.list(), [("Buds", Some(10)), ("Mouse", Some(30))]);
    }

    #[test]
    fn reads_come_early_then_every_few_minutes() {
        let mut s = Sim::new();
        assert!(s.t.next_read().is_none());
        s.add(Link::Classic, HP, "Buds");
        let start = s.now;
        for want in FIRST_READS {
            assert_eq!(s.t.next_read(), Some(start + want));
            s.now = start + want;
            assert_eq!(s.t.due(s.now).len(), 1);
            s.read(HP, Some(50));
        }
        assert_eq!(s.t.next_read(), Some(s.now + EVERY));
        assert!(s.t.due(s.now).is_empty());
    }

    #[test]
    fn nameless_devices_are_left_out() {
        let mut s = Sim::new();
        assert!(s.add(Link::Le, MOUSE, "").is_empty());
        assert!(s.list().is_empty());
    }

    /// The node list works on any PC; the battery key is only on Bluetooth nodes.
    #[test]
    #[ignore = "reads this machine's devices"]
    fn bluetooth_nodes_live() {
        assert!(!present_nodes("USB").is_empty());
        assert!(present_nodes("NOSUCHBUS").is_empty());
        for bus in ["BTHENUM", "BTHLE", "BTHLEDevice", "BTHHFENUM"] {
            println!("{bus}: {} nodes", present_nodes(bus).len());
        }
        println!("levels: {:?}", property_levels());
    }

    /// Prints what the real worker reports: `cargo test bluetooth_live -- --ignored --nocapture`.
    /// Set INKPILL_BT_SECS to watch longer while a device is switched on and off.
    #[test]
    #[ignore = "talks to the Bluetooth stack"]
    fn bluetooth_live() {
        let secs = std::env::var("INKPILL_BT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // Both watchers must finish their first look around.
        let (tx, rx) = mpsc::channel();
        let status = BluetoothConnectionStatus::Connected;
        let classic = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(status).unwrap();
        let le = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(status).unwrap();
        let _watchers = [
            start_watcher(Link::Classic, &classic, &tx).unwrap(),
            start_watcher(Link::Le, &le, &tx).unwrap(),
        ];
        let mut ready = 0;
        while ready < 2 {
            match rx
                .recv_timeout(Duration::from_secs(15))
                .expect("both watchers should get ready")
            {
                Raw::Ready(l) => {
                    println!("{l:?} ready");
                    ready += 1;
                }
                Raw::Added(l, id, name) => println!("{l:?} connected: {name} ({id})"),
                Raw::Removed(..) => {}
            }
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || watch(move |ev| drop(tx.send(ev))));
        let end = Instant::now() + Duration::from_secs(secs);
        while let Ok(ev) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            println!("{ev:?}");
        }
    }
}
