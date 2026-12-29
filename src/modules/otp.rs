//! Finds a one-time code in the text of a notification. Nothing here is logged or stored.
//!
//! A number only counts when the words around it say that it is a code. A missed code costs the
//! user a few key presses; a wrong "Copy code" button under a price or a date is worse.

/// Words for "code". Endings match too ("passcode", "Sicherheitscode").
const CODE: [&str; 12] = [
    "code", "otp", "pin", "código", "codigo", "codice", "kode", "kod", "koden", "код", "passwort",
    "2fa",
];
/// The same in languages that write without spaces.
const CODE_CJK: [&str; 9] = [
    "验证码",
    "驗證碼",
    "校验码",
    "动态码",
    "認証コード",
    "確認コード",
    "認証番号",
    "인증번호",
    "인증코드",
];
/// "… code" that is something else.
const OTHER_CODES: [&str; 26] = [
    "promo",
    "promotion",
    "discount",
    "coupon",
    "voucher",
    "gift",
    "referral",
    "invite",
    "invitation",
    "zip",
    "postal",
    "post",
    "qr",
    "bar",
    "error",
    "exit",
    "status",
    "source",
    "area",
    "country",
    "dress",
    "vs",
    "studio",
    "claude",
    "booking",
    "tracking",
];
/// Right before a number: it is that kind of number.
const NOT_BEFORE: [&str; 34] = [
    "order",
    "invoice",
    "ticket",
    "flight",
    "room",
    "gate",
    "case",
    "ref",
    "reference",
    "tracking",
    "account",
    "card",
    "ending",
    "pr",
    "issue",
    "line",
    "build",
    "version",
    "error",
    "exit",
    "status",
    "postcode",
    "zip",
    "until",
    "at",
    "amount",
    "total",
    "paid",
    "balance",
    "over",
    "about",
    "around",
    "nearly",
    "call",
];
/// Right after a number: it counts something.
const NOT_AFTER: [&str; 38] = [
    "tokens",
    "files",
    "lines",
    "messages",
    "points",
    "steps",
    "users",
    "views",
    "people",
    "followers",
    "items",
    "minutes",
    "min",
    "mins",
    "hours",
    "days",
    "seconds",
    "sec",
    "km",
    "kg",
    "mb",
    "gb",
    "kb",
    "am",
    "pm",
    "usd",
    "eur",
    "gbp",
    "inr",
    "lkr",
    "rs",
    "dollars",
    "euros",
    "tests",
    "commits",
    "photos",
    "times",
    "changes",
];
/// Advertising, unless it also talks about signing in.
const SALES: [&str; 7] = [
    "% off", "discount", "sale", "coupon", "promo", "voucher", "cashback",
];
const LOGIN: [&str; 12] = [
    "verif", "sign in", "sign-in", "log in", "login", "authenti", "security", "confirm",
    "one-time", "one time", "passcode", "2fa",
];
/// Words that may stand between "use 123456 to" and the end of the thought.
const TO_DO: [&str; 9] = [
    "verify",
    "sign",
    "log",
    "login",
    "confirm",
    "authenticate",
    "complete",
    "access",
    "reset",
];
/// Links "123456" to a "code" further on: "123456 is your Google code".
const IS_YOUR: [&str; 13] = [
    "is", "as", "your", "ist", "ihr", "dein", "es", "tu", "su", "est", "votre", "ton", "è",
];

/// "is" right before the number.
const SAYS: [&str; 5] = ["is", "ist", "lautet", "es", "est"];

/// Words between "code" and the number that change nothing.
const JOIN: [&str; 15] = [
    "for",
    "to",
    "your",
    "the",
    "this",
    "sign",
    "in",
    "login",
    "verification",
    "number",
    "de",
    "del",
    "verificación",
    "vérification",
    "di",
];

struct Found {
    /// What to copy.
    code: String,
    start: usize,
    end: usize,
    letters: bool,
}

/// The code in `text`, ready to paste.
pub fn find_code(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().take(1000).collect();
    let lower: String = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let low: Vec<char> = lower.chars().collect();
    let login = LOGIN.iter().any(|w| lower.contains(w));
    if !login && SALES.iter().any(|w| lower.contains(w)) {
        return None;
    }
    candidates(&chars)
        .into_iter()
        .find(|f| {
            // Letters and digits mixed are also coupons, models and names.
            (!f.letters || login) && linked(&low, f)
        })
        .map(|f| f.code)
}

