//! CPU and memory load for the Controls tab. Cheap kernel calls only; sampled once a second
//! while that tab is open.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[path = "gpu.rs"]
mod gpu;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SysStats {
    pub cpu: f32,
    /// Busiest GPU engine (what Task Manager shows).
    pub gpu: f32,
    pub ram: f32,
    /// Used fraction of the system drive (0 when unknown).
    pub disk: f32,
    /// Network throughput in bytes per second (down, up), all physical interfaces.
    pub net_down: f32,
    pub net_up: f32,
}

pub const HIST_LEN: usize = 60;

#[derive(Default)]
pub struct StatsSampler {
    prev: Option<(u64, u64)>,
    pub last: SysStats,
    disk_tick: u32,
    net_prev: Option<(u64, u64, std::time::Instant)>,
    proc_prev: std::collections::HashMap<u32, u64>,
    proc_t: Option<std::time::Instant>,
    gpu: gpu::GpuSampler,
    /// Busiest process since the last sample: (exe name, CPU fraction of the whole machine).
    pub top: Option<(String, f32)>,
    /// Last 60 (cpu, ram) samples for the sparkline.
    pub hist: std::collections::VecDeque<(f32, f32)>,
}

/// The process that used the most CPU between two readings (`now` = pid, name, CPU time in
/// 100 ns units). `dt` is the wall time between them, `ncpu` the logical processor count.
pub fn top_by_delta(prev: &std::collections::HashMap<u32, u64>, now: &[(u32, String, u64)], dt: f32, ncpu: u32) -> Option<(String, f32)> {
    if dt <= 0.0 {
        return None;
    }
    let mut best: Option<(String, f32)> = None;
    for (pid, name, t) in now {
        let Some(p) = prev.get(pid) else { continue };
        let frac = t.saturating_sub(*p) as f32 / 1e7 / dt / ncpu.max(1) as f32;
        if frac > 0.0 && best.as_ref().is_none_or(|b| frac > b.1) {
            best = Some((name.clone(), frac.min(1.0)));
        }
    }
    best
}

fn process_times() -> Vec<(u32, String, u64)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return out };
    let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut ok = unsafe { Process32FirstW(snap, &mut e) }.is_ok();
    while ok {
        if e.th32ProcessID > 4 {
            if let Ok(h) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) } {
                let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                if unsafe { GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u) }.is_ok() {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]), ft(k) + ft(u)));
                }
                let _ = unsafe { CloseHandle(h) };
            }
        }
        ok = unsafe { Process32NextW(snap, &mut e) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snap) };
    out
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// CPU load 0..1 between two (idle, total) counter readings; `total` includes idle.
pub fn cpu_load(prev: (u64, u64), now: (u64, u64)) -> f32 {
    let total = now.1.saturating_sub(prev.1);
    if total == 0 {
        return 0.0;
    }
    let idle = now.0.saturating_sub(prev.0).min(total);
    1.0 - idle as f32 / total as f32
}

impl StatsSampler {
    /// Only processor, memory and network, for the closed island: a fraction of a full sample.
    pub fn sample_light(&mut self, gpu: bool) {
        if gpu {
            self.last.gpu = self.gpu.poll();
        }
        self.sample_basics();
    }

    fn sample_basics(&mut self) {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_ok() {
            // Kernel time already contains idle time.
            let now = (ft(i), ft(k) + ft(u));
            if let Some(p) = self.prev {
                self.last.cpu = cpu_load(p, now);
            }
            self.prev = Some(now);
        }
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            self.last.ram = m.dwMemoryLoad as f32 / 100.0;
        }
        if let Some((rx, tx)) = net_octets() {
            let now = std::time::Instant::now();
            if let Some((prx, ptx, t)) = self.net_prev {
                let dt = now.duration_since(t).as_secs_f32().max(0.05);
                self.last.net_down = rx.saturating_sub(prx) as f32 / dt;
                self.last.net_up = tx.saturating_sub(ptx) as f32 / dt;
            }
            self.net_prev = Some((rx, tx, now));
        }
    }

    pub fn sample(&mut self) -> SysStats {
        self.sample_basics();
        self.last.gpu = self.gpu.poll();
        let now_t = std::time::Instant::now();
        let procs = process_times();
        if let Some(t) = self.proc_t {
            let ncpu = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
            self.top = top_by_delta(&self.proc_prev, &procs, now_t.duration_since(t).as_secs_f32(), ncpu);
        }
        self.proc_prev = procs.iter().map(|(p, _, t)| (*p, *t)).collect();
        self.proc_t = Some(now_t);
        self.disk_tick += 1;
        if self.disk_tick % 15 == 1 {
            self.last.disk = system_drive_used();
        }
        if self.hist.len() >= HIST_LEN {
            self.hist.pop_front();
        }
        self.hist.push_back((self.last.cpu, self.last.ram));
        self.last
    }
}

