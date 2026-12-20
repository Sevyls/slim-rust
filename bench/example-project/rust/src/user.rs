//! User module: finder, authorization checkers, privileges, list/read/create/update/delete.

use crate::authz::{self, ADMIN, ADVISOR, CRU, CRUD, MANAGING_ADVISOR, N, NEWCOMER, R};
use crate::validation::Validator;
use crate::web::{self, AppError, G, Globals, forbidden};
use crate::{activity, auth, php, security};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::{Map, Value, json};
use slim::{HttpError, Request, Response, RouteArgs};
use sqlx::MySqlPool;

pub const STATUSES: [&str; 4] = ["unverified", "active", "locked", "suspended"];
pub const LANGS: [(&str, &str); 3] = [("en_US", "English"), ("de_CH", "Deutsch"), ("fr_CH", "Francais")];
const THEMES: [&str; 2] = ["light", "dark"];

#[derive(sqlx::FromRow, Default, Clone)]
pub struct UserRow {
    pub id: i32,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub email: Option<String>,
    pub user_role_id: i32,
    pub status: Option<String>,
    pub updated_at: Option<NaiveDateTime>,
    pub created_at: Option<NaiveDateTime>,
    pub theme: Option<String>,
    pub language: Option<String>,
}

impl UserRow {
    /// `UserData::getFullName`.
    pub fn full_name(&self) -> String {
        format!("{} {}", self.first_name.as_deref().unwrap_or(""), self.last_name.as_deref().unwrap_or(""))
    }
    /// `UserData::$language` (English unless valid).
    pub fn lang(&self) -> &'static str {
        LANGS.iter().map(|l| l.0).find(|l| Some(*l) == self.language.as_deref()).unwrap_or("en_US")
    }
}

const FIELDS: &str = "id, first_name, last_name, email, user_role_id, status, updated_at, created_at, theme, language";

/// `UserFinder::findUserById` (`None` = the empty UserData).
pub async fn find_user(db: &MySqlPool, id: i64) -> sqlx::Result<Option<UserRow>> {
    if id == 0 {
        return Ok(None);
    }
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FIELDS} FROM user WHERE deleted_at IS NULL AND id = ?"))).bind(id).fetch_optional(db).await
}

pub async fn find_all(db: &MySqlPool) -> sqlx::Result<Vec<UserRow>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FIELDS} FROM user WHERE deleted_at IS NULL"))).fetch_all(db).await
}

fn status_display(g: &Globals, status: &str) -> String {
    g.t(&php::ucfirst(status))
}

/// `UserStatus::getAllDisplayNames()`.
pub fn statuses(g: &Globals) -> Map<String, Value> {
    STATUSES.iter().map(|s| (s.to_string(), status_display(g, s).into())).collect()
}

fn role_display(g: &Globals, role: &str) -> String {
    g.t(match role {
        NEWCOMER => "Newcomer",
        ADVISOR => "Advisor",
        MANAGING_ADVISOR => "Managing advisor",
        _ => "Admin",
    })
}

// --- Authorization -------------------------------------------------------------------------------

/// `UserAssignRoleAuthorizationChecker::userRoleIsGranted`.
async fn role_is_granted(g: &Globals, new_role: &Value, role_of_user_to_mutate: Option<i64>, own: Option<i64>) -> sqlx::Result<bool> {
    if g.logged_in_user().is_none() {
        return Ok(false);
    }
    let db = &g.state.db;
    let own = match own {
        Some(h) => h,
        None => authz::role_hierarchy(db, g.logged_in_user().unwrap()).await?,
    };
    let h = authz::hierarchies(db).await?;
    let by_id = authz::hierarchies(db).await?.by_id;
    if own < h.of(MANAGING_ADVISOR) {
        return Ok(true);
    }
    let empty = matches!(new_role, Value::Null) || php::to_str(new_role).is_empty() || php::to_str(new_role) == "0";
    let at_least_advisor = |id: i64| by_id.get(&id).is_some_and(|x| *x >= h.of(ADVISOR));
    Ok(!empty
        && own <= h.of(MANAGING_ADVISOR)
        && at_least_advisor(php::to_int(new_role))
        && role_of_user_to_mutate.is_none_or(at_least_advisor))
}

