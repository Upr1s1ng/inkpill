//! Carries an install over from the names the app had before: settings folder, autostart entry,
//! program file and a copy that is still running. The old names live only here, in the installer
//! and in the release workflow (old copies look for a file with their own name).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, LPARAM, WPARAM};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

/// Autostart values the app has used.
pub const RUN_VALUES: [PCWSTR; 2] = [w!("Islet"), w!("Notch")];
const NAMES: [&str; 2] = ["Islet", "Notch"];

/// The settings folder under `base`. An older one is renamed; if something still holds it open it
/// is used as it is and the next start tries again, so settings are never left behind.
pub fn data_dir(base: &Path) -> PathBuf {
    let dir = base.join("Inkpill");
    if !dir.exists() {
        if let Some(old) = NAMES.iter().map(|n| base.join(n)).find(|p| p.exists()) {
            if std::fs::rename(&old, &dir).is_err() {
                return old;
            }
        }
    }
    dir
}

/// Before anything else at start-up: closes a running copy with the old name, then gives this
/// program file its new name. True when the renamed file was started and this process should end.
pub fn take_over(beside_others: bool) -> bool {
    if !beside_others {
        close_running(w!("NotchD2DWindowClass"));
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(new) = rename_program(&exe) else { return false };
    std::process::Command::new(&new).args(std::env::args_os().skip(1)).creation_flags(0x0800_0000).spawn().is_ok()
}

/// Renames `islet.exe` to `inkpill.exe` in place and removes what an update left behind.
fn rename_program(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    for n in NAMES {
        let _ = std::fs::remove_file(dir.join(format!("{}.old.exe", n.to_lowercase())));
    }
    let name = exe.file_name()?.to_str()?;
    let new = dir.join("inkpill.exe");
    let old = NAMES.iter().any(|n| name.eq_ignore_ascii_case(&format!("{n}.exe")));
    if !old || new.exists() || dir.to_string_lossy().contains("WindowsApps") {
        return None;
    }
    std::fs::rename(exe, &new).ok()?;
    Some(new)
}

fn close_running(class: PCWSTR) {
    unsafe {
        let Ok(hwnd) = FindWindowW(class, PCWSTR::null()) else { return };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(p) = process {
            WaitForSingleObject(p, 5000);
            let _ = CloseHandle(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("inkpill-legacy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_move_once() {
        let base = scratch("data");
        assert_eq!(data_dir(&base), base.join("Inkpill"));
        std::fs::create_dir_all(base.join("Notch")).unwrap();
        std::fs::create_dir_all(base.join("Islet")).unwrap();
        std::fs::write(base.join("Islet/config.json"), "new").unwrap();
        assert_eq!(std::fs::read_to_string(data_dir(&base).join("config.json")).unwrap(), "new");
        assert!(!base.join("Islet").exists());
        // Settings that already exist under the new name are never replaced.
        assert_eq!(std::fs::read_to_string(data_dir(&base).join("config.json")).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn locked_settings_stay_in_use() {
        let base = scratch("locked");
        std::fs::create_dir_all(base.join("Islet")).unwrap();
        let open = std::fs::File::create(base.join("Islet/x")).unwrap();
        assert_eq!(data_dir(&base), base.join("Islet"));
        drop(open);
        assert_eq!(data_dir(&base), base.join("Inkpill"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn program_file_is_renamed() {
        let d = scratch("exe");
        for f in ["islet.exe", "islet.old.exe"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        assert_eq!(rename_program(&d.join("islet.exe")), Some(d.join("inkpill.exe")));
        assert!(!d.join("islet.exe").exists() && !d.join("islet.old.exe").exists());
        assert_eq!(rename_program(&d.join("inkpill.exe")), None);
        std::fs::write(d.join("islet.exe"), "y").unwrap();
        assert_eq!(rename_program(&d.join("islet.exe")), None, "never replaces another program");
        assert_eq!(rename_program(&d.join("my-island.exe")), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
