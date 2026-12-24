//! Levels of what the PC is playing right now (WASAPI loopback) for the music bars. The capture
//! thread only exists while bars are on screen, and the sound never leaves this file.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

pub const BANDS: usize = 6;
/// Edges of the bands in Hz.
const EDGES: [f32; BANDS + 1] = [45.0, 110.0, 250.0, 600.0, 1500.0, 4000.0, 10000.0];
const WINDOW: usize = 1024;

pub static ENABLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static WANTED_MS: AtomicU64 = AtomicU64::new(0);
static LEVELS: [AtomicU32; BANDS] = [const { AtomicU32::new(0) }; BANDS];

fn now_ms() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Level 0..1 of bar `i` of `n`, or `None` while the option is off. Keeps the capture alive.
pub fn level(i: usize, n: usize) -> Option<f32> {
    if !ENABLED.load(Relaxed) {
        return None;
    }
    WANTED_MS.store(now_ms(), Relaxed);
    if !RUNNING.swap(true, Relaxed) {
        let started = std::thread::Builder::new().name("inkpill-spectrum".into()).spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            while wanted() {
                // Ends when the output device changes or goes away: open the new one.
                let _ = capture();
                std::thread::sleep(Duration::from_millis(300));
            }
            LEVELS.iter().for_each(|l| l.store(0, Relaxed));
            RUNNING.store(false, Relaxed);
        });
        if started.is_err() {
            RUNNING.store(false, Relaxed);
        }
    }
    let band = if n <= 1 { 0 } else { (i * (BANDS - 1) + (n - 1) / 2) / (n - 1) };
    Some(f32::from_bits(LEVELS[band.min(BANDS - 1)].load(Relaxed)))
}

fn wanted() -> bool {
    ENABLED.load(Relaxed) && now_ms().saturating_sub(WANTED_MS.load(Relaxed)) < 2000
}

fn capture() -> windows::core::Result<()> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let id = |en: &IMMDeviceEnumerator| -> windows::core::Result<String> {
            let p = en.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(s)
        };
        let opened = id(&en)?;
        let client: IAudioClient = en.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let fmt = client.GetMixFormat()?;
        let (rate, channels, bits) = ((*fmt).nSamplesPerSec as f32, (*fmt).nChannels as usize, (*fmt).wBitsPerSample);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None);
        CoTaskMemFree(Some(fmt as *const _));
        init?;
        // The shared mix is 32-bit float on every Windows 10/11 device.
        if bits != 32 || channels == 0 {
            return Err(windows::core::Error::empty());
        }
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut mono: Vec<f32> = Vec::with_capacity(WINDOW * 4);
        let mut meter = Meter::default();
        let mut rounds = 0u32;
        while wanted() {
            std::thread::sleep(Duration::from_millis(30));
            rounds += 1;
            if rounds.is_multiple_of(60) && id(&en)? != opened {
                break;
            }
            while cap.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    mono.extend(std::iter::repeat_n(0.0, frames as usize));
                } else {
                    let s = std::slice::from_raw_parts(data as *const f32, frames as usize * channels);
                    mono.extend(s.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32));
                }
                cap.ReleaseBuffer(frames)?;
            }
            // No packets arrive while nothing plays: let the bars fall.
            let bands = if mono.len() >= WINDOW { bands(&mono[mono.len() - WINDOW..], rate) } else { [0.0; BANDS] };
            let keep = mono.len().min(WINDOW / 2);
            mono.drain(..mono.len() - keep);
            for (l, v) in LEVELS.iter().zip(meter.step(bands)) {
                l.store(v.to_bits(), Relaxed);
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

/// Strength of each band: a few Goertzel probes per band, spaced evenly in pitch.
fn bands(s: &[f32], rate: f32) -> [f32; BANDS] {
    const PROBES: usize = 4;
    let n = s.len() as f32;
    let mut out = [0.0; BANDS];
    for (b, o) in out.iter_mut().enumerate() {
        for k in 0..PROBES {
            let f = EDGES[b] * (EDGES[b + 1] / EDGES[b]).powf((k as f32 + 0.5) / PROBES as f32);
            let c = 2.0 * (std::f32::consts::TAU * f / rate).cos();
            let (mut a, mut p) = (0.0f32, 0.0f32);
            for (i, x) in s.iter().enumerate() {
                let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n).cos();
                (a, p) = (x * hann + c * a - p, a);
            }
            *o += (a * a + p * p - c * a * p).max(0.0).sqrt() / n;
        }
        // Music gets quieter towards the treble: lift the upper bands to match.
        *o *= 1.0 + b as f32 * 0.8;
    }
    out
}

/// Turns raw strengths into bar heights: relative to the recent peak, quick to rise, slow to fall.
#[derive(Default)]
struct Meter {
    peak: f32,
    shown: [f32; BANDS],
}

impl Meter {
    fn step(&mut self, raw: [f32; BANDS]) -> [f32; BANDS] {
        let top = raw.iter().copied().fold(0.0, f32::max);
        self.peak = top.max(self.peak * 0.995).max(1e-3);
        for (s, r) in self.shown.iter_mut().zip(raw) {
            let want = (r / self.peak).clamp(0.0, 1.0).sqrt();
            *s += (want - *s) * if want > *s { 0.7 } else { 0.25 };
        }
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f32) -> Vec<f32> {
        (0..WINDOW).map(|i| (std::f32::consts::TAU * f * i as f32 / 48000.0).sin() * 0.5).collect()
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        for (f, band) in [(170.0, 1), (900.0, 3), (6000.0, 5)] {
            let b = bands(&tone(f), 48000.0);
            let max = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
            assert_eq!(max, band, "{f} Hz -> {b:?}");
        }
    }

    #[test]
    fn meter_rises_and_falls_back_to_zero() {
        let mut m = Meter::default();
        for _ in 0..5 {
            m.step([0.2; BANDS]);
        }
        assert!(m.shown[0] > 0.95);
        for _ in 0..60 {
            m.step([0.0; BANDS]);
        }
        assert!(m.shown[0] < 0.01);
    }

    #[test]
    fn off_means_no_levels() {
        assert_eq!(level(0, 6), None);
    }
}
