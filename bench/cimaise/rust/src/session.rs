//! PHP's native file sessions as `public/index.php` configures them: strict
//! mode, `PHPSESSID` cookie (path `/`, HttpOnly, SameSite=Lax, Secure on
//! HTTPS), 32 hex-digit ids, 1440 s lifetime, an exclusive per-session lock
//! for the length of a request, plus `LazySession` for cookie-less GET/HEAD and
//! the lock-free read-only session of `/media/*`.

use crate::db::Object;
use serde_json::Value;
use slim::middleware::{Middleware, Next};
use slim::{Request, Response};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime};

pub const COOKIE: &str = "PHPSESSID";
/// `session.gc_maxlifetime`.
const LIFETIME: Duration = Duration::from_secs(1440);

#[derive(Default)]
struct State {
    id: String,
    data: Object,
    /// Started by `LazySession::start()`: kept only if the response needs it.
    lazy: bool,
    /// Writes are persisted (false for `/media/*` and after `destroy`).
    writable: bool,
    /// The id must be (re)sent as a cookie.
    send_cookie: bool,
    destroyed: bool,
    /// Ids to delete when the request ends (`session_regenerate_id(true)`).
    stale: Vec<String>,
}

/// `$_SESSION` for one request (cheap to clone; all clones share the state).
#[derive(Clone, Default)]
pub struct Session(Arc<Mutex<State>>);

impl Session {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `$_SESSION[$key] ?? null`.
    pub fn get(&self, key: &str) -> Value {
        self.state().data.get(key).cloned().unwrap_or(Value::Null)
    }

    pub fn set(&self, key: &str, value: impl Into<Value>) {
        self.state().data.insert(key.to_owned(), value.into());
    }

    pub fn remove(&self, key: &str) -> Value {
        self.state().data.shift_remove(key).unwrap_or(Value::Null)
    }

    /// Runs `f` on `$_SESSION`.
    pub fn with<R>(&self, f: impl FnOnce(&mut Object) -> R) -> R {
        f(&mut self.state().data)
    }

    pub fn id(&self) -> String {
        self.state().id.clone()
    }

    pub fn can_share_anonymous(&self) -> bool {
        let state = self.state();
        state.lazy && !state.send_cookie && !state.destroyed && state.stale.is_empty()
            && !substantive_session(&state.data)
    }

    /// `session_regenerate_id(true)`.
    pub fn regenerate(&self) {
        let mut state = self.state();
        let old = std::mem::replace(&mut state.id, new_id());
        if !old.is_empty() {
            state.stale.push(old);
        }
        state.send_cookie = true;
        state.lazy = false;
    }

    /// `session_destroy()`: the stored session is deleted; `$_SESSION` stays
    /// readable for the rest of the request but is no longer saved.
    pub fn destroy(&self) {
        let mut state = self.state();
        state.destroyed = true;
        state.writable = false;
    }

    /// `$_SESSION = []`.
    pub fn clear(&self) {
        self.state().data.clear();
    }

    /// `$_SESSION['csrf']`, created as `CsrfMiddleware` does when missing.
    pub fn csrf(&self) -> String {
        let mut state = self.state();
        match state.data.get("csrf") {
            Some(Value::String(token)) => token.clone(),
            _ => {
                let token = crate::web::random_hex(32);
                state.data.insert("csrf".into(), token.clone().into());
                token
            }
        }
    }

    /// `$_SESSION['flash'][] = ['type' => $kind, 'message' => $message]`.
    pub fn flash(&self, kind: &str, message: impl Into<String>) {
        let mut state = self.state();
        let entry = serde_json::json!({"type": kind, "message": message.into()});
        match state.data.get_mut("flash") {
            Some(Value::Array(list)) => list.push(entry),
            Some(Value::Object(map)) => {
                let next = map.len().to_string();
                map.insert(next, entry);
            }
            _ => {
                state.data.insert("flash".into(), Value::Array(vec![entry]));
            }
        }
    }
}

/// A fresh id as PHP 8.4+ makes them (32 characters, 4 bits each).
fn new_id() -> String {
    crate::web::random_hex(16)
}

/// `session.use_strict_mode` accepts only ids it could have issued.
fn valid_id(id: &str) -> bool {
    (22..=256).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b',' || b == b'-')
}

