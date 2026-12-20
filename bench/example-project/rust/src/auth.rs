//! Authentication module: login/logout, password forgotten/reset/change, register verification,
//! account unlock, verification tokens and the mails they send.

use crate::validation::Validator;
use crate::web::{self, AppError, Delay, G, Globals, forbidden};
use crate::{activity, i18n, php, security, user};
use serde_json::{Map, Value, json};
use slim::{HttpError, Request, Response, RouteArgs};
use slim_view::View;

/// `AuthenticationValidator::addPasswordValidationRules`.
pub fn password_rules(g: &Globals, v: &mut Validator<'_>, required: bool) {
    let req = Some(g.t("Field is required"));
    for name in ["password", "password2"] {
        v.require_presence(name, required, req.clone())
            .not_empty_string(name, g.t("Password required"))
            .min_length(name, 3, g.tf("Minimum length is %d", &["3"]))
            .max_length(name, 1000, g.tf("Maximum length is %d", &["1000"]));
    }
    v.rule("password2", g.t("Passwords do not match"), |v, data| Some(v) == data.get("password"));
}

#[derive(sqlx::FromRow, Default)]
struct DbUser {
    id: i32,
    first_name: Option<String>,
    last_name: Option<String>,
    email: String,
    password_hash: String,
    status: Option<String>,
    language: Option<String>,
}

impl DbUser {
    fn full_name(&self) -> String {
        format!("{} {}", self.first_name.as_deref().unwrap_or(""), self.last_name.as_deref().unwrap_or(""))
    }
    fn lang(&self) -> &'static str {
        user::LANGS.iter().map(|l| l.0).find(|l| Some(*l) == self.language.as_deref()).unwrap_or("en_US")
    }
}

async fn find_by_email(g: &Globals, email: &str) -> sqlx::Result<Option<DbUser>> {
    sqlx::query_as("SELECT id, first_name, last_name, email, password_hash, status, language FROM user WHERE deleted_at IS NULL AND email = ?")
        .bind(email)
        .fetch_optional(&g.state.db)
        .await
}

