//! Extra command-bar utilities (all pure apart from the random source and today's date):
//! `flip`, `roll 2d6`, `rand 1 100`, `upper/lower/title/slug text`, `count text`,
//! `epoch 1700000000`, `lorem 20`, `urlenc/urldec text`, `date +30d`, `days until 2027-01-01`.
//! Each returns (shown title, text copied on Enter).

use crate::modules::command::random_u64;

pub type Out = (String, String);

fn same(s: String) -> Out {
    (s.clone(), s)
}

pub fn parse(s: &str) -> Option<Out> {
    let s = s.trim();
    let (w, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((s, ""));
    let w = w.to_ascii_lowercase();
    match w.as_str() {
        "flip" | "coin" if rest.is_empty() => Some(same(if random_u64() & 1 == 0 { "Heads" } else { "Tails" }.into())),
        "roll" | "dice" => roll(rest),
        "rand" | "random" => rand_range(rest),
        "upper" if !rest.is_empty() => Some(same(rest.to_uppercase())),
        "lower" if !rest.is_empty() => Some(same(rest.to_lowercase())),
        "title" if !rest.is_empty() => Some(same(title_case(rest))),
        "slug" if !rest.is_empty() => Some(same(slug(rest))),
        "count" | "len" if !rest.is_empty() => {
            let t = format!("{} words · {} characters", rest.split_whitespace().count(), rest.chars().count());
            Some((t, rest.chars().count().to_string()))
        }
        "epoch" | "unix" => epoch(rest),
        "lorem" => lorem(rest),
        "urlenc" | "urlencode" if !rest.is_empty() => Some(same(url_encode(rest))),
        "urldec" | "urldecode" if !rest.is_empty() => url_decode(rest).map(same),
        "date" | "today" => date_offset(rest),
        "days" => days_until(rest),
        _ => None,
    }
}

fn roll(rest: &str) -> Option<Out> {
    let spec = if rest.is_empty() { "1d6" } else { rest };
    let (n, m) = spec.to_ascii_lowercase().split_once('d').map(|(a, b)| (a.to_string(), b.to_string()))?;
    let n: u32 = if n.is_empty() { 1 } else { n.parse().ok()? };
    let m: u64 = m.parse().ok()?;
    if !(1..=100).contains(&n) || !(2..=1000).contains(&m) {
        return None;
    }
    let rolls: Vec<u64> = (0..n).map(|_| random_u64() % m + 1).collect();
    let total: u64 = rolls.iter().sum();
    let t = if n == 1 { total.to_string() } else { format!("{total}  ({})", rolls.iter().map(u64::to_string).collect::<Vec<_>>().join(" + ")) };
    Some((t, total.to_string()))
}

fn rand_range(rest: &str) -> Option<Out> {
    let mut it = rest.split_whitespace();
    let a: i64 = it.next()?.parse().ok()?;
    let b: i64 = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    let (lo, hi) = (a.min(b), a.max(b));
    let span = (hi - lo) as u64 + 1;
    Some(same((lo + (random_u64() % span) as i64).to_string()))
}

pub fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const WEEKDAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];

fn fmt_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn weekday(days: i64) -> &'static str {
    WEEKDAYS[days.rem_euclid(7) as usize]
}

fn today() -> i64 {
    let t = crate::util::local_now();
    days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64)
}

fn epoch(rest: &str) -> Option<Out> {
    if rest.is_empty() || rest == "now" {
        let n = crate::util::unix_now();
        return Some((format!("{n}  ({})", fmt_epoch(n as i64)), n.to_string()));
    }
    let mut n: i64 = rest.parse().ok()?;
    if n > 99_999_999_999 {
        n /= 1000; // milliseconds
    }
    let t = fmt_epoch(n);
    Some((t.clone(), t))
}

pub fn fmt_epoch(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let r = secs.rem_euclid(86400);
    format!("{} {:02}:{:02}:{:02} UTC", fmt_date(days), r / 3600, r % 3600 / 60, r % 60)
}

