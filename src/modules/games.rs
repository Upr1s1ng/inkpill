//! Is the program in front a game? Windows keeps a list for its Game Bar; folders that game
//! stores use and the user's own `games.txt` add to it. Only asked while the line over games is on.

/// Folders the stores install into, lower case.
const STORES: [&str; 6] = [
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\xboxgames\\",
    "\\riot games\\",
    "\\gog games\\",
    "\\ea games\\",
];

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// `known`: full paths of games Windows has seen. Only the file name has to match, because some
/// games move to a new folder with every update.
fn looks_like_game(exe: &str, known: &[String]) -> bool {
    let low = exe.to_lowercase();
    STORES.iter().any(|s| low.contains(s))
        || known
            .iter()
            .any(|k| file_name(k).eq_ignore_ascii_case(file_name(exe)))
}

pub fn is_game(exe: &str) -> bool {
    crate::util::in_app_list(1, file_name(exe)) || looks_like_game(exe, &known_games())
}

/// Programs Windows' own Game Bar has recognised as games.
fn known_games() -> Vec<String> {
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        RRF_RT_REG_SZ,
    };
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("System\\GameConfigStore\\Children"),
            Some(0),
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return out;
        }
        for i in 0..2000 {
            let mut name = [0u16; 128];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(
                key,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            let mut buf = [0u16; 520];
            let mut bytes = std::mem::size_of_val(&buf) as u32;
            let got = RegGetValueW(
                key,
                PCWSTR(name.as_ptr()),
                w!("MatchedExeFullPath"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut bytes),
            );
            if got.is_ok() {
                let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                out.push(String::from_utf16_lossy(&buf[..n]));
            }
        }
        let _ = RegCloseKey(key);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_are_told_from_other_programs() {
        let known = vec![
            r"C:\Users\me\AppData\Local\Roblox\Versions\version-1\RobloxPlayerBeta.exe".to_string(),
        ];
        for g in [
            r"C:\Users\me\AppData\Local\Roblox\Versions\version-2\robloxplayerbeta.exe",
            r"D:\Steam\steamapps\common\Among Us\Among Us.exe",
            r"C:\XboxGames\Halo\Content\halo.exe",
        ] {
            assert!(looks_like_game(g, &known), "{g}");
        }
        for p in [
            r"C:\Program Files\VideoLAN\VLC\vlc.exe",
            r"C:\Program Files\Microsoft\Edge\msedge.exe",
            "",
        ] {
            assert!(!looks_like_game(p, &known), "{p}");
        }
    }

    #[test]
    #[ignore = "reads this PC's list"]
    fn known_games_live() {
        println!("{} games known to Windows", known_games().len());
    }
}