/// `AuthenticationLogger::logLoginRequest`.
async fn log_login(g: &Globals, email: &str, success: bool, user_id: Option<i64>) -> sqlx::Result<()> {
    let (_, ip, _) = g.network();
    sqlx::query("INSERT INTO authentication_log (email, ip_address, is_success, user_id, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(email)
        .bind(ip)
        .bind(i32::from(success))
        .bind(user_id)
        .bind(php::now().format("%Y-%m-%d %H:%M:%S").to_string())
        .execute(&g.state.db)
        .await?;
    Ok(())
}

// --- Mail ----------------------------------------------------------------------------------------

/// `Mailer::getContentFromTemplate` + `send` on the null transport + `EmailLoggerRepository`.
async fn send_mail(req: &Request, g: &G, template: &str, data: Value, to: &str, subject: &str) -> slim::Result<()> {
    let path = format!("authentication/email/{}{template}", i18n::language_path(g.locale()));
    let _html = web::fetch(&View::from_request(req)?, g, &path, data)?;
    // ponytail: the bench runs Symfony Mailer's null transport on both sides; add lettre for SMTP.
    sqlx::query("INSERT INTO email_log (user_id, from_email, to_email, other_recipient, subject, created_at) VALUES (?, ?, ?, NULL, ?, ?)")
        .bind(g.logged_in_user())
        .bind(web::SENDER_EMAIL)
        .bind(to)
        .bind(subject)
        .bind(php::now().format("%Y-%m-%d %H:%M:%S").to_string())
        .execute(&g.state.db)
        .await?;
    Ok(())
}

/// `RegistrationMailSender::sendRegisterVerificationToken`.
pub async fn send_registration_mail(req: &Request, g: &G, email: &str, name: &str, language: &str, query: &Map<String, Value>) -> slim::Result<()> {
    let original = g.locale();
    g.set_language(Some(language));
    let subject = g.t("Account created");
    let data = json!({ "userFullName": name, "queryParams": query });
    send_mail(req, g, "new-account.email.html", data, email, &subject).await?;
    g.set_language(Some(original));
    Ok(())
}

// --- Verification tokens -------------------------------------------------------------------------

/// `VerificationTokenCreator::createUserVerification`: returns the query params with token and id.
pub async fn create_user_verification(g: &Globals, user_id: i64, mut query: Map<String, Value>) -> slim::Result<Map<String, Value>> {
    let token = php::random_hex(50);
    let expires_at = chrono::Local::now().timestamp() + 2 * 3600;
    crate::db::soft_delete(&g.state.db, "user_verification", "user_id", user_id).await?;
    let id = sqlx::query("INSERT INTO user_verification (user_id, token, expires_at) VALUES (?, ?, ?)")
        .bind(user_id)
        .bind(php::password_hash(&token))
        .bind(expires_at)
        .execute(&g.state.db)
        .await?
        .last_insert_id() as i64;
    query.insert("token".into(), json!(token));
    query.insert("id".into(), json!(id));
    let row = json!({ "user_id": user_id, "token": "******", "expires_at": expires_at.to_string() });
    activity::log(g, "created", "user_verification", Some(id), Some(row), Some(user_id)).await?;
    Ok(query)
}

#[derive(sqlx::FromRow)]
struct Verification {
    user_id: i32,
    token: String,
    expires_at: i64,
    used_at: Option<chrono::NaiveDateTime>,
}

async fn find_verification(g: &Globals, id: i64) -> sqlx::Result<Option<Verification>> {
    sqlx::query_as("SELECT user_id, token, expires_at, used_at FROM user_verification WHERE deleted_at IS NULL AND id = ?")
        .bind(id)
        .fetch_optional(&g.state.db)
        .await
}

fn token_valid(v: &Verification, token: &str) -> bool {
    v.used_at.is_none() && v.expires_at > chrono::Local::now().timestamp() && php::password_verify(token, &v.token)
}

/// `VerificationTokenUpdater::setVerificationEntryToUsed`.
async fn set_used(g: &Globals, id: i64, user_id: i64) -> sqlx::Result<()> {
    let now = php::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let r = sqlx::query("UPDATE user_verification SET used_at = ? WHERE id = ?").bind(&now).bind(id).execute(&g.state.db).await?;
    if r.rows_affected() > 0 {
        activity::log(g, "updated", "user_verification", Some(id), Some(json!({ "used_at": now })), Some(user_id)).await?;
    }
    Ok(())
}

async fn set_status_active(g: &Globals, user_id: i64) -> sqlx::Result<bool> {
    Ok(sqlx::query("UPDATE user SET status = 'active' WHERE id = ?").bind(user_id).execute(&g.state.db).await?.rows_affected() > 0)
}

// --- Login ---------------------------------------------------------------------------------------

/// GET /login
pub async fn login_page(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let query = web::query(&req);
    if g.user_id().is_some() {
        let logout = web::url_for(&req, "logout", &[], &[])?;
        let msg = php::sprintf(&g.t("You are already logged-in.<br>Would you like to %slogout%s?"), &[&format!("<a href=\"{logout}\">"), "</a>"]);
        g.flash("info", msg);
        return match query.get("redirect") {
            Some(r) => Ok(web::redirect(&php::to_str(r))),
            None => Ok(web::redirect(&web::url_for(&req, "home-page", &[], &[])?)),
        };
    }
    web::render(&req, 200, "authentication/login.html", json!({ "queryParams": query }))
}

/// `LoginVerifier::verifyLoginAndGetUserId`.
async fn verify_login(req: &Request, g: &G, values: &Map<String, Value>, query: &Map<String, Value>) -> slim::Result<i64> {
    let mut v = Validator::new();
    v.require_presence("email", true, Some(g.t("Field is required")))
        .email("email", g.t("Invalid email"))
        .require_presence("password", true, Some(g.t("Field is required")))
        .not_empty_string("password", g.t("Invalid password"))
        .require_presence("g-recaptcha-response", false, None);
    v.check(values)?;
    let email = php::to_str(&values["email"]);
    let captcha = values.get("g-recaptcha-response");
    security::login_check(g, &email, captcha).await?;
    let db_user = find_by_email(g, &email).await?;
    if let Some(u) = &db_user
        && php::password_verify(&php::to_str(&values["password"]), &u.password_hash)
    {
        let id = i64::from(u.id);
        if u.status.as_deref() == Some("active") {
            log_login(g, &u.email, true, Some(id)).await?;
            activity::log(g, "read", "user", Some(id), Some(json!(["login"])), Some(id)).await?;
            return Ok(id);
        }
        return Err(non_active_user(req, g, u, query, captcha).await);
    }
    log_login(g, &email, false, db_user.map(|u| u.id.into())).await?;
    security::login_check(g, &email, captcha).await?;
    Err(AppError::InvalidCredentials(email).into())
}

/// `LoginNonActiveUserHandler::handleLoginAttemptFromNonActiveUser` (always ends in an error).
async fn non_active_user(req: &Request, g: &G, u: &DbUser, query: &Map<String, Value>, captcha: Option<&Value>) -> slim::Error {
    let run = async {
        security::email_abuse_check(g, Some(&u.email), captcha, None).await?;
        let unable = g.t("Unable to login at the moment, please check your email inbox for a more detailed message.");
        let id = i64::from(u.id);
        log_login(g, &u.email, false, Some(id)).await?;
        let original = g.locale();
        g.set_language(Some(u.lang()));
        let name = u.full_name();
        let (subject, template, with_token) = match u.status.as_deref() {
            Some("unverified") => ("Login failed because your account is unverified", "login-but-unverified.email.html", true),
            Some("suspended") => ("Login failed because your account is suspended", "login-but-suspended.email.html", false),
            Some("locked") => ("Login failed because your account is locked", "login-but-locked.email.html", true),
            _ => return Err(slim::Error::msg("Invalid status")),
        };
        let mut data = json!({ "userFullName": name });
        if with_token {
            data["queryParams"] = Value::Object(create_user_verification(g, id, query.clone()).await?);
        }
        send_mail(req, g, template, data, &u.email, &g.t(subject)).await?;
        web::log_notice(format!("Login attempt on {} user id {id}.", u.status.as_deref().unwrap_or("")));
        g.set_language(Some(original));
        Err::<(), _>(AppError::UnableToLogin(unable).into())
    };
    run.await.unwrap_err()
}

fn login_error_page(req: &Request, status: u16, data: Value) -> slim::Result<Response> {
    let mut ctx = json!({ "formError": true, "queryParams": web::query(req) });
    if let (Value::Object(c), Value::Object(d)) = (&mut ctx, data) {
        c.extend(d);
    }
    web::render(req, status, "authentication/login.html", ctx)
}

/// `TemplateRenderer::respondWithFormThrottle`.
fn throttle_page(req: &Request, g: &Globals, template: &str, delay: &Delay, kind: web::SecurityType, preload: Value) -> slim::Result<Response> {
    let delay_value = match delay {
        Delay::Seconds(s) => json!(s),
        Delay::Captcha => json!("captcha"),
    };
    let data = json!({
        "throttleDelay": delay_value, "formErrorMessage": AppError::public_message(g, delay, kind),
        "preloadValues": preload, "formError": true, "queryParams": web::query(req),
    });
    web::render(req, 422, template, data)
}

/// `TemplateRenderer::renderOnValidationError`.
fn validation_page(req: &Request, template: &str, errors: &web::Errors, extra: Value) -> slim::Result<Response> {
    let mut data = json!({ "preloadValues": null, "validation": errors, "formError": true, "queryParams": web::query(req) });
    if let (Value::Object(d), Value::Object(e)) = (&mut data, extra) {
        d.extend(e);
    }
    web::render(req, 422, template, data)
}

/// POST /login
pub async fn login_submit(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let values = web::body(&req);
    let query = web::query(&req);
    match verify_login(&req, &g, &values, &query).await {
        Ok(user_id) => {
            g.regenerate_session_id();
            g.set_user_id(Some(user_id));
            g.flash("success", g.t("Login successful"));
            let theme = user::find_user(&g.state.db, user_id).await?.and_then(|u| u.theme).filter(|t| t == "light" || t == "dark");
            let theme_query = theme.map_or(json!({}), |t| json!({ "theme": t }));
            match query.get("redirect") {
                Some(r) => Ok(web::redirect_query(&php::to_str(r), &theme_query)),
                None => Ok(web::redirect_query(&web::url_for(&req, "home-page", &[], &[])?, &theme_query)),
            }
        }
        Err(e) => match e.downcast_ref::<AppError>() {
            Some(AppError::Validation(errors)) => validation_page(&req, "authentication/login.html", errors, json!({})),
            Some(AppError::InvalidCredentials(email)) => {
                web::log_notice(format!("InvalidCredentialsException thrown with message: \"Invalid credentials\" user \"{email}\""));
                let mut data = json!({ "formErrorMessage": g.t("Invalid credentials. Please try again.") });
                if values.get("email").is_some_and(|e| !php::to_str(e).is_empty() && php::to_str(e) != "0") {
                    data["preloadValues"] = json!({ "email": values["email"] });
                }
                login_error_page(&req, 401, data)
            }
            Some(AppError::Security(delay, kind, _)) => {
                throttle_page(&req, &g, "authentication/login.html", delay, *kind, json!({ "email": values.get("email") }))
            }
            Some(AppError::UnableToLogin(msg)) => login_error_page(&req, 401, json!({ "formErrorMessage": msg })),
            _ => Err(e),
        },
    }
}

/// GET /logout
pub async fn logout(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.reset_session();
    g.flash("success", g.t("Logged out successfully."));
    Ok(web::redirect(&web::url_for(&req, "login-page", &[], &[])?))
}

// --- Password reset ------------------------------------------------------------------------------

/// POST /password-forgotten
pub async fn password_forgotten(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let values = web::body(&req);
    let result: slim::Result<()> = async {
        let mut v = Validator::new();
        v.require_presence("email", true, Some(g.t("Field is required"))).email("email", g.t("Invalid email"));
        v.check(&values)?;
        let email = php::to_str(&values["email"]);
        security::email_abuse_check(&g, Some(&email), values.get("g-recaptcha-response"), None).await?;
        let Some(u) = find_by_email(&g, &email).await? else { return Err(AppError::NotFound("User not existing".into()).into()) };
        let query = create_user_verification(&g, u.id.into(), Map::new()).await?;
        let original = g.locale();
        g.set_language(Some(u.lang()));
        let data = json!({ "userFullName": u.full_name(), "queryParams": query });
        send_mail(&req, &g, "password-reset.email.html", data, &u.email, &g.t("Reset password")).await?;
        g.set_language(Some(original));
        Ok(())
    }
    .await;
    if let Err(e) = result {
        match e.downcast_ref::<AppError>() {
            Some(AppError::NotFound(_)) => web::log_notice(format!(
                "Someone with email {} tried to request password\n                reset link but account doesn't exist",
                php::to_str(&values["email"])
            )),
            Some(AppError::Validation(errors)) => return validation_page(&req, "authentication/login.html", errors, json!({})),
            Some(AppError::Security(delay, kind, _)) => {
                return throttle_page(&req, &g, "authentication/login.html", delay, *kind, json!({ "email": values.get("email") }));
            }
            _ => return Err(e),
        }
    }
    g.flash("success", g.t("Password recovery email is being sent to you.<br>\nPlease check the spam folder if you don't see it in the inbox."));
    Ok(web::redirect(&web::url_for(&req, "login-page", &[], &[])?))
}

/// GET /reset-password
pub async fn reset_page(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let q = web::query(&req);
    if let (Some(token), Some(id)) = (q.get("token").filter(|v| !v.is_null()), q.get("id").filter(|v| !v.is_null())) {
        return web::render(&req, 200, "authentication/reset-password.html", json!({ "token": token, "id": id }));
    }
    let mut logged = q.clone();
    logged.insert("token".into(), json!("***"));
    tracing::error!("GET request malformed: {}", php::json(&logged));
    let msg = g.t("Token not found. Please click on the link you received via email.");
    web::render(&req, 400, "authentication/reset-password.html", json!({ "formErrorMessage": msg }))
}

/// POST /reset-password
pub async fn reset_submit(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let body = web::body(&req);
    let result: slim::Result<()> = async {
        let mut v = Validator::new();
        password_rules(&g, &mut v, true);
        v.require_presence("id", true, Some(g.t("Field is required")))
            .numeric("id", g.t("Token id is not numeric"))
            .require_presence("token", true, Some(g.t("Field is required")))
            .not_empty_string("token", g.t("Token is required"));
        v.check(&body)?;
        let id = php::to_int(&body["id"]);
        let user_id = match find_verification(&g, id).await? {
            Some(ver) if token_valid(&ver, &php::to_str(&body["token"])) => {
                set_used(&g, id, ver.user_id.into()).await?;
                i64::from(ver.user_id)
            }
            _ => {
                let email: Option<Option<String>> = sqlx::query_scalar(
                    "SELECT user.email FROM user_verification INNER JOIN user ON user_verification.user_id = user.id WHERE user_verification.id = ?",
                )
                .bind(id)
                .fetch_optional(&g.state.db)
                .await?;
                return Err(AppError::InvalidToken(email.flatten()).into());
            }
        };
        let hash = php::password_hash(&php::to_str(&body["password"]));
        let updated = sqlx::query("UPDATE user SET password_hash = ? WHERE id = ?").bind(hash).bind(user_id).execute(&g.state.db).await?;
        if updated.rows_affected() == 0 {
            return Err(AppError::Domain("Password could not be reset. Please try again or contact support.".into()).into());
        }
        activity::log(&g, "updated", "user", Some(user_id), Some(json!({ "password_hash": "******" })), None).await?;
        web::log_notice(format!("Password was reset for user {user_id}"));
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            g.flash("success", g.tf("Successfully changed password. <b>%s</b>", &[&g.t("Please log in.")]));
            Ok(web::redirect(&web::url_for(&req, "login-page", &[], &[])?))
        }
        Err(e) => match e.downcast_ref::<AppError>() {
            Some(AppError::InvalidToken(email)) => {
                let msg = g.t("<b>Invalid, used or expired link. <br> Please request a new link below and make \nsure to click on the most recent email we send you</a>.</b>");
                let mut data = json!({ "formErrorMessage": msg });
                if let Some(email) = email {
                    data["preloadValues"] = json!({ "email": email });
                }
                tracing::error!("Invalid or expired token password reset user_verification id: {}", php::to_str(&body["id"]));
                web::render(&req, 200, "authentication/login.html", data)
            }
            Some(AppError::Validation(errors)) => {
                g.flash("error", "Validation error");
                let extra = json!({ "token": body.get("token"), "id": body.get("id") });
                validation_page(&req, "authentication/reset-password.html", errors, extra)
            }
            _ => Err(e),
        },
    }
}

