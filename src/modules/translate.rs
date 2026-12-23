//! Translation through MyMemory's free, keyless API: `tr <text>` in the command bar and, when switched
//! on, the lines of the current song. Only that text is sent. The service allows about 5000
//! characters a day per address, so song translations are cached beside the lyrics.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::json_mini::{self, JsonVal};
use crate::modules::lyrics::{url_encode, winhttp_get, LrcLine};

const HOST: &str = "api.mymemory.translated.net";
/// The API refuses more than 500 bytes at once.
const MAX_BYTES: usize = 450;

/// (code, English name)
const LANGS: [(&str, &str); 24] = [
    ("en", "english"), ("es", "spanish"), ("de", "german"), ("fr", "french"), ("ja", "japanese"),
    ("zh", "chinese"), ("si", "sinhala"), ("ta", "tamil"), ("it", "italian"), ("pt", "portuguese"),
    ("nl", "dutch"), ("sv", "swedish"), ("no", "norwegian"), ("da", "danish"), ("fi", "finnish"),
    ("pl", "polish"), ("ru", "russian"), ("uk", "ukrainian"), ("tr", "turkish"), ("ar", "arabic"),
    ("hi", "hindi"), ("ko", "korean"), ("id", "indonesian"), ("vi", "vietnamese"),
];

/// Target language of song translations as an index into `LANGS` + 1; 0 = off.
static LYRICS_TO: AtomicU8 = AtomicU8::new(0);

/// `lang` is the interface language (`i18n::LANG_CODES` starts in the same order as `LANGS`).
pub fn set_lyrics(on: bool, lang: u8) {
    LYRICS_TO.store(if on { lang.min(7) + 1 } else { 0 }, Relaxed);
}

/// Language code lyrics should be translated to, if that is switched on.
pub fn lyrics_target() -> Option<&'static str> {
    let i = LYRICS_TO.load(Relaxed) as usize;
    i.checked_sub(1).map(|i| LANGS[i].0)
}

fn lang(word: &str) -> Option<(&'static str, &'static str)> {
    let w = word.to_ascii_lowercase();
    LANGS.iter().find(|(c, n)| *c == w || *n == w).copied()
}

/// "good morning to spanish" -> (text, code, name). Without a language it goes to English.
pub fn parse_request(s: &str) -> Option<(String, &'static str, &'static str)> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut words = s.rsplitn(3, char::is_whitespace);
    if let (Some(l), Some(to), Some(text)) = (words.next(), words.next(), words.next()) {
        if let (Some((code, name)), "to" | "in") = (lang(l), to.to_ascii_lowercase().as_str()) {
            return Some((text.trim().to_string(), code, name));
        }
    }
    Some((s.to_string(), "en", "english"))
}

fn parse_answer(body: &str) -> Option<String> {
    let JsonVal::Obj(m) = json_mini::parse(body).ok()? else { return None };
    // 200 arrives as a number, errors as text.
    if m.get("responseStatus").and_then(JsonVal::as_f64) != Some(200.0) {
        return None;
    }
    let JsonVal::Obj(d) = m.get("responseData")? else { return None };
    let t = d.get("translatedText")?.as_str()?.trim();
    (!t.is_empty() && !t.starts_with("MYMEMORY WARNING")).then(|| t.to_string())
}

/// Blocking; call it from a worker thread.
pub fn translate(text: &str, to: &str) -> Option<String> {
    let mut end = text.len().min(MAX_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let path = format!("/get?q={}&langpair={}", url_encode(&text[..end]), url_encode(&format!("Autodetect|{to}")));
    parse_answer(&winhttp_get(HOST, &path).ok()?)
}

/// Groups of line numbers whose text fits one request. Repeated lines (choruses) are sent once.
fn batches(lines: &[LrcLine]) -> Vec<Vec<usize>> {
    let mut seen = std::collections::HashSet::new();
    let (mut out, mut cur, mut size) = (Vec::new(), Vec::new(), 0);
    for (i, l) in lines.iter().enumerate() {
        let n = l.text.len() + 1;
        if l.text.is_empty() || n > MAX_BYTES || !seen.insert(l.text.as_str()) {
            continue;
        }
        if size + n > MAX_BYTES {
            out.push(std::mem::take(&mut cur));
            size = 0;
        }
        cur.push(i);
        size += n;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// One translation per line ("" where there is none). `None` when nothing could be translated.
pub fn translate_lines(lines: &[LrcLine], to: &str) -> Option<Vec<String>> {
    let mut by_text = std::collections::HashMap::new();
    for b in batches(lines) {
        let text = b.iter().map(|i| lines[*i].text.as_str()).collect::<Vec<_>>().join("\n");
        // Out of quota or offline: keep what there is instead of asking again and again.
        let Some(t) = translate(&text, to) else { break };
        let got: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // A merged or split line would put every later one under the wrong words.
        if got.len() == b.len() {
            by_text.extend(b.iter().zip(got).map(|(i, g)| (lines[*i].text.as_str(), g.to_string())));
        }
    }
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if by_text.iter().all(|(a, b)| same(a, b)) {
        return None; // already in that language
    }
    Some(lines.iter().map(|l| by_text.get(l.text.as_str()).filter(|t| !same(&l.text, t)).cloned().unwrap_or_default()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str) -> LrcLine {
        LrcLine { text: t.into(), ..Default::default() }
    }

    #[test]
    fn requests() {
        assert_eq!(parse_request("good morning to spanish").unwrap(), ("good morning".into(), "es", "spanish"));
        assert_eq!(parse_request("hello in FR").unwrap().1, "fr");
        assert_eq!(parse_request("bonjour").unwrap(), ("bonjour".into(), "en", "english"));
        assert_eq!(parse_request("I want to go").unwrap().0, "I want to go");
        assert!(parse_request("  ").is_none());
    }

    #[test]
    fn answers() {
        let ok = r#"{"responseData":{"translatedText":"Hola","match":1},"responseStatus":200}"#;
        assert_eq!(parse_answer(ok).as_deref(), Some("Hola"));
        assert!(parse_answer(r#"{"responseData":{"translatedText":"MYMEMORY WARNING: X"},"responseStatus":200}"#).is_none());
        assert!(parse_answer(r#"{"responseData":{"translatedText":"x"},"responseStatus":"403"}"#).is_none());
        assert!(parse_answer("oops").is_none());
    }

    #[test]
    fn batches_fit_and_skip_repeats() {
        let long = "a".repeat(200);
        let l = [line(&long), line("hey"), line(""), line("hey"), line(&"b".repeat(300))];
        assert_eq!(batches(&l), vec![vec![0, 1], vec![4]]);
    }

    #[test]
    #[ignore] // network
    fn translate_live() {
        assert!(translate("good morning", "es").unwrap().to_lowercase().contains("buen"));
        let l = [line("Hello, how are you?"), line("The night is dark")];
        println!("{:?}", translate_lines(&l, "es"));
    }
}
