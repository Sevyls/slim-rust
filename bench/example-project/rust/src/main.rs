//! samuelgfeller/slim-example-project rebuilt on slim-rust: same routes, middleware, templates,
//! database and responses as the PHP app in `../php` (the benchmark reference).

mod activity;
mod auth;
mod authz;
mod client;
mod dashboard;
mod db;
mod filter;
mod i18n;
mod note;
mod php;
mod security;
mod user;
mod validation;
mod web;

use minijinja::value::{Rest, ValueKind};
use minijinja::{State as TplState, UndefinedBehavior, Value as TplValue};
use slim::prelude::*;
use slim_view::{View, ViewMiddleware};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions};
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use web::user_auth;

const PHP_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../php");

fn tpl_str(v: &TplValue) -> String {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => String::new(),
        ValueKind::Bool => if v.is_true() { "1".into() } else { String::new() },
        _ => v.to_string(),
    }
}

/// minijinja configured to behave like the PHP templates: `html()`-style escaping, `__()`.
fn view(tr: Arc<i18n::Translations>) -> View {
    let mut view = View::create(concat!(env!("CARGO_MANIFEST_DIR"), "/templates"));
    let env = view.env_mut();
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    env.set_formatter(|out, _state, value| {
        let s = tpl_str(value);
        let s = if value.is_safe() { s } else { slim::php::htmlspecialchars(&s) };
        out.write_str(&s).map_err(|_| minijinja::Error::from(minijinja::ErrorKind::WriteFailure))
    });
    let locale = |state: &TplState| state.lookup("_locale").map(|l| l.to_string()).unwrap_or_else(|| "en_US".into());
    let t = tr.clone();
    env.add_function("__", move |state: &TplState, msg: String, args: Rest<TplValue>| {
        let args: Vec<String> = args.iter().map(tpl_str).collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        TplValue::from_safe_string(t.tr(&locale(state), &msg, &args))
    });
    env.add_function("translations", move |state: &TplState, msgs: Vec<String>| {
        let map: serde_json::Map<String, serde_json::Value> =
            msgs.iter().map(|m| (m.clone(), tr.get(&locale(state), m).into())).collect();
        TplValue::from_safe_string(php::json_default(&map))
    });
    env.add_function("ucfirst", |s: String| php::ucfirst(&s));
    env.add_function("empty", |v: TplValue| match v.kind() {
        ValueKind::Undefined | ValueKind::None => true,
        ValueKind::Seq | ValueKind::Map => v.len() == Some(0),
        ValueKind::Number => v.as_i64() == Some(0),
        _ => { let s = tpl_str(&v); s.is_empty() || s == "0" }
    });
    env.add_filter("html", |v: TplValue| TplValue::from_safe_string(slim::php::htmlspecialchars(&tpl_str(&v))));
    view
}

/// nginx's `try_files $uri`: serves files from `php/public` before the app sees the request.
async fn static_files(req: Request, next: Next) -> slim::Result<Response> {
    let rel = Path::new(req.uri().path().trim_start_matches('/'));
    if req.method() == "GET" && rel.components().all(|c| matches!(c, Component::Normal(_))) && !rel.as_os_str().is_empty() {
        let file: PathBuf = Path::new(PHP_DIR).join("public").join(rel);
        if file.is_file() && file.extension().is_none_or(|e| e != "php") {
            return Ok(Response::new().with_file(&file).await?);
        }
    }
    next.handle(req).await
}