/// `UserUpdateAuthorizationChecker::isGrantedToUpdate`.
pub async fn is_granted_to_update(g: &Globals, data: &Map<String, Value>, user_id: i64, log: bool) -> sqlx::Result<bool> {
    let Some(me) = g.logged_in_user() else { return Ok(false) };
    let db = &g.state.db;
    let own = authz::role_hierarchy(db, me).await?;
    let target: Option<(i32, Option<i32>)> = sqlx::query_as(
        "SELECT user_role.id, user_role.hierarchy FROM user LEFT JOIN user_role ON user.user_role_id = user_role.id \
         WHERE user.deleted_at IS NULL AND user.id = ?",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let (target_role, target_h) = target.map_or((None, 100), |(id, h)| (Some(id.into()), h.map_or(100, i64::from)));
    let h = authz::hierarchies(db).await?;
    let mut granted: Vec<&str> = vec![];
    if (own <= h.of(MANAGING_ADVISOR) && target_h >= h.of(ADVISOR)) || own <= h.of(ADMIN) || me == user_id {
        granted.extend(["personal_info", "first_name", "last_name", "email", "password_hash", "theme", "language"]);
        if own <= h.of(MANAGING_ADVISOR) {
            granted.push("status");
            if let Some(role) = data.get("user_role_id")
                && role_is_granted(g, role, target_role, Some(own)).await?
            {
                granted.push("user_role_id");
            }
            if me != user_id {
                granted.push("password_without_verification");
            }
        }
    }
    for (key, value) in data {
        if key != "id" && !granted.contains(&key.as_str()) {
            if log {
                web::log_notice(format!("User {me} tried to update user but isn't allowed to change{key} to \"{}\".", php::to_str(value)));
            }
            return Ok(false);
        }
    }
    Ok(true)
}

/// `UserDeleteAuthorizationChecker::isGrantedToDelete`.
pub async fn is_granted_to_delete(g: &Globals, user_id: i64, log: bool) -> sqlx::Result<bool> {
    let Some(me) = g.logged_in_user() else { return Ok(false) };
    let db = &g.state.db;
    let own = authz::role_hierarchy(db, me).await?;
    let other = authz::role_hierarchy(db, user_id).await?;
    let h = authz::hierarchies(db).await?;
    if (own <= h.of(MANAGING_ADVISOR) && (other >= h.of(ADVISOR) || user_id == me)) || own <= h.of(ADMIN) {
        return Ok(true);
    }
    if log {
        web::log_notice(format!("User {me} tried to delete user but isn't allowed."));
    }
    Ok(false)
}

/// `UserPrivilegeDeterminer::getMutationPrivilege`.
pub async fn mutation_privilege(g: &Globals, user_id: i64, column: Option<&str>) -> sqlx::Result<&'static str> {
    let mut update = N;
    if let Some(c) = column
        && is_granted_to_update(g, &Map::from_iter([(c.to_string(), json!("value"))]), user_id, false).await?
    {
        update = CRU;
    }
    if (update == CRU || column.is_none()) && is_granted_to_delete(g, user_id, false).await? {
        return Ok(CRUD);
    }
    if update == CRU {
        return Ok(CRU);
    }
    if authz::is_granted_to_read_user(g, Some(user_id), false).await? {
        return Ok(R);
    }
    Ok(N)
}

