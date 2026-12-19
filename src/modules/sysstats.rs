//! CPU and memory load for the Controls tab. Cheap kernel calls only; sampled once a second
//! while that tab is open.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SysStats {
    pub cpu: f32,
    pub ram: f32,
    /// Used fraction of the system drive (0 when unknown).
    pub disk: f32,
    /// Network throughput in bytes per second (down, up), all physical interfaces.
    pub net_down: f32,
    pub net_up: f32,
}

#[derive(Default)]
pub struct StatsSampler {
    prev: Option<(u64, u64)>,
    pub last: SysStats,
    disk_tick: u32,
    net_prev: Option<(u64, u64, std::time::Instant)>,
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
    pub fn sample(&mut self) -> SysStats {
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
        self.disk_tick += 1;
        if self.disk_tick % 15 == 1 {
            self.last.disk = system_drive_used();
        }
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
    fn sampler_runs() {
        let mut s = StatsSampler::default();
        s.sample();
        let r = s.sample();
        assert!((0.0..=1.0).contains(&r.cpu) && r.ram > 0.0 && r.ram <= 1.0);
    }
}
