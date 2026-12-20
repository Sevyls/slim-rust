//! Finished anonymous HTML, validated against SQLite changes and page inputs.

use crate::db::Db;
use sha2::{Digest, Sha256};
use slim::{Request, Response};
use sqlx::{Sqlite, pool::PoolConnection};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NONCE: &str = "__CIMAISE_CSP_NONCE__";
const MAX_AGE: Duration = Duration::from_secs(600);
const MAX_ENTRIES: usize = 2000;
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validator {
    pub database: i64,
    pub revision: String,
    pub pending: bool,
    pub day: String,
}

struct Entry {
    validator: Validator,
    created: Instant,
    body: String,
    headers: Vec<(String, String)>,
    etag: String,
}

#[derive(Default)]
struct Entries {
    items: HashMap<String, Arc<Entry>>,
    bytes: usize,
}

#[derive(Default)]
pub struct HtmlCache {
    monitor: tokio::sync::Mutex<Option<PoolConnection<Sqlite>>>,
    entries: Mutex<Entries>,
}

impl HtmlCache {
    /// `data_version` is meaningful only on the same connection. This connection
    /// is retained exclusively for reads, so commits by every writer change it.
    pub async fn database_version(&self, db: &Db) -> slim::Result<Option<i64>> {
        let Db::Sqlite(pool) = db else {
            return Ok(None);
        };
        let mut monitor = self.monitor.lock().await;
        if monitor.is_none() {
            *monitor = Some(pool.acquire().await?);
        }
        let connection = monitor.as_mut().expect("SQLite monitor initialized");
        let version = sqlx::query_scalar("PRAGMA data_version")
            .fetch_one(&mut **connection)
            .await?;
        Ok(Some(version))
    }

    pub fn get(&self, key: &str, validator: &Validator, nonce: &str) -> Option<Response> {
        let entry = {
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let entry = entries.items.get(key)?.clone();
            if entry.validator != *validator || entry.created.elapsed() >= MAX_AGE {
                entries.items.remove(key);
                entries.bytes -= entry.body.len();
                return None;
            }
            entry
        };
        let mut response = Response::new().with_body(entry.body.replace(NONCE, nonce));
        for (name, value) in &entry.headers {
            response = response.with_added_header(name, value);
        }
        Some(
            response
                .with_header("ETag", &entry.etag)
                .with_header("X-Cimaise-Cache", "hit"),
        )
    }

    pub fn put(
        &self,
        key: String,
        validator: Validator,
        nonce: &str,
        csrf: &str,
        response: &Response,
    ) {
        if nonce.is_empty()
            || response.status_code() != 200
            || response.has_header("Set-Cookie")
            || (!response.header_line("Content-Encoding").is_empty()
                && !response
                    .header_line("Content-Encoding")
                    .eq_ignore_ascii_case("identity"))
            || !response.header_line("Cache-Control").starts_with("public")
        {
            return;
        }
        let Some(body) = shareable_body(response, nonce, csrf) else {
            return;
        };
        let body = body.replace(nonce, NONCE);
        if body.len() > MAX_BYTES {
            return;
        }
        let skipped = [
            "set-cookie",
            "x-csrf-token",
            "cache-control",
            "expires",
            "etag",
            "vary",
            "pragma",
            "content-length",
            "content-encoding",
            "last-modified",
        ];
        let mut headers = Vec::new();
        for (name, value) in response.headers() {
            if !skipped.contains(&name.as_str()) {
                let Ok(value) = value.to_str() else { return };
                headers.push((name.as_str().to_owned(), value.to_owned()));
            }
        }
        let etag = response.header_line("ETag");
        if etag.is_empty() {
            return;
        }
        let entry = Arc::new(Entry {
            validator,
            created: Instant::now(),
            body,
            headers,
            etag,
        });
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = entries.items.remove(&key) {
            entries.bytes -= old.body.len();
        }
        if entries.items.len() >= MAX_ENTRIES || entries.bytes + entry.body.len() > MAX_BYTES {
            let now = Instant::now();
            entries
                .items
                .retain(|_, item| now.duration_since(item.created) < MAX_AGE);
            entries.bytes = entries.items.values().map(|item| item.body.len()).sum();
        }
        if entries.items.len() < MAX_ENTRIES && entries.bytes + entry.body.len() <= MAX_BYTES {
            entries.bytes += entry.body.len();
            entries.items.insert(key, entry);
        }
    }
}

fn shareable_body<'a>(response: &'a Response, nonce: &str, csrf: &str) -> Option<&'a str> {
    let body = response
        .body()
        .as_bytes()
        .and_then(|b| std::str::from_utf8(b).ok())?;
    if nonce.is_empty()
        || response.has_header("Set-Cookie")
        || body.is_empty()
        || body.contains(NONCE)
        || (!csrf.is_empty() && body.contains(csrf))
    {
        return None;
    }
    Some(body)
}

