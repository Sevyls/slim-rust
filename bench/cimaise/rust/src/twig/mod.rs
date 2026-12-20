//! Renders the original Cimaise Twig templates with minijinja.

mod runtime;
pub mod translate;

pub use runtime::{environment, escape_html, php_json, php_str, strip_tags};

/// `json_encode($value, $flags)` for a decoded value.
pub fn json_encode(value: &serde_json::Value, flags: i64) -> String {
    let mut out = String::new();
    // Encoding a serde value cannot hit minijinja's undefined/invalid cases.
    let _ = php_json(&minijinja::Value::from(minijinja::value::Serde(value)), flags, &mut out, 0);
    out
}

/// PHP's JSON flag bits used by the port.
pub mod json_flags {
    pub const PRETTY_PRINT: i64 = 128;
    pub const UNESCAPED_SLASHES: i64 = 64;
    pub const UNESCAPED_UNICODE: i64 = 256;
    pub const INVALID_UTF8_SUBSTITUTE: i64 = 2_097_152;
}

/// PHP `rawurldecode`: `%XX` sequences decoded, `+` kept.
pub fn rawurldecode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