/// Total received / sent octets over interfaces that are up and not loopback.
fn net_octets() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return None;
    }
    let (mut rx, mut tx) = (0u64, 0u64);
    unsafe {
        let t = &*table;
        let rows = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize);
        for r in rows {
            // OperStatus 1 = up; type 24 = software loopback; skip tunnels/filters without a MAC.
            if r.OperStatus.0 == 1 && r.Type != 24 && r.PhysicalAddressLength > 0 {
                rx += r.InOctets;
                tx += r.OutOctets;
            }
        }
        FreeMibTable(table as *const _);
    }
    Some((rx, tx))
}

/// "1.2 MB/s" style rate.
pub fn fmt_rate(bps: f32) -> String {
    if bps >= 1_048_576.0 {
        format!("{:.1} MB/s", bps / 1_048_576.0)
    } else if bps >= 1024.0 {
        format!("{:.0} KB/s", bps / 1024.0)
    } else {
        format!("{:.0} B/s", bps)
    }
}

/// Used fraction of C:\ (drive letters other than C are not tracked).
fn system_drive_used() -> f32 {
    use windows::core::w;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let (mut free, mut total) = (0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut total), None) }.is_err() {
        return 0.0;
    }
    used_fraction(free, total)
}

pub fn used_fraction(free: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        1.0 - (free.min(total) as f32 / total as f32)
    }
}

/// "3h 05m" / "2d 4h" style duration.
pub fn fmt_duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else {
        format!("{h}h {m:02}m")
    }
}

/// One-line battery report for the command bar.
pub fn battery_text() -> String {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.BatteryFlag == 128 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return "No battery".into();
    }
    let state = if s.ACLineStatus == 1 { if s.BatteryLifePercent >= 100 { "full" } else { "charging" } } else { "on battery" };
    let left = if s.ACLineStatus != 1 && s.BatteryLifeTime != u32::MAX { format!(" · {} left", fmt_duration(s.BatteryLifeTime as u64)) } else { String::new() };
    let health = battery_health().map(|h| format!(" · health {:.0}%", h * 100.0)).unwrap_or_default();
    format!("Battery {}% · {state}{left}{health}", s.BatteryLifePercent)
}

/// Full-charge capacity as a share of the design capacity, when the battery reports both.
pub fn battery_health() -> Option<f32> {
    let r = windows::Devices::Power::Battery::AggregateBattery().ok()?.GetReport().ok()?;
    let full = r.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
    let design = r.DesignCapacityInMilliwattHours().ok()?.Value().ok()?;
    (full > 0 && design > 0).then(|| (full as f32 / design as f32).min(1.0))
}

/// Time since boot.
pub fn uptime_text() -> String {
    let ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    format!("Up {}", fmt_duration(ms / 1000))
}

/// Memory and system-drive usage right now.
pub fn memory_text() -> String {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return "Memory unavailable".into();
    }
    let gb = |b: u64| b as f64 / 1_073_741_824.0;
    format!("RAM {:.1} / {:.1} GB · C: {:.0}% used", gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys), system_drive_used() * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn load_math() {
        assert_eq!(cpu_load((0, 0), (50, 100)), 0.5);
        assert_eq!(cpu_load((10, 10), (10, 10)), 0.0);
        assert_eq!(cpu_load((0, 0), (200, 100)), 0.0);
    }
    #[test]
    fn duration_format() {
        assert_eq!(fmt_duration(3 * 3600 + 5 * 60), "3h 05m");
        assert_eq!(fmt_duration(2 * 86_400 + 4 * 3600), "2d 4h");
    }
    #[test]
    fn rate_format() {
        assert_eq!(fmt_rate(500.0), "500 B/s");
        assert_eq!(fmt_rate(2048.0), "2 KB/s");
        assert_eq!(fmt_rate(3_145_728.0), "3.0 MB/s");
    }
    #[test]
    fn disk_math() {
        assert_eq!(used_fraction(25, 100), 0.75);
        assert_eq!(used_fraction(0, 0), 0.0);
        assert_eq!(used_fraction(200, 100), 0.0);
    }
    #[test]
    fn top_process() {
        let mut prev = std::collections::HashMap::new();
        prev.insert(10u32, 0u64);
        prev.insert(11u32, 0u64);
        let now = vec![(10, "a.exe".to_string(), 10_000_000u64), (11, "b.exe".to_string(), 30_000_000), (12, "new.exe".to_string(), 99)];
        let (n, f) = top_by_delta(&prev, &now, 1.0, 4).unwrap();
        assert_eq!(n, "b.exe");
        assert!((f - 0.75).abs() < 1e-4);
        assert!(top_by_delta(&prev, &now, 0.0, 4).is_none());
    }
    #[test]
    fn sampler_runs() {
        let mut s = StatsSampler::default();
        s.sample();
        let r = s.sample();
        assert!((0.0..=1.0).contains(&r.cpu) && r.ram > 0.0 && r.ram <= 1.0);
    }
}
