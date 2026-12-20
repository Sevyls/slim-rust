use serde_json::{Value, json};
use crate::db::Db;
use std::collections::HashMap;
use std::sync::Arc;

pub type Settings = HashMap<String, Value>;

#[derive(Clone)]
pub struct RequestSettings(Arc<Settings>);

pub fn share(request: &mut slim::Request, settings: Arc<Settings>) {
    request.extensions_mut().insert(RequestSettings(settings));
}

pub async fn for_request(db: &Db, request: &slim::Request) -> slim::Result<Arc<Settings>> {
    if let Some(settings) = request.extensions().get::<RequestSettings>() {
        return Ok(settings.0.clone());
    }
    Ok(Arc::new(load(db).await?))
}

pub async fn load(db: &Db) -> slim::Result<Settings> {
    let rows = db.all("SELECT `key`, `value` FROM settings", &[]).await?;
    let mut settings = defaults();
    for mut row in rows {
        let key = crate::page::field(&row, "key");
        let value = match row.remove("value") {
            Some(Value::String(raw)) => serde_json::from_str(&raw).unwrap_or(Value::String(raw)),
            _ => Value::Null,
        };
        settings.insert(key, value);
    }
    Ok(settings)
}

fn encode(value: &Value) -> (String, &'static str) {
    use crate::twig::json_flags::{INVALID_UTF8_SUBSTITUTE, UNESCAPED_SLASHES};
    let json = crate::twig::json_encode(value, UNESCAPED_SLASHES | INVALID_UTF8_SUBSTITUTE);
    let kind = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(s) if is_numeric(s) => "number",
        _ => "string",
    };
    (json, kind)
}

/// PHP 8 `is_numeric()` on a string.
pub fn is_numeric(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let t = t.trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (mantissa, exponent) = match t.find(['e', 'E']) {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = digits(int) && digits(frac) && !(int.is_empty() && frac.is_empty());
    let exponent_ok = exponent.is_none_or(|e| {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        !e.is_empty() && digits(e)
    });
    mantissa_ok && exponent_ok
}

/// `SettingsService::set`.
pub async fn set(db: &Db, key: &str, value: &Value) -> slim::Result<()> {
    let (json, kind) = encode(value);
    let sql = format!(
        "{} INTO settings(`key`,`value`,`type`,`updated_at`) VALUES(?, ?, ?, {})",
        db.replace(),
        db.now()
    );
    db.exec(&sql, &crate::params![key, json, kind]).await?;
    Ok(())
}

/// `SettingsService::setMany`: one transaction; unchanged rows are not rewritten.
pub async fn set_many(db: &Db, values: &[(&str, Value)]) -> slim::Result<()> {
    if values.is_empty() {
        return Ok(());
    }
    let mut tx = db.begin().await?;
    let stored: HashMap<String, (Value, Value)> = tx
        .all("SELECT `key`, `value`, `type` FROM settings", &[])
        .await?
        .into_iter()
        .map(|mut r| {
            let key = crate::page::field(&r, "key");
            (key, (r.remove("value").unwrap_or_default(), r.remove("type").unwrap_or_default()))
        })
        .collect();
    let sql = format!(
        "{} INTO settings(`key`,`value`,`type`,`updated_at`) VALUES(?, ?, ?, {})",
        db.replace(),
        db.now()
    );
    for (key, value) in values {
        let (json, kind) = encode(value);
        if stored.get(*key) == Some(&(Value::String(json.clone()), Value::String(kind.into()))) {
            continue;
        }
        tx.exec(&sql, &crate::params![*key, json, kind]).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// `SettingsService::defaults()`, which `all()` merges under the stored values.
fn defaults() -> Settings {
    let pairs = json!({
        "image.formats": {"avif": true, "webp": true, "jpg": true, "jxl": false},
        "image.quality": {"avif": 50, "webp": 75, "jpg": 85, "jxl": 60},
        "image.breakpoints": {"sm": 768, "md": 1200, "lg": 1920, "xl": 2560, "xxl": 3840},
        "image.preview": {"width": 480, "height": null},
        "image.variants_async": true,
        "gallery.default_template_id": null,
        "site.title": "Cimaise",
        "site.logo": null,
        "site.description": "Professional Photography Portfolio",
        "site.copyright": "© {year} Photography Portfolio",
        "site.email": "",
        "site.language": "en",
        "admin.language": "en",
        "date.format": "Y-m-d",
        "pagination.limit": 12,
        "admin.debug_logs": false,
        "privacy.cookie_banner_enabled": true,
        "privacy.custom_js_essential": "",
        "privacy.custom_js_analytics": "",
        "privacy.custom_js_marketing": "",
        "cookie_banner.show_analytics": false,
        "cookie_banner.show_marketing": false,
        "privacy.nsfw_global_warning": false,
        "frontend.disable_right_click": true,
        "frontend.dark_mode": false,
        "frontend.custom_css": "",
        "navigation.show_tags_in_header": false,
        "performance.compression_enabled": true,
        "performance.compression_type": "auto",
        "performance.compression_level": 6,
        "performance.cache_enabled": true,
        "performance.static_cache_max_age": 31536000,
        "performance.media_cache_max_age": 86400,
        "performance.html_cache_max_age": 3600,
    });
    match pairs {
        Value::Object(map) => map.into_iter().collect(),
        _ => unreachable!(),
    }
}

/// `$settings->get($key, $default)`: the stored value unless it is null.
pub fn get<'a>(settings: &'a Settings, key: &str, default: &'a Value) -> &'a Value {
    match settings.get(key) {
        None | Some(Value::Null) => default,
        Some(value) => value,
    }
}

/// `(int) $value` for a decoded setting.
pub fn int(value: &Value) -> i64 {
    match value {
        Value::Bool(b) => i64::from(*b),
        Value::Number(n) => n
            .as_i64()
            .unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Value::String(s) => crate::gallery::integer(s),
        Value::Array(a) => i64::from(!a.is_empty()),
        Value::Object(o) => i64::from(!o.is_empty()),
        Value::Null => 0,
    }
}

/// `SettingsService::boolean($value, $default)`: FILTER_VALIDATE_BOOLEAN with
/// FILTER_NULL_ON_FAILURE, falling back to the default.
pub fn boolean(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => match n.as_f64() {
            Some(1.0) => true,
            Some(0.0) => false,
            _ => default,
        },
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => true,
            "0" | "false" | "off" | "no" | "" => false,
            _ => default,
        },
        Some(_) => default,
    }
}

/// `(string) ($settings->get($key, $default) ?? $default)`.
pub fn string(settings: &Settings, key: &str, default: &str) -> String {
    match settings.get(key) {
        None | Some(Value::Null) => default.to_owned(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Bool(value)) => if *value { "1" } else { "" }.to_owned(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Array(_) | Value::Object(_)) => "Array".to_owned(),
    }
}

pub fn truthy(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64() != Some(0.0),
        Some(Value::String(value)) => !value.is_empty() && value != "0",
        Some(Value::Array(value)) => !value.is_empty(),
        Some(Value::Object(value)) => !value.is_empty(),
    }
}

