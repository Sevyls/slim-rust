//! Request infrastructure every Cimaise route shares: `ClientIp`,
//! `CookieHelper`, `RequestRoute`, `TrustedProxyMiddleware`,
//! `SecurityHeadersMiddleware`, `FlashMiddleware`, `CsrfMiddleware`,
//! `setcookie()` headers and the `BaseController` response helpers.

use crate::session;
use serde_json::Value;
use slim::middleware::{Middleware, Next};
use slim::{Request, Response};
use std::net::IpAddr;

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    // ponytail: getrandom failing is unrecoverable for a web app (PHP's random_bytes throws too).
    getrandom::fill(&mut buf).expect("system random source");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `RequestRoute::isAdmin`.
pub fn is_admin_path(path: &str) -> bool {
    path == "/admin" || path.starts_with("/admin/") || path == "/admin-login"
}

/// `CookieHelper::isHttps`, after `TrustedProxyMiddleware` ran.
#[derive(Clone, Copy)]
struct Https(bool);

pub fn is_https(req: &Request) -> bool {
    if let Some(Https(https)) = req.extensions().get::<Https>() {
        return *https;
    }
    req.uri().scheme_str() == Some("https") || req.uri().port_u16() == Some(443) || forwarded_https(req)
}

fn forwarded_https(req: &Request) -> bool {
    let forwarded = req.header_line("X-Forwarded-Proto");
    !forwarded.is_empty()
        && req.remote_addr().is_some_and(|a| is_trusted_proxy(&a.ip().to_string()))
        && forwarded.rsplit(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https")
}

/// `ClientIp::isTrustedProxy`: `TRUSTED_PROXIES` addresses and CIDR ranges.
pub fn is_trusted_proxy(ip: &str) -> bool {
    let env = crate::env::global();
    let raw = env.get("TRUSTED_PROXIES").unwrap_or_default();
    let Ok(addr) = ip.parse::<IpAddr>() else { return false };
    raw.split(',').map(str::trim).filter(|e| !e.is_empty()).any(|entry| {
        if entry == "*" {
            return env.get("APP_ENV").as_deref() == Some("development");
        }
        cidr_contains(entry, addr)
    })
}

fn cidr_contains(entry: &str, addr: IpAddr) -> bool {
    let (net, bits) = match entry.split_once('/') {
        Some((net, bits)) => (net, Some(bits)),
        None => (entry, None),
    };
    let Ok(net) = net.parse::<IpAddr>() else { return false };
    let (a, n): (Vec<u8>, Vec<u8>) = match (addr, net) {
        (IpAddr::V4(a), IpAddr::V4(n)) => (a.octets().to_vec(), n.octets().to_vec()),
        (IpAddr::V6(a), IpAddr::V6(n)) => (a.octets().to_vec(), n.octets().to_vec()),
        _ => return false,
    };
    let Some(bits) = bits else { return a == n };
    let Ok(bits) = bits.parse::<usize>() else { return false };
    if bits > a.len() * 8 {
        return false;
    }
    let (bytes, rem) = (bits / 8, bits % 8);
    a[..bytes] == n[..bytes] && (rem == 0 || ((a[bytes] ^ n[bytes]) & (0xFFu8 << (8 - rem))) == 0)
}

/// `ClientIp::resolve`.
pub fn client_ip(req: &Request) -> String {
    let Some(remote) = req.remote_addr().map(|a| a.ip().to_string()) else {
        return "unknown".into();
    };
    if !is_trusted_proxy(&remote) {
        return remote;
    }
    let forwarded = req.header_line("X-Forwarded-For");
    if forwarded.is_empty() {
        let real = req.header_line("X-Real-IP").trim().to_owned();
        if crate::env::global().get("TRUST_X_REAL_IP").as_deref() == Some("1")
            && real.parse::<IpAddr>().is_ok()
            && !is_trusted_proxy(&real)
        {
            return real;
        }
        return remote;
    }
    for hop in forwarded.split(',').map(str::trim).rev() {
        if hop.parse::<IpAddr>().is_err() {
            break;
        }
        if !is_trusted_proxy(hop) {
            return hop.to_owned();
        }
    }
    remote
}

/// `TrustedProxyMiddleware`: forwarded scheme, host and port from a trusted proxy.
pub struct TrustedProxy;

impl Middleware for TrustedProxy {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        let trusted = req.remote_addr().is_some_and(|a| is_trusted_proxy(&a.ip().to_string()));
        let mut https = req.uri().scheme_str() == Some("https") || req.uri().port_u16() == Some(443);
        if trusted {
            let nearest = |name: &str| req.header_line(name).rsplit(',').next().unwrap_or("").trim().to_owned();
            let proto = nearest("X-Forwarded-Proto").to_ascii_lowercase();
            let host = nearest("X-Forwarded-Host");
            let mut port = nearest("X-Forwarded-Port");
            let mut parts = req.uri().clone().into_parts();
            let mut scheme = parts.scheme.as_ref().map_or("http", |s| s.as_str()).to_owned();
            if proto == "https" || proto == "http" {
                scheme = proto.clone();
                https = proto == "https";
            }
            let mut authority = parts.authority.as_ref().map(|a| a.host().to_owned()).unwrap_or_else(|| {
                req.header_line("Host").split(':').next().unwrap_or("").to_owned()
            });
            if !host.is_empty() {
                let (host_only, embedded) = match host.rsplit_once(':') {
                    Some((h, p)) if host.matches(':').count() == 1 && p.bytes().all(|b| b.is_ascii_digit()) => {
                        (h.to_owned(), Some(p.to_owned()))
                    }
                    _ => (host.clone(), None),
                };
                if !host_only.is_empty()
                    && host_only.len() <= 255
                    && host_only.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                {
                    authority = host_only;
                    if port.is_empty() {
                        port = embedded.unwrap_or_default();
                    }
                }
            }
            if let Ok(p) = port.parse::<u16>().map_err(|_| ()).and_then(|p| if p >= 1 { Ok(p) } else { Err(()) }) {
                let default = (scheme == "https" && p == 443) || (scheme == "http" && p == 80);
                if !default {
                    authority = format!("{authority}:{p}");
                }
            }
            if let (Ok(s), Ok(a)) = (scheme.parse(), authority.parse()) {
                parts.scheme = Some(s);
                parts.authority = Some(a);
                if parts.path_and_query.is_none() {
                    parts.path_and_query = Some("/".parse().expect("static path"));
                }
                if let Ok(uri) = slim::Uri::from_parts(parts) {
                    req = req.with_uri(uri);
                }
            }
        } else {
            https = https || forwarded_https(&req);
        }
        req.extensions_mut().insert(Https(https));
        next.handle(req).await
    }
}

