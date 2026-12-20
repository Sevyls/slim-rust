//! PHP/Twig semantics for minijinja: output conversion, escapers, the Twig
//! core filters and tests the Cimaise templates use, and the helpers the
//! translator emits. Behavior follows Twig 3.27 on PHP 8.

use minijinja::value::{Rest, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, State, UndefinedBehavior};
use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;

fn err(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, msg.into())
}

/// PHP `(string)` of a float (`precision=14`, `%.14G`).
pub fn php_float(f: f64) -> String {
    if f.is_nan() {
        return "NAN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "INF".into() } else { "-INF".into() };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let sci = format!("{:.13e}", f);
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if !(-5..15).contains(&exp) {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        let m = if m.contains('.') {
            m.to_owned()
        } else {
            format!("{m}.0")
        };
        return format!("{m}E{}{}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let decimals = (13 - exp).max(0) as usize;
    let s = format!("{:.*}", decimals, f);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// PHP string conversion of a template value.
pub fn php_str(v: &Value) -> Cow<'_, str> {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => Cow::Borrowed(""),
        ValueKind::Bool => Cow::Borrowed(if v.is_true() { "1" } else { "" }),
        ValueKind::Number if !v.is_integer() => {
            Cow::Owned(php_float(f64::try_from(v.clone()).unwrap_or(0.0)))
        }
        ValueKind::String => Cow::Borrowed(v.as_str().unwrap_or("")),
        ValueKind::Seq | ValueKind::Map => Cow::Borrowed("Array"),
        _ => Cow::Owned(v.to_string()),
    }
}

/// `htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8')`.
pub fn escape_html(s: &str) -> Cow<'_, str> {
    if !s.contains(['&', '<', '>', '"', '\'']) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

fn escape_html_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || ",.-_".contains(c) {
            out.push(c);
            continue;
        }
        let ord = c as u32;
        if (ord <= 0x1f && !"\t\n\r".contains(c)) || (0x7f..=0x9f).contains(&ord) {
            out.push_str("&#xFFFD;");
        } else if c.len_utf8() == 1 {
            match ord {
                34 => out.push_str("&quot;"),
                38 => out.push_str("&amp;"),
                60 => out.push_str("&lt;"),
                62 => out.push_str("&gt;"),
                _ => write!(out, "&#x{ord:02X};").unwrap(),
            }
        } else {
            write!(out, "&#x{ord:04X};").unwrap();
        }
    }
    out
}

fn escape_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            c if c.is_ascii_alphanumeric() || ",._".contains(c) => out.push(c),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    write!(out, "\\u{:04X}", unit).unwrap();
                }
            }
        }
    }
    out
}

/// `rawurlencode`.
pub fn escape_url(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}

fn escape_css(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            write!(out, "\\{:X} ", c as u32).unwrap();
        }
    }
    out
}

fn escape(
    v: Value,
    strategy: Option<String>,
    _charset: Option<Value>,
    _auto: Option<Value>,
) -> Result<Value, Error> {
    let strategy = strategy.as_deref().unwrap_or("html");
    if v.is_safe() && strategy == "html" {
        return Ok(v);
    }
    let s = php_str(&v);
    Ok(Value::from_safe_string(match strategy {
        "html" => escape_html(&s).into_owned(),
        "html_attr" => escape_html_attr(&s),
        "js" => escape_js(&s),
        "url" => escape_url(&s),
        "css" => escape_css(&s),
        other => return Err(err(format!("unknown escaping strategy {other}"))),
    }))
}

/// Twig's `empty` test.
fn is_empty(v: &Value) -> bool {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => true,
        ValueKind::Bool => !v.is_true(),
        ValueKind::String => v.as_str() == Some(""),
        ValueKind::Seq | ValueKind::Map => v.len() == Some(0),
        _ => false,
    }
}

/// Map values (PHP arrays iterate values, not keys).
fn values(v: &Value) -> Result<Vec<Value>, Error> {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => Ok(Vec::new()),
        ValueKind::Map => Ok(v
            .try_iter()?
            .map(|k| v.get_item(&k).unwrap_or_default())
            .collect()),
        _ => Ok(v.try_iter()?.collect()),
    }
}