/// `AuthorizedUserRoleFilterer::filterAuthorizedUserRoles`.
async fn authorized_roles(g: &Globals, attributed: Option<i64>) -> sqlx::Result<Vec<(i64, String)>> {
    let roles: Vec<(i32, String)> = sqlx::query_as("SELECT id, name FROM user_role").fetch_all(&g.state.db).await?;
    let mut out = vec![];
    for (id, name) in roles {
        let id = i64::from(id);
        if attributed == Some(id) || role_is_granted(g, &json!(id), attributed, None).await? {
            out.push((id, role_display(g, &name)));
        }
    }
    Ok(out)
}

/// A PHP int-keyed array as JSON (`[]` when empty).
pub fn int_map(pairs: &[(i64, String)]) -> Value {
    if pairs.is_empty() {
        return json!([]);
    }
    Value::Object(pairs.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect())
}

/// `UserNameAbbreviator::abbreviateUserNames`: unique first names, else first name + shortest
/// distinguishing last-name prefix.
pub fn abbreviate(users: &[UserRow]) -> Vec<(i64, String)> {
    fn build(last: &[u8], other: &[u8], i: usize) -> Vec<u8> {
        let contains = |hay: &[u8], needle: &[u8]| hay.windows(needle.len().max(1)).any(|w| w == needle) || needle.is_empty();
        if last.len() > i && contains(other, &last[..i]) { build(other, last, i + 1) } else { last[..i.min(last.len())].to_vec() }
    }
    let mut groups: Vec<(String, Vec<&UserRow>)> = vec![];
    for u in users {
        let first = u.first_name.clone().unwrap_or_default();
        match groups.iter_mut().find(|(f, _)| *f == first) {
            Some((_, g)) => g.push(u),
            None => groups.push((first, vec![u])),
        }
    }
    let mut out = vec![];
    for (first, group) in groups {
        if group.len() == 1 {
            out.push((group[0].id.into(), first));
            continue;
        }
        for u in &group {
            let last = u.last_name.clone().unwrap_or_default();
            let mut abbr: Vec<u8> = vec![];
            for other in group.iter().filter(|o| o.id != u.id) {
                let built = build(last.as_bytes(), other.last_name.as_deref().unwrap_or("").as_bytes(), 1);
                if built.len() > abbr.len() {
                    abbr = built;
                }
            }
            let mut abbr = String::from_utf8_lossy(&abbr).into_owned();
            if abbr != last {
                abbr.push('.');
            }
            out.push((u.id.into(), format!("{first} {abbr}")));
        }
    }
    out
}

// --- Actions -------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserResult {
    id: i32,
    first_name: Option<String>,
    last_name: Option<String>,
    email: Option<String>,
    status: Option<String>,
    user_role_id: Option<i32>,
    updated_at: Option<String>,
    created_at: Option<String>,
    status_privilege: Option<&'static str>,
    user_role_privilege: Option<&'static str>,
    available_user_roles: Value,
}

fn ymd_his(dt: Option<NaiveDateTime>) -> Option<String> {
    dt.map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
}

fn status_of(u: &UserRow) -> Option<String> {
    match &u.status {
        Some(s) => STATUSES.contains(&s.as_str()).then(|| s.clone()),
        None => Some("unverified".into()),
    }
}

/// `getUserRoleAssignmentPrivilege`.
fn role_assignment_privilege(roles: &[(i64, String)]) -> &'static str {
    if roles.len() > 1 { CRU } else { R }
}

/// GET /users/list
pub async fn list_page(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    if authz::is_granted_to_read_user(&g, None, true).await? {
        let assets = json!({
            "css": ["assets/general/page-component/form/form.css", "assets/general/page-component/button/plus-button.css",
                "assets/general/page-component/modal/form-modal.css", "assets/general/page-component/skeleton-loader/skeleton-loader.css",
                "assets/user/list/user-list-skeleton-loader.css", "assets/user/list/user-list.css"],
            "jsModules": ["assets/user/list/user-list-main.js", "assets/user/create/user-create-main.js"],
        });
        return web::render(&req, 200, "user/user-list.html", assets);
    }
    Err(HttpError::forbidden().with_message("Not allowed to see this page.").into())
}

