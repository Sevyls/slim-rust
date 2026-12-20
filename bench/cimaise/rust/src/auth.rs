//! `AdminSession`, `AuthMiddleware`, `Admin\AuthController` and the access
//! helpers of `BaseController` (album passwords, NSFW consent).

use crate::db::Object;
use crate::page::{self, Site, field, id};
use crate::params;
use crate::session::{self, Session};
use crate::web::{self, constant_eq, found, form, form_flag, redirect_path, safe_referer};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use slim::middleware::{Middleware, Next};
use slim::{Request, Response, RouteArgs};
use std::sync::Arc;

const FINGERPRINT_KEY: &str = "admin_pw_fp";
const VERIFIED_AT: &str = "admin_verified_at";
const FORCE_VERIFY: &str = "force_admin_verify";
const REMEMBER_SECONDS: i64 = 30 * 24 * 60 * 60;
const ALBUM_ACCESS_WINDOW: i64 = 86_400;
const NSFW_COOKIE_SECONDS: i64 = 2_592_000;

fn sha256_hex(s: &str) -> String {
    Sha256::digest(s).iter().map(|b| format!("{b:02x}")).collect()
}

/// `AdminSession::fingerprint`.
pub fn fingerprint(password_hash: &str) -> String {
    sha256_hex(&format!("cimaise-admin-session|{password_hash}"))[..32].to_owned()
}

/// `AdminSession::bind`.
pub fn bind(session: &Session, password_hash: &str) {
    session.set(FINGERPRINT_KEY, fingerprint(password_hash));
}

/// `AdminSession::rowAuthorises`.
pub fn row_authorises(session: &Session, user: Option<&Object>) -> bool {
    let Some(user) = user else { return false };
    if page::empty(user.get("is_active")) || field(user, "role") != "admin" {
        return false;
    }
    match session.get(FINGERPRINT_KEY) {
        Value::String(bound) => constant_eq(&fingerprint(&field(user, "password_hash")), &bound),
        _ => false,
    }
}

/// `AdminSession::isCurrent` (fails closed on database errors).
pub async fn is_current(site: &Site, session: &Session) -> bool {
    let admin = id(&session.get("admin_id"));
    if admin <= 0 {
        return false;
    }
    let user = site
        .db
        .one("SELECT is_active, role, password_hash FROM users WHERE id = ? LIMIT 1", &params![admin])
        .await;
    matches!(user, Ok(u) if row_authorises(session, u.as_ref()))
}

/// `BaseController::isAdmin`.
pub async fn is_admin(site: &Site, session: &Session) -> bool {
    !page::empty(Some(&session.get("admin_id")))
        && page::empty(Some(&session.get("view_as_guest")))
        && is_current(site, session).await
}

/// `AuthMiddleware::invalidateVerification`.
pub fn invalidate_verification(session: &Session) {
    session.remove(VERIFIED_AT);
    session.set(FORCE_VERIFY, true);
}

fn remember_cookie(req: &Request, value: &str) -> String {
    let expires = if value.is_empty() { 0 } else { web::now() + REMEMBER_SECONDS };
    web::set_cookie("remember_token", value, expires, web::is_https(req))
}

