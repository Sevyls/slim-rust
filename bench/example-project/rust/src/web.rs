//! App state, PHP's per-request globals (session, headers, locale, view attributes), the app's
//! exceptions, responders and the middleware stack of `config/middleware.php`.

use crate::i18n::{self, Translations};
use crate::php;
use serde::Serialize;
use serde_json::{Map, Value, json};
use slim::{HttpError, Next, Request, Response, RouteContext};
use slim_view::View;
use sqlx::MySqlPool;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

pub const APP_NAME: &str = "Slim Example Project";
pub const VERSION: &str = "4.0.2";
pub const MAIN_CONTACT_EMAIL: &str = "slim-example-project@samuel-gfeller.ch";
pub const SENDER_EMAIL: &str = "no-reply@samuel-gfeller.ch";
const SESSION_NAME: &str = "slim-example-project";
const SESSION_LIFETIME: i64 = 18000;

pub struct State {
    pub db: MySqlPool,
    pub tr: Arc<Translations>,
    // ponytail: in-memory sessions (PHP uses files), never evicted; add expiry if it runs for days.
    sessions: Mutex<HashMap<String, SessionData>>,
}

impl State {
    pub fn new(db: MySqlPool, tr: Arc<Translations>) -> Self {
        Self { db, tr, sessions: Mutex::default() }
    }
}

#[derive(Clone, Default)]
pub struct SessionData {
    pub user_id: Option<i64>,
    /// odan/session flash: category → messages, in insertion order.
    flash: Vec<(String, Vec<String>)>,
}

#[derive(Default)]
struct Session {
    started: bool,
    incoming_id: Option<String>,
    id: String,
    data: SessionData,
}

/// What PHP keeps in process globals for one request: `$_SESSION`, `header()`, `setlocale()`,
/// the PhpRenderer attributes and `UserNetworkSessionData`.
pub struct Globals {
    pub state: Arc<State>,
    pub(crate) authz_cache: crate::authz::RequestCache,
    session: Mutex<Session>,
    headers: Mutex<Vec<(&'static str, String)>>,
    locale: Mutex<&'static str>,
    view_attrs: Mutex<Option<Map<String, Value>>>,
    network: Mutex<(Option<i64>, Option<String>, Option<String>)>,
}

pub type G = Arc<Globals>;
const GLOBALS: &str = "php_globals";

pub fn g(req: &Request) -> G {
    req.attribute::<G>(GLOBALS).cloned().expect("ExceptionHandlingMiddleware sets the globals")
}

impl Globals {
    pub fn locale(&self) -> &'static str {
        *self.locale.lock().unwrap()
    }
    /// `LocaleConfigurator::setLanguage`; returns the locale that was set.
    pub fn set_language(&self, requested: Option<&str>) -> &'static str {
        let l = i18n::available_locale(requested);
        *self.locale.lock().unwrap() = l;
        l
    }
    /// `__($msg)`.
    pub fn t(&self, msg: &str) -> String {
        self.state.tr.get(self.locale(), msg).to_string()
    }
    /// `__($msg, ...$args)`.
    pub fn tf(&self, msg: &str, args: &[&str]) -> String {
        self.state.tr.tr(self.locale(), msg, args)
    }

    pub fn user_id(&self) -> Option<i64> {
        self.session.lock().unwrap().data.user_id
    }
    pub fn set_user_id(&self, id: Option<i64>) {
        self.session.lock().unwrap().data.user_id = id;
    }
    pub fn flash(&self, category: &str, msg: impl Into<String>) {
        let mut s = self.session.lock().unwrap();
        match s.data.flash.iter_mut().find(|(c, _)| c == category) {
            Some((_, msgs)) => msgs.push(msg.into()),
            None => s.data.flash.push((category.to_string(), vec![msg.into()])),
        }
    }
    fn take_flash(&self) -> Vec<(String, Vec<String>)> {
        std::mem::take(&mut self.session.lock().unwrap().data.flash)
    }
    /// `session_regenerate_id(true)`.
    pub fn regenerate_session_id(&self) {
        let mut s = self.session.lock().unwrap();
        self.state.sessions.lock().unwrap().remove(&s.id);
        s.id = php::random_hex(16);
    }
    /// `destroy()` + `start()` + `regenerateId()`.
    pub fn reset_session(&self) {
        let mut s = self.session.lock().unwrap();
        self.state.sessions.lock().unwrap().remove(&s.id);
        s.data = SessionData::default();
        s.id = php::random_hex(16);
    }

    /// `UserNetworkSessionData`: (user id, IP, user agent).
    pub fn network(&self) -> (Option<i64>, Option<String>, Option<String>) {
        self.network.lock().unwrap().clone()
    }
    pub fn logged_in_user(&self) -> Option<i64> {
        self.network.lock().unwrap().0
    }
}