/// PUT /change-password/{user_id}
pub async fn change_password(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let body = web::body(&req);
    let user_id: i64 = args["user_id"].parse().unwrap_or(0);
    let mut v = Validator::new();
    password_rules(&g, &mut v, true);
    v.check(&body)?;
    let pw_hash_key = Map::from_iter([("password_hash".to_string(), json!("value"))]);
    let granted = |key: &str| Map::from_iter([(key.to_string(), json!("value"))]);
    if body.get("old_password").is_some_and(|v| !v.is_null()) {
        if user::is_granted_to_update(&g, &pw_hash_key, user_id, true).await? {
            let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM user WHERE deleted_at IS NULL AND id = ?")
                .bind(user_id)
                .fetch_optional(&g.state.db)
                .await?;
            let old = Map::from_iter([("old_password".to_string(), body["old_password"].clone())]);
            let mut v = Validator::new();
            v.not_empty_string("old_password", g.t("Old password required")).rule("old_password", g.t("Incorrect password"), move |v, _| {
                php::password_verify(&php::to_str(v), hash.as_deref().unwrap_or(""))
            });
            v.check(&old)?;
        }
    } else if !user::is_granted_to_update(&g, &granted("password_without_verification"), user_id, true).await?
        || !user::is_granted_to_update(&g, &pw_hash_key, user_id, true).await?
    {
        return forbidden("Not granted to update password without verification.");
    }
    if !user::is_granted_to_update(&g, &pw_hash_key, user_id, true).await? {
        tracing::warn!("Failed attempt to change password of user id: {user_id}");
        return forbidden("Not allowed to change password.");
    }
    let hash = php::password_hash(&php::to_str(&body["password"]));
    let r = sqlx::query("UPDATE user SET password_hash = ? WHERE id = ?").bind(hash).bind(user_id).execute(&g.state.db).await?;
    if r.rows_affected() > 0 {
        activity::log(&g, "updated", "user", Some(user_id), Some(json!({ "password_hash": "******" })), None).await?;
    }
    // PHP compares `(int)$session user_id === $args['user_id']` (a string), so it never regenerates.
    Ok(web::json_response(200, &json!({ "status": "success", "data": null })))
}