fn expires_at(seconds: i64) -> String {
    chrono::Local::now()
        .checked_add_signed(chrono::Duration::seconds(seconds))
        .unwrap_or_else(chrono::Local::now)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

async fn clear_remember_token(site: &Site, user: i64) -> slim::Result<()> {
    if user > 0 {
        site.db
            .exec("UPDATE users SET remember_token = NULL, remember_token_expires_at = NULL WHERE id = ?", &params![user])
            .await?;
    }
    Ok(())
}

/// `AuthMiddleware`.
pub struct Auth(pub Arc<Site>);

impl Middleware for Auth {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let site = &*self.0;
        let session = session::of(&req);
        let path = page::relative_path(site, &req);
        let login = format!("{}/admin/login", site.base_path);
        if path == "/admin/login" {
            return next.handle(req).await;
        }
        let logged_in = !page::empty(Some(&session.get("admin_id")));
        if path == "/admin/logout" {
            return if logged_in { next.handle(req).await } else { Ok(found(&login)) };
        }
        if !logged_in {
            // Like the reference, a remember-me login still answers with the login redirect.
            let cookie = try_remember_login(site, &session, &req).await?;
            let response = found(&login);
            return Ok(match cookie {
                Some(c) => response.with_added_header("Set-Cookie", &c),
                None => response,
            });
        }
        let now = web::now();
        let force = !page::empty(Some(&session.remove(FORCE_VERIFY)));
        let verified = session.get(VERIFIED_AT);
        let fresh = !force && !verified.is_null() && now - id(&verified) < 15;
        if !fresh {
            let user = site
                .db
                .one(
                    "SELECT id, email, role, is_active, first_name, last_name, password_hash FROM users WHERE id = ? LIMIT 1",
                    &params![&session.get("admin_id")],
                )
                .await?;
            if !row_authorises(&session, user.as_ref()) {
                clear_remember_token(site, id(&session.get("admin_id"))).await?;
                session.destroy();
                return Ok(found(&login).with_added_header("Set-Cookie", &remember_cookie(&req, "")));
            }
            let user = user.unwrap_or_default();
            session.set("admin_email", user.get("email").cloned().unwrap_or(Value::Null));
            session.set("admin_name", format!("{} {}", field(&user, "first_name"), field(&user, "last_name")).trim().to_owned());
            session.set("admin_role", user.get("role").cloned().unwrap_or(Value::Null));
            session.set(VERIFIED_AT, now);
        }
        // ponytail: PHP drains due image jobs after the response on PHP-FPM; the job worker (M5) runs them here instead.
        next.handle(req).await
    }
}

/// `AuthMiddleware::tryRememberLogin`; returns the cookie to send, if any.
async fn try_remember_login(site: &Site, session: &Session, req: &Request) -> slim::Result<Option<String>> {
    let Some(raw) = req.cookie_param("remember_token").filter(|t| !t.is_empty()) else { return Ok(None) };
    let hashed = sha256_hex(raw);
    let users = site
        .db
        .all(
            "SELECT id, email, role, is_active, first_name, last_name, password_hash, remember_token, remember_token_expires_at
             FROM users WHERE remember_token IS NOT NULL AND remember_token_expires_at > ? AND is_active = 1 AND role = ?",
            &params![expires_at(0), "admin"],
        )
        .await?;
    let Some(user) = users.into_iter().find(|u| constant_eq(&field(u, "remember_token"), &hashed)) else {
        return Ok(Some(remember_cookie(req, "")));
    };
    let token = web::random_hex(32);
    let rotated = site
        .db
        .exec(
            "UPDATE users SET remember_token = ?, remember_token_expires_at = ?
             WHERE id = ? AND remember_token = ? AND password_hash = ? AND is_active = 1",
            &params![
                sha256_hex(&token),
                expires_at(REMEMBER_SECONDS),
                id(&user["id"]),
                field(&user, "remember_token"),
                field(&user, "password_hash")
            ],
        )
        .await?;
    if rotated != 1 {
        return Ok(Some(remember_cookie(req, "")));
    }
    session.regenerate();
    sign_in(session, &user);
    session.set("csrf", web::random_hex(32));
    Ok(Some(remember_cookie(req, &token)))
}

fn sign_in(session: &Session, user: &Object) {
    session.set("admin_id", id(&user["id"]));
    session.set("admin_email", user.get("email").cloned().unwrap_or(Value::Null));
    session.set("admin_name", format!("{} {}", field(user, "first_name"), field(user, "last_name")).trim().to_owned());
    session.set("admin_role", user.get("role").cloned().unwrap_or(Value::Null));
    bind(session, &field(user, "password_hash"));
}

/// The translation map of the request's scope.
pub async fn translations(site: &Site, req: &Request) -> slim::Result<Object> {
    let st = crate::settings::load(&site.db).await?;
    let scope = if web::is_admin_path(&page::relative_path(site, req)) {
        crate::i18n::Scope::Admin
    } else {
        crate::i18n::Scope::Frontend
    };
    crate::i18n::all(&site.i18n, &site.db, &st, scope).await
}

async fn trans(site: &Site, req: &Request, key: &str) -> slim::Result<String> {
    Ok(crate::i18n::trans(&translations(site, req).await?, key, &[]))
}

async fn admin_locale(site: &Site) -> String {
    match crate::settings::load(&site.db).await {
        Ok(st) => crate::settings::string(&st, "admin.language", "en"),
        Err(_) => "en".into(),
    }
}

