//! The application-wide middleware of `public/index.php` that is not about
//! sessions or security headers: the update-maintenance flag, the installed
//! check, the 404/405/500 error pages and `CacheMiddleware`'s header policy.

use crate::page::{self, Site};
use crate::settings;
use crate::web;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use slim::middleware::{Middleware, Next};
use slim::{Request, Response};
use std::sync::Arc;

const NO_STORE: &str = "no-store, no-cache, must-revalidate, max-age=0";

/// `storage/.maintenance`, written by the updater: 503 for everything but `/admin/updates`.
pub struct UpdateMaintenance(pub Arc<Site>);

impl Middleware for UpdateMaintenance {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let flag = self.0.root.join("storage/.maintenance");
        let Ok(raw) = tokio::fs::read(&flag).await else { return next.handle(req).await };
        let time = serde_json::from_slice::<Value>(&raw).ok().map_or(0, |d| page::id(&d["time"]));
        if time > 0 && web::now() - time > 1800 {
            let _ = tokio::fs::remove_file(&flag).await;
            return next.handle(req).await;
        }
        if req.uri().path().contains("/admin/updates") {
            return next.handle(req).await;
        }
        Ok(Response::new()
            .with_status(503)
            .with_header("Retry-After", "120")
            .with_header("X-Cimaise-Maintenance", "1")
            .with_header("Content-Type", "text/html; charset=utf-8")
            .with_header("Cache-Control", "no-store, max-age=0")
            .with_header("X-Robots-Tag", "noindex")
            .with_body(concat!(
                "<!DOCTYPE html>\n",
                "<html lang=\"en\"><head><meta charset=\"utf-8\">",
                "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
                "<meta name=\"robots\" content=\"noindex\">",
                "<title>Maintenance — Cimaise</title>",
                "<style>body{font-family:-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;",
                "background:#111;color:#eee;display:flex;align-items:center;justify-content:center;",
                "min-height:100vh;margin:0;text-align:center}main{max-width:32rem;padding:2rem}",
                "h1{font-size:1.5rem;font-weight:600}p{color:#aaa;line-height:1.6}</style></head>",
                "<body><main><h1>Update in progress</h1>",
                "<p>The site is being updated and will be back in a few minutes.<br>",
                "Please try again shortly.</p></main></body></html>",
            )))
    }
}

/// `RequestRoute::isInstaller`.
pub fn is_installer_path(path: &str) -> bool {
    path == "/install" || path.starts_with("/install/") || path.ends_with("/installer.php")
}

/// The "installed" check: `storage/tmp/.installed` plus a non-empty `.env`,
/// else `Installer::isInstalled()`; uninstalled sites redirect to the installer.
pub struct Installed(pub Arc<Site>);

impl Installed {
    async fn check(&self) -> bool {
        let site = &*self.0;
        let marker = site.root.join("storage/tmp/.installed");
        let has_env = tokio::fs::metadata(site.root.join(".env")).await.is_ok_and(|m| m.len() > 0);
        let marker_present = tokio::fs::metadata(&marker).await.is_ok();
        if marker_present && !has_env {
            let _ = tokio::fs::remove_file(&marker).await;
            return false;
        }
        if marker_present {
            if site.db.is_sqlite() && !site.config.get("DB_CONNECTION").is_some_and(|c| c != "sqlite") {
                let path = site.config.get_or("DB_DATABASE", "database/database.sqlite");
                let path = if path.starts_with('/') { path.into() } else { site.root.join(path) };
                if tokio::fs::metadata(&path).await.is_err() {
                    let _ = tokio::fs::remove_file(&marker).await;
                    return false;
                }
            }
            return true;
        }
        if !has_env {
            return false;
        }
        let tables = if site.db.is_sqlite() {
            site.db.all("SELECT name FROM sqlite_master WHERE type='table'", &[]).await
        } else {
            site.db.all("SHOW TABLES", &[]).await
        };
        let names: Vec<String> = tables
            .unwrap_or_default()
            .iter()
            .filter_map(|row| row.values().next().map(page::text))
            .collect();
        let installed = ["users", "settings", "templates", "categories"].iter().all(|t| names.iter().any(|n| n == t))
            && page::id(&site.db.value("SELECT COUNT(*) as count FROM users", &[]).await.unwrap_or(Value::Null)) > 0;
        if installed {
            let _ = tokio::fs::create_dir_all(marker.parent().unwrap_or(&site.root)).await;
            let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            let _ = tokio::fs::write(&marker, stamp).await;
        }
        installed
    }
}