/// The session files and their per-id locks.
pub struct Store {
    dir: PathBuf,
    locks: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Arc<Store> {
        Arc::new(Store { dir, locks: Mutex::default() })
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("sess_{id}"))
    }

    /// The exclusive lock PHP's file handler holds from `session_start()` to the end of the request.
    async fn lock(&self, id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let mutex = {
            let mut locks = self.locks.lock().unwrap_or_else(|e| e.into_inner());
            if locks.len() > 4096 {
                locks.retain(|_, lock| lock.strong_count() > 0);
            }
            match locks.get(id).and_then(Weak::upgrade) {
                Some(mutex) => mutex,
                None => {
                    let mutex = Arc::new(tokio::sync::Mutex::new(()));
                    locks.insert(id.to_owned(), Arc::downgrade(&mutex));
                    mutex
                }
            }
        };
        mutex.lock_owned().await
    }

    /// A stored, unexpired session.
    async fn load(&self, id: &str) -> Option<Object> {
        let path = self.path(id);
        let modified = tokio::fs::metadata(&path).await.ok()?.modified().ok()?;
        if SystemTime::now().duration_since(modified).unwrap_or_default() > LIFETIME {
            let _ = tokio::fs::remove_file(&path).await;
            return None;
        }
        serde_json::from_slice(&tokio::fs::read(&path).await.ok()?).ok()
    }

    async fn save(&self, id: &str, data: &Object) -> std::io::Result<()> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let tmp = self.dir.join(format!(".sess_{id}.{}", crate::web::random_hex(4)));
        tokio::fs::write(&tmp, serde_json::to_vec(data)?).await?;
        tokio::fs::rename(&tmp, self.path(id)).await
    }

    async fn delete(&self, id: &str) {
        let _ = tokio::fs::remove_file(self.path(id)).await;
    }

    /// `session.gc_probability`/`gc_divisor` = 1/100: drop expired files.
    fn maybe_collect(self: &Arc<Self>) {
        let mut byte = [0u8; 1];
        if getrandom::fill(&mut byte).is_err() || byte[0] >= 3 {
            return;
        }
        let store = self.clone();
        tokio::spawn(async move {
            let Ok(mut dir) = tokio::fs::read_dir(&store.dir).await else { return };
            while let Ok(Some(entry)) = dir.next_entry().await {
                let expired = entry
                    .metadata()
                    .await
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .is_some_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() > LIFETIME);
                if expired {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        });
    }
}

/// Starts the session as `public/index.php` does and finalizes it as
/// `LazySessionMiddleware` and PHP's shutdown do.
pub struct SessionMiddleware {
    pub store: Arc<Store>,
}

impl Middleware for SessionMiddleware {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        let path = req.uri().path().to_owned();
        let method = req.method().as_str().to_ascii_uppercase();
        let cookie = req.cookie_param(COOKIE).filter(|id| !id.is_empty()).map(str::to_owned);
        let is_admin = crate::web::is_admin_path(&path);
        let is_media = !is_admin && (path.starts_with("/media/") || path.contains("/media/"));
        let session = Session::default();
        let mut guard = None;
        if is_media {
            // H2: read the session without holding its lock; never write it.
            if let Some(id) = cookie.filter(|id| valid_id(id)) {
                let data = self.store.load(&id).await.unwrap_or_default();
                let mut state = session.state();
                state.data = data;
                state.id = id;
            }
        } else if matches!(method.as_str(), "GET" | "HEAD") && cookie.is_none() {
            let mut state = session.state();
            state.id = new_id();
            state.lazy = true;
            state.writable = true;
        } else {
            let existing = cookie.filter(|id| valid_id(id));
            let id = existing.clone().unwrap_or_else(new_id);
            guard = Some(self.store.lock(&id).await);
            let data = match &existing {
                Some(id) => self.store.load(id).await,
                None => None,
            };
            let mut state = session.state();
            // Strict mode: an unknown id is replaced by a fresh one.
            state.send_cookie = data.is_none();
            state.id = if data.is_none() && existing.is_some() { new_id() } else { id };
            state.data = data.unwrap_or_default();
            state.writable = true;
            if state.send_cookie {
                drop(state);
                self.store.maybe_collect();
            }
        }
        req.extensions_mut().insert(session.clone());
        let secure = crate::web::is_https(&req);
        let mut response = next.handle(req).await?;

