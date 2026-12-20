use crate::settings::{self, Settings};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Headers {
    pub cache_control: String,
    pub expires: Option<String>,
}

pub fn asset(
    settings: &Settings,
    key: &str,
    default: &str,
    suffix: &str,
    disabled: &str,
) -> slim::Result<Headers> {
    if !settings::truthy(settings.get("performance.cache_enabled"), true) {
        return Ok(Headers {
            cache_control: disabled.to_owned(),
            expires: None,
        });
    }
    let age = settings::string(settings, key, default);
    let seconds = match settings.get(key) {
        Some(Value::Bool(value)) => f64::from(u8::from(*value)),
        _ => age.trim().parse::<f64>()?,
    };
    if !seconds.is_finite() {
        return Err(slim::Error::msg("Invalid asset cache max age"));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let expiry_seconds = (now as f64 + seconds).trunc();
    if !(0.0..253_402_300_800.0).contains(&expiry_seconds) {
        return Err(slim::Error::msg("Asset cache expiry is out of range"));
    }
    let expiry = UNIX_EPOCH + Duration::from_secs(expiry_seconds as u64);
    Ok(Headers {
        cache_control: format!("public, max-age={age}, {suffix}"),
        expires: Some(httpdate::fmt_http_date(expiry)),
    })
}