/// GET /users
pub async fn fetch_list(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let mut list = vec![];
    for u in find_all(&g.state.db).await? {
        let id = i64::from(u.id);
        if !authz::is_granted_to_read_user(&g, Some(id), true).await? {
            continue;
        }
        let role = (u.user_role_id != 0).then_some(u.user_role_id);
        let roles = authorized_roles(&g, role.map(i64::from)).await?;
        list.push(UserResult {
            id: u.id,
            status: status_of(&u),
            first_name: u.first_name,
            last_name: u.last_name,
            email: u.email,
            user_role_id: role,
            updated_at: ymd_his(u.updated_at),
            created_at: ymd_his(u.created_at),
            user_role_privilege: Some(role_assignment_privilege(&roles)),
            available_user_roles: int_map(&roles),
            status_privilege: Some(mutation_privilege(&g, id, Some("status")).await?),
        });
    }
    Ok(web::json_response(200, &json!({ "userResultDataArray": list, "statuses": statuses(&g) })))
}

/// GET /users/dropdown-options
pub async fn dropdown_options(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let roles = authorized_roles(&g, None).await?;
    let langs: Map<String, Value> = LANGS.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    Ok(web::json_response(200, &json!({ "userRoles": int_map(&roles), "statuses": statuses(&g), "languages": langs })))
}

/// GET /users/{user_id} and GET /profile
pub async fn read_page(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let me = g.user_id();
    let user_id = args.get("user_id").map_or(me.unwrap_or(0), |id| id.parse().unwrap_or(0));
    if !authz::is_granted_to_read_user(&g, Some(user_id), true).await? {
        return forbidden("Not allowed to read user.");
    }
    let Some(u) = find_user(&g.state.db, user_id).await? else {
        return Err(HttpError::not_found().with_message("User not found.").into());
    };
    let role = (u.user_role_id != 0).then_some(i64::from(u.user_role_id));
    let status_privilege = mutation_privilege(&g, user_id, Some("status")).await?;
    let roles = authorized_roles(&g, role).await?;
    let general = mutation_privilege(&g, user_id, Some("personal_info")).await?;
    let pw = mutation_privilege(&g, user_id, Some("password_without_verification")).await?;
    let date = |d: Option<NaiveDateTime>| d.map(|d| php::date_long_short(g.locale(), d)).unwrap_or_default();
    let user = json!({
        "id": u.id, "firstName": u.first_name, "lastName": u.last_name, "email": u.email, "status": status_of(&u),
        "userRoleId": role, "language": u.lang(), "createdAt": date(u.created_at), "updatedAt": date(u.updated_at),
        "statusPrivilege": status_privilege, "availableUserRoles": roles, "userRolePrivilege": role_assignment_privilege(&roles),
        "generalPrivilege": general, "passwordWithoutVerificationPrivilege": pw,
    });
    let statuses: Vec<Value> = STATUSES.iter().map(|s| json!([s, g.t(&php::ucfirst(s))])).collect();
    let data = json!({
        "user": user, "isOwnProfile": Some(user_id) == me, "userStatuses": statuses,
        "css": ["assets/general/page-component/form/form.css", "assets/general/page-component/modal/alert-modal.css",
            "assets/general/page-component/modal/form-modal.css", "assets/general/dark-mode/dark-mode-toggle-switch.css",
            "assets/general/page-component/contenteditable/contenteditable.css", "assets/user/user.css"],
        "jsModules": ["assets/user/read/user-read-update-main.js", "assets/general/dark-mode/dark-mode.js"],
    });
    web::render(&req, 200, "user/user-read.html", data)
}

