//! GPU load through the PDH "GPU Engine" counters. The query is slow to open, so it lives on its
//! own thread, which ends by itself a few seconds after the Controls tab is closed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};

const LINGER: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct GpuSampler {
    level: Arc<AtomicU32>,
    /// Keep sampling until then; None = no thread running.
    until: Arc<Mutex<Option<Instant>>>,
}

/// Load of the busiest engine, 0..1. Instances look like
/// "pid_4_luid_0x0_0xD1A2_phys_0_eng_0_engtype_3D": one per process and engine, so sum the
/// processes of each engine and take the largest.
fn busiest(items: &[(String, f64)]) -> f32 {
    let mut per: HashMap<&str, f64> = HashMap::new();
    for (name, v) in items {
        let engine = name.find("luid").map_or(name.as_str(), |i| &name[i..]);
        *per.entry(engine).or_default() += v.max(0.0);
    }
    (per.values().fold(0.0f64, |a, b| a.max(*b)) / 100.0).min(1.0) as f32
}

impl GpuSampler {
    /// Latest reading; keeps the sampling thread alive (starting it if needed).
    pub fn poll(&self) -> f32 {
        if let Ok(mut u) = self.until.lock() {
            if u.replace(Instant::now() + LINGER).is_none() {
                self.level.store(0, Ordering::Relaxed);
                let (level, until) = (self.level.clone(), self.until.clone());
                std::thread::spawn(move || run(&level, &until));
            }
        }
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

fn run(level: &AtomicU32, until: &Mutex<Option<Instant>>) {
    let mut q = PDH_HQUERY::default();
    let mut c = PDH_HCOUNTER::default();
    let ready = unsafe {
        PdhOpenQueryW(None, 0, &mut q) == 0
            && PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c) == 0
    };
    loop {
        if ready && unsafe { PdhCollectQueryData(q) } == 0 {
            if let Some(items) = read(c) {
                level.store(busiest(&items).to_bits(), Ordering::Relaxed);
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        let Ok(mut u) = until.lock() else { break };
        if u.is_none_or(|t| Instant::now() > t) {
            *u = None;
            break;
        }
    }
    unsafe { PdhCloseQuery(q) };
}

fn read(c: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    let (mut bytes, mut n) = (0u32, 0u32);
    unsafe {
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut n, None) != PDH_MORE_DATA {
            return None;
        }
        // The names live behind the items in the same buffer; u64 keeps it aligned.
        let mut buf = vec![0u64; bytes as usize / 8 + 1];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut n, Some(items)) != 0 {
            return None;
        }
        let list = std::slice::from_raw_parts(items, n as usize);
        Some(
            list.iter()
                .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_processes_per_engine() {
        let i = |n: &str, v: f64| (n.to_string(), v);
        let v = [
            i("pid_1_luid_0_phys_0_eng_0_engtype_3D", 20.0),
            i("pid_2_luid_0_phys_0_eng_0_engtype_3D", 30.0),
            i("pid_1_luid_0_phys_0_eng_1_engtype_Copy", 40.0),
        ];
        assert!((busiest(&v) - 0.5).abs() < 1e-6);
        assert_eq!(busiest(&[]), 0.0);
        assert_eq!(busiest(&[i("x", 250.0)]), 1.0);
    }
    #[test]
    #[ignore = "reads this machine's GPU"]
    fn gpu_live() {
        let s = GpuSampler::default();
        for _ in 0..5 {
            println!("gpu {:.3}", s.poll());
            std::thread::sleep(Duration::from_millis(900));
        }
    }
}