// --- Register verification / account unlock ------------------------------------------------------

fn redirect_param(q: &Map<String, Value>) -> Value {
    q.get("redirect").map_or(json!({}), |r| json!({ "redirect": r }))
}

fn malformed(g: &Globals, q: &Map<String, Value>, message: &str) -> slim::Result<Response> {
    g.flash("error", g.t("Token not found. Please click on the link you received via email."));
    let mut logged = q.clone();
    logged.insert("token".into(), json!("***"));
    tracing::error!("GET request malformed: {}", php::json(&logged));
    Err(HttpError::bad_request().with_message(message).into())
}

/// GET /register-verification
pub async fn register_verify(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let q = web::query(&req);
    let (Some(id), Some(token)) = (q.get("id").filter(|v| !v.is_null()), q.get("token").filter(|v| !v.is_null())) else {
        return malformed(&g, &q, "Query params malformed. Please request another verification email.");
    };
    let id = php::to_int(id);
    let token = php::to_str(token);
    let home = web::url_for(&req, "home-page", &[], &[])?;
    let login = web::url_for(&req, "login-page", &[], &[])?;
    let to_redirect_or = |fallback: &str| q.get("redirect").map_or_else(|| web::redirect(fallback), |r| web::redirect(&php::to_str(r)));
    let ver = find_verification(&g, id).await?;
    let Some(ver) = ver.filter(|v| v.user_id != 0) else {
        return invalid_register_link(&g, &q, id, &login);
    };
    let status = user::find_user(&g.state.db, ver.user_id.into()).await?.map_or(Some("unverified".to_string()), |u| u.status);
    if status.as_deref() != Some("unverified") {
        if g.user_id().is_none() {
            g.flash("info", g.t("You are already verified. Please log in."));
            return Ok(web::redirect_query(&login, &redirect_param(&q)));
        }
        let logout = web::url_for(&req, "logout", &[], &[])?;
        g.flash("info", php::sprintf(&g.t("You are already logged in.<br>Would you like to %slogout%s?"), &[&format!("<a href=\"{logout}\">"), "</a>"]));
        return Ok(to_redirect_or(&home));
    }
    if !token_valid(&ver, &token) {
        return invalid_register_link(&g, &q, id, &login);
    }
    let user_id = i64::from(ver.user_id);
    if !set_status_active(&g, user_id).await? {
        return Err(AppError::Domain("User status could not be set to \"active\"".into()).into());
    }
    set_used(&g, id, user_id).await?;
    activity::log(&g, "updated", "user", Some(user_id), Some(json!({ "status": "active" })), Some(user_id)).await?;
    g.flash("success", php::sprintf(&g.t("Congratulations!<br>Your account has been %s! <br><b>%s</b>"), &[&g.t("verified"), &g.t("You are now logged in.")]));
    g.regenerate_session_id();
    g.set_user_id(Some(user_id));
    Ok(to_redirect_or(&home))
}