/// The request's CSP nonce (`$request->getAttribute('csp_nonce')`).
#[derive(Clone)]
pub struct Nonce(pub String);

pub fn nonce(req: &Request) -> String {
    req.extensions().get::<Nonce>().map(|n| n.0.clone()).unwrap_or_default()
}

/// `SecurityHeadersMiddleware`.
pub struct SecurityHeaders;

impl Middleware for SecurityHeaders {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        use base64::Engine as _;
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| slim::Error::msg(e.to_string()))?;
        let nonce = base64::engine::general_purpose::STANDARD.encode(bytes);
        req.extensions_mut().insert(Nonce(nonce.clone()));
        let path = req.uri().path().to_owned();
        let https = is_https(&req);
        let response = next.handle(req).await?;
        let csp = if path.starts_with("/admin") || path.starts_with("/cimaise/admin") {
            "upgrade-insecure-requests; default-src 'self'; img-src 'self' data: blob:; \
             script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; \
             font-src 'self' data:; connect-src 'self'; frame-src 'self'; \
             object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
                .to_owned()
        } else {
            format!(
                "upgrade-insecure-requests; default-src 'self'; img-src 'self' data: blob: https:; \
                 script-src 'self' 'nonce-{nonce}' https://www.google.com/recaptcha/ https://www.gstatic.com/recaptcha/ \
                 https://www.googletagmanager.com https://www.google-analytics.com; style-src 'self' 'unsafe-inline'; \
                 font-src 'self' data:; connect-src 'self' https://www.google-analytics.com https://*.google-analytics.com \
                 https://*.analytics.google.com https://www.googletagmanager.com; \
                 frame-src https://www.google.com/recaptcha/ https://recaptcha.google.com/recaptcha/; \
                 object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
            )
        };
        let mut response = response
            .with_header("X-Content-Type-Options", "nosniff")
            .with_header("X-Frame-Options", "DENY")
            .with_header("X-XSS-Protection", "1; mode=block")
            .with_header("Referrer-Policy", "strict-origin-when-cross-origin")
            .with_header(
                "Permissions-Policy",
                "geolocation=(), microphone=(), camera=(), payment=(), usb=(), accelerometer=(), gyroscope=(), magnetometer=(), midi=(), fullscreen=(self)",
            )
            .with_header("Cross-Origin-Opener-Policy", "same-origin")
            .with_header("X-Permitted-Cross-Domain-Policies", "none");
        let noindex = crate::env::global().get("CIMAISE_NOINDEX").unwrap_or_default().to_ascii_lowercase();
        if !["", "0", "false", "off", "no"].contains(&noindex.as_str()) {
            response = response.with_header("X-Robots-Tag", "noindex, nofollow");
        }
        response = if response.status_code() == 304 {
            response.without_header("Content-Security-Policy")
        } else {
            response.with_header("Content-Security-Policy", &csp)
        };
        if https {
            response = response.with_header("Strict-Transport-Security", "max-age=31536000; includeSubDomains");
        }
        Ok(response)
    }
}