// --- Exceptions ----------------------------------------------------------------------------------

pub type Errors = Map<String, Value>;

#[derive(Debug, Clone, PartialEq)]
pub enum Delay {
    Seconds(i64),
    Captcha,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SecurityType {
    UserLogin,
    UserEmail,
    GlobalLogin,
    GlobalEmail,
}

#[derive(Debug)]
pub enum AppError {
    Validation(Errors),
    Forbidden(String),
    InvalidOperation(String),
    /// DomainRecordNotFoundException
    NotFound(String),
    InvalidCredentials(String),
    UnableToLogin(String),
    Security(Delay, SecurityType, String),
    InvalidToken(Option<String>),
    /// \DomainException
    Domain(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Validation(_) => f.write_str("Validation error"),
            AppError::InvalidCredentials(_) => f.write_str("Invalid credentials"),
            AppError::InvalidToken(_) => f.write_str("Not existing, invalid, used or expired token."),
            AppError::Security(_, _, m)
            | AppError::Forbidden(m)
            | AppError::InvalidOperation(m)
            | AppError::NotFound(m)
            | AppError::UnableToLogin(m)
            | AppError::Domain(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AppError {}

pub fn forbidden<T>(msg: &str) -> slim::Result<T> {
    Err(AppError::Forbidden(msg.into()).into())
}

impl AppError {
    /// `SecurityException::getPublicMessage`.
    pub fn public_message(g: &Globals, delay: &Delay, kind: SecurityType) -> String {
        let wait = match delay {
            Delay::Seconds(s) => g.tf("wait %s", &[&format!("<span class=\"throttle-time-span\">{s}</span>s")]),
            Delay::Captcha => g.t("fill out the captcha"),
        };
        match kind {
            SecurityType::UserLogin | SecurityType::UserEmail => {
                g.tf("It looks like you are doing this too much.<br> Please %s and try again.", &[&wait])
            }
            _ => g.t("The site is under a too high request load. \n            <br> Therefore, a general throttling is in place. Please fill out the captcha and try again."),
        }
    }
}

fn app_error(e: &slim::Error) -> Option<&AppError> {
    e.downcast_ref::<AppError>()
}

// --- Responders ----------------------------------------------------------------------------------

/// `JsonResponder::encodeAndAddToResponse`.
pub fn json_response(status: u16, data: &impl Serialize) -> Response {
    let mut res = Response::new().with_status(status).with_header("Content-Type", "application/json");
    res.write(php::json(data));
    res
}

pub fn redirect(url: &str) -> Response {
    Response::new().with_status(302).with_header("Location", url)
}

/// `RedirectHandler::redirectToUrl` with query params.
pub fn redirect_query(url: &str, query: &Value) -> Response {
    let q = slim::php::http_build_query(query);
    if q.is_empty() { redirect(url) } else { redirect(&format!("{url}?{q}")) }
}

pub fn url_for(req: &Request, name: &str, data: &[(&str, &str)], query: &[(&str, &str)]) -> slim::Result<String> {
    req.route_parser().ok_or_else(|| slim::Error::msg("no route parser"))?.url_for(name, data, query)
}

/// Templates that call `$this->setLayout('')`.
const NO_LAYOUT: [&str; 2] = ["authentication/login.html", "authentication/reset-password.html"];

/// PhpRenderer::render: the template, then `layout/layout.html` around it with the same data.
pub fn render(req: &Request, status: u16, template: &str, data: Value) -> slim::Result<Response> {
    let html = page(&View::from_request(req)?, &g(req), template, data)?;
    let mut res = Response::new().with_status(status);
    res.write(html);
    Ok(res)
}

fn page(view: &View, g: &G, template: &str, mut data: Value) -> slim::Result<String> {
    let content = fetch(view, g, template, data.clone())?;
    if NO_LAYOUT.contains(&template) {
        return Ok(content);
    }
    data["content"] = content.into();
    fetch(view, g, "layout/layout.html", data)
}

pub fn fetch(view: &View, g: &G, template: &str, data: Value) -> slim::Result<String> {
    let mut ctx = g.view_attrs.lock().unwrap().clone().unwrap_or_default();
    if let Value::Object(data) = data {
        ctx.extend(data);
    }
    let mut ctx = minijinja::Value::from(minijinja::value::Serde(&ctx));
    let extra = minijinja::context! {
        _locale => g.locale(),
        flash => minijinja::Value::from_object(Flash(g.clone())),
    };
    ctx = minijinja::value::merge_maps([ctx, extra]);
    view.fetch(template, ctx)
}

/// `$flash->all()` for templates: returns and clears the flash messages.
#[derive(Debug)]
struct Flash(G);

impl fmt::Debug for Globals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Globals")
    }
}

impl minijinja::value::Object for Flash {
    fn call_method(
        self: &Arc<Self>,
        _: &mut minijinja::State<'_, '_>,
        method: &str,
        _: &[minijinja::Value],
    ) -> Result<minijinja::Value, minijinja::Error> {
        match method {
            "all" => Ok(minijinja::Value::from(minijinja::value::Serde(self.0.take_flash()))),
            _ => Err(minijinja::Error::from(minijinja::ErrorKind::UnknownMethod)),
        }
    }
}

// --- Middleware ----------------------------------------------------------------------------------

/// slim-error-renderer's ExceptionHandlingMiddleware (prod mode). Outermost, so it also owns PHP's
/// request globals and does what PHP does at shutdown: write the session, send `header()`s.
pub struct ExceptionHandlingMiddleware(pub Arc<State>);

impl slim::Middleware for ExceptionHandlingMiddleware {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let g: G = Arc::new(Globals {
            state: self.0.clone(),
            authz_cache: crate::authz::RequestCache::default(),
            session: Mutex::default(),
            headers: Mutex::default(),
            locale: Mutex::new("en_US"),
            view_attrs: Mutex::default(),
            network: Mutex::default(),
        });
        let view = View::from_request(&req)?;
        let (accept, content_type, method, path) =
            (req.header_line("Accept"), req.header_line("Content-Type"), req.method().clone(), req.uri().path().to_string());
        let res = match next.handle(req.with_attribute(GLOBALS, g.clone())).await {
            Ok(res) => res,
            Err(e) => {
                let (status, message) = match e.http() {
                    Some(h) => (h.status().as_u16(), Some(h.message().to_string())),
                    None => (if matches!(app_error(&e), Some(AppError::Domain(_))) { 400 } else { 500 }, None),
                };
                tracing::error!("{e} Method: {method}, Path: {path}");
                let mut res = Response::new().with_status(status);
                if !accept.contains("text/html") && !content_type.contains("text/html") {
                    let message = message.unwrap_or_else(|| res.reason_phrase().to_string());
                    res = res.with_header("Content-Type", "application/json");
                    res.write(php::json(&json!({ "status": status, "message": message })));
                } else {
                    let subject = php::strip_tags(&message.clone().unwrap_or_default().replace('"', ""));
                    let data = json!({
                        "statusCode": status,
                        "exceptionMessage": message,
                        "errorReportEmailAddress": MAIN_CONTACT_EMAIL,
                        "emailSubject": subject,
                        "css": ["assets/error/prod-error-page.css"],
                        "js": ["assets/error/prod-error-page.js"],
                    });
                    res.write(page(&view, &g, "error/error-page.html", data)?);
                }
                res
            }
        };
        Ok(shutdown(&g, res))
    }
}

/// Session write and the `header()` calls PHP made before Slim emitted the response.
fn shutdown(g: &Globals, mut res: Response) -> Response {
    let s = std::mem::take(&mut *g.session.lock().unwrap());
    if s.started {
        g.state.sessions.lock().unwrap().insert(s.id.clone(), s.data);
        let mut h = g.headers.lock().unwrap();
        h.push(("Expires", "Thu, 19 Nov 1981 08:52:00 GMT".into()));
        h.push(("Cache-Control", "no-store, no-cache, must-revalidate".into()));
        h.push(("Pragma", "no-cache".into()));
        if s.incoming_id.as_deref() != Some(s.id.as_str()) {
            let expires = (chrono::Utc::now() + chrono::Duration::seconds(SESSION_LIFETIME)).format("%a, %d %b %Y %H:%M:%S GMT");
            h.push((
                "Set-Cookie",
                format!("{SESSION_NAME}={}; expires={expires}; Max-Age={SESSION_LIFETIME}; path=/; HttpOnly; SameSite=Lax", s.id),
            ));
        }
    }
    for (name, value) in g.headers.lock().unwrap().drain(..) {
        if name == "Set-Cookie" || !res.has_header(name) {
            res = res.with_added_header(name, &value);
        }
    }
    res
}

/// odan/session's SessionStartMiddleware.
pub async fn session_start(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    {
        let mut s = g.session.lock().unwrap();
        s.started = true;
        s.incoming_id = req.cookie_param(SESSION_NAME).map(str::to_string);
        match s.incoming_id.clone() {
            Some(id) => {
                s.data = g.state.sessions.lock().unwrap().get(&id).cloned().unwrap_or_default();
                s.id = id;
            }
            None => s.id = php::random_hex(16),
        }
    }
    next.handle(req).await
}

pub async fn user_network_session_data(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    let ip = req.remote_addr().map(|a| a.ip().to_string());
    let ua = req.headers().get("User-Agent").and_then(|v| v.to_str().ok()).map(str::to_string);
    *g.network.lock().unwrap() = (g.user_id(), ip, ua);
    next.handle(req).await
}

pub async fn locale(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    let mut locale = match g.user_id() {
        // UserData defaults language to English, so a logged-in user never falls through.
        Some(id) => Some(crate::user::find_user(&g.state.db, id).await?.map_or("en_US".to_string(), |u| u.lang().to_string())),
        None => None,
    };
    if locale.is_none() {
        locale = Some(req.header_line("Accept-Language").split(',').next().unwrap_or("").to_string());
    }
    g.set_language(locale.as_deref());
    next.handle(req).await
}

/// PhpViewMiddleware: the template attributes every page gets.
pub async fn php_view(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    let user_id = g.user_id();
    let route_name = RouteContext::from_request(&req)?.route().and_then(|r| r.name().map(str::to_string));
    let mut attrs = json!({
        "version": VERSION,
        "uri": req.uri().to_string(),
        "basePath": "",
        "currRouteName": route_name,
        "config": { "app_name": APP_NAME, "email": {
            "main_contact_email": MAIN_CONTACT_EMAIL, "main_sender_address": SENDER_EMAIL, "main_sender_name": APP_NAME } },
        "authenticatedUser": user_id,
        "languageCode": i18n::language_code(g.locale()),
    });
    if let Some(id) = user_id {
        attrs["userListAuthorization"] = crate::authz::is_granted_to_read_user(&g, Some(id + 1), false).await?.into();
    }
    let Value::Object(attrs) = attrs else { unreachable!() };
    *g.view_attrs.lock().unwrap() = Some(attrs);
    next.handle(req).await
}

pub async fn validation_exception(req: Request, next: Next) -> slim::Result<Response> {
    match next.handle(req).await {
        Err(e) => match app_error(&e) {
            Some(AppError::Validation(errors)) => Ok(json_response(
                422,
                &json!({ "status": "error", "message": "Validation error", "data": { "errors": errors } }),
            )),
            _ => Err(e),
        },
        ok => ok,
    }
}

pub async fn forbidden_exception(req: Request, next: Next) -> slim::Result<Response> {
    match next.handle(req).await {
        Err(e) => match app_error(&e) {
            Some(AppError::Forbidden(m)) => Ok(json_response(403, &json!({ "status": "error", "message": m }))),
            _ => Err(e),
        },
        ok => ok,
    }
}

pub async fn invalid_operation_exception(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    let path = req.uri().path().to_string();
    match next.handle(req).await {
        Err(e) => match app_error(&e) {
            Some(AppError::InvalidOperation(m)) => {
                let user = g.logged_in_user().map(|u| u.to_string()).unwrap_or_default();
                tracing::info!("Invalid operation from user {user} on {path} with message: {m}");
                Ok(json_response(400, &json!({ "status": "error", "message": m })))
            }
            _ => Err(e),
        },
        ok => ok,
    }
}

/// UserAuthenticationMiddleware (route and group middleware).
pub async fn user_auth(req: Request, next: Next) -> slim::Result<Response> {
    let g = g(&req);
    if let Some(id) = g.user_id() {
        let user = crate::user::find_user(&g.state.db, id).await?;
        if user.and_then(|u| u.status).as_deref() == Some("active") {
            return next.handle(req).await;
        }
        g.reset_session();
    }
    g.flash("info", "Please login to access this page.");
    if req.header_line("Content-Type") == "application/json" {
        return Ok(json_response(401, &json!({ "loginUrl": url_for(&req, "login-page", &[], &[])? })));
    }
    let login = url_for(&req, "login-page", &[], &[("redirect", req.uri().path())])?;
    Ok(redirect(&login))
}

/// The catch-all route: `Route "host/path" not found.`
pub async fn route_not_found(req: Request) -> slim::Result<Response> {
    let host = req.uri().host().unwrap_or("").to_string();
    Err(HttpError::not_found().with_message(format!("Route \"{host}{}\" not found.", req.uri().path())).into())
}

/// `(array)$request->getParsedBody()`.
pub fn body(req: &Request) -> Map<String, Value> {
    match req.parsed_body() {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    }
}

pub fn query(req: &Request) -> Map<String, Value> {
    match req.query_params() {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    }
}

/// Logs like Monolog (`logs/app.log`).
pub fn log_notice(msg: impl fmt::Display) {
    tracing::info!("{msg}");
}

pub fn log_error(msg: impl fmt::Display) {
    tracing::error!("{msg}");
}