fn invalid_register_link(g: &Globals, q: &Map<String, Value>, id: i64, login: &str) -> slim::Result<Response> {
    g.flash("error", g.t("Invalid or expired link. Please log in to receive a new link."));
    tracing::error!("Invalid or expired token user_verification id: {id}");
    Ok(web::redirect_query(login, &redirect_param(q)))
}

/// GET /unlock-account
pub async fn unlock_account(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let q = web::query(&req);
    let (Some(id), Some(token)) = (q.get("id").filter(|v| !v.is_null()), q.get("token").filter(|v| !v.is_null())) else {
        return malformed(&g, &q, "Query params malformed.");
    };
    let id = php::to_int(id);
    let login = web::url_for(&req, "login-page", &[], &[])?;
    let ver = find_verification(&g, id).await?.filter(|v| token_valid(v, &php::to_str(token)));
    let Some(ver) = ver else {
        g.flash("error", g.t("Invalid or expired link. Please <b>log in</b> to receive a new link."));
        tracing::error!("Invalid or expired token user_verification id: {id}");
        return Ok(web::redirect_query(&login, &redirect_param(&q)));
    };
    let user_id = i64::from(ver.user_id);
    let status = user::find_user(&g.state.db, user_id).await?.map_or(Some("unverified".to_string()), |u| u.status);
    if status.as_deref() != Some("locked") {
        g.flash("info", g.t("User account not locked."));
        web::log_notice(format!("Not locked user tried to unlock account. user_verification id: {id}"));
        return Ok(web::redirect_query(&login, &redirect_param(&q)));
    }
    set_status_active(&g, user_id).await?;
    set_used(&g, id, user_id).await?;
    activity::log(&g, "updated", "user", Some(user_id), Some(json!({ "status": "active" })), Some(user_id)).await?;
    g.regenerate_session_id();
    g.set_user_id(Some(user_id));
    if let Some(r) = q.get("redirect") {
        g.flash("success", php::sprintf(&g.t("Congratulations!<br>Your account has been %s! <br><b>%s</b>"), &[&g.t("unlocked"), &g.t("You are now logged in.")]));
        return Ok(web::redirect(&php::to_str(r)));
    }
    Ok(web::redirect(&web::url_for(&req, "home-page", &[], &[])?))
}

/// The DB lookup for `user_id` in a PHP route argument.
pub fn arg_id(args: &RouteArgs, name: &str) -> i64 {
    args.get(name).and_then(|v| v.parse().ok()).unwrap_or(0)
}