/// The Twig globals `FlashMiddleware` takes from the session before the route runs.
#[derive(Clone, Default)]
pub struct SessionGlobals {
    pub flash: Value,
    pub csrf: String,
    pub admin_logged_in: bool,
    pub admin_name: String,
    pub view_as_guest: bool,
}

/// Where `Flash` leaves the [`SessionGlobals`] for error pages rendered outside it.
#[derive(Clone, Default)]
pub struct GlobalsSlot(std::sync::Arc<std::sync::Mutex<Option<SessionGlobals>>>);

impl GlobalsSlot {
    pub fn take(&self) -> Option<SessionGlobals> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// `FlashMiddleware`.
pub struct Flash;

impl Middleware for Flash {
    async fn process(&self, mut req: Request, next: Next) -> slim::Result<Response> {
        let session = session::of(&req);
        let flash = match session.remove("flash") {
            v @ (Value::Array(_) | Value::Object(_)) => v,
            _ => Value::Array(vec![]),
        };
        let globals = SessionGlobals {
            flash,
            csrf: crate::page::text(&session.get("csrf")),
            admin_logged_in: !crate::page::empty(Some(&session.get("admin_id"))),
            admin_name: crate::page::text(&session.get("admin_name")),
            view_as_guest: !crate::page::empty(Some(&session.get("view_as_guest"))),
        };
        if let Some(slot) = req.extensions().get::<GlobalsSlot>() {
            *slot.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(globals.clone());
        }
        req.extensions_mut().insert(globals);
        next.handle(req).await
    }
}

/// `CsrfMiddleware`.
pub struct Csrf;

impl Middleware for Csrf {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let session = session::of(&req);
        if !session.get("csrf").is_string() {
            session.set("csrf", random_hex(32));
        }
        let method = req.method().as_str().to_ascii_uppercase();
        let path = req.uri().path();
        let exempt = (path.starts_with("/install/") && method == "POST")
            || (path == "/api/analytics/track" && method == "POST");
        if !exempt && matches!(method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE") {
            let token = match form_body(&req).and_then(|_| req.parsed_body_param("csrf")) {
                Some(v) => v.clone(),
                None => Value::String(req.header_line("X-CSRF-Token")),
            };
            let valid = matches!((&token, session.get("csrf")), (Value::String(t), Value::String(s)) if constant_eq(t, &s));
            if !valid {
                let response = Response::new().with_status(400);
                if req.header_line("Accept").to_ascii_lowercase().contains("application/json") {
                    return Ok(response
                        .with_header("Content-Type", "application/json")
                        .with_body(r#"{"ok":false,"error":"Invalid CSRF token"}"#));
                }
                return Ok(response.with_body("Invalid CSRF token"));
            }
        }
        let response = next.handle(req).await?;
        let is_image = response.header_line("Content-Type").starts_with("image/");
        match session.get("csrf") {
            Value::String(token) if !is_image => Ok(response.with_header("X-CSRF-Token", &token)),
            _ => Ok(response),
        }
    }
}

/// The parsed body as `$_POST` holds it: only form-encoded and multipart requests.
pub fn form_body(req: &Request) -> Option<&Value> {
    let kind = req.header_line("Content-Type").to_ascii_lowercase();
    let form = kind.starts_with("application/x-www-form-urlencoded") || kind.starts_with("multipart/form-data");
    if form { req.parsed_body() } else { None }
}

/// `hash_equals`.
pub fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// PHP's default `text/html; charset=UTF-8` for responses without a Content-Type.
pub struct DefaultContentType;

impl Middleware for DefaultContentType {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let response = next.handle(req).await?;
        if response.has_header("Content-Type") || response.status_code() == 304 {
            return Ok(response);
        }
        Ok(response.with_header("Content-Type", "text/html; charset=UTF-8"))
    }
}

/// `setcookie($name, $value, ['expires' => $expires, 'path' => '/', 'secure' => ..., 'httponly' => true, 'samesite' => 'Lax'])`.
pub fn set_cookie(name: &str, value: &str, expires: i64, secure: bool) -> String {
    let mut out = String::from(name);
    if value.is_empty() {
        out.push_str("=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0");
    } else {
        out.push('=');
        out.push_str(&urlencode(value));
        if expires > 0 {
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(expires as u64);
            out.push_str(&format!(
                "; expires={}; Max-Age={}",
                httpdate::fmt_http_date(at),
                (expires - now()).max(0)
            ));
        }
    }
    out.push_str("; path=/");
    if secure {
        out.push_str("; secure");
    }
    out.push_str("; HttpOnly; SameSite=Lax");
    out
}

/// PHP `urlencode()`.
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `BaseController::redirect`: the base path plus `SafeRedirect::path`.
pub fn redirect_path(base_path: &str, target: &str) -> String {
    let cleaned: String = target.chars().filter(|c| !c.is_control()).collect::<String>().replace('\\', "/");
    let lower = cleaned.to_ascii_lowercase();
    let scheme = lower.find(':').is_some_and(|i| {
        i > 0
            && lower.as_bytes()[0].is_ascii_alphabetic()
            && lower[..i].bytes().all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
    });
    if scheme {
        return format!("{base_path}/");
    }
    format!("{base_path}/{}", cleaned.trim_start_matches('/'))
}

/// A 302 to `location`.
pub fn found(location: &str) -> Response {
    Response::new().with_status(302).with_header("Location", location)
}

/// `BaseController::safeReferer`: the Referer when it is this host over http(s).
pub fn safe_referer(req: &Request, base_path: &str, fallback: &str) -> String {
    let referer = req.header_line("Referer");
    if referer.is_empty() {
        return redirect_path(base_path, fallback);
    }
    let server = req.header_line("Host");
    let server = match server.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) => h.to_owned(),
        _ => server,
    };
    if let Ok(uri) = referer.parse::<slim::Uri>() {
        let scheme_ok = matches!(uri.scheme_str().map(str::to_ascii_lowercase).as_deref(), Some("http" | "https"));
        if scheme_ok && !server.is_empty() && uri.host().is_some_and(|h| h.eq_ignore_ascii_case(&server)) {
            return referer;
        }
    }
    redirect_path(base_path, fallback)
}