#[tokio::main]
async fn main() -> slim::Result<()> {
    let logs = Path::new(env!("CARGO_MANIFEST_DIR")).join("logs");
    std::fs::create_dir_all(&logs)?;
    let log = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("app.log"))?;
    tracing_subscriber::fmt().with_writer(std::sync::Mutex::new(log)).with_ansi(false).init();

    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "mysql://root@127.0.0.1:3306/slim_example_project".into());
    // Like the PHP app: utf8mb4_unicode_ci and the server's time zone (sqlx defaults to UTC).
    let opts = MySqlConnectOptions::from_str(&url)?.charset("utf8mb4").collation("utf8mb4_unicode_ci").timezone(None);
    let pool_size = std::env::var("DB_POOL").ok().and_then(|p| p.parse().ok()).unwrap_or(32);
    let db = MySqlPoolOptions::new().max_connections(pool_size).connect_with(opts).await?;
    let tr = Arc::new(i18n::Translations::load(&Path::new(PHP_DIR).join("resources/translations"))?);
    let state = Arc::new(web::State::new(db, tr.clone()));

    let mut app = App::new();
    app.redirect("/hello[/{name}]", "/", 301).set_name("hello-page");
    app.get("/login", auth::login_page).set_name("login-page");
    app.post("/login", auth::login_submit).set_name("login-submit");
    app.get("/logout", auth::logout).set_name("logout");
    app.get("/", dashboard::page).set_name("home-page").add(user_auth);
    app.put("/dashboard-toggle-panel", dashboard::toggle_panel).set_name("dashboard-toggle-panel");
    app.get("/register-verification", auth::register_verify).set_name("register-verification");
    app.get("/unlock-account", auth::unlock_account).set_name("account-unlock-verification");
    app.post("/password-forgotten", auth::password_forgotten).set_name("password-forgotten-email-submit");
    app.get("/reset-password", auth::reset_page).set_name("password-reset-page");
    app.post("/reset-password", auth::reset_submit).set_name("password-reset-submit");
    app.put("/change-password/{user_id:[0-9]+}", auth::change_password).set_name("change-password-submit").add(user_auth);
    app.get("/translate", dashboard::translate).set_name("translate");
    app.group("/users", |g| {
        g.get("/list", user::list_page).set_name("user-list-page");
        g.get("", user::fetch_list).set_name("user-list");
        g.get("/dropdown-options", user::dropdown_options).set_name("user-create-dropdown");
        g.get("/activity", activity::fetch_list).set_name("user-get-activity");
        g.post("", user::create).set_name("user-create-submit");
        g.get("/{user_id:[0-9]+}", user::read_page).set_name("user-read-page");
        g.put("/{user_id:[0-9]+}", user::update).set_name("user-update-submit");
        g.delete("/{user_id:[0-9]+}", user::delete).set_name("user-delete-submit");
    })
    .add(user_auth);
    app.get("/profile", user::read_page).set_name("profile-page").add(user_auth);
    app.group("/clients", |g| {
        g.get("/{client_id:[0-9]+}", client::read_page).set_name("client-read-page");
        g.get("", client::fetch_list).set_name("client-list");
        g.get("/dropdown-options", client::dropdown_options).set_name("client-create-dropdown");
        g.post("", client::create).set_name("client-create-submit");
        g.put("/{client_id:[0-9]+}", client::update).set_name("client-update-submit");
        g.delete("/{client_id:[0-9]+}", client::delete).set_name("client-delete-submit");
    })
    .add(user_auth);
    app.get("/clients/list", client::list_page).set_name("client-list-page").add(user_auth);
    app.group("/notes", |g| {
        g.get("", note::fetch_list).set_name("note-list");
        g.get("/{note_id:[0-9]+}", note::read_page).set_name("note-read-page");
        g.post("", note::create).set_name("note-create-submit");
        g.put("/{note_id:[0-9]+}", note::update).set_name("note-update-submit");
        g.delete("/{note_id:[0-9]+}", note::delete).set_name("note-delete-submit");
    })
    .add(user_auth);
    app.group("/api", |g| {
        g.options("/{routes:.+}", |res: Response| async move { res });
        g.post("/clients", client::api_create).set_name("api-client-create-submit");
    })
    .add(client::cors);
    app.map(&["GET", "POST", "PUT", "DELETE", "PATCH"], "/{routes:.+}", web::route_not_found);

    // config/middleware.php, in the same add order (the last added runs first).
    app.add_body_parsing_middleware();
    app.add(web::php_view);
    app.add(web::locale);
    app.add(web::user_network_session_data);
    app.add(web::session_start);
    app.add_routing_middleware();
    app.add(web::validation_exception);
    app.add(web::forbidden_exception);
    app.add(web::invalid_operation_exception);
    app.add(web::ExceptionHandlingMiddleware(state));
    app.add(ViewMiddleware::new(view(tr)));
    app.add(static_files);

    app.run(&std::env::var("ADDR").unwrap_or_else(|_| "127.0.0.1:8091".into())).await
}