impl Middleware for Installed {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let path = page::relative_path(&self.0, &req);
        if is_installer_path(&path) || self.check().await {
            return next.handle(req).await;
        }
        let uri = req.uri().to_string();
        if uri.contains("/install") || uri.contains("/media/") || uri.contains("/assets/") {
            return next.handle(req).await;
        }
        Ok(web::found(&format!("{}/installer.php", self.0.base_path)))
    }
}

/// The custom `ErrorMiddleware` handlers: Twig 404/405/500 pages, always `no-store`.
pub struct Errors(pub Arc<Site>);

impl Errors {
    async fn page(&self, req: &Request, status: u16, kind: &str, data: serde_json::Map<String, Value>) -> Response {
        let site = &*self.0;
        let admin = req.uri().path().contains("/admin");
        let template = format!("errors/{kind}{}.twig", if admin { "_admin" } else { "" });
        let response = Response::new().with_status(status).with_header("Cache-Control", NO_STORE);
        match page::view(site, req, response, &template, data).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("error page {template} failed: {e}");
                let title = match status {
                    404 => "Not Found",
                    405 => "Method Not Allowed",
                    _ => "Internal Server Error",
                };
                Response::new()
                    .with_status(status)
                    .with_header("Content-Type", "text/html; charset=utf-8")
                    .with_header("Cache-Control", NO_STORE)
                    .with_body(format!(
                        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>{title}</title></head><body><h1>{title}</h1></body></html>"
                    ))
            }
        }
    }
}

impl Middleware for Errors {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        let slot = web::GlobalsSlot::default();
        req.extensions_mut().insert(slot.clone());
        let probe = probe(&req);
        let error = match next.handle(req).await {
            Ok(response) => return Ok(response),
            Err(e) => e,
        };
        let mut req = probe;
        if let Some(globals) = slot.take() {
            req.extensions_mut().insert(globals);
        }
        let debug = self.0.app_debug;
        Ok(match error.status().as_u16() {
            404 => self.page(&req, 404, "404", Default::default()).await,
            405 => {
                let allowed = error.http().map(|h| h.allowed_methods().to_vec()).unwrap_or_default();
                let allow = allowed.join(", ");
                let ajax = req.header_line("X-Requested-With") == "XMLHttpRequest"
                    || req.header_line("Accept").contains("application/json");
                if ajax {
                    let message = if debug { error.to_string() } else { "Method not allowed".into() };
                    let body = json!({"error": "Method not allowed", "allowed_methods": allowed, "message": message});
                    Response::new()
                        .with_status(405)
                        .with_header("Cache-Control", NO_STORE)
                        .with_header("Allow", &allow)
                        .with_header("Content-Type", "application/json")
                        .with_body(crate::twig::json_encode(&body, 0))
                } else {
                    let message = if debug {
                        error.to_string()
                    } else {
                        "Method not allowed. Please use the correct HTTP method.".into()
                    };
                    let mut data = serde_json::Map::new();
                    data.insert("message".into(), message.into());
                    self.page(&req, 405, "500", data).await.with_header("Allow", &allow)
                }
            }
            _ => {
                eprintln!("Unhandled exception at {}: {error:#}", req.uri().path());
                let mut data = serde_json::Map::new();
                data.insert("message".into(), if debug { format!("{error:?}") } else { String::new() }.into());
                self.page(&req, 500, "500", data).await
            }
        })
    }
}