/// `(key, value)` pairs; lists are keyed by index.
fn pairs(v: &Value) -> Result<Vec<(Value, Value)>, Error> {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => Ok(Vec::new()),
        ValueKind::Map => Ok(v
            .try_iter()?
            .map(|k| (k.clone(), v.get_item(&k).unwrap_or_default()))
            .collect()),
        _ => Ok(v
            .try_iter()?
            .enumerate()
            .map(|(i, x)| (Value::from(i), x))
            .collect()),
    }
}

/// A map whose keys are 0..n in order is a PHP list.
fn is_list_like(v: &Value) -> bool {
    match v.kind() {
        ValueKind::Seq => true,
        ValueKind::Map => v
            .try_iter()
            .map(|it| {
                it.enumerate().all(|(i, k)| {
                    k.as_i64() == Some(i as i64) || k.as_str() == Some(&i.to_string())
                })
            })
            .unwrap_or(false),
        _ => false,
    }
}

fn json_string(s: &str, flags: i64, out: &mut String) {
    let slashes = flags & 64 == 0;
    let unicode = flags & 256 == 0;
    out.push('"');
    for c in s.chars() {
        match c {
            '"' if flags & 8 != 0 => out.push_str("\\u0022"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' if slashes => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '<' if flags & 1 != 0 => out.push_str("\\u003C"),
            '>' if flags & 1 != 0 => out.push_str("\\u003E"),
            '&' if flags & 2 != 0 => out.push_str("\\u0026"),
            '\'' if flags & 4 != 0 => out.push_str("\\u0027"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c if unicode && !c.is_ascii() => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    write!(out, "\\u{unit:04x}").unwrap();
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// PHP `json_encode` with the flag bits PHP defines.
pub fn php_json(v: &Value, flags: i64, out: &mut String, indent: usize) -> Result<(), Error> {
    let pretty = flags & 128 != 0;
    let nl = |out: &mut String, level: usize| {
        if pretty {
            out.push('\n');
            out.extend(std::iter::repeat_n("    ", level));
        }
    };
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => out.push_str("null"),
        ValueKind::Bool => out.push_str(if v.is_true() { "true" } else { "false" }),
        ValueKind::Number if v.is_integer() => write!(out, "{v}").unwrap(),
        ValueKind::Number => {
            // serialize_precision=-1: shortest round-trip; whole floats lose
            // their ".0" unless JSON_PRESERVE_ZERO_FRACTION (1024) is set.
            let f = f64::try_from(v.clone()).unwrap_or(0.0);
            let s = format!("{f:?}");
            match s.strip_suffix(".0") {
                Some(whole) if flags & 1024 == 0 => out.push_str(whole),
                _ => out.push_str(&s),
            }
        }
        ValueKind::String => json_string(v.as_str().unwrap_or(""), flags, out),
        ValueKind::Seq | ValueKind::Map => {
            let force_object = flags & 16 != 0;
            let list = !force_object && is_list_like(v);
            let entries = pairs(v)?;
            if entries.is_empty() {
                out.push_str(if list || v.kind() == ValueKind::Seq || !force_object {
                    "[]"
                } else {
                    "{}"
                });
                return Ok(());
            }
            out.push(if list { '[' } else { '{' });
            for (i, (k, x)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                nl(out, indent + 1);
                if !list {
                    json_string(&php_str(k), flags, out);
                    out.push_str(if pretty { ": " } else { ":" });
                }
                php_json(x, flags, out, indent + 1)?;
            }
            nl(out, indent);
            out.push(if list { ']' } else { '}' });
        }
        _ => out.push_str("{}"),
    }
    Ok(())
}

fn json_encode(v: Value, flags: Option<i64>) -> Result<Value, Error> {
    let mut out = String::new();
    php_json(&v, flags.unwrap_or(0), &mut out, 0)?;
    Ok(Value::from(out))
}

/// Twig `merge` (PHP `array_merge` for lists, key override for hashes).
fn merge(a: Value, b: Value) -> Result<Value, Error> {
    let a_list = a.kind() == ValueKind::Seq || (a.kind() != ValueKind::Map && is_empty(&a));
    if a_list && is_list_like(&b) {
        let mut out = values(&a)?;
        out.extend(values(&b)?);
        return Ok(Value::from(out));
    }
    let mut out: Vec<(Value, Value)> = Vec::new();
    for (k, v) in pairs(&a)?.into_iter().chain(pairs(&b)?) {
        let key = Value::from(php_str(&k).into_owned());
        if let Some(slot) = out.iter_mut().find(|(x, _)| *x == key) {
            slot.1 = v;
        } else {
            out.push((key, v));
        }
    }
    Ok(Value::from_pairs(out))
}

fn length(v: Value) -> usize {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => 0,
        ValueKind::String => v.as_str().unwrap_or("").chars().count(),
        ValueKind::Seq | ValueKind::Map => v.len().unwrap_or(0),
        _ => php_str(&v).len(),
    }
}

fn join(v: Value, glue: Option<String>, and: Option<String>) -> Result<String, Error> {
    let items: Vec<String> = values(&v)?
        .iter()
        .map(|x| php_str(x).into_owned())
        .collect();
    let glue = glue.unwrap_or_default();
    match (and, items.len()) {
        (Some(and), n) if n > 1 => Ok(format!(
            "{}{and}{}",
            items[..n - 1].join(&glue),
            items[n - 1]
        )),
        _ => Ok(items.join(&glue)),
    }
}

fn split(v: Value, delim: String, limit: Option<i64>) -> Result<Value, Error> {
    let s = php_str(&v);
    if delim.is_empty() {
        let size = limit.unwrap_or(1).max(1) as usize;
        let chars: Vec<char> = s.chars().collect();
        return Ok(Value::from(
            chars
                .chunks(size)
                .map(|c| c.iter().collect::<String>())
                .collect::<Vec<_>>(),
        ));
    }
    let parts: Vec<String> = match limit {
        Some(l) if l > 0 => s
            .splitn(l as usize, delim.as_str())
            .map(str::to_owned)
            .collect(),
        Some(l) if l < 0 => {
            let all: Vec<&str> = s.split(delim.as_str()).collect();
            let keep = all.len().saturating_sub((-l) as usize);
            all[..keep].iter().map(|x| (*x).to_owned()).collect()
        }
        _ => s.split(delim.as_str()).map(str::to_owned).collect(),
    };
    Ok(Value::from(parts))
}

const PHP_TRIM: &[char] = &[' ', '\t', '\n', '\r', '\0', '\x0b'];

fn trim(v: Value, chars: Option<String>, side: Option<String>) -> String {
    let s = php_str(&v);
    let set: Vec<char> = chars
        .map(|c| c.chars().collect())
        .unwrap_or_else(|| PHP_TRIM.to_vec());
    let set = set.as_slice();
    match side.as_deref() {
        Some("left") => s.trim_start_matches(set).to_owned(),
        Some("right") => s.trim_end_matches(set).to_owned(),
        _ => s.trim_matches(set).to_owned(),
    }
}

fn round(v: Value, precision: Option<i32>, method: Option<String>) -> Result<Value, Error> {
    let f = f64::try_from(v.clone())
        .or_else(|_| php_str(&v).trim().parse::<f64>())
        .unwrap_or(0.0);
    let p = 10f64.powi(precision.unwrap_or(0));
    let r = match method.as_deref().unwrap_or("common") {
        "common" => (f * p).round() / p,
        "ceil" => (f * p).ceil() / p,
        "floor" => (f * p).floor() / p,
        m => return Err(err(format!("unknown round method {m}"))),
    };
    Ok(Value::from(r))
}

fn slice(
    v: Value,
    start: i64,
    length: Option<Value>,
    _preserve: Option<bool>,
) -> Result<Value, Error> {
    let length = length
        .filter(|l| !l.is_none() && !l.is_undefined())
        .and_then(|l| l.as_i64());
    let range = |n: usize| {
        let n = n as i64;
        let s = if start < 0 {
            (n + start).max(0)
        } else {
            start.min(n)
        };
        let e = match length {
            Some(l) if l < 0 => (n + l).max(s),
            Some(l) => (s + l).min(n),
            None => n,
        };
        (s as usize, e as usize)
    };
    match v.kind() {
        ValueKind::Seq | ValueKind::Map => {
            let items = pairs(&v)?;
            let (s, e) = range(items.len());
            if v.kind() == ValueKind::Seq {
                Ok(Value::from(
                    items[s..e]
                        .iter()
                        .map(|(_, x)| x.clone())
                        .collect::<Vec<_>>(),
                ))
            } else {
                Ok(Value::from_pairs(items[s..e].iter().cloned()))
            }
        }
        _ => {
            let chars: Vec<char> = php_str(&v).chars().collect();
            let (s, e) = range(chars.len());
            Ok(Value::from(chars[s..e].iter().collect::<String>()))
        }
    }
}

fn first(v: Value) -> Result<Value, Error> {
    Ok(match v.kind() {
        ValueKind::String => v
            .as_str()
            .unwrap_or("")
            .chars()
            .next()
            .map(|c| c.to_string())
            .map(Value::from)
            .unwrap_or_default(),
        _ => values(&v)?.into_iter().next().unwrap_or(Value::from(())),
    })
}

fn last(v: Value) -> Result<Value, Error> {
    Ok(match v.kind() {
        ValueKind::String => v
            .as_str()
            .unwrap_or("")
            .chars()
            .last()
            .map(|c| c.to_string())
            .map(Value::from)
            .unwrap_or_default(),
        _ => values(&v)?.into_iter().last().unwrap_or(Value::from(())),
    })
}

/// PHP `date()` formatting for the format characters the templates use.
pub fn php_date(dt: &chrono::NaiveDateTime, format: &str) -> Result<String, Error> {
    use chrono::{Datelike, Timelike};
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        match c {
            'd' => write!(out, "{:02}", dt.day()).unwrap(),
            'j' => write!(out, "{}", dt.day()).unwrap(),
            'D' => out.push_str(&dt.format("%a").to_string()),
            'l' => out.push_str(&dt.format("%A").to_string()),
            'N' => write!(out, "{}", dt.weekday().number_from_monday()).unwrap(),
            'w' => write!(out, "{}", dt.weekday().num_days_from_sunday()).unwrap(),
            'z' => write!(out, "{}", dt.ordinal0()).unwrap(),
            'S' => out.push_str(match dt.day() {
                1 | 21 | 31 => "st",
                2 | 22 => "nd",
                3 | 23 => "rd",
                _ => "th",
            }),
            'F' => out.push_str(&dt.format("%B").to_string()),
            'M' => out.push_str(&dt.format("%b").to_string()),
            'm' => write!(out, "{:02}", dt.month()).unwrap(),
            'n' => write!(out, "{}", dt.month()).unwrap(),
            'Y' => write!(out, "{}", dt.year()).unwrap(),
            'y' => write!(out, "{:02}", dt.year() % 100).unwrap(),
            'a' => out.push_str(if dt.hour() < 12 { "am" } else { "pm" }),
            'A' => out.push_str(if dt.hour() < 12 { "AM" } else { "PM" }),
            'g' => write!(out, "{}", (dt.hour() + 11) % 12 + 1).unwrap(),
            'h' => write!(out, "{:02}", (dt.hour() + 11) % 12 + 1).unwrap(),
            'G' => write!(out, "{}", dt.hour()).unwrap(),
            'H' => write!(out, "{:02}", dt.hour()).unwrap(),
            'i' => write!(out, "{:02}", dt.minute()).unwrap(),
            's' => write!(out, "{:02}", dt.second()).unwrap(),
            '\\' => out.extend(chars.next()),
            c if c.is_ascii_alphabetic() => {
                return Err(err(format!("date format character {c:?} is not ported")));
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// A date-time as PHP's `new DateTime($s)` reads the literal forms stored by Cimaise.
// ponytail: literal dates only; PHP also parses relative formats ("next monday").
pub fn parse_php_datetime(s: &str) -> Option<chrono::NaiveDateTime> {
    let s = s.trim();
    let date = chrono::NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()?;
    let rest = s[10..].trim_start_matches([' ', 'T']);
    if rest.is_empty() {
        return date.and_hms_opt(0, 0, 0);
    }
    let time = chrono::NaiveTime::parse_from_str(rest, "%H:%M:%S")
        .or_else(|_| chrono::NaiveTime::parse_from_str(rest, "%H:%M"))
        .ok()?;
    Some(date.and_time(time))
}

/// Twig `date`: strings and timestamps in the default timezone (the app's
/// `APP_TIMEZONE`, UTC in the benchmark), `null` meaning now.
fn date(v: Value, format: Option<String>, _tz: Option<Value>) -> Result<String, Error> {
    let format = format.unwrap_or_else(|| "F j, Y H:i".to_owned());
    let dt = match v.kind() {
        ValueKind::Undefined | ValueKind::None => chrono::Utc::now().naive_utc(),
        ValueKind::Number => chrono::DateTime::from_timestamp(v.as_i64().unwrap_or(0), 0)
            .ok_or_else(|| err("bad timestamp"))?
            .naive_utc(),
        _ => parse_php_datetime(&php_str(&v))
            .ok_or_else(|| err(format!("cannot parse date {:?}", php_str(&v))))?,
    };
    php_date(&dt, &format)
}

thread_local! {
    /// Values handed back by arrow-function macros (`__ret`).
    static RETURNS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

fn call_arrow(state: &mut State, f: &Value, arg: Value) -> Result<Value, Error> {
    f.call(state, &[arg])?;
    RETURNS
        .with(|r| r.borrow_mut().pop())
        .ok_or_else(|| err("arrow function returned nothing"))
}

fn filter(state: &mut State, v: Value, f: Value) -> Result<Value, Error> {
    let mut out = Vec::new();
    for x in values(&v)? {
        if call_arrow(state, &f, x.clone())?.is_true() {
            out.push(x);
        }
    }
    Ok(Value::from(out))
}

fn map(state: &mut State, v: Value, f: Value) -> Result<Value, Error> {
    let mut out = Vec::new();
    for x in values(&v)? {
        out.push(call_arrow(state, &f, x)?);
    }
    Ok(Value::from(out))
}

/// PHP `strip_tags` without allowed tags.
fn striptags(v: Value) -> String {
    strip_tags(&php_str(&v))
}

/// PHP `strip_tags` for well-formed markup.
pub fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        match (depth, quote, c) {
            (0, _, '<') => depth = 1,
            (0, _, c) => out.push(c),
            (_, Some(q), c) if c == q => quote = None,
            (_, Some(_), _) => {}
            (_, None, '"' | '\'') => quote = Some(c),
            (_, None, '<') => depth += 1,
            (_, None, '>') => depth -= 1,
            _ => {}
        }
    }
    out
}

fn title(v: Value) -> String {
    let s = php_str(&v).to_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = !c.is_alphanumeric() && c != '\'';
    }
    out
}

/// Twig `replace` (PHP `strtr` with a pairs array: longest match first).
fn replace(v: Value, map: Value) -> Result<String, Error> {
    let s = php_str(&v).into_owned();
    let mut pairs: Vec<(String, String)> = pairs(&map)?
        .iter()
        .map(|(k, x)| (php_str(k).into_owned(), php_str(x).into_owned()))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    pairs.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    'outer: while i < s.len() {
        for (from, to) in &pairs {
            if s[i..].starts_with(from.as_str()) {
                out.push_str(to);
                i += from.len();
                continue 'outer;
            }
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    Ok(out)
}

fn spaceless(v: Value) -> Value {
    let s = php_str(&v);
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_ref();
    // preg_replace('/>\s+</', '><', ...)
    while let Some(i) = rest.find('>') {
        out.push_str(&rest[..=i]);
        let after = &rest[i + 1..];
        let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
        if trimmed.len() != after.len() && trimmed.starts_with('<') {
            rest = trimmed;
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    Value::from_safe_string(out.trim_matches(PHP_TRIM).to_owned())
}

fn raw(v: Value) -> Value {
    match v.kind() {
        ValueKind::String if !v.is_safe() => {
            Value::from_safe_string(v.as_str().unwrap_or("").to_owned())
        }
        _ => v,
    }
}

/// Extra arguments are ignored, as PHP ignores surplus arguments.
fn default(v: Value, d: Option<Value>, _extra: Rest<Value>) -> Value {
    if is_empty(&v) {
        d.unwrap_or_else(|| Value::from(""))
    } else {
        v
    }
}

fn php_cmp_num(v: &Value) -> Option<f64> {
    match v.kind() {
        ValueKind::Number => f64::try_from(v.clone()).ok(),
        ValueKind::Bool => Some(if v.is_true() { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn min_max(args: Rest<Value>, want_max: bool) -> Result<Value, Error> {
    let items = if args.len() == 1 {
        values(&args[0])?
    } else {
        args.0
    };
    let mut best: Option<Value> = None;
    for x in items {
        best = Some(match best {
            None => x,
            Some(b) => {
                let (bx, xx) = (php_cmp_num(&b), php_cmp_num(&x));
                let x_wins = match (bx, xx) {
                    (Some(bn), Some(xn)) => {
                        if want_max {
                            xn > bn
                        } else {
                            xn < bn
                        }
                    }
                    _ => {
                        if want_max {
                            php_str(&x) > php_str(&b)
                        } else {
                            php_str(&x) < php_str(&b)
                        }
                    }
                };
                if x_wins { x } else { b }
            }
        });
    }
    best.ok_or_else(|| err("min/max of nothing"))
}

/// Template-level helpers emitted by the translator, plus Twig core
/// filters and tests. App-specific functions are added by the caller.
pub fn environment(views: PathBuf) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_loader(move |name| {
        let path = views.join(name);
        if name.contains("..") {
            return Ok(None);
        }
        match std::fs::read_to_string(&path) {
            Ok(src) => super::translate::translate(name, &src)
                .map(Some)
                .map_err(|e| Error::new(ErrorKind::SyntaxError, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                Err(Error::new(ErrorKind::InvalidOperation, "cannot read template").with_source(e))
            }
        }
    });
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .expect("valid syntax config"),
    );
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_formatter(|out, state, v| {
        if v.is_safe() || *state.auto_escape() == AutoEscape::None {
            out.write_str(&php_str(v))?;
        } else {
            out.write_str(&escape_html(&php_str(v)))?;
        }
        Ok(())
    });

    // Translator helpers.
    env.add_function("__cat", |parts: Rest<Value>| {
        let mut s = String::new();
        for p in parts.iter() {
            s.push_str(&php_str(p));
        }
        s
    });
    env.add_function("__coalesce", |a: Value, b: Value| {
        if a.is_none() || a.is_undefined() {
            b
        } else {
            a
        }
    });
    env.add_function("__bool", |v: Value| v.is_true());
    env.add_function("__starts_with", |a: Value, b: Value| {
        php_str(&a).starts_with(php_str(&b).as_ref())
    });
    env.add_function("__ends_with", |a: Value, b: Value| {
        php_str(&a).ends_with(php_str(&b).as_ref())
    });
    env.add_function("__same", |a: Value, b: Value| {
        a.kind() == b.kind() && a == b
    });
    env.add_function("__in", |a: Value, b: Value| -> Result<bool, Error> {
        Ok(match b.kind() {
            ValueKind::String => php_str(&b).contains(php_str(&a).as_ref()),
            ValueKind::Seq | ValueKind::Map => values(&b)?.iter().any(|x| {
                *x == a || (x.kind() != a.kind() && php_str(x) == php_str(&a) && !is_empty(x))
            }),
            _ => false,
        })
    });
    env.add_function("__range", |a: i64, b: i64| -> Value {
        if a <= b {
            Value::from((a..=b).collect::<Vec<_>>())
        } else {
            Value::from((b..=a).rev().collect::<Vec<_>>())
        }
    });
    env.add_function("__ret", |v: Value| {
        RETURNS.with(|r| r.borrow_mut().push(v));
        Value::from_safe_string(String::new())
    });
    env.add_filter("__iter", |v: Value| values(&v).map(Value::from));
    env.add_filter("__pairs", |v: Value| -> Result<Value, Error> {
        Ok(Value::from(
            pairs(&v)?
                .into_iter()
                .map(|(k, x)| Value::from(vec![k, x]))
                .collect::<Vec<_>>(),
        ))
    });
    env.add_test("__null", |v: Value| v.is_none() || v.is_undefined());
    env.add_test("__empty", |v: Value| is_empty(&v));
    env.add_test("__iterable", |v: Value| {
        matches!(
            v.kind(),
            ValueKind::Seq | ValueKind::Map | ValueKind::Iterable
        )
    });
    env.add_test("__same_as", |a: Value, b: Value| {
        a.kind() == b.kind() && a == b
    });

    // Twig core filters and functions.
    env.add_filter("escape", escape);
    env.add_filter("date", date);
    env.add_filter("raw", raw);
    env.add_filter("default", default);
    env.add_filter("length", length);
    env.add_filter("merge", merge);
    env.add_filter("json_encode", json_encode);
    env.add_filter("join", join);
    env.add_filter("split", split);
    env.add_filter("trim", trim);
    env.add_filter("round", round);
    env.add_filter("slice", slice);
    env.add_filter("first", first);
    env.add_filter("last", last);
    env.add_filter("filter", filter);
    env.add_filter("map", map);
    env.add_filter("striptags", striptags);
    env.add_filter("title", title);
    env.add_filter("replace", replace);
    env.add_filter("spaceless", spaceless);
    env.add_filter("upper", |v: Value| php_str(&v).to_uppercase());
    env.add_filter("lower", |v: Value| php_str(&v).to_lowercase());
    env.add_filter("capitalize", |v: Value| {
        let s = php_str(&v).to_lowercase();
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect::<String>())
            .unwrap_or_default()
    });
    env.add_filter("keys", |v: Value| -> Result<Value, Error> {
        Ok(Value::from(
            pairs(&v)?.into_iter().map(|(k, _)| k).collect::<Vec<_>>(),
        ))
    });
    env.add_filter("url_encode", |v: Value| escape_url(&php_str(&v)));
    env.add_filter("abs", |v: Value| -> Result<Value, Error> {
        Ok(if v.is_integer() {
            Value::from(v.as_i64().unwrap_or(0).abs())
        } else {
            Value::from(f64::try_from(v).unwrap_or(0.0).abs())
        })
    });
    env.add_filter("nl2br", |v: Value| {
        let s = escape_html(&php_str(&v)).into_owned();
        Value::from_safe_string(s.replace("\r\n", "<br />\r\n").replace('\n', "<br />\n"))
    });
    env.add_function("min", |args: Rest<Value>| min_max(args, false));
    env.add_function("max", |args: Rest<Value>| min_max(args, true));
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-5
    #[test]
    fn php_output_semantics() {
        assert_eq!(php_float(1.0), "1");
        assert_eq!(php_float(0.1 + 0.2), "0.3");
        assert_eq!(php_float(2.0 / 3.0), "0.66666666666667");
        assert_eq!(php_float(1e20), "1.0E+20");
        assert_eq!(php_float(1.5e-7), "1.5E-7");
        assert_eq!(escape_html("a&'\"<>/"), "a&amp;&#039;&quot;&lt;&gt;/");
        assert_eq!(escape_html_attr("a b/é"), "a&#x20;b&#x2F;&#x00E9;");
        assert_eq!(escape_js("a'/é😀"), "a\\u0027\\/\\u00E9\\uD83D\\uDE00");
        let mut s = String::new();
        php_json(
            &Value::from(minijinja::value::Serde(
                serde_json::json!({"a": "x/é", "b": [1.0, 2], "c": {}}),
            )),
            0,
            &mut s,
            0,
        )
        .unwrap();
        assert_eq!(s, r#"{"a":"x\/\u00e9","b":[1,2],"c":[]}"#);
    }

    // SPEC: CIM-5
    #[test]
    fn renders_twig_semantics() {
        let mut env = environment(PathBuf::from("/nonexistent"));
        let src = super::super::translate::translate(
            "t",
            "{{ none ~ 'a' ~ true ~ 1.0 }}|{{ x ?? 'd' }}|{{ '' ?: 'e' }}|{% set f = 0 %}{% for i in [1, 2] %}{% set f = f + i %}{% endfor %}{{ f }}|{% for v in {a: 'A'} %}{{ v }}{% endfor %}|{{ [1, 2]|merge([3])|join(',') }}|{{ {a: 1}|merge({b: 2})|json_encode|raw }}|{{ \"<b>\" }}|{{ \"<b>\"|raw }}|{{ [1, 2, 3]|filter(n => n > 1)|join }}|{{ x is null ? 'n' }}|{{ '' is empty }}",
        )
        .unwrap();
        env.add_template_owned("t", src).unwrap();
        assert_eq!(
            env.get_template("t").unwrap().render(()).unwrap(),
            "a11|d|e|3|A|1,2,3|{\"a\":1,\"b\":2}|&lt;b&gt;|<b>|23|n|1"
        );
    }
}
