//! One-off background jobs (translation, colour picking) and the queue their results come back on.

use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub enum JobDone {
    /// `None` = no answer from the service.
    Translated(Option<String>),
    /// 0xRRGGBB
    Color(u32),
    Radios(crate::modules::quick::Radios),
    /// The linked calendar was read, or could not be.
    Calendar,
    /// Something was done with a file on the shelf.
    File(crate::modules::file_actions::Outcome),
    /// Files the Windows index has for this text.
    Files(String, Vec<crate::modules::finder::FileHit>),
    /// The page for the phone is up, or why not.
    Phone(Result<crate::modules::phone::Page, &'static str>),
    /// Apps or icons for the search list are ready.
    Icons,
}

static DONE: Mutex<Vec<JobDone>> = Mutex::new(Vec::new());
static HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static MSG: AtomicU32 = AtomicU32::new(0);

/// Window + message that hear about finished jobs.
pub fn set_notify(hwnd: isize, msg: u32) {
    HWND_RAW.store(hwnd, Relaxed);
    MSG.store(msg, Relaxed);
}

pub fn finish(d: JobDone) {
    DONE.lock().unwrap_or_else(|e| e.into_inner()).push(d);
    unsafe {
        let _ = PostMessageW(Some(HWND(HWND_RAW.load(Relaxed) as *mut _)), MSG.load(Relaxed), WPARAM(0), LPARAM(0));
    }
}

pub fn drain() -> Vec<JobDone> {
    std::mem::take(&mut *DONE.lock().unwrap_or_else(|e| e.into_inner()))
}
