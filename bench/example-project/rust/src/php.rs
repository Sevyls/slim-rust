//! The bits of PHP the app's output depends on: json_encode, sprintf, is_numeric and ICU dates.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;

/// `json_encode($v, JSON_UNESCAPED_SLASHES)`: non-ASCII as `\uXXXX`, like PHP.
pub fn json(v: &impl Serialize) -> String {
    escape_unicode(&serde_json::to_string(v).unwrap_or_default(), false)
}

/// `json_encode($v)` with default flags (also escapes `/`).
pub fn json_default(v: &impl Serialize) -> String {
    escape_unicode(&serde_json::to_string(v).unwrap_or_default(), true)
}

// Non-ASCII chars and `/` only occur inside JSON strings, so a pass over the output is enough.
fn escape_unicode(s: &str, slashes: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '/' if slashes => out.push_str("\\/"),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out
}

/// `vsprintf` for the `%s` / `%d` / `%%` placeholders the app uses.
pub fn sprintf(fmt: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(fmt.len());
    let mut args = args.iter();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('s') => out.push_str(args.next().copied().unwrap_or("")),
            Some('d') => {
                let a = args.next().copied().unwrap_or("0");
                out.push_str(&a.trim().parse::<f64>().map(|n| (n as i64).to_string()).unwrap_or_else(|_| "0".into()))
            }
            Some(other) => {
                out.push('%');
                out.push(other)
            }
            None => out.push('%'),
        }
    }
    out
}

/// PHP 8 `is_numeric` for strings.
pub fn is_numeric_str(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']).trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let b = t.strip_prefix(['+', '-']).unwrap_or(t).as_bytes();
    let (mut i, mut digits) = (0, 0);
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == b.len()
}

/// `is_numeric` for any JSON value.
pub fn is_numeric(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Number(_) => true,
        serde_json::Value::String(s) => is_numeric_str(s),
        _ => false,
    }
}

/// `(string)$value` for scalars (null → "", bool → "1"/"").
pub fn to_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(true) => "1".into(),
        serde_json::Value::Bool(false) | serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `(int)$value`.
pub fn to_int(v: &serde_json::Value) -> i64 {
    match v {
        serde_json::Value::Number(n) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        serde_json::Value::String(s) => {
            let t = s.trim_start();
            let end = t.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))).map_or(t.len(), |(i, _)| i);
            t[..end].parse().unwrap_or(0)
        }
        serde_json::Value::Bool(b) => *b as i64,
        _ => 0,
    }
}