#[cfg(test)]
mod set_tests {
    use super::*;

    // SPEC: CIM-9
    #[tokio::test]
    async fn request_snapshot_is_shared_only_within_the_request() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE settings (`key` TEXT PRIMARY KEY, `value` TEXT, `type` TEXT, `updated_at` TEXT)")
            .execute(&pool).await.unwrap();
        let db = Db::Sqlite(pool);
        set(&db, "site.title", &json!("Before")).await.unwrap();
        let mut first = slim::Request::new("GET", "/");
        share(&mut first, Arc::new(load(&db).await.unwrap()));
        set(&db, "site.title", &json!("After")).await.unwrap();
        assert_eq!(string(&for_request(&db, &first).await.unwrap(), "site.title", ""), "Before");
        let second = slim::Request::new("GET", "/");
        assert_eq!(string(&for_request(&db, &second).await.unwrap(), "site.title", ""), "After");
        let empty = Db::Sqlite(sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap());
        assert!(for_request(&empty, &second).await.is_err());
    }

    // SPEC: CIM-8
    #[test]
    fn classifies_values_like_settings_service() {
        assert_eq!(encode(&json!("1.5e3")), ("\"1.5e3\"".to_owned(), "number"));
        assert_eq!(encode(&json!(" 12 ")).1, "number");
        assert_eq!(encode(&json!("12a")).1, "string");
        assert_eq!(encode(&json!(".5")).1, "number");
        assert_eq!(encode(&json!(".")).1, "string");
        assert_eq!(encode(&json!(true)), ("true".to_owned(), "boolean"));
        assert_eq!(encode(&json!(null)), ("null".to_owned(), "null"));
        assert_eq!(encode(&json!(["a/b", "é"])), ("[\"a/b\",\"\\u00e9\"]".to_owned(), "string"));
    }
}
