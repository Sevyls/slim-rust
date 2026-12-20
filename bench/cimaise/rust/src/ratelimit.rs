//! `RateLimitMiddleware` (storage/rate_limits) and `FileBasedRateLimitMiddleware`
//! (storage/tmp, the admin login): JSON lists of attempt timestamps per client
//! and endpoint, with the reference's success/failure heuristics.

use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use slim::middleware::{Middleware, Next};
use slim::{Request, Response};
use std::path::PathBuf;

/// One process serves every request, so one lock stands in for PHP's `flock`.
static FILES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn read(path: &PathBuf) -> Option<Value> {
    serde_json::from_slice(&tokio::fs::read(path).await.ok()?).ok()
}

fn live(list: Option<&Value>, now: i64, window: i64) -> Vec<i64> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| crate::page::id(t))
        .filter(|t| now - t < window)
        .collect()
}

fn too_many(remaining: i64) -> Response {
    let minutes = (remaining as f64 / 60.0).ceil() as i64;
    Response::new()
        .with_status(429)
        .with_header("Retry-After", &remaining.to_string())
        .with_body(format!("Too Many Attempts. Please try again in {minutes} minutes."))
}

/// `RateLimitMiddleware($maxAttempts, $windowSec, $countAllRequests)` on a route.
pub struct RateLimit {
    pub dir: PathBuf,
    pub pattern: &'static str,
    pub max: usize,
    pub window: i64,
    pub count_all: bool,
}

impl RateLimit {
    pub fn new(root: &std::path::Path, pattern: &'static str, max: usize, window: i64, count_all: bool) -> Self {
        RateLimit { dir: root.join("storage/rate_limits"), pattern, max, window, count_all }
    }

    fn identifier(&self, path: &str) -> String {
        let route = self.pattern;
        if route.starts_with("/album/") && route.ends_with("/unlock") {
            return format!("album_unlock:{}", crate::twig::rawurldecode(path).to_lowercase());
        }
        if route.ends_with("/login") || route == "login" {
            return "login".into();
        }
        if route.starts_with("/download/image/") {
            return "download_image".into();
        }
        if route.ends_with("/nsfw-confirm") {
            return "nsfw_confirm".into();
        }
        format!("generic:{route}")
    }
}

impl Middleware for RateLimit {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let ip = crate::web::client_ip(&req);
        let id = self.identifier(req.uri().path());
        let file = self.dir.join(format!("rl_{}.json", hex(&Sha1::digest(format!("{id}:{ip}")))));
        let now = crate::web::now();
        {
            let _lock = FILES.lock().await;
            let attempts = live(read(&file).await.as_ref(), now, self.window);
            if attempts.len() >= self.max {
                return Ok(too_many(self.window - now + attempts.iter().min().copied().unwrap_or(now)));
            }
            if self.count_all {
                let mut attempts = attempts;
                attempts.push(now);
                tokio::fs::write(&file, serde_json::to_vec(&attempts)?).await?;
            }
        }
        if self.count_all {
            return next.handle(req).await;
        }
        let response = next.handle(req).await?;
        let status = response.status_code();
        let mut failed = false;
        let mut success = false;
        if id == "login" {
            match response.header_line("X-Auth-Result").as_str() {
                "failed" => failed = true,
                "success" => success = true,
                "" if status == 200 => {
                    let body = response.text();
                    failed = ["Credenziali non valide", "Invalid credentials", "Login failed", "Account disattivato", "Account disabled"]
                        .iter()
                        .any(|m| body.contains(m));
                }
                _ => {}
            }
        }
        if status == 302 {
            let location = response.header_line("Location");
            if location.contains("error=1") || location.contains("error=nsfw") {
                failed = true;
            }
            if id == "login" && location.contains("/login") {
                failed = true;
            }
            if id == "login" && !location.contains("/login") && !location.contains("error=") {
                success = true;
            }
            if id.starts_with("album_unlock:") && !location.contains("error=") {
                success = true;
            }
        }
        let download_failure = id == "download_image" && (400..500).contains(&status);
        if failed || success || download_failure {
            let _lock = FILES.lock().await;
            if success {
                let _ = tokio::fs::remove_file(&file).await;
            } else {
                let mut attempts = live(read(&file).await.as_ref(), now, self.window);
                attempts.push(now);
                tokio::fs::write(&file, serde_json::to_vec(&attempts)?).await?;
            }
        }
        Ok(response)
    }
}

/// `FileBasedRateLimitMiddleware(storage/tmp, $max, $window, $prefix)`.
pub struct FileRateLimit {
    pub dir: PathBuf,
    pub pattern: &'static str,
    pub max: usize,
    pub window: i64,
    pub prefix: &'static str,
}

impl Middleware for FileRateLimit {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let ip = crate::web::client_ip(&req);
        let key = format!("{ip}:{}:{}", self.pattern, req.method().as_str());
        let file = self.dir.join(format!("{}_{}.json", self.prefix, hex(&Sha256::digest(key))));
        let now = crate::web::now();
        let mut attempts = {
            let _lock = FILES.lock().await;
            live(read(&file).await.as_ref().and_then(|d| d.get("attempts")), now, self.window)
        };
        if attempts.len() >= self.max {
            let body = json!({
                "error": "Too many attempts",
                "message": format!("Rate limit exceeded. Try again in {} seconds.", self.window),
                "retry_after": self.window,
            });
            return Ok(Response::new()
                .with_status(429)
                .with_header("Content-Type", "application/json")
                .with_header("Retry-After", &self.window.to_string())
                .with_body(crate::twig::json_encode(&body, 0)));
        }
        let response = next.handle(req).await?;
        let login = self.prefix == "login" || self.pattern.contains("/login");
        let status = response.status_code();
        let result = response.header_line("X-Auth-Result");
        let (success, failed) = if login {
            (result == "success", result == "failed")
        } else {
            ((200..300).contains(&status), (400..500).contains(&status))
        };
        let _lock = FILES.lock().await;
        if success {
            let _ = tokio::fs::remove_file(&file).await;
        } else if failed {
            attempts.push(now);
            let data = json!({"attempts": attempts, "last_updated": now});
            tokio::fs::write(&file, crate::twig::json_encode(&data, crate::twig::json_flags::PRETTY_PRINT)).await?;
        }
        Ok(response.without_header("X-Auth-Result"))
    }
}
