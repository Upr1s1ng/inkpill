//! Tiny synthesised UI sounds (opt-in), so no audio files ship with the app.

use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_NOSTOP};

const RATE: u32 = 22_050;

/// A soft sine blip gliding from `from` to `to` Hz, as a 16-bit mono WAV.
fn blip(from: f32, to: f32, secs: f32) -> Vec<u8> {
    let n = (RATE as f32 * secs) as u32;
    let mut out = Vec::with_capacity(44 + n as usize * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n * 2).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes()); // PCM, mono
    }
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes()); // block align, bits
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(n * 2).to_le_bytes());
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        phase += (from + (to - from) * t) / RATE as f32 * std::f32::consts::TAU;
        // Quick attack, smooth decay to exactly zero: no clicks.
        let env = (t * 20.0).min(1.0) * (1.0 - t).powi(2);
        out.extend_from_slice(&((phase.sin() * env * 3200.0) as i16).to_le_bytes());
    }
    out
}

fn play(wav: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_NOSTOP);
    }
}

pub fn peek() {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    play(W.get_or_init(|| blip(760.0, 1140.0, 0.11)));
}

pub fn open() {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    play(W.get_or_init(|| blip(420.0, 620.0, 0.09)));
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav_is_well_formed_and_ends_silent() {
        let w = super::blip(400.0, 800.0, 0.1);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize + 8, w.len());
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize + 44, w.len());
        assert!(i16::from_le_bytes(w[w.len() - 2..].try_into().unwrap()).abs() < 5);
    }
}