/// Runs that look like a code on their own.
fn candidates(c: &[char]) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        // Groups of ASCII letters and digits with single hyphens between them, or single spaces
        // between two groups of digits.
        let mut groups: Vec<(usize, usize)> = Vec::new();
        loop {
            let g = i;
            while i < c.len() && c[i].is_ascii_alphanumeric() {
                i += 1;
            }
            groups.push((g, i));
            let next = c.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric());
            let digits = |a: usize, b: usize| c[a..b].iter().all(char::is_ascii_digit);
            let go_on = match c.get(i) {
                Some('-') => next,
                Some(' ') => digits(g, i) && c.get(i + 1).is_some_and(char::is_ascii_digit),
                _ => false,
            };
            if !go_on {
                break;
            }
            i += 1;
        }
        let end = i;
        if !stands_alone(c, start, end) {
            continue;
        }
        let parts: Vec<String> = groups
            .iter()
            .map(|(a, b)| c[*a..*b].iter().collect())
            .collect();
        if let Some((code, letters)) = shape(&parts) {
            out.push(Found {
                code,
                start,
                end,
                letters,
            });
        }
    }
    out
}

/// Part of a price, a date, a time, a link, a phone or order number?
fn stands_alone(c: &[char], start: usize, end: usize) -> bool {
    let near = |i: Option<usize>| i.and_then(|i| c.get(i)).copied();
    let (b1, b2) = (near(start.checked_sub(1)), near(start.checked_sub(2)));
    let (a1, a2) = (near(Some(end)), near(Some(end + 1)));
    let money = |x: Option<char>| x.is_some_and(|x| "$€£¥₹₩₽฿".contains(x));
    if money(b1) || money(a1) || (b1 == Some(' ') && money(b2)) || (a1 == Some(' ') && money(a2)) {
        return false;
    }
    if b1.is_some_and(|x| "+#@_*/\\=&%~-".contains(x))
        || a1.is_some_and(|x| "@_*/\\=&%°~-".contains(x))
    {
        return false;
    }
    // "1,234" and "10:45", but not "code:1234" or "1234."
    let digit = |x: Option<char>| x.is_some_and(|x| x.is_ascii_alphanumeric());
    let joint = |x: Option<char>| x.is_some_and(|x| ".,:'’".contains(x));
    let number_before = joint(b1) && b2.is_some_and(|x| x.is_ascii_digit());
    !(number_before || (joint(a1) && digit(a2)))
}

/// The code these groups make, and whether it has letters.
fn shape(g: &[String]) -> Option<(String, bool)> {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let mixed = |s: &str| {
        s.bytes().any(|b| b.is_ascii_digit())
            && s.bytes().filter(u8::is_ascii_uppercase).count() > 0
            && !s.bytes().any(|b| b.is_ascii_lowercase())
    };
    match g {
        [a] if digits(a) => (4..=8).contains(&a.len()).then(|| (a.clone(), false)),
        [a] => ((5..=10).contains(&a.len()) && mixed(a)).then(|| (a.clone(), true)),
        [a, b] if digits(a) && digits(b) => {
            (a.len() == b.len() && (3..=4).contains(&a.len())).then(|| (format!("{a}{b}"), false))
        }
        // "G-123456": the letter is printed in front of the field already.
        [a, b] if a.len() == 1 && digits(b) => (b.len() == 6).then(|| (b.clone(), false)),
        // "WDJB-7KLM"
        [a, b] => (a.len() == 4 && b.len() == 4 && mixed(&format!("{a}{b}")))
            .then(|| (format!("{a}-{b}"), true)),
        _ => None,
    }
}

