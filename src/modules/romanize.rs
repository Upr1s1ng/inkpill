//! Lyric romanization: kana (Hepburn-ish) and Hangul (Revised Romanization, no sound
//! assimilation). Kanji and other scripts are left untouched.

use std::sync::atomic::{AtomicBool, Ordering};

/// Applied when lyrics are parsed, so a change takes effect from the next song.
pub static ROMANIZE: AtomicBool = AtomicBool::new(false);

const KANA: &[(&str, &str)] = &[
    ("あ", "a"), ("い", "i"), ("う", "u"), ("え", "e"), ("お", "o"),
    ("か", "ka"), ("き", "ki"), ("く", "ku"), ("け", "ke"), ("こ", "ko"),
    ("さ", "sa"), ("し", "shi"), ("す", "su"), ("せ", "se"), ("そ", "so"),
    ("た", "ta"), ("ち", "chi"), ("つ", "tsu"), ("て", "te"), ("と", "to"),
    ("な", "na"), ("に", "ni"), ("ぬ", "nu"), ("ね", "ne"), ("の", "no"),
    ("は", "ha"), ("ひ", "hi"), ("ふ", "fu"), ("へ", "he"), ("ほ", "ho"),
    ("ま", "ma"), ("み", "mi"), ("む", "mu"), ("め", "me"), ("も", "mo"),
    ("や", "ya"), ("ゆ", "yu"), ("よ", "yo"),
    ("ら", "ra"), ("り", "ri"), ("る", "ru"), ("れ", "re"), ("ろ", "ro"),
    ("わ", "wa"), ("を", "o"), ("ん", "n"),
    ("が", "ga"), ("ぎ", "gi"), ("ぐ", "gu"), ("げ", "ge"), ("ご", "go"),
    ("ざ", "za"), ("じ", "ji"), ("ず", "zu"), ("ぜ", "ze"), ("ぞ", "zo"),
    ("だ", "da"), ("ぢ", "ji"), ("づ", "zu"), ("で", "de"), ("ど", "do"),
    ("ば", "ba"), ("び", "bi"), ("ぶ", "bu"), ("べ", "be"), ("ぼ", "bo"),
    ("ぱ", "pa"), ("ぴ", "pi"), ("ぷ", "pu"), ("ぺ", "pe"), ("ぽ", "po"),
    ("ぁ", "a"), ("ぃ", "i"), ("ぅ", "u"), ("ぇ", "e"), ("ぉ", "o"),
];

/// Katakana block is hiragana + 0x60.
fn to_hira(c: char) -> char {
    match c as u32 {
        0x30A1..=0x30F6 => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

fn kana_base(c: char) -> Option<&'static str> {
    KANA.iter().find(|(k, _)| k.starts_with(c) && k.chars().count() == 1).map(|(_, r)| *r)
}

fn small_ya(c: char) -> Option<char> {
    match c {
        'ゃ' => Some('a'),
        'ゅ' => Some('u'),
        'ょ' => Some('o'),
        _ => None,
    }
}

pub fn romanize_kana(s: &str) -> String {
    let chars: Vec<char> = s.chars().map(to_hira).collect();
    let mut out = String::new();
    let mut geminate = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'っ' {
            geminate = true;
            i += 1;
            continue;
        }
        if c == 'ー' {
            if let Some(v) = out.chars().last().filter(|v| "aiueo".contains(*v)) {
                out.push(v);
            }
            i += 1;
            continue;
        }
        let Some(base) = kana_base(c) else {
            geminate = false;
            out.push(chars[i]);
            i += 1;
            continue;
        };
        let mut syl = base.to_string();
        if let Some(v) = chars.get(i + 1).copied().and_then(small_ya) {
            // きゃ -> kya, しゃ -> sha, じゃ -> ja
            syl = match base {
                "shi" => format!("sh{v}"),
                "chi" => format!("ch{v}"),
                "ji" => format!("j{v}"),
                _ => format!("{}y{v}", &base[..base.len() - 1]),
            };
            i += 1;
        }
        if geminate {
            if let Some(f) = syl.chars().next().filter(|f| !"aiueon".contains(*f)) {
                if syl.starts_with("ch") {
                    out.push('t');
                } else {
                    out.push(f);
                }
            }
            geminate = false;
        }
        out.push_str(&syl);
        i += 1;
    }
    out
}

const INITIAL: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const VOWEL: [&str; 21] = ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
const FINAL: [&str; 28] = ["", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t"];

pub fn romanize_hangul(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let u = c as u32;
        if (0xAC00..=0xD7A3).contains(&u) {
            let n = u - 0xAC00;
            out.push_str(INITIAL[(n / 588) as usize]);
            out.push_str(VOWEL[((n % 588) / 28) as usize]);
            out.push_str(FINAL[(n % 28) as usize]);
        } else {
            out.push(c);
        }
    }
    out
}

fn has_script(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x3040..=0x30FF | 0xAC00..=0xD7A3))
}

/// Kana and Hangul to Latin letters; anything else (kanji, Latin, digits) stays as is.
pub fn romanize(s: &str) -> String {
    if !has_script(s) {
        return s.to_string();
    }
    romanize_hangul(&romanize_kana(s))
}

pub fn enabled() -> bool {
    ROMANIZE.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kana() {
        assert_eq!(romanize("さくら"), "sakura");
        assert_eq!(romanize("きょう"), "kyou");
        assert_eq!(romanize("ありがとう"), "arigatou");
        assert_eq!(romanize("ラーメン"), "raamen");
        assert_eq!(romanize("がっこう"), "gakkou");
        assert_eq!(romanize("まっちゃ"), "matcha");
        assert_eq!(romanize("しゃしん"), "shashin");
    }

    #[test]
    fn hangul() {
        assert_eq!(romanize("사랑"), "sarang");
        assert_eq!(romanize("한국"), "hanguk");
        assert_eq!(romanize("안녕"), "annyeong");
    }

    #[test]
    fn other_text_is_untouched_and_never_panics() {
        assert_eq!(romanize("Hello 世界 123"), "Hello 世界 123");
        assert_eq!(romanize("ぁっー"), "aa");
        assert_eq!(romanize(""), "");
        assert_eq!(romanize("っっ"), "");
    }
}
