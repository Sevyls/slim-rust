//! gettext: the PHP app's `.mo` catalogs, one per locale, and `LocaleConfigurator`'s locale choice.

use std::collections::HashMap;
use std::path::Path;

pub const LOCALES: [&str; 3] = ["en_US", "de_CH", "fr_CH"];

pub struct Translations(HashMap<&'static str, HashMap<String, String>>);

impl Translations {
    /// Loads `<dir>/<locale>/LC_MESSAGES/messages_<locale>.mo` for every locale.
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        let mut all = HashMap::new();
        for locale in LOCALES {
            let bytes = std::fs::read(dir.join(locale).join("LC_MESSAGES").join(format!("messages_{locale}.mo")))?;
            all.insert(locale, parse_mo(&bytes));
        }
        Ok(Self(all))
    }

    /// `gettext($msg)` in `locale`.
    pub fn get<'a>(&'a self, locale: &str, msg: &'a str) -> &'a str {
        self.0.get(locale).and_then(|m| m.get(msg)).map_or(msg, String::as_str)
    }

    /// `__($msg, ...$args)`.
    pub fn tr(&self, locale: &str, msg: &str, args: &[&str]) -> String {
        let t = self.get(locale, msg);
        if args.is_empty() { t.to_string() } else { crate::php::sprintf(t, args) }
    }
}

fn parse_mo(b: &[u8]) -> HashMap<String, String> {
    let le = b.get(..4) == Some(&[0xde, 0x12, 0x04, 0x95]);
    let u32_at = |o: usize| -> usize {
        let w: [u8; 4] = b[o..o + 4].try_into().unwrap();
        (if le { u32::from_le_bytes(w) } else { u32::from_be_bytes(w) }) as usize
    };
    let (n, orig, trans) = (u32_at(8), u32_at(12), u32_at(16));
    let s = |table: usize, i: usize| {
        let (len, off) = (u32_at(table + i * 8), u32_at(table + i * 8 + 4));
        String::from_utf8_lossy(&b[off..off + len]).into_owned()
    };
    (0..n).map(|i| (s(orig, i), s(trans, i))).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect()
}

/// `LocaleConfigurator::getAvailableLocale` (after `-` → `_`).
pub fn available_locale(requested: Option<&str>) -> &'static str {
    let requested = requested.unwrap_or("").replace('-', "_");
    if let Some(l) = LOCALES.iter().find(|l| **l == requested) {
        return l;
    }
    let lang = requested.split('_').next().unwrap_or("");
    LOCALES.iter().find(|l| !lang.is_empty() && l.split('_').next() == Some(lang)).copied().unwrap_or("en_US")
}

/// `getLanguageCodeFromLocale`: "de_CH" → "de".
pub fn language_code(locale: &str) -> &str {
    locale.split('_').next().unwrap_or(locale)
}

/// `getLanguageCodeForPath`: "" for English, else "de/".
pub fn language_path(locale: &str) -> String {
    match language_code(locale) {
        "en" | "" => String::new(),
        code => format!("{code}/"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn locale_choice() {
        assert_eq!(super::available_locale(Some("de-CH")), "de_CH");
        assert_eq!(super::available_locale(Some("fr")), "fr_CH");
        assert_eq!(super::available_locale(Some("it-IT")), "en_US");
        assert_eq!(super::available_locale(None), "en_US");
    }
}