/// A body-less copy of the request (headers, cookies, extensions) for rendering error pages.
fn probe(req: &Request) -> Request {
    let mut copy = Request::new(req.method().as_str(), &req.uri().to_string())
        .with_cookie_params(req.cookie_params().clone());
    *copy.headers_mut() = req.headers().clone();
    *copy.extensions_mut() = req.extensions().clone();
    if let Some(addr) = req.remote_addr() {
        copy = copy.with_remote_addr(addr);
    }
    copy
}

/// `CacheMiddleware` with an anonymous finished-HTML cache for SQLite.
pub struct Cache {
    site: Arc<Site>,
    html: crate::html_cache::HtmlCache,
}

impl Cache {
    pub fn new(site: Arc<Site>) -> Self {
        Self { site, html: crate::html_cache::HtmlCache::default() }
    }

    async fn validator(&self) -> slim::Result<Option<crate::html_cache::Validator>> {
        let Some(database) = self.html.database_version(&self.site.db).await? else { return Ok(None) };
        Ok(Some(crate::html_cache::Validator {
            database,
            revision: crate::revision(&self.site.revision_file).await?,
            pending: page::generation_pending(&self.site.revision_file).await,
            day: chrono::Utc::now().format("%Y-%m-%d").to_string(),
        }))
    }
}

fn no_cache(response: Response) -> Response {
    response
        .with_header("Cache-Control", NO_STORE)
        .with_header("Pragma", "no-cache")
        .with_header("Expires", "0")
}

fn restricted(response: &Response) -> bool {
    let cc = response.header_line("Cache-Control").to_ascii_lowercase();
    cc.contains("private") || cc.contains("no-store")
}

fn expires(max_age: i64) -> String {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs((web::now() + max_age).max(0) as u64);
    httpdate::fmt_http_date(at)
}

fn add_vary(response: Response, values: &str) -> Response {
    let mut merged: Vec<String> = Vec::new();
    for v in response.header_line("Vary").split(',').chain(values.split(',')) {
        let v = v.trim();
        if !v.is_empty() && !merged.iter().any(|m| m == v) {
            merged.push(v.to_owned());
        }
    }
    response.with_header("Vary", &merged.join(", "))
}

fn normalize_etag(etag: &str) -> &str {
    let etag = etag.strip_prefix("W/").unwrap_or(etag).trim_matches('"');
    ["-gzip", "-br", "-zstd", "-deflate"].iter().find_map(|s| etag.strip_suffix(s)).unwrap_or(etag)
}

fn matches_etag(etag: &str, if_none_match: &str) -> bool {
    if if_none_match.trim() == "*" {
        return true;
    }
    let ours = normalize_etag(etag);
    if_none_match.split(',').map(str::trim).filter(|c| !c.is_empty() && *c != "*").any(|c| normalize_etag(c) == ours)
}

