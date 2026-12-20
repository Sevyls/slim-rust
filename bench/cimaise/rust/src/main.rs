mod album;
mod auth;
mod cache;
mod db;
mod env;
mod feed;
mod fonts;
mod gallery;
mod home;
mod html_cache;
mod i18n;
mod manifest;
mod page;
mod password;
mod ratelimit;
mod routes;
mod session;
mod settings;
mod stack;
mod twig;
mod views;
mod web;

use slim::prelude::*;
use db::Db;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
struct ManifestConfig {
    db: Db,
    public_dir: PathBuf,
    base_path: String,
    timezone: chrono_tz::Tz,
}

fn parse_revision(bytes: &[u8]) -> &str {
    if let Ok(value) = std::str::from_utf8(bytes) {
        let value = value.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\0']);
        if value.len() == 32
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return value;
        }
    }
    "0"
}

pub async fn revision(path: &Path) -> std::io::Result<String> {
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(parse_revision(&bytes).to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok("0".to_owned()),
        Err(error) => Err(error),
    }
}

fn app(
    revision_file: PathBuf,
    manifest: Option<ManifestConfig>,
    site: Option<Arc<page::Site>>,
    base_path: &str,
) -> App {
    let revision_file = Arc::new(revision_file);
    let mut app = App::new();
    app.set_base_path(base_path);
    let has_site = site.is_some();
    if let Some(site) = &site {
        routes::register(&mut app, site);
    }
    app.get("/api/image-generation-revision", move |res: Response| {
        let revision_file = revision_file.clone();
        async move {
            let revision = revision(&revision_file).await?;
            Ok::<_, slim::Error>(
                res.with_json(&json!({ "revision": revision }))
                    .with_header("Cache-Control", "no-store"),
            )
        }
    });
    let feed_config = manifest.clone();
    let gallery_config = manifest.clone();
    app.get(
        "/api/home/gallery",
        move |request: Request, response: Response| {
            let config = gallery_config.clone();
            async move {
                let config = config
                    .ok_or_else(|| slim::Error::msg("Cimaise SQLite database is not configured"))?;
                let body = gallery::render(&config.db, &request, &config.base_path).await?;
                let settings = settings::load(&config.db).await?;
                let mut response = response
                    .with_header("Content-Type", "application/json")
                    .with_body(body);
                if settings::truthy(settings.get("performance.cache_enabled"), true) {
                    let age = settings::string(&settings, "performance.api_cache_max_age", "60");
                    response = response
                        .with_header(
                            "Cache-Control",
                            &format!("private, max-age={age}, stale-while-revalidate=30"),
                        )
                        .with_header("Vary", "Accept-Encoding");
                }
                Ok::<_, slim::Error>(response)
            }
        },
    );
    app.get("/site.webmanifest", move |res: Response| {
        let manifest = manifest.clone();
        async move {
            let config = manifest.ok_or_else(|| {
                slim::Error::msg("Cimaise SQLite database and public directory are not configured")
            })?;
            let result =
                manifest::render(&config.db, &config.public_dir, &config.base_path).await?;
            let mut response = res
                .with_header("Content-Type", "application/manifest+json")
                .with_header("Cache-Control", &result.cache_control)
                .with_body(result.body);
            if let Some(expires) = result.expires {
                response = response
                    .with_header("Expires", &expires)
                    .with_header("Pragma", "public");
            }
            Ok::<_, slim::Error>(response)
        }
    });
    for (route, format) in [
        ("/feed.xml", feed::Format::Rss),
        ("/feed/atom", feed::Format::Atom),
    ] {
        let config = feed_config.clone();
        app.get(route, move |request: Request, response: Response| {
            let config = config.clone();
            async move {
                let config = config
                    .ok_or_else(|| slim::Error::msg("Cimaise SQLite database is not configured"))?;
                let result = feed::render(
                    &config.db,
                    &request,
                    &config.base_path,
                    config.timezone,
                    format,
                )
                .await?;
                let mut response = response
                    .with_header("Content-Type", result.content_type)
                    .with_header("Cache-Control", &result.cache_control)
                    .with_body(result.body);
                if let Some(expires) = result.expires {
                    response = response
                        .with_header("Expires", &expires)
                        .with_header("Pragma", "public");
                }
                Ok::<_, slim::Error>(response)
            }
        });
    }
    if !has_site {
        app.add_error_middleware(false, true, true);
    }
    app
}

/// SQLite's default build counts every allocation under one process-wide
/// mutex. sqlx copies each result value, so under concurrent page loads that
/// lock serialized the server (PHP-FPM runs one request per process and never
/// contends). Must run before SQLite initializes, i.e. before any connection.
fn disable_sqlite_memstatus() -> slim::Result<()> {
    // SAFETY: called once at startup, before any other SQLite API; the
    // variadic argument is the int this option expects.
    let rc = unsafe {
        libsqlite3_sys::sqlite3_config(
            libsqlite3_sys::SQLITE_CONFIG_MEMSTATUS,
            0 as std::os::raw::c_int,
        )
    };
    if rc != libsqlite3_sys::SQLITE_OK {
        return Err(slim::Error::msg(format!(
            "sqlite3_config(MEMSTATUS) failed: {rc}"
        )));
    }
    Ok(())
}