/// `UserValidator::validateUserValues`.
async fn validate(g: &Globals, values: &Map<String, Value>, create: bool) -> slim::Result<()> {
    let db = &g.state.db;
    let email_exists = match values.get("email").and_then(Value::as_str) {
        Some(email) => {
            let mut sql = "SELECT id FROM user WHERE deleted_at IS NULL AND email = ?".to_string();
            if values.get("id").is_some_and(|v| !v.is_null()) {
                sql.push_str(" AND id != ?");
            }
            let mut q = sqlx::query_scalar::<_, i32>(sqlx::AssertSqlSafe(sql)).bind(email);
            if let Some(id) = values.get("id").filter(|v| !v.is_null()) {
                q = q.bind(php::to_int(id));
            }
            q.fetch_optional(db).await?.is_some()
        }
        None => false,
    };
    let role_exists = match values.get("user_role_id").filter(|v| !v.is_null()) {
        Some(role) => sqlx::query_scalar::<_, i32>("SELECT id FROM user_role WHERE id = ?").bind(php::to_str(role)).fetch_optional(db).await?.is_some(),
        None => false,
    };
    let (req_msg, invalid) = (Some(g.t("Field is required")), g.t("Invalid option"));
    let mut v = Validator::new();
    for name in ["first_name", "last_name"] {
        v.require_presence(name, create, req_msg.clone())
            .min_length(name, 2, g.tf("Minimum length is %d", &["2"]))
            .max_length(name, 100, g.tf("Maximum length is %d", &["100"]))
            .not_empty_string(name, g.t("Required"));
    }
    v.require_presence("email", create, req_msg.clone())
        .email("email", g.t("Invalid email"))
        .rule("email", g.t("Email already exists"), move |_, _| !email_exists)
        .require_presence("status", create, req_msg.clone())
        .rule("status", invalid.clone(), |v, _| v.as_str().is_some_and(|s| STATUSES.contains(&s)))
        .require_presence("language", false, req_msg.clone())
        .rule("language", invalid.clone(), |v, _| v.as_str().is_some_and(|s| LANGS.iter().any(|l| l.0 == s)))
        .require_presence("user_role_id", create, req_msg.clone())
        .numeric("user_role_id", invalid.clone())
        .rule("user_role_id", invalid.clone(), move |_, _| role_exists)
        .require_presence("theme", false, req_msg)
        .rule("theme", invalid, |v, _| v.as_str().is_some_and(|s| THEMES.contains(&s)));
    auth::password_rules(g, &mut v, create);
    Ok(v.check(values)?)
}