/// GET `/login`, `/admin-login`.
pub async fn to_login(site: &Site, _req: Request, _res: Response, _args: RouteArgs) -> slim::Result<Response> {
    Ok(found(&format!("{}/admin/login", site.base_path)))
}

/// GET `/admin/login`.
pub async fn show_login(site: &Site, req: Request, res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let session = session::of(&req);
    if !session.get("admin_id").is_null() {
        if is_current(site, &session).await {
            return Ok(found(&redirect_path(&site.base_path, "/admin")));
        }
        for key in ["admin_id", "admin_email", "admin_name", "admin_role", FINGERPRINT_KEY] {
            session.remove(key);
        }
    }
    let csrf = session.csrf();
    let flash = match session.remove("flash") {
        Value::Null => json!([]),
        v => v,
    };
    let mut data = Object::new();
    data.insert("csrf".into(), csrf.into());
    data.insert("admin_locale".into(), admin_locale(site).await.into());
    data.insert("session".into(), json!({ "flash": flash }));
    page::view(site, &req, res, "admin/login.twig", data).await
}

async fn login_error(site: &Site, req: &Request, res: Response, key: &str) -> slim::Result<Response> {
    let session = session::of(req);
    let mut data = Object::new();
    data.insert("error".into(), trans(site, req, key).await?.into());
    data.insert("csrf".into(), page::text(&session.get("csrf")).into());
    data.insert("admin_locale".into(), admin_locale(site).await.into());
    Ok(page::view(site, req, res, "admin/login.twig", data).await?.with_header("X-Auth-Result", "failed"))
}

/// POST `/admin/login`.
pub async fn login(site: &Site, req: Request, res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let session = session::of(&req);
    let email = form(&req, "email").trim().to_lowercase();
    let password = form(&req, "password");
    let csrf = form(&req, "csrf");
    let remember = form_flag(&req, "remember_me");
    let stored = session.get("csrf");
    let valid = matches!(&stored, Value::String(s) if constant_eq(s, &csrf));
    if !valid {
        let expired = stored.is_null();
        session.set("csrf", web::random_hex(32));
        if expired {
            session.flash("warning", trans(site, &req, "admin.flash.session_expired").await?);
            return Ok(found(&redirect_path(&site.base_path, "/admin/login")));
        }
        return login_error(site, &req, res, "admin.flash.csrf_invalid").await;
    }
    if email.is_empty() || password.is_empty() {
        return login_error(site, &req, res, "admin.flash.email_password_required").await;
    }
    let user = site
        .db
        .one(
            "SELECT id, email, password_hash, role, is_active, first_name, last_name FROM users WHERE LOWER(email) = ? LIMIT 1",
            &params![&email],
        )
        .await?;
    let Some(user) = user.filter(|u| crate::password::verify(&password, &field(u, "password_hash"))) else {
        return login_error(site, &req, res, "admin.flash.invalid_credentials").await;
    };
    if page::empty(user.get("is_active")) {
        return login_error(site, &req, res, "admin.flash.account_deactivated").await;
    }
    if field(&user, "role") != "admin" {
        return login_error(site, &req, res, "admin.flash.access_denied_admin_only").await;
    }
    let user_id = id(&user["id"]);
    site.db
        .exec(&format!("UPDATE users SET last_login = {} WHERE id = ?", site.db.now()), &params![user_id])
        .await?;
    session.regenerate();
    sign_in(&session, &user);
    // ponytail: the `user_login_success` hook fires once plugins (M6) can listen.
    let mut response = found(&redirect_path(&site.base_path, "/admin")).with_header("X-Auth-Result", "success");
    if remember {
        let token = web::random_hex(32);
        let stored = site
            .db
            .exec(
                "UPDATE users SET remember_token = ?, remember_token_expires_at = ?
                 WHERE id = ? AND password_hash = ? AND is_active = 1 AND role = 'admin'",
                &params![sha256_hex(&token), expires_at(REMEMBER_SECONDS), user_id, field(&user, "password_hash")],
            )
            .await;
        if matches!(stored, Ok(1)) {
            response = response.with_added_header("Set-Cookie", &remember_cookie(&req, &token));
        }
    }
    session.set("csrf", web::random_hex(32));
    Ok(response)
}