pub fn ucfirst(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

const EN_MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DE_MONTHS: [&str; 12] =
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const FR_MONTHS: [&str; 12] =
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const EN_DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DE_DAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const FR_DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

// ponytail: ICU 79 patterns for the app's three locales only; use icu4x if locales are added.
/// `IntlDateFormatter(locale, LONG, SHORT)`: "February 7, 2026 at 8:05 AM".
pub fn date_long_short(locale: &str, dt: NaiveDateTime) -> String {
    let (d, m, y, h, min) = (dt.day(), dt.month0() as usize, dt.year(), dt.hour(), dt.minute());
    match locale {
        "de_CH" => format!("{d}. {} {y} um {h:02}:{min:02}", DE_MONTHS[m]),
        "fr_CH" => format!("{d} {} {y} à {h:02}:{min:02}", FR_MONTHS[m]),
        _ => {
            let (h12, ampm) = (if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
            format!("{} {d}, {y} at {h12}:{min:02}\u{202f}{ampm}", EN_MONTHS[m])
        }
    }
}

/// `IntlDateFormatter(locale, FULL, NONE)`: "Saturday, February 7, 2026".
pub fn date_full(locale: &str, date: NaiveDate) -> String {
    let (d, m, y, wd) = (date.day(), date.month0() as usize, date.year(), date.weekday().num_days_from_monday() as usize);
    match locale {
        "de_CH" => format!("{}, {d}. {} {y}", DE_DAYS[wd], DE_MONTHS[m]),
        "fr_CH" => format!("{}, {d} {} {y}", FR_DAYS[wd], FR_MONTHS[m]),
        _ => format!("{}, {} {d}, {y}", EN_DAYS[wd], EN_MONTHS[m]),
    }
}

/// A DB datetime as PHP's `json_encode(DateTimeImmutable)`.
#[derive(Serialize)]
pub struct PhpDateTime {
    date: String,
    timezone_type: u8,
    timezone: &'static str,
}

impl PhpDateTime {
    pub fn new(dt: NaiveDateTime) -> Self {
        Self { date: dt.format("%Y-%m-%d %H:%M:%S%.6f").to_string(), timezone_type: 3, timezone: "Europe/Zurich" }
    }
}

pub fn now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("OS random source");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// `password_hash($p, PASSWORD_DEFAULT)` (bcrypt, cost 10, `$2y$`).
pub fn password_hash(p: &str) -> String {
    bcrypt::hash_with_result(p, 10).map(|h| h.format_for_version(bcrypt::Version::TwoY)).unwrap_or_default()
}

pub fn password_verify(p: &str, hash: &str) -> bool {
    bcrypt::verify(p, hash).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_compat() {
        assert_eq!(json(&serde_json::json!({"a": "é/\u{202f}"})), r#"{"a":"\u00e9/\u202f"}"#);
        assert_eq!(json_default(&serde_json::json!(["a/b"])), r#"["a\/b"]"#);
        assert_eq!(sprintf("Min %d, %s%%", &["3", "x"]), "Min 3, x%");
        assert!(is_numeric_str(" 12") && is_numeric_str("1e3") && is_numeric_str("-.5") && !is_numeric_str("1a") && !is_numeric_str("."));
        let dt = NaiveDate::from_ymd_opt(2026, 2, 7).unwrap().and_hms_opt(8, 5, 0).unwrap();
        assert_eq!(date_long_short("en_US", dt), "February 7, 2026 at 8:05\u{202f}AM");
        assert_eq!(date_long_short("de_CH", dt), "7. Februar 2026 um 08:05");
        assert_eq!(date_full("fr_CH", dt.date()), "samedi, 7 février 2026");
        assert!(password_verify("12345678", &password_hash("12345678")));
    }
}

/// PHP `empty()` for JSON values.
pub fn empty(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => true,
        serde_json::Value::Bool(b) => !b,
        serde_json::Value::Number(n) => n.as_f64() == Some(0.0),
        serde_json::Value::String(s) => s.is_empty() || s == "0",
        serde_json::Value::Array(a) => a.is_empty(),
        serde_json::Value::Object(o) => o.is_empty(),
    }
}

/// `strip_tags` (no allowed tags).
pub fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// `(new DateTime())->diff($birthdate)->y`.
pub fn age(birthdate: NaiveDate) -> i32 {
    let today = now().date();
    let (a, b) = if birthdate <= today { (birthdate, today) } else { (today, birthdate) };
    b.year() - a.year() - i32::from((b.month(), b.day()) < (a.month(), a.day()))
}

/// Cake's `date` rule with `['ymd', 'mdy', 'dmy']`, parsed like `new DateTime($value)` would.
// ponytail: numeric dates only (what the date inputs send); PHP also parses "next monday" etc.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = s.split(['-', '/', '.', ' ']).collect();
    let [a, b, c] = parts[..] else { return None };
    let n = |x: &str| x.parse::<u32>().ok().filter(|_| x.chars().all(|c| c.is_ascii_digit()));
    let year = |x: &str| n(x).map(|y| if x.len() == 2 { 2000 + y } else { y } as i32);
    if a.len() == 4 {
        return NaiveDate::from_ymd_opt(year(a)?, n(b)?, n(c)?);
    }
    // PHP reads "a/b/c" as m/d/Y and "a.b.c" / "a-b-c" as d.m.Y.
    if s.contains('/') { NaiveDate::from_ymd_opt(year(c)?, n(a)?, n(b)?) } else { NaiveDate::from_ymd_opt(year(c)?, n(b)?, n(a)?) }
}