/// POST /users
pub async fn create(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let values = web::body(&req);
    let me = g.logged_in_user().unwrap_or(0);
    let own = authz::role_hierarchy(&g.state.db, me).await?;
    let h = authz::hierarchies(&g.state.db).await?;
    let role = values.get("user_role_id").cloned().unwrap_or(Value::Null);
    let granted = own <= h.of(MANAGING_ADVISOR) && (role_is_granted(&g, &role, None, Some(own)).await? || role.is_null());
    if !granted {
        web::log_notice(format!("User {me} tried to create user but isn't allowed."));
        return forbidden("Not allowed to create user.");
    }
    validate(&g, &values, true).await?;
    let email = values.get("email").and_then(Value::as_str).map(str::to_string);
    security::email_abuse_check(&g, email.as_deref(), values.get("g-recaptcha-response"), None).await?;
    let get = |k: &str| values.get(k).cloned().unwrap_or(Value::Null);
    let status = match values.get("status") {
        Some(s) => s.as_str().filter(|s| STATUSES.contains(s)).map(str::to_string),
        None => Some("unverified".into()),
    };
    let language = values.get("language").and_then(Value::as_str).filter(|l| LANGS.iter().any(|x| x.0 == *l)).unwrap_or("en_US");
    let role = match &role {
        Value::Null => None,
        v if php::to_str(v).is_empty() || php::to_str(v) == "0" => None,
        v => Some(v.clone()),
    };
    let role = match role {
        Some(r) => r,
        None => sqlx::query_scalar::<_, i32>("SELECT id FROM user_role WHERE name = ?").bind(NEWCOMER).fetch_optional(&g.state.db).await?.map_or(Value::Null, Value::from),
    };
    let theme = values.get("theme").and_then(Value::as_str).filter(|t| THEMES.contains(t));
    let id = sqlx::query(
        "INSERT INTO user (id, first_name, last_name, email, password_hash, user_role_id, status, theme, language) VALUES (NULL, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(get("first_name").as_str())
    .bind(get("last_name").as_str())
    .bind(email.as_deref())
    .bind(php::password_hash(get("password").as_str().unwrap_or("")))
    .bind(php::to_str(&role))
    .bind(status.as_deref())
    .bind(theme)
    .bind(language)
    .execute(&g.state.db)
    .await?
    .last_insert_id() as i64;
    let row = json!({
        "first_name": get("first_name"), "last_name": get("last_name"), "email": email, "user_role_id": role,
        "status": status, "language": language,
    });
    activity::log(&g, "created", "user", Some(id), Some(row), None).await?;
    if status.as_deref() == Some("unverified") {
        let q = auth::create_user_verification(&g, id, Map::new()).await?;
        let name = format!("{} {}", get("first_name").as_str().unwrap_or(""), get("last_name").as_str().unwrap_or(""));
        auth::send_registration_mail(&req, &g, email.as_deref().unwrap_or(""), &name, language, &q).await?;
    }
    web::log_notice(format!("User \"{}\" created", email.unwrap_or_default()));
    Ok(web::json_response(201, &json!({ "status": "success", "data": null })))
}

/// PUT /users/{user_id}
pub async fn update(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let user_id: i64 = args["user_id"].parse().unwrap_or(0);
    let mut values = web::body(&req);
    values.insert("id".into(), json!(user_id));
    validate(&g, &values, false).await?;
    values.shift_remove("id");
    if !is_granted_to_update(&g, &values, user_id, true).await? {
        web::log_notice(format!("User tried to update other user with id: {user_id}"));
        return forbidden("Not allowed to update user.");
    }
    const COLUMNS: [&str; 7] = ["first_name", "last_name", "email", "status", "user_role_id", "theme", "language"];
    if let Some(col) = values.keys().find(|k| !COLUMNS.contains(&k.as_str())) {
        return Err(AppError::InvalidOperation(format!("Not allowed to change user column {col}")).into());
    }
    let updated = crate::db::update(&g.state.db, "user", &values, user_id).await?;
    if updated {
        activity::log(&g, "updated", "user", Some(user_id), Some(Value::Object(values)), None).await?;
        return Ok(web::json_response(200, &json!({ "status": "success", "data": null })));
    }
    Ok(web::json_response(200, &json!({ "status": "warning", "message": "User wasn't updated" })))
}

/// DELETE /users/{user_id}
pub async fn delete(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g: G = web::g(&req);
    let user_id: i64 = args["user_id"].parse().unwrap_or(0);
    if !is_granted_to_delete(&g, user_id, true).await? {
        web::log_notice(format!("403 Forbidden, user {} tried to delete other user with id: {user_id}", g.user_id().unwrap_or(0)));
        return forbidden("Not allowed to delete user.");
    }
    let deleted = crate::db::soft_delete(&g.state.db, "user", "id", user_id).await?;
    if deleted {
        activity::log(&g, "deleted", "user", Some(user_id), None, None).await?;
        if g.user_id() == Some(user_id) {
            g.reset_session();
            g.flash("success", "Successfully deleted your account. You are now logged out.");
        } else {
            g.flash("success", g.t("Successfully deleted user."));
        }
        return Ok(web::json_response(200, &json!({ "status": "success" })));
    }
    Ok(web::json_response(200, &json!({ "status": "warning", "message": "User not deleted." })).with_added_header("Warning", "The account was not deleted"))
}