/// POST `/admin/logout`.
pub async fn logout(site: &Site, req: Request, _res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let session = session::of(&req);
    let stored = session.get("csrf");
    let csrf = form(&req, "csrf");
    if !matches!(&stored, Value::String(s) if constant_eq(s, &csrf)) {
        session.flash("danger", trans(site, &req, "admin.flash.csrf_invalid").await?);
        return Ok(found(&redirect_path(&site.base_path, "/admin")));
    }
    let mut response = Response::new();
    let user = id(&session.get("admin_id"));
    if user > 0 {
        clear_remember_token(site, user).await?;
        response = response.with_added_header("Set-Cookie", &remember_cookie(&req, ""));
    }
    session.clear();
    let secure = if web::is_https(&req) { "; secure" } else { "" };
    response = response.with_added_header(
        "Set-Cookie",
        &format!("{}=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0; path=/{secure}; HttpOnly", session::COOKIE),
    );
    session.destroy();
    Ok(response
        .with_status(302)
        .with_header("Clear-Site-Data", "\"cache\"")
        .with_header("Location", &redirect_path(&site.base_path, "/admin/login")))
}

async fn back(site: &Site, req: &Request, kind: &str, key: &str) -> slim::Result<Response> {
    session::of(req).flash(kind, trans(site, req, key).await?);
    Ok(found(&safe_referer(req, &site.base_path, "/admin")))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| {
            c.is_ascii_alphabetic() || c.is_whitespace() || "-'.".contains(c) || ('\u{C0}'..='\u{17F}').contains(&c)
        })
}

