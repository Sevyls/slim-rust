use crate::settings::{self, string as setting_string};
use serde::Serialize;
use serde_json::Value;
use crate::db::Db;
use std::path::Path;

const ICONS: [(&str, &str); 8] = [
    ("icon-72x72.png", "72x72"),
    ("favicon-96x96.png", "96x96"),
    ("icon-128x128.png", "128x128"),
    ("icon-144x144.png", "144x144"),
    ("icon-152x152.png", "152x152"),
    ("android-chrome-192x192.png", "192x192"),
    ("icon-384x384.png", "384x384"),
    ("android-chrome-512x512.png", "512x512"),
];

#[derive(Serialize)]
struct Icon {
    src: String,
    sizes: &'static str,
    #[serde(rename = "type")]
    mime: &'static str,
    purpose: &'static str,
}

#[derive(Serialize)]
struct Manifest {
    name: String,
    short_name: String,
    description: String,
    icons: Vec<Icon>,
    start_url: String,
    scope: String,
    display: &'static str,
    theme_color: String,
    background_color: String,
}

pub struct ManifestResponse {
    pub body: String,
    pub cache_control: String,
    pub expires: Option<String>,
}

fn short_name(name: &str) -> String {
    if name.chars().count() <= 12 {
        return name.to_owned();
    }
    let prefix: String = name.chars().take(12).collect();
    match prefix.rfind(' ') {
        Some(position) if position > 0 => prefix[..position].to_owned(),
        _ => prefix,
    }
}

fn php_pretty_json(value: &impl Serialize) -> Result<String, serde_json::Error> {
    let mut buffer = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, formatter);
    value.serialize(&mut serializer)?;
    let json = String::from_utf8(buffer).expect("JSON is UTF-8");
    let mut escaped = String::new();
    for character in json.chars() {
        if character.is_ascii() {
            escaped.push(character);
        } else {
            for unit in character.encode_utf16(&mut [0; 2]) {
                use std::fmt::Write;
                write!(escaped, "\\u{unit:04x}").expect("writing to a string cannot fail");
            }
        }
    }
    Ok(escaped)
}

async fn exists(public_dir: &Path, file: &str) -> std::io::Result<bool> {
    tokio::fs::try_exists(public_dir.join(file.trim_start_matches('/'))).await
}

pub async fn render(
    db: &Db,
    public_dir: &Path,
    base_path: &str,
) -> slim::Result<ManifestResponse> {
    let settings = settings::load(db).await?;

    let cached = match settings.get("pwa.existing_icons") {
        Some(Value::Array(values)) => values.iter().collect::<Vec<_>>(),
        Some(Value::Object(values)) => values.values().collect(),
        _ => Vec::new(),
    };
    let mut rebuild = cached.is_empty();
    for item in &cached {
        match item.as_str() {
            Some(file) if exists(public_dir, file).await? => {}
            _ => {
                rebuild = true;
                break;
            }
        }
    }
    let files = if rebuild {
        let mut files = Vec::new();
        for (file, _) in ICONS {
            if exists(public_dir, file).await? {
                files.push(file.to_owned());
            }
        }
        settings::set(db, "pwa.existing_icons", &serde_json::json!(files)).await?;
        files
    } else {
        cached
            .iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    };

    let icons = files
        .iter()
        .filter_map(|file| {
            ICONS
                .iter()
                .find(|(name, _)| name == file)
                .map(|(_, size)| Icon {
                    src: format!("{base_path}/{file}"),
                    sizes: size,
                    mime: "image/png",
                    purpose: "any maskable",
                })
        })
        .collect();
    let name = setting_string(&settings, "seo.site_title", "Photography Portfolio");
    let url = format!("{base_path}/");
    let manifest = Manifest {
        short_name: short_name(&name),
        name,
        description: setting_string(&settings, "seo.site_description", ""),
        icons,
        start_url: url.clone(),
        scope: url,
        display: "standalone",
        theme_color: setting_string(&settings, "pwa.theme_color", "#ffffff"),
        background_color: setting_string(&settings, "pwa.background_color", "#ffffff"),
    };
    let headers = crate::cache::asset(
        &settings,
        "performance.dynamic_asset_max_age",
        "86400",
        "stale-while-revalidate=60",
        "public, max-age=86400",
    )?;
    Ok(ManifestResponse {
        body: php_pretty_json(&manifest)?,
        cache_control: headers.cache_control,
        expires: headers.expires,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;
    use sqlx::sqlite::SqlitePoolOptions;

    // SPEC: CIM-2
    #[tokio::test]
    async fn manifest_reads_settings_and_rebuilds_invalid_icon_cache() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE settings (`key` TEXT PRIMARY KEY, `value` TEXT, `type` TEXT, `updated_at` TEXT)")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO settings (`key`, `value`) VALUES ('seo.site_title', ?), ('pwa.existing_icons', ?)")
            .bind("\"Café Portraits\"").bind("[\"missing.png\"]").execute(&pool).await.unwrap();
        let public = tempfile::tempdir().unwrap();
        tokio::fs::write(public.path().join("icon-72x72.png"), b"icon")
            .await
            .unwrap();
        let rendered = render(&Db::Sqlite(pool.clone()), public.path(), "/photos").await.unwrap();
        assert!(rendered.body.contains("Caf\\u00e9 Portraits"));
        assert_eq!(
            rendered.cache_control,
            "public, max-age=86400, stale-while-revalidate=60"
        );
        assert!(rendered.expires.is_some());
        let manifest: Value = serde_json::from_str(&rendered.body).unwrap();
        assert_eq!(manifest["name"], "Café Portraits");
        assert_eq!(manifest["short_name"], "Café");
        assert_eq!(manifest["icons"][0]["src"], "/photos/icon-72x72.png");
        assert_eq!(manifest["scope"], "/photos/");
        let cache: String =
            sqlx::query_scalar("SELECT value FROM settings WHERE `key` = 'pwa.existing_icons'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cache, "[\"icon-72x72.png\"]");
        sqlx::query(
            "INSERT INTO settings (`key`, `value`) VALUES ('performance.cache_enabled', 'false')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let uncached = render(&Db::Sqlite(pool.clone()), public.path(), "/photos").await.unwrap();
        assert_eq!(uncached.cache_control, "public, max-age=86400");
        assert!(uncached.expires.is_none());
        sqlx::query("UPDATE settings SET value = 'true' WHERE `key` = 'performance.cache_enabled'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO settings (`key`, `value`) VALUES ('performance.dynamic_asset_max_age', '-9999999999')")
            .execute(&pool).await.unwrap();
        assert!(render(&Db::Sqlite(pool.clone()), public.path(), "").await.is_err());
    }

    // SPEC: CIM-2
    #[test]
    fn short_name_uses_character_boundaries_and_php_word_rule() {
        assert_eq!(short_name("1234567890123"), "123456789012");
        assert_eq!(short_name(" Cafééééééééé"), " Caféééééééé");
        assert_eq!(short_name("My Photography Site"), "My");
    }
}