#[tokio::main]
async fn main() -> slim::Result<()> {
    // ponytail: errors go to stderr; Cimaise's Logger writes storage/logs/*.log.
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
    disable_sqlite_memstatus()?;
    let base_path = std::env::var("CIMAISE_BASE_PATH").unwrap_or_default();
    if !base_path.is_empty() && (!base_path.starts_with('/') || base_path.ends_with('/')) {
        return Err(slim::Error::msg(
            "CIMAISE_BASE_PATH must start with / and not end with /",
        ));
    }
    // The installation: `.env` (database, APP_URL, ...), templates, translations,
    // public/ and storage/. Process environment variables override `.env`.
    let root = PathBuf::from(
        std::env::var_os("CIMAISE_ROOT")
            .ok_or_else(|| slim::Error::msg("CIMAISE_ROOT must name the Cimaise installation"))?,
    );
    let env = env::Env::load(&root);
    env::install(env.clone());
    let revision_file = std::env::var_os("CIMAISE_REVISION_FILE")
        .map_or_else(|| root.join("storage/image-jobs/revision"), PathBuf::from);
    let zone = env.get_or("APP_TIMEZONE", "UTC");
    let timezone = zone
        .parse()
        .map_err(|_| slim::Error::msg(format!("Invalid APP_TIMEZONE: {zone}")))?;
    let db = Db::from_env(&env, &root);
    let config = ManifestConfig {
        db: db.clone(),
        public_dir: root.join("public"),
        base_path: base_path.clone(),
        timezone,
    };
    let site = Arc::new(page::Site::load(db, &env, &root, &base_path, revision_file.clone())?);
    app(revision_file, Some(config), Some(site), &base_path)
        .run(&std::env::var("ADDR").unwrap_or_else(|_| "127.0.0.1:18093".into()))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-1
    #[test]
    fn validates_the_revision_marker() {
        let marker = b"0123456789abcdef0123456789abcdef";
        assert_eq!(parse_revision(marker), "0123456789abcdef0123456789abcdef");
        assert_eq!(
            parse_revision(b" \t0123456789abcdef0123456789abcdef\n"),
            "0123456789abcdef0123456789abcdef"
        );
        assert_eq!(
            parse_revision(b"\x000123456789abcdef0123456789abcdef\0"),
            "0123456789abcdef0123456789abcdef"
        );
        assert_eq!(parse_revision(b"\x0c0123456789abcdef0123456789abcdef"), "0");
        assert_eq!(parse_revision(b"0123456789ABCDEF0123456789abcdef"), "0");
        assert_eq!(parse_revision(b"0123456789abcdef"), "0");
        assert_eq!(parse_revision(&[0xff; 32]), "0");
    }

    // SPEC: CIM-1
    #[tokio::test]
    async fn absent_marker_returns_the_reference_response() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("missing-image-jobs/revision");
        let response = app(path, None, None, "")
            .handle(Request::get("/api/image-generation-revision"))
            .await
            .unwrap();
        assert_eq!(response.status_code(), 200);
        assert_eq!(response.header_line("Content-Type"), "application/json");
        assert_eq!(response.header_line("Cache-Control"), "no-store");
        assert_eq!(response.text(), r#"{"revision":"0"}"#);
    }

    // SPEC: CIM-2
    #[tokio::test]
    async fn manifest_requires_explicit_database_configuration() {
        let response = app(PathBuf::from("missing"), None, None, "")
            .handle(Request::get("/site.webmanifest"))
            .await
            .unwrap();
        assert_eq!(response.status_code(), 500);
    }

    // SPEC: CIM-2
    #[tokio::test]
    async fn manifest_uses_configured_mount_and_sqlite_database() {
        let db = Db::Sqlite(
            sqlx::sqlite::SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .unwrap(),
        );
        db.exec("CREATE TABLE settings (`key` TEXT PRIMARY KEY, `value` TEXT, `type` TEXT, `updated_at` TEXT)", &[])
            .await.unwrap();
        let public = tempfile::tempdir().unwrap();
        let config = ManifestConfig {
            db,
            public_dir: public.path().to_path_buf(),
            base_path: "/photos".to_owned(),
            timezone: chrono_tz::UTC,
        };
        let response = app(PathBuf::from("missing"), Some(config), None, "/photos")
            .handle(Request::get("/photos/site.webmanifest"))
            .await
            .unwrap();
        assert_eq!(response.status_code(), 200);
        assert_eq!(
            response.header_line("Content-Type"),
            "application/manifest+json"
        );
        assert_eq!(
            response.header_line("Cache-Control"),
            "public, max-age=86400, stale-while-revalidate=60"
        );
        assert_eq!(response.header_line("Pragma"), "public");
        let body: serde_json::Value = serde_json::from_str(&response.text()).unwrap();
        assert_eq!(body["scope"], "/photos/");
        assert_eq!(body["name"], "Photography Portfolio");
    }

    // SPEC: CIM-1
    #[tokio::test]
    async fn non_missing_io_errors_are_not_silenced() {
        assert!(
            revision(Path::new(env!("CARGO_MANIFEST_DIR")))
                .await
                .is_err()
        );
    }
}