/// PHP `FILTER_VALIDATE_EMAIL`, close enough for a single admin form.
// ponytail: local@domain with a dotted domain; PHP's regex also rejects some exotic forms.
pub fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else { return false };
    !local.is_empty()
        && local.len() <= 64
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local.chars().all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~.-".contains(c))
        && domain.contains('.')
        && domain.split('.').all(|l| {
            !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// POST `/admin/profile/update`.
pub async fn update_profile(site: &Site, req: Request, _res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let session = session::of(&req);
    if page::empty(Some(&session.get("admin_id"))) {
        return Ok(found(&redirect_path(&site.base_path, "/admin/login")));
    }
    let first = form(&req, "first_name").trim().to_owned();
    let last = form(&req, "last_name").trim().to_owned();
    let email = form(&req, "email").trim().to_owned();
    if !matches!(session.get("csrf"), Value::String(s) if constant_eq(&s, &form(&req, "csrf"))) {
        return back(site, &req, "danger", "admin.flash.csrf_invalid").await;
    }
    if first.is_empty() || last.is_empty() || email.is_empty() {
        return back(site, &req, "danger", "admin.flash.all_fields_required").await;
    }
    if first.len() > 50 || last.len() > 50 {
        return back(site, &req, "danger", "admin.flash.name_max_length").await;
    }
    if !valid_name(&first) || !valid_name(&last) {
        return back(site, &req, "danger", "admin.flash.name_invalid_chars").await;
    }
    if !valid_email(&email) {
        return back(site, &req, "danger", "admin.flash.email_invalid").await;
    }
    let admin = id(&session.get("admin_id"));
    if site.db.one("SELECT id FROM users WHERE email = ? AND id != ?", &params![&email, admin]).await?.is_some() {
        return back(site, &req, "danger", "admin.flash.email_already_used").await;
    }
    let sql = format!("UPDATE users SET first_name = ?, last_name = ?, email = ?, updated_at = {} WHERE id = ?", site.db.now());
    match site.db.exec(&sql, &params![&first, &last, &email, admin]).await {
        Ok(_) => {
            session.set("admin_name", format!("{first} {last}").trim().to_owned());
            session.set("admin_email", email);
            back(site, &req, "success", "admin.flash.profile_updated").await
        }
        Err(e) => {
            tracing_error("AuthController::updateProfile error", &e);
            back(site, &req, "danger", "admin.flash.error_generic").await
        }
    }
}

fn tracing_error(context: &str, error: &dyn std::fmt::Display) {
    eprintln!("{context}: {error}");
}

/// POST `/admin/profile/password`.
pub async fn change_password(site: &Site, req: Request, _res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let session = session::of(&req);
    if page::empty(Some(&session.get("admin_id"))) {
        return Ok(found(&redirect_path(&site.base_path, "/admin/login")));
    }
    let current = form(&req, "current_password");
    let new = form(&req, "new_password");
    let confirm = form(&req, "confirm_password");
    if !matches!(session.get("csrf"), Value::String(s) if constant_eq(&s, &form(&req, "csrf"))) {
        return back(site, &req, "danger", "admin.flash.csrf_invalid").await;
    }
    // ponytail: the `auth_can_change_password` filter applies once plugins (M6) can register one.
    if current.is_empty() || new.is_empty() || confirm.is_empty() {
        return back(site, &req, "danger", "admin.flash.all_fields_required").await;
    }
    if new.len() < 8 {
        return back(site, &req, "danger", "admin.flash.password_min_length").await;
    }
    if new != confirm {
        return back(site, &req, "danger", "admin.flash.passwords_not_match").await;
    }
    let admin = id(&session.get("admin_id"));
    let user = site.db.one("SELECT password_hash FROM users WHERE id = ?", &params![admin]).await?;
    if !user.is_some_and(|u| crate::password::verify(&current, &field(&u, "password_hash"))) {
        return back(site, &req, "danger", "admin.flash.current_password_incorrect").await;
    }
    let hashed = crate::password::hash_argon2id(&new)?;
    let sql = format!(
        "UPDATE users SET password_hash = ?, remember_token = NULL, remember_token_expires_at = NULL, updated_at = {} WHERE id = ?",
        site.db.now()
    );
    match site.db.exec(&sql, &params![&hashed, admin]).await {
        Ok(_) => {
            bind(&session, &hashed);
            invalidate_verification(&session);
            clear_remember_token(site, admin).await?;
            let response = back(site, &req, "success", "admin.flash.password_changed").await?;
            Ok(response.with_added_header("Set-Cookie", &remember_cookie(&req, "")))
        }
        Err(e) => {
            tracing_error("AuthController::changePassword error", &e);
            back(site, &req, "danger", "admin.flash.error_generic").await
        }
    }
}

/// GET `/admin/csrf-token`.
pub async fn csrf_token(_site: &Site, req: Request, res: Response, _args: RouteArgs) -> slim::Result<Response> {
    let token = page::text(&session::of(&req).get("csrf"));
    Ok(res
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "no-store, no-cache, must-revalidate, max-age=0")
        .with_body(crate::twig::json_encode(&json!({ "token": token }), 0)))
}

// ---- BaseController access helpers ----

fn album_fingerprint(password_hash: &str) -> String {
    if password_hash.is_empty() { String::new() } else { sha256_hex(password_hash)[..24].to_owned() }
}

fn nested_remove(session: &Session, outer: &str, key: &str) {
    session.with(|data| {
        if let Some(Value::Object(map)) = data.get_mut(outer) {
            map.shift_remove(key);
        }
    });
}

/// `BaseController::hasAlbumPasswordAccess`.
pub fn has_album_password_access(session: &Session, album: i64, current_hash: Option<&str>) -> bool {
    if album <= 0 {
        return false;
    }
    let key = album.to_string();
    let granted = session.get("album_access").get(&key).and_then(Value::as_i64);
    let Some(granted) = granted else { return false };
    if web::now() - granted >= ALBUM_ACCESS_WINDOW {
        nested_remove(session, "album_access", &key);
        nested_remove(session, "album_access_fp", &key);
        return false;
    }
    if let Some(hash) = current_hash {
        let stored = session.get("album_access_fp").get(&key).cloned().unwrap_or(Value::Null);
        if !stored.is_null() && stored != Value::String(album_fingerprint(hash)) {
            nested_remove(session, "album_access", &key);
            nested_remove(session, "album_access_fp", &key);
            return false;
        }
    }
    true
}

fn nested_set(session: &Session, outer: &str, key: &str, value: Value) {
    session.with(|data| {
        let entry = data.entry(outer.to_owned()).or_insert_with(|| Value::Object(Default::default()));
        if !entry.is_object() {
            *entry = Value::Object(Default::default());
        }
        if let Value::Object(map) = entry {
            map.insert(key.to_owned(), value);
        }
    });
}

/// `BaseController::grantAlbumPasswordAccess`.
pub fn grant_album_password_access(session: &Session, album: i64, password_hash: &str) {
    if album <= 0 {
        return;
    }
    nested_set(session, "album_access", &album.to_string(), web::now().into());
    nested_set(session, "album_access_fp", &album.to_string(), album_fingerprint(password_hash).into());
}

/// `AppSecret::session`.
fn secret() -> Option<String> {
    let secret = crate::env::global().get("SESSION_SECRET")?.trim().to_owned();
    (!secret.is_empty() && secret != "your-session-secret-key-here").then_some(secret)
}

fn hmac_hex(payload: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(payload.as_bytes());
    mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn verify_nsfw_cookie(value: &str) -> bool {
    let Some(secret) = secret() else { return false };
    let parts: Vec<&str> = value.split('|').collect();
    let [flag, timestamp, signature] = parts[..] else { return false };
    if flag != "1" || timestamp.is_empty() || !timestamp.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let age = web::now() - timestamp.parse::<i64>().unwrap_or(i64::MAX);
    if !(0..=NSFW_COOKIE_SECONDS).contains(&age) {
        return false;
    }
    constant_eq(&hmac_hex(&format!("{flag}|{timestamp}"), &secret), signature)
}

/// `BaseController::hasNsfwConsent`.
pub async fn has_nsfw_consent(site: &Site, req: &Request) -> bool {
    let session = session::of(req);
    if is_admin(site, &session).await || !page::empty(Some(&session.get("nsfw_confirmed_global"))) {
        return true;
    }
    if req.cookie_param("nsfw_consent").is_some_and(|v| !v.is_empty() && verify_nsfw_cookie(v)) {
        session.set("nsfw_confirmed_global", true);
        return true;
    }
    false
}

/// `BaseController::hasNsfwAlbumConsent`.
pub async fn has_nsfw_album_consent(site: &Site, req: &Request, album: i64) -> bool {
    if has_nsfw_consent(site, req).await {
        return true;
    }
    album > 0 && session::of(req).get("nsfw_confirmed").get(album.to_string()) == Some(&Value::Bool(true))
}

/// `BaseController::grantNsfwConsent`; returns the consent cookie to send.
pub fn grant_nsfw_consent(req: &Request, album: Option<i64>) -> Option<String> {
    let session = session::of(req);
    session.set("nsfw_confirmed_global", true);
    if let Some(album) = album.filter(|a| *a > 0) {
        nested_set(&session, "nsfw_confirmed", &album.to_string(), true.into());
    }
    let secret = secret()?;
    let payload = format!("1|{}", web::now());
    let value = format!("{payload}|{}", hmac_hex(&payload, &secret));
    Some(web::set_cookie("nsfw_consent", &value, web::now() + NSFW_COOKIE_SECONDS, web::is_https(req)))
}

/// `BaseController::validateAlbumAccess`: `Ok(())` or the gate to show.
pub async fn validate_album_access(
    site: &Site,
    req: &Request,
    album: i64,
    password_protected: bool,
    nsfw: bool,
    variant: Option<&str>,
    password_hash: Option<&str>,
) -> Result<(), &'static str> {
    if is_admin(site, &session::of(req)).await || variant.is_some_and(|v| v.eq_ignore_ascii_case("blur")) {
        return Ok(());
    }
    if password_protected && !has_album_password_access(&session::of(req), album, password_hash) {
        return Err("password");
    }
    if nsfw && !has_nsfw_album_consent(site, req, album).await {
        return Err("nsfw");
    }
    Ok(())
}

/// `BaseController::validateCsrf`.
pub fn validate_csrf(req: &Request) -> bool {
    let token = match req.parsed_body_param("csrf") {
        Some(v) => v.clone(),
        None => Value::String(req.header_line("X-CSRF-Token")),
    };
    matches!((&token, session::of(req).get("csrf")), (Value::String(t), Value::String(s)) if constant_eq(t, &s))
}

fn with_cookie(response: Response, cookie: Option<String>) -> Response {
    match cookie {
        Some(c) => response.with_added_header("Set-Cookie", &c),
        None => response,
    }
}

/// POST `/album/{slug}/unlock`.
pub async fn unlock_album(site: &Site, req: Request, _res: Response, args: RouteArgs) -> slim::Result<Response> {
    let slug = args.get("slug").unwrap_or_default().to_owned();
    let to = |suffix: &str| found(&redirect_path(&site.base_path, &format!("/album/{slug}{suffix}")));
    if !validate_csrf(&req) {
        return Ok(to("?error=1"));
    }
    let album = site
        .db
        .one("SELECT id, password_hash, is_nsfw FROM albums WHERE slug = ? AND is_published = 1", &params![&slug])
        .await?;
    let Some(album) = album.filter(|a| !page::empty(a.get("password_hash"))) else { return Ok(to("")) };
    let password = form(&req, "password");
    let hash = field(&album, "password_hash");
    if password.is_empty() || !crate::password::verify(&password, &hash) {
        return Ok(to("?error=1"));
    }
    let nsfw = !page::empty(album.get("is_nsfw"));
    if nsfw && !form_flag(&req, "nsfw_confirmed") {
        return Ok(to("?error=nsfw"));
    }
    let session = session::of(&req);
    session.regenerate();
    let album_id = id(&album["id"]);
    grant_album_password_access(&session, album_id, &hash);
    let cookie = if nsfw { grant_nsfw_consent(&req, Some(album_id)) } else { None };
    // ponytail: the `album_password_unlock` analytics event is recorded once AnalyticsService (M6) is ported.
    Ok(with_cookie(to(""), cookie))
}

/// POST `/album/{slug}/nsfw-confirm`.
pub async fn confirm_nsfw(site: &Site, req: Request, _res: Response, args: RouteArgs) -> slim::Result<Response> {
    let slug = args.get("slug").unwrap_or_default().to_owned();
    let back = found(&redirect_path(&site.base_path, &format!("/album/{slug}")));
    if !validate_csrf(&req) {
        return Ok(back);
    }
    let album = site
        .db
        .one(
            "SELECT id, is_nsfw, password_hash FROM albums WHERE slug = ? AND is_published = 1 AND is_nsfw = 1",
            &params![&slug],
        )
        .await?;
    let Some(album) = album else { return Ok(found(&redirect_path(&site.base_path, "/galleries"))) };
    if !page::empty(album.get("password_hash")) || !form_flag(&req, "nsfw_confirmed") {
        return Ok(back);
    }
    session::of(&req).regenerate();
    let cookie = grant_nsfw_consent(&req, Some(id(&album["id"])));
    Ok(with_cookie(back, cookie))
}

/// POST `/nsfw-global-confirm`, `/nsfw/confirm`.
pub async fn confirm_nsfw_global(_site: &Site, req: Request, res: Response, _args: RouteArgs) -> slim::Result<Response> {
    if !validate_csrf(&req) {
        return Ok(res.with_status(403));
    }
    if !form_flag(&req, "nsfw_confirmed") {
        return Ok(res.with_status(400));
    }
    session::of(&req).regenerate();
    let cookie = grant_nsfw_consent(&req, None);
    Ok(with_cookie(res.with_status(204), cookie))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-9
    #[test]
    fn binds_sessions_to_the_password_hash() {
        let session = Session::default();
        bind(&session, "h1");
        let mut user = Object::new();
        user.insert("is_active".into(), 1.into());
        user.insert("role".into(), "admin".into());
        user.insert("password_hash".into(), "h1".into());
        assert!(row_authorises(&session, Some(&user)));
        user.insert("password_hash".into(), "h2".into());
        assert!(!row_authorises(&session, Some(&user)));
        assert_eq!(fingerprint("x").len(), 32);
    }

    // SPEC: CIM-9
    #[test]
    fn album_grants_are_revoked_when_the_password_changes() {
        let session = Session::default();
        grant_album_password_access(&session, 7, "hash-a");
        assert!(has_album_password_access(&session, 7, Some("hash-a")));
        assert!(has_album_password_access(&session, 7, None));
        assert!(!has_album_password_access(&session, 7, Some("hash-b")));
        assert!(!has_album_password_access(&session, 7, None));
    }

    // SPEC: CIM-9
    #[test]
    fn validates_admin_profile_input() {
        assert!(valid_name("Zoë-Anne O'Neil"));
        assert!(!valid_name("<b>"));
        assert!(valid_email("a.b@example.org"));
        assert!(!valid_email("a@b"));
        assert!(!valid_email("a..b@example.org"));
    }
}
