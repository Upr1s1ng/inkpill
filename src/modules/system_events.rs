use windows::core::PWSTR;
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, VK_CAPITAL};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Transient system changes worth a peek.
#[derive(Debug, Clone, PartialEq)]
pub enum SysEvent {
    CapsLock(bool),
    Layout(String),
    Charger { plugged: bool, pct: u8 },
    LowBattery(u8),
    FullyCharged,
}

pub struct SystemEventMonitor {
    last_caps: bool,
    last_langid: u16,
    last_ac_line: u8,
    low_bat_warned: bool,
    /// Battery % at the previous poll (255 = unknown), for the "fully charged" edge.
    last_pct: u8,
    full_armed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct PowerInfo {
    pub has_battery: bool,
    pub pct: u8,
    pub charging: bool,
    pub ac: bool,
}

/// Battery state, or `None` on machines without a battery.
pub fn power_info() -> Option<PowerInfo> {
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_err() {
            return None;
        }
        // BatteryFlag 128 = no system battery; 255 = unknown.
        let has_battery = sps.BatteryFlag != 128 && sps.BatteryFlag != 255 && sps.BatteryLifePercent <= 100;
        if !has_battery {
            return None;
        }
        Some(PowerInfo {
            has_battery,
            pct: sps.BatteryLifePercent,
            charging: (sps.BatteryFlag & 8) != 0 || (sps.ACLineStatus == 1 && sps.BatteryLifePercent < 100),
            ac: sps.ACLineStatus == 1,
        })
    }
}

fn foreground_langid() -> u16 {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = if fg.is_invalid() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        (GetKeyboardLayout(tid).0 as usize & 0xFFFF) as u16
    }
}

fn caps_on() -> bool {
    unsafe { (GetKeyState(VK_CAPITAL.0 as i32) & 1) != 0 }
}

/// "English (United States)" for a LANGID, falling back to the hex id.
pub fn layout_display_name(langid: u16) -> String {
    unsafe {
        let mut name = [0u16; 85];
        let n = LCIDToLocaleName(langid as u32, Some(&mut name), 0);
        if n > 0 {
            let mut disp = [0u16; 128];
            let m = GetLocaleInfoEx(
                PWSTR(name.as_mut_ptr()),
                LOCALE_SLOCALIZEDDISPLAYNAME,
                Some(&mut disp),
            );
            if m > 1 {
                return String::from_utf16_lossy(&disp[..(m - 1) as usize]);
            }
            return String::from_utf16_lossy(&name[..(n - 1).max(0) as usize]);
        }
        format!("Layout 0x{langid:04X}")
    }
}

impl SystemEventMonitor {
    pub fn new() -> Self {
        let ac = power_info().map(|p| if p.ac { 1 } else { 0 }).unwrap_or(255);
        Self {
            last_caps: caps_on(),
            last_langid: foreground_langid(),
            last_ac_line: ac,
            low_bat_warned: false,
            last_pct: 255,
            full_armed: true,
        }
    }

    /// Fast, cheap checks (Caps Lock). Call ~10x per second.
    pub fn poll_fast(&mut self) -> Option<SysEvent> {
        let caps = caps_on();
        if caps != self.last_caps {
            self.last_caps = caps;
            return Some(SysEvent::CapsLock(caps));
        }
        None
    }

    /// Slower checks (layout, power). Call about once per second.
    pub fn poll_slow(&mut self) -> Option<SysEvent> {
        let lang = foreground_langid();
        if lang != 0 && lang != self.last_langid {
            let first = self.last_langid == 0;
            self.last_langid = lang;
            if !first {
                return Some(SysEvent::Layout(layout_display_name(lang)));
            }
        }
        if let Some(p) = power_info() {
            let ac = if p.ac { 1 } else { 0 };
            if ac != self.last_ac_line {
                let had = self.last_ac_line != 255;
                self.last_ac_line = ac;
                if had {
                    return Some(SysEvent::Charger {
                        plugged: p.ac,
                        pct: p.pct,
                    });
                }
            }
            if !p.ac && p.pct <= 15 && !self.low_bat_warned {
                self.low_bat_warned = true;
                return Some(SysEvent::LowBattery(p.pct));
            }
            if p.ac || p.pct > 20 {
                self.low_bat_warned = false;
            }
            // Edge-triggered, with hysteresis: batteries that hover 99<->100% on AC
            // would otherwise re-announce. Re-armed after unplugging or < 95%.
            let prev = std::mem::replace(&mut self.last_pct, p.pct);
            if !p.ac || p.pct < 95 {
                self.full_armed = true;
            }
            if p.has_battery && p.ac && p.pct >= 100 && prev != 255 && prev < 100 && self.full_armed {
                self.full_armed = false;
                return Some(SysEvent::FullyCharged);
            }
        }
        None
    }
}