pub fn etag(response: &Response, nonce: &str, csrf: &str) -> Option<String> {
    let body = shareable_body(response, nonce, csrf)?;
    Some(format!(
        "\"{:x}\"",
        Sha256::digest(body.replace(nonce, NONCE).as_bytes())
    ))
}

pub fn key(req: &Request, path: &str) -> Option<String> {
    if req.method().as_str() != "GET"
        || req.uri().query().is_some_and(|q| !q.is_empty())
        || !req.cookie_params().is_empty()
        || !req.header_line("Cookie").is_empty()
        || !(path == "/"
            || path
                .strip_prefix("/album/")
                .is_some_and(|slug| !slug.is_empty() && !slug.contains('/')))
    {
        return None;
    }
    Some(format!(
        "{}|{}|{}",
        crate::web::is_https(req),
        req.header_line("Host"),
        req.uri()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validator(database: i64) -> Validator {
        Validator {
            database,
            revision: "0".into(),
            pending: false,
            day: "2026-01-01".into(),
        }
    }

    // SPEC: CIM-10
    #[test]
    fn eligibility_and_private_content_are_not_cached() {
        let cache = HtmlCache::default();
        let clean = Request::get("/album/example");
        assert!(key(&clean, "/album/example").is_some());
        assert!(key(&Request::get("/album/example?template=1"), "/album/example").is_none());
        assert!(
            key(
                &Request::get("/album/example").with_header("Cookie", "returning=1"),
                "/album/example"
            )
            .is_none()
        );
        assert!(key(&Request::new("HEAD", "/"), "/").is_none());
        assert!(key(&Request::get("/admin"), "/admin").is_none());

        for response in [
            Response::new()
                .with_header("Cache-Control", "private, no-store")
                .with_body("private"),
            Response::new()
                .with_header("Cache-Control", "public")
                .with_header("Set-Cookie", "a=b")
                .with_body("cookie"),
            Response::new()
                .with_header("Cache-Control", "public")
                .with_body("secret-csrf"),
            Response::new()
                .with_header("Cache-Control", "public")
                .with_body(NONCE),
        ] {
            cache.put(
                "x".into(),
                validator(1),
                "nonce-1",
                "secret-csrf",
                &response,
            );
            assert!(cache.get("x", &validator(1), "nonce-2").is_none());
        }
    }

    // SPEC: CIM-10
    #[tokio::test]
    async fn cache_replaces_nonce_and_rejects_external_database_changes() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(file.path());
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(3)
            .connect_with(options)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE pages (title TEXT)")
            .execute(&pool)
            .await
            .unwrap();
        let db = Db::Sqlite(pool.clone());
        let cache = HtmlCache::default();
        let before = cache.database_version(&db).await.unwrap().unwrap();
        let response = Response::new()
            .with_header("Cache-Control", "public")
            .with_header("X-Robots-Tag", "index")
            .with_header("ETag", "\"page\"")
            .with_body("<script nonce=\"nonce-1\"></script>");
        cache.put("x".into(), validator(before), "nonce-1", "csrf", &response);
        let hit = cache.get("x", &validator(before), "nonce-2").unwrap();
        assert_eq!(hit.text(), "<script nonce=\"nonce-2\"></script>");
        assert_eq!(
            etag(&response, "nonce-1", "csrf"),
            etag(&hit, "nonce-2", "csrf")
        );
        assert_eq!(hit.header_line("X-Robots-Tag"), "index");
        assert_eq!(hit.header_line("X-Cimaise-Cache"), "hit");
        sqlx::query("INSERT INTO pages VALUES ('changed')")
            .execute(&pool)
            .await
            .unwrap();
        let after = cache.database_version(&db).await.unwrap().unwrap();
        assert_ne!(before, after);
        assert!(cache.get("x", &validator(after), "nonce-3").is_none());
    }

    // SPEC: CIM-10
    #[test]
    fn cache_expires_and_rejects_other_changed_inputs() {
        let cache = HtmlCache::default();
        let response = Response::new()
            .with_header("Cache-Control", "public")
            .with_header("ETag", "\"page\"")
            .with_body("<script nonce=\"n1\"></script>");
        for changed in [
            Validator {
                revision: "changed".into(),
                ..validator(1)
            },
            Validator {
                pending: true,
                ..validator(1)
            },
            Validator {
                day: "2026-01-02".into(),
                ..validator(1)
            },
        ] {
            cache.put("x".into(), validator(1), "n1", "", &response);
            assert!(cache.get("x", &changed, "n2").is_none());
        }
        cache.put("x".into(), validator(1), "n1", "", &response);
        {
            let mut entries = cache.entries.lock().unwrap();
            Arc::get_mut(entries.items.get_mut("x").unwrap())
                .unwrap()
                .created = Instant::now() - MAX_AGE;
        }
        assert!(cache.get("x", &validator(1), "n2").is_none());
    }
}