/// `BaseController::isAjaxRequest`.
pub fn is_ajax(req: &Request) -> bool {
    req.header_line("X-Requested-With").to_ascii_lowercase().contains("xmlhttprequest")
        || req.header_line("Accept").to_ascii_lowercase().contains("application/json")
}

/// `BaseController::jsonResponse` (JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE).
pub fn json(value: &Value, status: u16) -> Response {
    use crate::twig::json_flags::{UNESCAPED_SLASHES, UNESCAPED_UNICODE};
    Response::new()
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_body(crate::twig::json_encode(value, UNESCAPED_SLASHES | UNESCAPED_UNICODE))
}

/// A form field as PHP's `(string) ($data[$key] ?? '')`.
pub fn form(req: &Request, key: &str) -> String {
    req.parsed_body_param(key).map(crate::page::text).unwrap_or_default()
}

/// `!empty($data[$key])`.
pub fn form_flag(req: &Request, key: &str) -> bool {
    !crate::page::empty(req.parsed_body_param(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-9
    #[test]
    fn matches_trusted_proxy_ranges() {
        assert!(cidr_contains("10.0.0.0/8", "10.2.3.4".parse().unwrap()));
        assert!(!cidr_contains("10.0.0.0/8", "11.2.3.4".parse().unwrap()));
        assert!(cidr_contains("192.168.1.128/25", "192.168.1.200".parse().unwrap()));
        assert!(!cidr_contains("192.168.1.128/25", "192.168.1.100".parse().unwrap()));
        assert!(!cidr_contains("10.0.0.0/33", "10.0.0.1".parse().unwrap()));
        assert!(cidr_contains("::1", "::1".parse().unwrap()));
        assert!(!cidr_contains("::1", "127.0.0.1".parse().unwrap()));
    }

    // SPEC: CIM-9
    #[test]
    fn redirects_stay_on_site() {
        assert_eq!(redirect_path("", "/admin"), "/admin");
        assert_eq!(redirect_path("/sub", "admin/albums"), "/sub/admin/albums");
        assert_eq!(redirect_path("", "javascript:alert(1)"), "/");
        assert_eq!(redirect_path("", "//evil.test/x"), "/evil.test/x");
        assert_eq!(redirect_path("", "\\\\evil.test"), "/evil.test");
    }

    // SPEC: CIM-9
    #[test]
    fn writes_cookies_like_setcookie() {
        assert_eq!(
            set_cookie("remember_token", "", 1, false),
            "remember_token=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0; path=/; HttpOnly; SameSite=Lax"
        );
        assert!(set_cookie("a", "b c", now() + 60, true).starts_with("a=b+c; expires="));
        assert!(set_cookie("a", "b", now() + 60, true).ends_with("; Max-Age=60; path=/; secure; HttpOnly; SameSite=Lax"));
    }
}