/// `date +30d`, `date -2w`, `date +3m` (months approximated as 30 days is avoided: real months).
fn date_offset(rest: &str) -> Option<Out> {
    let base = today();
    if rest.is_empty() {
        return Some((format!("{}  {}", fmt_date(base), weekday(base)), fmt_date(base)));
    }
    let (sign, body) = match rest.as_bytes()[0] {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let unit = body.chars().last()?;
    let n: i64 = body[..body.len() - unit.len_utf8()].trim().parse().ok()?;
    let target = match unit {
        'd' => base + sign * n,
        'w' => base + sign * n * 7,
        'm' | 'y' => {
            let (y, m, d) = civil_from_days(base);
            let months = if unit == 'y' { n * 12 } else { n } * sign;
            let idx = y * 12 + (m - 1) + months;
            let (ny, nm) = (idx.div_euclid(12), idx.rem_euclid(12) + 1);
            // Clamp the day to the target month's length.
            let last = civil_from_days(days_from_civil(ny + (nm / 12), nm % 12 + 1, 1) - 1).2;
            days_from_civil(ny, nm, d.min(last))
        }
        _ => return None,
    };
    Some((format!("{}  {}", fmt_date(target), weekday(target)), fmt_date(target)))
}

fn days_until(rest: &str) -> Option<Out> {
    let date = rest.strip_prefix("until")?.trim();
    let mut p = date.split('-');
    let (y, m, d): (i64, i64, i64) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    if p.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let n = days_from_civil(y, m, d) - today();
    let t = match n {
        0 => "Today".to_string(),
        1 => "1 day".to_string(),
        -1 => "1 day ago".to_string(),
        n if n < 0 => format!("{} days ago", -n),
        n => format!("{n} days"),
    };
    Some((t, n.to_string()))
}

fn lorem(rest: &str) -> Option<Out> {
    const W: &[&str] = &[
        "lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit", "sed", "do", "eiusmod", "tempor", "incididunt", "ut", "labore",
        "et", "dolore", "magna", "aliqua", "enim", "ad", "minim", "veniam", "quis", "nostrud", "exercitation", "ullamco", "laboris", "nisi", "aliquip",
    ];
    let n: usize = if rest.is_empty() { 20 } else { rest.parse().ok()? };
    if !(1..=500).contains(&n) {
        return None;
    }
    let mut words: Vec<&str> = (0..n).map(|i| if i < 2 { W[i] } else { W[(random_u64() % W.len() as u64) as usize] }).collect();
    let mut s = words.remove(0).to_string();
    for w in words {
        s.push(' ');
        s.push_str(w);
    }
    let mut c = s.chars();
    let s = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() + ".";
    let short: String = s.chars().take(60).collect();
    Some((format!("{short}{}", if s.chars().count() > 60 { "…" } else { "" }), s))
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn url_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = s.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(19723), (2024, 1, 1));
        for d in [-1000, 0, 11016, 20000, 30000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(weekday(0), "Thursday");
        assert_eq!(weekday(19723), "Monday");
    }

    #[test]
    fn text_tools() {
        assert_eq!(parse("upper hi there").unwrap().1, "HI THERE");
        assert_eq!(parse("title hELLO wORLD").unwrap().1, "Hello World");
        assert_eq!(parse("slug Hello, World! 2").unwrap().1, "hello-world-2");
        assert_eq!(parse("count a b  c").unwrap().1, "6");
        assert_eq!(parse("urlenc a b&c").unwrap().1, "a%20b%26c");
        assert_eq!(parse("urldec a%20b%26c").unwrap().1, "a b&c");
        assert!(parse("urldec %zz").is_none());
        assert!(parse("upper").is_none());
    }

    #[test]
    fn epoch_and_dates() {
        assert_eq!(parse("epoch 1700000000").unwrap().1, "2023-11-14 22:13:20 UTC");
        assert_eq!(parse("epoch 1700000000000").unwrap().1, "2023-11-14 22:13:20 UTC");
        assert!(parse("date +30d").is_some());
        assert!(parse("date +2w").is_some());
        assert!(parse("date -1m").is_some());
        assert!(parse("date +1y").is_some());
        assert!(parse("date foo").is_none());
        assert!(parse("days until 1970-01-01").unwrap().0.contains("ago"));
        assert!(parse("days until 2020-13-01").is_none());
    }

    #[test]
    fn randoms() {
        let n: u64 = parse("roll 2d6").unwrap().1.parse().unwrap();
        assert!((2..=12).contains(&n));
        assert!(parse("roll 0d6").is_none());
        for _ in 0..50 {
            let r: i64 = parse("rand 5 -5").unwrap().1.parse().unwrap();
            assert!((-5..=5).contains(&r));
        }
        assert!(["Heads", "Tails"].contains(&parse("flip").unwrap().1.as_str()));
        assert!(parse("lorem 12").unwrap().1.split(' ').count() == 12);
        assert!(parse("lorem 0").is_none());
    }
}