/// The body hash behind the HTML ETag, with per-request tokens masked.
fn body_etag(body: &[u8]) -> Option<String> {
    if body.is_empty() || body.len() > 256 * 1024 {
        return None;
    }
    let text = String::from_utf8_lossy(body);
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    // preg_replace('/\s*nonce="[^"]*"/', '')
    while let Some(i) = rest.find("nonce=\"") {
        let head = rest[..i].trim_end_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
        let after = &rest[i + 7..];
        match after.find('"') {
            Some(end) => {
                out.push_str(head);
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    // preg_replace('/name="csrf"\s+value="[^"]*"/', 'name="csrf" value=""')
    let mut hashed = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(i) = rest.find("name=\"csrf\"") {
        hashed.push_str(&rest[..i]);
        let after = &rest[i + 11..];
        let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
        let replaced = (trimmed.len() < after.len())
            .then(|| trimmed.strip_prefix("value=\""))
            .flatten()
            .and_then(|v| v.find('"').map(|end| &v[end + 1..]));
        match replaced {
            Some(next) => {
                hashed.push_str("name=\"csrf\" value=\"\"");
                rest = next;
            }
            None => {
                hashed.push_str("name=\"csrf\"");
                rest = after;
            }
        }
    }
    hashed.push_str(rest);
    Some(format!("\"{}\"", Sha1::digest(hashed.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

impl Middleware for Cache {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        let site = &*self.site;
        let path = page::relative_path(site, &req);
        let nonce = web::nonce(&req);
        let key = crate::html_cache::key(&req, &path).filter(|_| !nonce.is_empty());
        let before = if key.is_some() { self.validator().await? } else { None };
        let st = Arc::new(settings::load(&site.db).await?);
        let enabled = settings::truthy(st.get("performance.cache_enabled"), true);
        let method = req.method().as_str().to_ascii_uppercase();
        if method == "GET" || method == "HEAD" {
            settings::share(&mut req, st.clone());
        }
        let if_none_match = req.header_line("If-None-Match");
        let session = crate::session::of(&req);
        let session_dependent = ["album_access", "nsfw_confirmed", "nsfw_confirmed_global", "admin_id"]
            .iter().any(|k| !page::empty(Some(&session.get(k))));
        let hit = if enabled && !session_dependent {
            match (&key, &before) {
                (Some(key), Some(before)) if self.validator().await?.as_ref() == Some(before) => {
                    self.html.get(key, before, &nonce).filter(|_| session.can_share_anonymous())
                }
                _ => None,
            }
        } else {
            None
        };
        let was_hit = hit.is_some();
        let response = match hit {
            Some(response) => response,
            None => next.handle(req).await?,
        };
        let writes = matches!(method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE");
        if writes && !page::empty(Some(&session.get("admin_id"))) && response.status_code() < 400 {
            let editor = ["settings", "pages", "social", "typography"].iter().any(|s| {
                path.strip_prefix("/admin/").and_then(|r| r.strip_prefix(s)).is_some_and(|r| r.is_empty() || r.starts_with('/'))
            });
            if editor {
                // ponytail: PageCacheService::clearAll + TwigGlobalsCache::invalidate; neither cache exists in the port.
                let _ = &site.db;
            }
        }
        if !enabled {
            return Ok(response);
        }
        if response.status_code() >= 400 {
            return Ok(no_cache(response));
        }
        if method != "GET" && method != "HEAD" {
            return Ok(response);
        }
        if path == "/admin" || path.starts_with("/admin/") {
            return Ok(no_cache(response));
        }
        let dependent = || {
            ["album_access", "nsfw_confirmed", "nsfw_confirmed_global", "admin_id"]
                .iter()
                .any(|k| !page::empty(Some(&session.get(k))))
        };
        let age = |key: &str, default: i64| -> i64 {
            st.get(key).map_or(default, settings::int)
        };
        if path.starts_with("/api/") {
            if path == "/api/image-generation-revision" {
                return Ok(response.with_header("Cache-Control", "no-store"));
            }
            if path == "/api/admin" || path.starts_with("/api/admin/") {
                return Ok(no_cache(response));
            }
            let max = age("performance.api_cache_max_age", 60);
            let response = response.with_header("Cache-Control", &format!("private, max-age={max}, stale-while-revalidate=30"));
            return Ok(add_vary(response, if dependent() { "Accept-Encoding, Cookie" } else { "Accept-Encoding" }));
        }
        if path == "/fonts/typography.css" || path == "/site.webmanifest" {
            let max = age("performance.dynamic_asset_max_age", 86400);
            return Ok(response
                .with_header("Cache-Control", &format!("public, max-age={max}, stale-while-revalidate=60"))
                .with_header("Expires", &expires(max))
                .with_header("Pragma", "public"));
        }
        let lower = path.to_ascii_lowercase();
        let statics = [
            ".css", ".js", ".jpg", ".jpeg", ".png", ".gif", ".webp", ".avif", ".svg", ".ico", ".woff", ".woff2", ".ttf",
            ".otf", ".eot", ".map", ".json", ".xml",
        ];
        if statics.iter().any(|e| lower.ends_with(e)) {
            if restricted(&response) {
                return Ok(response);
            }
            let max = age("performance.static_cache_max_age", 31_536_000);
            return Ok(response
                .with_header("Cache-Control", &format!("public, max-age={max}, immutable"))
                .with_header("Expires", &expires(max))
                .with_header("Pragma", "public"));
        }
        if path.starts_with("/media/protected/") {
            return Ok(response.with_header("Cache-Control", "private, no-store, max-age=0").with_header("Pragma", "no-cache"));
        }
        if path.starts_with("/media/") {
            if restricted(&response) {
                return Ok(response);
            }
            let max = age("performance.media_cache_max_age", 86400);
            let mut result = response
                .with_header("Cache-Control", &format!("public, max-age={max}"))
                .with_header("Expires", &expires(max))
                .with_header("Pragma", "public");
            if !result.has_header("ETag") {
                let (len, modified) = (result.header_line("Content-Length"), result.header_line("Last-Modified"));
                if !len.is_empty() && !modified.is_empty() {
                    let digest = md5::Md5::digest(format!("{len}{modified}")).iter().map(|b| format!("{b:02x}")).collect::<String>();
                    result = result.with_header("ETag", &format!("W/\"{digest}\""));
                }
            }
            return Ok(result);
        }
        let content_type = response.header_line("Content-Type");
        if !content_type.is_empty() && !content_type.contains("text/html") {
            return Ok(response);
        }
        if restricted(&response) {
            return Ok(response);
        }
        let dependent = dependent();
        let visibility = if dependent { "private" } else { "public" };
        let max = age("performance.html_cache_max_age", 3600);
        let vary = if dependent { "Accept-Encoding, Cookie" } else { "Accept-Encoding" };
        let cache_control = format!("{visibility}, no-cache, max-age={max}, must-revalidate");
        let csrf = page::text(&session.get("csrf"));
        let etag = if was_hit {
            Some(response.header_line("ETag"))
        } else if key.is_some() && before.is_some() && !dependent
            && response.status_code() == 200 && session.can_share_anonymous()
        {
            crate::html_cache::etag(&response, &nonce, &csrf)
                .or_else(|| body_etag(response.body().as_bytes().unwrap_or_default()))
        } else {
            body_etag(response.body().as_bytes().unwrap_or_default())
        };
        if let Some(etag) = &etag {
            if !if_none_match.is_empty() && matches_etag(etag, &if_none_match) {
                let not_modified = response
                    .with_status(304)
                    .with_body(Vec::<u8>::new())
                    .with_header("ETag", etag)
                    .with_header("Cache-Control", &cache_control);
                return Ok(add_vary(not_modified, vary));
            }
        }
        let mut result = response.with_header("Cache-Control", &cache_control).with_header("Expires", &expires(max));
        if let Some(etag) = etag {
            result = result.with_header("ETag", &etag);
        }
        let result = add_vary(result, vary);
        if !was_hit && enabled && !dependent && session.can_share_anonymous() {
            if let (Some(key), Some(before)) = (key, before) {
                if self.validator().await?.as_ref() == Some(&before) {
                    self.html.put(key, before, &nonce, &csrf, &result);
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-9
    #[test]
    fn html_etags_ignore_per_request_tokens() {
        let a = body_etag(br#"<script nonce="abc">x</script><input name="csrf" value="111">"#);
        let b = body_etag(br#"<script  nonce="xyz">x</script><input name="csrf"  value="222">"#);
        assert_eq!(a, b);
        assert!(matches_etag("\"abc\"", "W/\"abc-gzip\", \"zzz\""));
        assert!(!matches_etag("\"abc\"", "\"abd\""));
    }
}