        let (lazy, keep_lazy, id, writable, send_cookie, destroyed, stale, data) = {
            let state = session.state();
            let keep = state.lazy && lazy_keep(&state.data, &response);
            (
                state.lazy,
                keep,
                state.id.clone(),
                state.writable,
                state.send_cookie,
                state.destroyed,
                state.stale.clone(),
                state.data.clone(),
            )
        };
        for old in stale {
            self.store.delete(&old).await;
        }
        if destroyed {
            self.store.delete(&id).await;
        }
        if lazy && !send_cookie {
            if keep_lazy && writable {
                self.store.save(&id, &data).await?;
                response = response.with_added_header("Set-Cookie", &session_cookie(&id, secure));
            } else {
                response = response.without_header("X-CSRF-Token");
            }
        } else if !is_media {
            if writable {
                self.store.save(&id, &data).await?;
            }
            if send_cookie {
                response = response.with_added_header("Set-Cookie", &session_cookie(&id, secure));
            }
        }
        drop(guard);
        Ok(response)
    }
}

fn session_cookie(id: &str, secure: bool) -> String {
    format!("{COOKIE}={id}; path=/{}; HttpOnly; SameSite=Lax", if secure { "; secure" } else { "" })
}

/// `LazySession::decide`: a lazily started session is kept when it holds
/// anything besides the CSRF token, or when the page embeds that token.
fn substantive_session(data: &Object) -> bool {
    data.iter().any(|(key, value)| {
        key != "csrf"
            && !matches!(value, Value::Null | Value::Bool(false))
            && value != &Value::String(String::new())
            && value != &Value::Array(vec![])
            && value != &Value::Object(Default::default())
    })
}

fn lazy_keep(data: &Object, response: &Response) -> bool {
    if substantive_session(data) {
        return true;
    }
    let content_type = response.header_line("Content-Type");
    let kind = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let scannable = kind.is_empty()
        || kind.starts_with("text/")
        || ["application/json", "application/javascript", "application/xhtml+xml", "application/manifest+json"]
            .contains(&kind.as_str());
    let encoding = response.header_line("Content-Encoding").trim().to_ascii_lowercase();
    if scannable && !encoding.is_empty() && encoding != "identity" {
        // ponytail: compressed bodies are not decoded; PHP decodes gzip/deflate/br. Compression runs inside this middleware only when enabled.
        return true;
    }
    let Some(Value::String(token)) = data.get("csrf") else { return false };
    if token.is_empty() || !scannable {
        return false;
    }
    let body = response.body().as_bytes().unwrap_or_default();
    body.windows(token.len()).any(|w| w == token.as_bytes())
}

/// The request's session (empty and unsaved if none was started).
pub fn of(req: &Request) -> Session {
    req.extensions().get::<Session>().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-10
    #[test]
    fn shared_html_requires_an_unmodified_lazy_session() {
        let session = Session::default();
        assert!(!session.can_share_anonymous());
        session.state().lazy = true;
        session.set("csrf", "token");
        assert!(session.can_share_anonymous());
        session.set("flash", serde_json::json!([{"message": "personal"}]));
        assert!(!session.can_share_anonymous());
        session.remove("flash");
        session.regenerate();
        assert!(!session.can_share_anonymous());
    }

    // SPEC: CIM-9
    #[test]
    fn lazy_sessions_are_kept_only_when_needed() {
        let mut data = Object::new();
        data.insert("csrf".into(), "abc123".into());
        data.insert("flash".into(), Value::Array(vec![]));
        let page = |body: &str| Response::new().with_header("Content-Type", "text/html").with_body(body.to_owned());
        assert!(!lazy_keep(&data, &page("<p>no token</p>")));
        assert!(lazy_keep(&data, &page("<input value=\"abc123\">")));
        let image = Response::new().with_header("Content-Type", "image/png").with_body("abc123");
        assert!(!lazy_keep(&data, &image));
        data.insert("nsfw_confirmed_global".into(), true.into());
        assert!(lazy_keep(&data, &page("")));
    }

    // SPEC: CIM-9
    #[test]
    fn strict_mode_rejects_foreign_ids() {
        assert!(valid_id(&new_id()));
        assert_eq!(new_id().len(), 32);
        assert!(!valid_id("../../etc/passwd"));
        assert!(!valid_id("short"));
    }
}
