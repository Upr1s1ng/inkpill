//! Global shortcuts: what they do, their keys, and turning a key press into a new one.
//! No Windows calls here; `os::window` registers them.

use crate::config::{AppConfig, Flag};

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

/// A key with its modifiers (Windows virtual-key code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    pub mods: u8,
    pub key: u16,
}

/// (what it does, default key, only with "Extra shortcuts" on). The shortcut's id is its place + 1.
pub const ACTIONS: [(&str, u16, bool); 9] = [
    ("Hide or show the island", b'D' as u16, false),
    ("Search and command bar", 0x20, false),
    ("Open or close the island", b'N' as u16, false),
    ("Previous tab", 0x25, false),
    ("Next tab", 0x27, false),
    ("Play or pause", b'P' as u16, true),
    ("Mute Discord", b'M' as u16, true),
    ("Start or pause focus", b'F' as u16, true),
    ("Mute the microphone", b'U' as u16, true),
];
pub const HIDE: usize = 0;
pub const SEARCH: usize = 1;
pub const EXPAND: usize = 2;
/// Order in Settings: the most used first.
pub const SHOWN: [usize; 9] = [EXPAND, SEARCH, HIDE, 3, 4, 5, 6, 8, 7];

/// Keys chosen by the user, by action; None = the default key with the chosen modifiers.
pub type Custom = [Option<Combo>; ACTIONS.len()];

const NAMES: [(u16, &str); 29] = [
    (0x20, "Space"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x21, "Page Up"),
    (0x22, "Page Down"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x2D, "Insert"),
    (0x13, "Pause"),
    (0x6A, "Num *"),
    (0x6B, "Num +"),
    (0x6D, "Num -"),
    (0x6E, "Num ."),
    (0x6F, "Num /"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

fn key_name(key: u16) -> Option<String> {
    Some(match key {
        0x30..=0x39 | 0x41..=0x5A => (key as u8 as char).to_string(),
        0x60..=0x69 => format!("Num {}", key - 0x60),
        0x70..=0x87 => format!("F{}", key - 0x6F),
        _ => NAMES.iter().find(|(k, _)| *k == key)?.1.to_string(),
    })
}

impl Combo {
    /// "Ctrl + Alt + N"
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (bit, name) in [(WIN, "Win"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")] {
            if self.mods & bit != 0 {
                out += name;
                out += " + ";
            }
        }
        out + &key_name(self.key).unwrap_or_else(|| format!("Key {}", self.key))
    }

    /// "Ctrl+Alt+N"
    pub fn short(&self) -> String {
        self.text().replace(" + ", "+")
    }

    fn usable(&self) -> bool {
        // Without Ctrl, Alt or Win a shortcut would take a key away from typing in every app;
        // F13 to F24 are on no normal keyboard, so those are fine alone.
        key_name(self.key).is_some()
            && (self.mods & (CTRL | ALT | WIN) != 0 || (0x7C..=0x87).contains(&self.key))
    }
}

/// The keys of action `i` now.
pub fn combo(cfg: &AppConfig, i: usize) -> Combo {
    let mods = [CTRL | ALT, CTRL | SHIFT, WIN | ALT][cfg.hotkey_mods.min(2) as usize];
    cfg.hotkeys[i].unwrap_or(Combo {
        mods,
        key: ACTIONS[i].1,
    })
}

/// Is action `i` switched on?
pub fn active(cfg: &AppConfig, i: usize) -> bool {
    !ACTIONS[i].2 || cfg.on(Flag::MediaKeys)
}

/// What a key press means while a new shortcut is being recorded.
#[derive(Debug, PartialEq)]
pub enum Press {
    /// Only modifiers so far.
    Wait,
    Cancel,
    /// Back to the default keys.
    Default,
    Set(Combo),
    /// Not possible, and why.
    Refuse(&'static str),
}

pub fn press(cfg: &AppConfig, i: usize, mods: u8, key: u16) -> Press {
    match key {
        // Shift, Ctrl, Alt (with their left and right codes), Win, Caps Lock.
        0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0x14 => return Press::Wait,
        0x1B if mods == 0 => return Press::Cancel,
        0x08 | 0x2E if mods == 0 => return Press::Default,
        _ => {}
    }
    let c = Combo { mods, key };
    if !c.usable() {
        return Press::Refuse("Use Ctrl, Alt or Win with another key");
    }
    if (0..ACTIONS.len()).any(|o| o != i && combo(cfg, o) == c) {
        return Press::Refuse("Already used by another Inkpill shortcut");
    }
    Press::Set(c)
}

/// Saved form: "mods:key" per action, empty for the default, separated by ";".
pub fn save(keys: &Custom) -> String {
    let one = |k: &Option<Combo>| {
        k.map(|c| format!("{}:{}", c.mods, c.key))
            .unwrap_or_default()
    };
    keys.iter().map(one).collect::<Vec<_>>().join(";")
}

pub fn load(text: &str) -> Custom {
    let mut out = Custom::default();
    for (slot, part) in out.iter_mut().zip(text.split(';')) {
        *slot = part
            .split_once(':')
            .and_then(|(m, k)| {
                Some(Combo {
                    mods: m.parse::<u8>().ok()? & 15,
                    key: k.parse().ok()?,
                })
            })
            .filter(Combo::usable);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_modifier_choice_and_custom_keys_win() {
        let mut cfg = AppConfig::default();
        assert_eq!(combo(&cfg, SEARCH).text(), "Ctrl + Alt + Space");
        cfg.hotkey_mods = 1;
        assert_eq!(combo(&cfg, HIDE).short(), "Ctrl+Shift+D");
        cfg.hotkeys[HIDE] = Some(Combo {
            mods: WIN | SHIFT,
            key: 0x72,
        });
        assert_eq!(combo(&cfg, HIDE).text(), "Win + Shift + F3");
    }

    #[test]
    fn a_press_becomes_a_shortcut_or_says_why_not() {
        let cfg = AppConfig::default();
        assert_eq!(press(&cfg, HIDE, CTRL, 0x11), Press::Wait);
        assert_eq!(press(&cfg, HIDE, 0, 0x1B), Press::Cancel);
        assert_eq!(press(&cfg, HIDE, 0, 0x08), Press::Default);
        assert_eq!(
            press(&cfg, HIDE, CTRL | SHIFT, b'K' as u16),
            Press::Set(Combo {
                mods: CTRL | SHIFT,
                key: b'K' as u16
            })
        );
        assert!(matches!(
            press(&cfg, HIDE, SHIFT, b'K' as u16),
            Press::Refuse(_)
        ));
        assert!(matches!(
            press(&cfg, HIDE, CTRL | ALT, b'N' as u16),
            Press::Refuse(_)
        ));
        // Its own current keys are fine.
        assert!(matches!(
            press(&cfg, HIDE, CTRL | ALT, b'D' as u16),
            Press::Set(_)
        ));
    }

    #[test]
    fn saved_keys_round_trip_and_damage_is_ignored() {
        let mut keys = Custom::default();
        keys[SEARCH] = Some(Combo {
            mods: CTRL,
            key: 0x20,
        });
        keys[7] = Some(Combo { mods: 0, key: 0x7C });
        assert_eq!(load(&save(&keys)), keys);
        for bad in [
            "",
            "x",
            ";;;;;;;;;;;;",
            "1:",
            ":32",
            "0:65",
            "255:99999",
            "4:65",
        ] {
            assert_eq!(load(bad), Custom::default(), "{bad}");
        }
    }
}