fn words(c: &[char]) -> Vec<String> {
    let s: String = c.iter().collect();
    s.split(|x: char| !x.is_alphanumeric() && x != '-')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Do the words around it call it a code?
fn linked(low: &[char], f: &Found) -> bool {
    let (before, after) = (words(&low[..f.start]), words(&low[f.end..]));
    if before
        .last()
        .is_some_and(|w| NOT_BEFORE.contains(&w.as_str()))
        || after
            .first()
            .is_some_and(|w| NOT_AFTER.contains(&w.as_str()))
    {
        return false;
    }
    let is_code = |list: &[String], i: usize| {
        let w = list[i].as_str();
        let named = CODE
            .iter()
            .any(|k| w == *k || (k.chars().count() > 3 && w.ends_with(k)));
        let other = OTHER_CODES.iter().any(|o| {
            (i > 0 && list[i - 1] == *o) || w.strip_prefix(o).is_some_and(|r| r == "code")
        });
        named && !other
    };
    // "Your code for Example is 123456": close behind the word, or further on with an "is" or ":".
    let near = before.len().saturating_sub(14);
    if let Some(i) = (near..before.len()).rev().find(|i| is_code(&before, *i)) {
        let between = &before[i + 1..];
        let first = between.first().map(String::as_str);
        // "Code review …" is about something else.
        let topic = matches!(
            first,
            Some("review" | "reviews" | "changes" | "quality" | "owner" | "owners" | "session")
        );
        let year = f.code.len() == 4 && (f.code.starts_with("19") || f.code.starts_with("20"));
        let says_so = between.last().is_some_and(|w| SAYS.contains(&w.as_str()))
            || low[..f.start]
                .iter()
                .rev()
                .find(|c| **c != ' ')
                .is_some_and(|c| matches!(c, ':' | '\n'));
        let joined = between.iter().all(|w| JOIN.contains(&w.as_str()))
            && !matches!(between.last().map(String::as_str), Some("for" | "to"));
        if !topic && (!year || between.len() <= 1) && (joined || says_so) {
            return true;
        }
    }
    // Languages without spaces.
    let gap: String = low[f.start.saturating_sub(16)..f.start].iter().collect();
    let tail: String = low[f.end..(f.end + 16).min(low.len())].iter().collect();
    if CODE_CJK.iter().any(|k| gap.contains(k) || tail.contains(k)) {
        return true;
    }
    match after.first().map(String::as_str) {
        // "123456 is your Example verification code"
        Some(w) if IS_YOUR.contains(&w) => (1..after.len().min(9)).any(|i| is_code(&after, i)),
        // "Use 123456 to sign in"
        Some("to" | "for") => {
            before.last().is_some_and(|w| w == "use" || w == "enter")
                && after.get(1).is_some_and(|w| TO_DO.contains(&w.as_str()))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_found() {
        for (text, code) in [
            ("Your verification code is 482913.", "482913"),
            (
                "Google\nG-482913 is your Google verification code.",
                "482913",
            ),
            ("482913 is your Example code. Don't share it.", "482913"),
            ("123 456 is your Instagram login code", "123456"),
            ("Your code for GitHub: 482-913", "482913"),
            ("Security code\n4829", "4829"),
            ("Use 482913 to sign in to Example", "482913"),
            ("Enter 48291357 to confirm your account", "48291357"),
            ("OTP: 7391 is valid for 10 minutes", "7391"),
            (
                "Your OTP for the payment of Rs. 4,500.00 at SHOP is 739124",
                "739124",
            ),
            (
                "Bank\nCode for your payment of $1,250 is 739124. Never share it.",
                "739124",
            ),
            ("Your account 4821 login code is 991823", "991823"),
            ("Enter this code to sign in: WDJB-7KLM", "WDJB-7KLM"),
            ("Your Steam Guard login code is K7F2P", "K7F2P"),
            ("Your one-time passcode is 2024", "2024"),
            ("Tu código de verificación es 482913", "482913"),
            ("Ihr Sicherheitscode lautet 482913", "482913"),
            ("Votre code de connexion est 482913", "482913"),
            ("482913 ist dein Bestätigungscode", "482913"),
            ("Ваш код: 482913", "482913"),
            ("【Example】验证码：482913，请勿泄露", "482913"),
            ("認証コードは482913です", "482913"),
            ("[Example] 인증번호 [482913]를 입력하세요", "482913"),
            ("PIN 4829", "4829"),
            ("código de verificación 482913", "482913"),
            ("Your login code\n482913", "482913"),
        ] {
            assert_eq!(find_code(text).as_deref(), Some(code), "{text}");
        }
    }

    #[test]
    fn prices_dates_and_phone_numbers_are_not_codes() {
        for text in [
            "",
            "You paid $482913 to Alex",
            "Your code editor subscription renews for 1299 EUR",
            "Payment of 4,500.00 received",
            "Order #482913 has shipped",
            "Your order 482913 has shipped",
            "Meeting moved to 2026-12-30",
            "Meeting on 12/30/2026 at 10:45",
            "Alarm at 1045",
            "Missed call from +94 77 123 4567",
            "Call 555-1234 or 0771234567",
            "Missed call: 077 123 4567",
            "Your code is ready. Call 0112345678 for help",
            "Use promo code 482913 for 20% off",
            "Use code SAVE2024 for 20% off today",
            "Your discount code: 482913",
            "The zip code is 90210",
            "Postcode 48291",
            "Error code 500123",
            "Process ended with exit code 1073",
            "Scan the QR code 482913",
            "Code review: PR 123456 was merged",
            "Code review 123456 is waiting",
            "Claude Code used 120345 tokens",
            "The code has 48291 lines",
            "Card ending 4829 was charged",
            "Flight 4829 departs from gate 12",
            "Happy new year 2027!",
            "The dress code for 2026 has changed",
            "Your code of conduct for the 2026 conference",
            "You have 1234 new messages",
            "Room 4829 is your room",
            "Winter sale: MODEL2024 is 50% off",
            "Your parcel AB12345678 is on its way",
            "https://example.com/code/482913",
            "Temperature 1200°, code red",
            "Score 482-913",
            "New code deployed to 1200 servers",
            "New code for 1200 servers",
            "The code freeze starts 2026",
            "Source code 482913",
            "Ops\nThe code moved, see ticket 482913",
        ] {
            assert_eq!(find_code(text), None, "{text}");
        }
    }

    #[test]
    fn odd_input_never_panics() {
        for s in [
            "-",
            "- -",
            "1-",
            "-1",
            "code",
            "code -",
            "İİİ code 482913",
            "\u{1F600}123456\u{1F600}",
            "code \u{0301}1234",
            &"1 ".repeat(900),
            &"code 1234 ".repeat(300),
        ] {
            let _ = find_code(s);
        }
    }
}
