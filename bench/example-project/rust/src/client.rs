//! Client module: list (with filters), read page, create (web + API), update, delete, dropdowns.

use crate::authz::{self, ADVISOR, CR, CRU, CRUD, Hierarchies, MANAGING_ADVISOR, N, NEWCOMER};
use crate::filter::{self, FilterData};
use crate::validation::Validator;
use crate::web::{self, AppError, Globals, forbidden};
use crate::{activity, db, note, php, user};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Map, Value, json};
use slim::{Request, Response, RouteArgs};

pub const SEXES: [(&str, &str); 3] = [("M", "Male"), ("F", "Female"), ("O", "Other")];
const VIGILANCE: [(&str, &str); 3] = [("low", "Low"), ("medium", "Medium"), ("high", "High")];
const ACTION_PENDING: &str = "Action pending";

/// `client` joined with its user, status and main note; absent columns stay `None`.
#[derive(sqlx::FromRow, Default)]
#[sqlx(default)]
struct ClientRow {
    id: i32,
    first_name: Option<String>,
    last_name: Option<String>,
    birthdate: Option<NaiveDate>,
    location: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    sex: Option<String>,
    client_message: Option<String>,
    vigilance_level: Option<String>,
    user_id: Option<i32>,
    client_status_id: Option<i32>,
    updated_at: Option<NaiveDateTime>,
    created_at: Option<NaiveDateTime>,
    deleted_at: Option<NaiveDateTime>,
    main_note_id: Option<i32>,
    note_message: Option<String>,
    note_hidden: Option<i8>,
    note_user_id: Option<i32>,
    note_updated_at: Option<NaiveDateTime>,
}

fn ymd_his(d: Option<NaiveDateTime>) -> Value {
    d.map_or(Value::Null, |d| d.format("%Y-%m-%d %H:%M:%S").to_string().into())
}

impl ClientRow {
    fn owner(&self) -> Option<i64> {
        self.user_id.filter(|&u| u != 0).map(i64::from)
    }
    fn sex(&self) -> Option<&str> {
        self.sex.as_deref().filter(|s| !s.is_empty() && *s != "0")
    }
    fn vigilance(&self) -> Option<&str> {
        self.vigilance_level.as_deref().filter(|v| VIGILANCE.iter().any(|(k, _)| k == v))
    }
    /// `ClientData::jsonSerialize`.
    fn json(&self) -> Map<String, Value> {
        let Value::Object(m) = json!({
            "id": self.id, "firstName": self.first_name, "lastName": self.last_name,
            "birthdate": self.birthdate.map(|b| b.format("%Y-%m-%d").to_string()),
            "location": self.location, "phone": self.phone, "email": self.email, "sex": self.sex(),
            "clientMessage": self.client_message, "vigilanceLevel": self.vigilance(), "userId": self.owner(),
            "clientStatusId": self.client_status_id.filter(|&s| s != 0),
            "updatedAt": ymd_his(self.updated_at), "createdAt": ymd_his(self.created_at), "deletedAt": ymd_his(self.deleted_at),
            "age": self.birthdate.map(php::age),
        }) else {
            unreachable!()
        };
        m
    }
}

// --- Authorization -------------------------------------------------------------------------------

/// `ClientReadAuthorizationChecker::isGrantedToRead`.
pub async fn is_granted_to_read(g: &Globals, _owner: Option<i64>, deleted: bool, log: bool) -> sqlx::Result<bool> {
    if let Some((_, own, h)) = authz::me_and_hierarchies(g).await?
        && ((own <= h.of(NEWCOMER) && !deleted) || own <= h.of(MANAGING_ADVISOR))
    {
        return Ok(true);
    }
    if log {
        web::log_notice(format!("User {} tried to read client but isn't allowed.", g.logged_in_user().unwrap_or(0)));
    }
    Ok(false)
}

/// `ClientAssignUserAuthorizationChecker::isGrantedToAssignUserToClient` (`===` against the int id).
fn assign_ok(me: i64, assigned: &Value, own: i64, h: &Hierarchies) -> bool {
    own <= h.of(ADVISOR) && (assigned.as_i64() == Some(me) || assigned.is_null() || own <= h.of(MANAGING_ADVISOR))
}

async fn is_granted_to_assign(g: &Globals, assigned: &Value) -> sqlx::Result<bool> {
    Ok(authz::me_and_hierarchies(g).await?.is_some_and(|(me, own, h)| assign_ok(me, assigned, own, &h)))
}

/// `ClientDeleteAuthorizationChecker::isGrantedToDelete`.
async fn is_granted_to_delete(g: &Globals, log: bool) -> sqlx::Result<bool> {
    if let Some((_, own, h)) = authz::me_and_hierarchies(g).await?
        && own <= h.of(MANAGING_ADVISOR)
    {
        return Ok(true);
    }
    if log {
        web::log_notice(format!("User {} tried to delete client but isn't allowed.", g.logged_in_user().unwrap_or(0)));
    }
    Ok(false)
}

/// `ClientUpdateAuthorizationChecker::isGrantedToUpdate`.
async fn is_granted_to_update(g: &Globals, data: &Map<String, Value>, owner: Option<i64>, log: bool) -> sqlx::Result<bool> {
    let Some((me, own, h)) = authz::me_and_hierarchies(g).await? else { return Ok(false) };
    let mut granted: Vec<&str> = vec![];
    if own <= h.of(ADVISOR) {
        granted.extend(["personal_info", "first_name", "last_name", "birthdate", "location", "phone", "email", "sex", "vigilance_level"]);
        if (Some(me) == owner || own <= h.of(MANAGING_ADVISOR)) && data.contains_key("client_status_id") {
            granted.push("client_status_id");
        }
        if let Some(assigned) = data.get("user_id")
            && assign_ok(me, assigned, own, &h)
        {
            granted.push("user_id");
        }
        if data.contains_key("deleted_at") && is_granted_to_delete(g, log).await? {
            granted.push("deleted_at");
        }
    }
    for (key, value) in data {
        if !granted.contains(&key.as_str()) {
            if log {
                web::log_notice(format!("User {me} tried to update client but isn't allowed to change{key} to \"{}\".", php::to_str(value)));
            }
            return Ok(false);
        }
    }
    Ok(true)
}

/// `ClientPrivilegeDeterminer::getMutationPrivilege`.
async fn mutation_privilege(g: &Globals, owner: Option<i64>, column: &str) -> sqlx::Result<&'static str> {
    if is_granted_to_delete(g, false).await? {
        return Ok(CRUD);
    }
    if is_granted_to_update(g, &Map::from_iter([(column.to_string(), json!("value"))]), owner, false).await? {
        return Ok(CRU);
    }
    Ok(N)
}

/// `ClientCreateAuthorizationChecker::isGrantedToCreate`.
async fn is_granted_to_create(g: &Globals, assigned: Option<&Value>) -> sqlx::Result<bool> {
    let me = g.logged_in_user().unwrap_or(0);
    if let Some((me, own, h)) = authz::me_and_hierarchies(g).await?
        && own <= h.of(ADVISOR)
        && assigned.is_none_or(|a| assign_ok(me, a, own, &h))
    {
        return Ok(true);
    }
    web::log_notice(format!("User {me} tried to create client but isn't allowed."));
    Ok(false)
}

// --- Finders -------------------------------------------------------------------------------------

/// `findAllClientStatusesMappedByIdName`.
pub async fn statuses(g: &Globals, translated: bool) -> sqlx::Result<Vec<(i64, String)>> {
    let rows: Vec<(i32, String)> = sqlx::query_as("SELECT id, name FROM client_status WHERE deleted_at IS NULL").fetch_all(&g.state.db).await?;
    Ok(rows.into_iter().map(|(id, name)| (id.into(), if translated { g.t(&name) } else { name })).collect())
}

fn display_names(g: &Globals, list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(k, v)| (k.to_string(), g.t(v))).collect()
}

fn str_map(pairs: &[(String, String)]) -> Value {
    Value::Object(pairs.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect())
}

pub async fn find_owner(g: &Globals, client_id: i64) -> sqlx::Result<Option<i64>> {
    let owner: Option<Option<i32>> = sqlx::query_scalar("SELECT user_id FROM client WHERE id = ?").bind(client_id).fetch_optional(&g.state.db).await?;
    Ok(owner.flatten().map(i64::from))
}

struct Dropdown {
    statuses: Vec<(i64, String)>,
    users: Vec<(i64, String)>,
    sexes: Vec<(String, String)>,
    vigilance: Vec<(String, String)>,
}

impl Dropdown {
    fn json(&self) -> Value {
        json!({ "statuses": user::int_map(&self.statuses), "users": user::int_map(&self.users),
            "sexes": str_map(&self.sexes), "vigilanceLevel": str_map(&self.vigilance) })
    }
}

/// `ClientDropdownFinder::findClientDropdownValues`.
async fn dropdown(g: &Globals, assigned: Option<i64>) -> sqlx::Result<Dropdown> {
    let mut granted = vec![];
    for u in user::find_all(&g.state.db).await? {
        let id = i64::from(u.id);
        if assigned == Some(id) || is_granted_to_assign(g, &json!(id)).await? {
            granted.push(u);
        }
    }
    Ok(Dropdown {
        statuses: statuses(g, true).await?,
        users: user::abbreviate(&granted),
        sexes: display_names(g, &SEXES),
        vigilance: display_names(g, &VIGILANCE),
    })
}

/// GET /clients/dropdown-options
pub async fn dropdown_options(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    Ok(web::json_response(200, &dropdown(&g, None).await?.json()))
}

// --- List ----------------------------------------------------------------------------------------

fn filter_error(msg: &str) -> slim::Result<Response> {
    Ok(web::json_response(422, &json!({ "status": "error", "message": msg })))
}

/// One `column => value` of ClientFilterWhereConditionBuilder (`''` → `IS NULL`).
fn cond(column: &str, value: &Value, binds: &mut Vec<Value>) -> String {
    let column = if column.contains('.') { column.to_string() } else { format!("client.{column}") };
    if value.is_null() || value.as_str() == Some("") {
        format!("{column} IS NULL")
    } else {
        binds.push(value.clone());
        format!("{column} = ?")
    }
}

/// GET /clients
pub async fn fetch_list(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    let p = web::query(&req);
    let (mut wh, mut binds): (Vec<String>, Vec<Value>) = (vec![], vec![]);
    let mut not_deleted = true;
    let valid = |v: &Value| php::is_numeric(v) || v.as_str() == Some("") || v.is_array() || v.is_object();
    let mut column_filter = |col: &str, v: &Value, wh: &mut Vec<String>| match v {
        Value::Array(_) | Value::Object(_) => {
            let items: Vec<Value> = match v {
                Value::Array(a) => a.clone(),
                Value::Object(o) => o.values().cloned().collect(),
                _ => unreachable!(),
            };
            let ors: Vec<String> = items.iter().map(|i| cond(col, i, &mut binds)).collect();
            wh.push(format!("({})", ors.join(" OR ")));
        }
        v => wh.push(cond(col, v, &mut binds)),
    };
    if let Some(u) = p.get("user") {
        if !valid(u) {
            return filter_error("Invalid filter format \"user\".");
        }
        column_filter("user_id", u, &mut wh);
    }
    if p.get("deleted-assigned-user").is_some_and(|v| php::to_int(v) == 1) {
        wh.push("user.deleted_at IS NOT NULL".into());
    }
    if p.get("include-deleted").is_some_and(|v| php::to_int(v) == 1) {
        not_deleted = false;
    }
    if p.get("deleted").is_some_and(|v| php::to_int(v) == 1) {
        not_deleted = false;
        wh.push("client.deleted_at IS NOT NULL".into());
    }
    if let Some(s) = p.get("status") {
        if !valid(s) {
            return filter_error("Invalid filter format \"status\".");
        }
        column_filter("client_status_id", s, &mut wh);
    }
    if not_deleted {
        wh.push("client.deleted_at IS NULL".into());
    }
    if let Some(name) = p.get("name") {
        let name = php::to_str(name);
        let like = |s: &str| Value::String(format!("%{s}%"));
        let mut ors = vec!["client.first_name LIKE ?", "client.last_name LIKE ?", "CONCAT(client.first_name, ' ', client.last_name) LIKE ?"]
            .join(" OR ");
        binds.extend([like(&name), like(&name), like(&name)]);
        if let Some((a, b)) = name.split_once(' ') {
            ors.push_str(" OR ((client.first_name LIKE ? AND client.last_name LIKE ?) OR (client.first_name LIKE ? AND client.last_name LIKE ?))");
            binds.extend([like(a), like(b), like(b), like(a)]);
        }
        wh.push(format!("({ors})"));
    }
    if let Some(r) = p.get("recently-assigned") {
        let date = if php::to_int(r) == 1 {
            php::now() - chrono::Duration::weeks(1)
        } else if let Some(d) = php::parse_date(&php::to_str(r)) {
            d.and_hms_opt(0, 0, 0).unwrap()
        } else {
            return filter_error("Invalid filter format \"recently-assigned\".");
        };
        wh.push("client.assigned_at > ?".into());
        binds.push(date.format("%Y-%m-%d %H:%M:%S").to_string().into());
        wh.push("client.user_id IS NOT NULL".into());
    }
    if p.get("saveFilter").is_some_and(|v| php::to_int(v) == 1) {
        filter::save_for_authenticated_user(&g, p.get("filterIds").unwrap_or(&Value::Null), filter::CLIENT_LIST).await?;
    }
    let sql = format!(
        "SELECT client.id, client.first_name, client.last_name, client.birthdate, client.email, client.location, client.phone, \
         client.sex, client.user_id, client.client_status_id, client.deleted_at FROM client \
         LEFT JOIN user ON client.user_id = user.id LEFT JOIN client_status ON client.client_status_id = client_status.id WHERE {}",
        wh.join(" AND ")
    );
    let mut q = sqlx::query_as::<_, ClientRow>(sqlx::AssertSqlSafe(sql));
    for b in &binds {
        q = match b {
            Value::Number(n) => q.bind(n.as_i64()),
            v => q.bind(php::to_str(v)),
        };
    }
    let rows = q.fetch_all(&g.state.db).await?;
    let mut clients = vec![];
    for r in rows {
        if !is_granted_to_read(&g, r.owner(), r.deleted_at.is_some(), true).await? {
            continue;
        }
        let mut c = r.json();
        c.insert("clientStatusPrivilege".into(), Value::Null);
        c.insert("assignedUserPrivilege".into(), mutation_privilege(&g, r.owner(), "user_id").await?.into());
        c.insert("clientStatusPrivilege".into(), mutation_privilege(&g, r.owner(), "client_status_id").await?.into());
        clients.push((r.owner(), c));
    }
    let statuses = statuses(&g, true).await?;
    let users = user::abbreviate(&user::find_all(&g.state.db).await?);
    let mut authorized = vec![];
    for (owner, c) in clients {
        if is_granted_to_read(&g, owner, false, true).await? {
            authorized.push(Value::Object(c));
        }
    }
    let out = json!({
        "clients": authorized, "statuses": user::int_map(&statuses), "users": user::int_map(&users),
        "sexes": { "M": "Male", "F": "Female", "O": "Other" },
    });
    Ok(web::json_response(200, &out))
}

/// GET /clients/list
pub async fn list_page(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    let me = g.user_id();
    let newcomer = || authz::is_authorized_by_role(&g, NEWCOMER);
    let fd = |name: String, param: &str, value: Option<String>, cat: Option<String>, authorized: bool| FilterData {
        name,
        param_name: param.into(),
        param_value: value,
        category: cat,
        authorized,
    };
    let mut all: Vec<(String, FilterData)> = vec![
        ("unassigned".into(), fd(g.t("Unassigned"), "user", None, None, newcomer().await?)),
        ("assigned_to_me".into(), fd(g.t("Assigned to me"), "user", me.map(|m| m.to_string()), None, newcomer().await?)),
        ("deleted".into(), fd(g.t("Deleted"), "deleted", Some("1".into()), None, authz::is_authorized_by_role(&g, MANAGING_ADVISOR).await?)),
    ];
    for (id, name) in statuses(&g, true).await? {
        all.push((format!("status_{id}"), fd(name, "status", Some(id.to_string()), Some(g.t("Status")), newcomer().await?)));
    }
    for (id, name) in user::abbreviate(&user::find_all(&g.state.db).await?) {
        if Some(id) != me {
            let label = format!("{} {name}", g.t("Assigned to"));
            all.push((format!("user_{id}"), fd(label, "user", Some(id.to_string()), Some(g.t("Other user")), newcomer().await?)));
        }
    }
    all.push((
        "deleted_assigned_user".into(),
        fd(g.t("Deleted assigned user"), "deleted-assigned-user", Some("1".into()), Some(g.t("Other user")), authz::is_authorized_by_role(&g, ADVISOR).await?),
    ));
    let (active, inactive) = filter::active_and_inactive(&g, all, filter::CLIENT_LIST).await?;
    let create = if is_granted_to_create(&g, None).await? { CR } else { N };
    let data = json!({
        "clientListFilters": { "active": active, "inactive": inactive }, "clientCreatePrivilege": create,
        "css": ["assets/general/page-component/form/form.css", "assets/general/page-component/filter-chip/filter-chip.css",
            "assets/general/page-component/skeleton-loader/skeleton-loader.css", "assets/general/page-component/button/plus-button.css",
            "assets/general/page-component/modal/form-modal.css", "assets/client/list/client-list.css",
            "assets/client/list/client-list-skeleton-loader.css"],
        "jsModules": ["assets/client/list/client-list-main.js", "assets/client/create/client-create-main.js"],
    });
    web::render(&req, 200, "client/clients-list.html", data)
}

// --- Read ----------------------------------------------------------------------------------------

/// GET /clients/{client_id}
pub async fn read_page(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    let client_id = crate::auth::arg_id(&args, "client_id");
    let row: ClientRow = sqlx::query_as(
        "SELECT client.id, client.first_name, client.last_name, client.birthdate, client.location, client.phone, client.email, \
         client.sex, client.client_message, client.vigilance_level, client.user_id, client.client_status_id, client.updated_at, \
         client.created_at, client.deleted_at, note.id AS main_note_id, note.message AS note_message, note.hidden AS note_hidden, \
         note.user_id AS note_user_id, note.updated_at AS note_updated_at FROM client \
         LEFT JOIN user ON client.user_id = user.id LEFT JOIN client_status ON client.client_status_id = client_status.id \
         LEFT JOIN note ON client.id = note.client_id AND note.is_main = 1 WHERE client.id = ?",
    )
    .bind(client_id)
    .fetch_optional(&g.state.db)
    .await?
    .unwrap_or_default();
    if row.id == 0 || !is_granted_to_read(&g, row.owner(), row.deleted_at.is_some(), true).await? {
        return forbidden("Not allowed to read client.");
    }
    let owner = row.owner();
    let general = mutation_privilege(&g, owner, "personal_info").await?;
    let note_privilege = note::main_note_privilege(&g, row.note_user_id.map(i64::from), owner).await?;
    let assigned = mutation_privilege(&g, owner, "user_id").await?;
    let status = mutation_privilege(&g, owner, "client_status_id").await?;
    let note_create = if note::is_granted_to_create(&g, 0, owner, false).await? { CR } else { N };
    let notes_amount: i64 = sqlx::query_scalar(
        "SELECT COUNT(n.id) FROM client LEFT JOIN note n ON n.client_id = client.id WHERE client.id = ? AND n.is_main = 0 AND n.deleted_at IS NULL",
    )
    .bind(client_id)
    .fetch_one(&g.state.db)
    .await?;
    let dd = dropdown(&g, owner).await?;
    let sexes = dd.sexes.clone();
    let vigilance = dd.vigilance.clone();
    let name_of = |list: &[(String, String)], k: Option<&str>| k.and_then(|k| list.iter().find(|(l, _)| l == k)).map(|(_, v)| v.clone());
    let email_parts: Option<Vec<String>> = row.email.as_deref().filter(|e| !e.is_empty() && *e != "0").map(|e| e.splitn(2, '@').map(str::to_string).collect());
    let mut c = row.json();
    c.extend(
        json!({
            "birthdateFormatted": row.birthdate.map(|b| b.format("%d.%m.%Y").to_string()),
            "sexName": name_of(&sexes, row.sex()), "vigilanceLevelName": name_of(&vigilance, row.vigilance()),
            "emailParts": email_parts, "notesAmount": notes_amount, "generalPrivilege": general,
            "clientStatusPrivilege": status, "assignedUserPrivilege": assigned, "noteCreationPrivilege": note_create,
            "mainNoteData": { "id": row.main_note_id, "message": row.note_message, "privilege": note_privilege },
        })
        .as_object()
        .unwrap()
        .clone(),
    );
    let data = json!({
        "clientReadData": c,
        "dropdownValues": { "statuses": dd.statuses, "users": dd.users, "sexes": sexes, "vigilanceLevel": vigilance },
        "css": ["assets/general/page-component/form/form.css", "assets/general/page-component/modal/alert-modal.css",
            "assets/general/page-component/loader/animated-checkmark.css", "assets/general/page-component/button/plus-button.css",
            "assets/general/page-component/skeleton-loader/skeleton-loader.css", "assets/client/read/client-read-note-skeleton-loader.css",
            "assets/general/page-component/contenteditable/contenteditable.css", "assets/client/note/client-note.css",
            "assets/client/read/client-read.css"],
        "js": [],
        "jsModules": ["assets/client/read/client-read-main.js"],
    });
    web::render(&req, 200, "client/client-read.html", data)
}

// --- Create / update / delete --------------------------------------------------------------------

/// `ClientValidator::validateClientValues`.
async fn validate(g: &Globals, values: &Map<String, Value>, create: bool) -> slim::Result<()> {
    let db = &g.state.db;
    let present = |k: &str| values.get(k).filter(|v| !v.is_null() && v.as_str() != Some(""));
    let status_exists = match present("client_status_id") {
        Some(v) => sqlx::query_scalar::<_, i32>("SELECT id FROM client_status WHERE id = ? AND deleted_at IS NULL")
            .bind(php::to_int(v))
            .fetch_optional(db)
            .await?
            .is_some(),
        None => false,
    };
    let user_exists = match present("user_id") {
        Some(v) => user::find_user(db, php::to_int(v)).await?.and_then(|u| u.email).is_some_and(|e| !e.is_empty() && e != "0"),
        None => false,
    };
    let req = || Some(g.t("Field is required"));
    let (min, max) = (|n: usize| g.tf("Minimum length is %d", &[&n.to_string()]), |n: usize| g.tf("Maximum length is %d", &[&n.to_string()]));
    let invalid = g.t("Invalid option");
    let mut v = Validator::new();
    for (name, lo, hi) in [("first_name", 2, 100), ("last_name", 2, 100)] {
        v.require_presence(name, create, req()).allow_empty_string(name).min_length(name, lo, min(lo)).max_length(name, hi, max(hi));
    }
    v.require_presence("email", create, req()).allow_empty_string("email").email("email", g.t("Invalid email"));
    let date = |v: &Value| v.as_str().and_then(php::parse_date);
    v.require_presence("birthdate", create, req())
        .allow_empty_string("birthdate")
        .rule_last("birthdate", g.t("Invalid date value"), move |v, _| date(v).is_some())
        .rule("birthdate", g.t("Cannot be in the future"), move |v, _| date(v).is_some_and(|d| d <= php::now().date()))
        .rule("birthdate", g.t("Cannot be older than 130 years"), move |v, _| {
            date(v).is_some_and(|d| d.and_hms_opt(0, 0, 0).unwrap() >= php::now() - chrono::Duration::days(365 * 130 + 32))
        });
    for (name, lo, hi) in [("location", 2, 100), ("phone", 3, 20)] {
        v.require_presence(name, create, req()).allow_empty_string(name).min_length(name, lo, min(lo)).max_length(name, hi, max(hi));
    }
    v.require_presence("sex", false, None).allow_empty_string("sex").in_list("sex", &["M", "F", "O", ""], "Invalid option".into());
    v.require_presence("vigilance_level", false, None)
        .allow_empty_string("vigilance_level")
        .rule("vigilance_level", invalid.clone(), |v, _| v.as_str().is_some_and(|s| VIGILANCE.iter().any(|(k, _)| *k == s)));
    v.require_presence("client_message", false, None)
        .allow_empty_string("client_message")
        .min_length("client_message", 3, min(3))
        .max_length("client_message", 1000, max(1000));
    v.require_presence("client_status_id", create, req())
        .not_empty_string("client_status_id", g.t("Required"))
        .numeric("client_status_id", g.t("Invalid option format"))
        .rule("client_status_id", invalid.clone(), move |_, _| status_exists);
    v.require_presence("user_id", false, None)
        .allow_empty_string("user_id")
        .numeric("user_id", g.t("Invalid option format"))
        .rule("user_id", invalid, move |_, _| user_exists);
    Ok(v.check(values)?)
}

/// `ClientData::toArrayForDatabase` for submitted values.
fn for_database(values: &Map<String, Value>) -> Map<String, Value> {
    let get = |k: &str| values.get(k).cloned().unwrap_or(Value::Null);
    let non_empty = |k: &str| values.get(k).filter(|v| !php::empty(v)).cloned();
    // `new DateTimeImmutable('')` is now, so an empty birthdate becomes today.
    let birthdate = values.get("birthdate").filter(|b| !b.is_null()).map(|b| {
        let b = php::to_str(b);
        if b.is_empty() { php::now().date() } else { php::parse_date(&b).unwrap_or_else(|| php::now().date()) }.format("%Y-%m-%d").to_string()
    });
    let vigilance = values.get("vigilance_level").and_then(Value::as_str).filter(|s| VIGILANCE.iter().any(|(k, _)| k == s));
    let Value::Object(m) = json!({
        "first_name": get("first_name"), "last_name": get("last_name"), "birthdate": birthdate, "location": get("location"),
        "phone": get("phone"), "email": get("email"), "sex": non_empty("sex"), "client_message": get("client_message"),
        "vigilance_level": vigilance, "user_id": non_empty("user_id").map(|v| php::to_int(&v)),
        "client_status_id": non_empty("client_status_id").map(|v| php::to_int(&v)),
    }) else {
        unreachable!()
    };
    m
}

/// POST /clients
pub async fn create(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let values = web::body(&req);
    validate(&g, &values, true).await?;
    let row = for_database(&values);
    if !is_granted_to_create(&g, Some(&row["user_id"])).await? {
        return forbidden("Not allowed to create client.");
    }
    let client_id = db::insert(&g.state.db, "client", &row).await? as i64;
    let activity_id = activity::log(&g, "created", "client", Some(client_id), Some(Value::Object(row)), None).await?;
    if values.get("message").is_some_and(|m| !php::empty(m)) {
        let note = json!({ "message": values["message"], "client_id": client_id, "user_id": g.logged_in_user(), "is_main": 1 });
        if let Err(e) = note::create_note(&g, note.as_object().unwrap().clone()).await {
            if matches!(e.downcast_ref::<AppError>(), Some(AppError::Validation(_))) {
                sqlx::query("DELETE FROM client WHERE id = ?").bind(client_id).execute(&g.state.db).await?;
                sqlx::query("DELETE FROM user_activity WHERE id = ?").bind(activity_id).execute(&g.state.db).await?;
            }
            return Err(e);
        }
    }
    Ok(web::json_response(201, &json!({ "status": "success", "data": null })))
}

/// CorsMiddleware for the `/api` group (`allowed_origin` is null in prod).
pub async fn cors(req: Request, next: slim::Next) -> slim::Result<Response> {
    let res = if req.method() == "OPTIONS" { Response::new() } else { next.handle(req).await? };
    Ok(res
        .with_header("Access-Control-Allow-Credentials", "true")
        .with_header("Access-Control-Allow-Origin", "")
        .with_header("Access-Control-Allow-Headers", "*")
        .with_header("Access-Control-Allow-Methods", "GET, POST, PUT, PATCH, DELETE, OPTIONS")
        .with_header("Cache-Control", "no-store, no-cache, must-revalidate, max-age=0")
        .with_header("Pragma", "no-cache"))
}

/// POST /api/clients
pub async fn api_create(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let mut values = web::body(&req);
    let status: Option<i32> = sqlx::query_scalar("SELECT id FROM client_status WHERE name = ? AND deleted_at IS NULL")
        .bind(ACTION_PENDING)
        .fetch_optional(&g.state.db)
        .await?;
    values.insert("client_status_id".into(), status.into());
    validate(&g, &values, true).await?;
    let client_id = db::insert(&g.state.db, "client", &values).await? as i64;
    activity::log(&g, "created", "client", Some(client_id), Some(Value::Object(values)), None).await?;
    Ok(web::json_response(201, &json!({ "status": "success", "data": null })))
}

const UPDATABLE: [&str; 11] =
    ["client_status_id", "user_id", "first_name", "last_name", "phone", "location", "birthdate", "email", "sex", "vigilance_level", "deleted_at"];

/// PUT /clients/{client_id}
pub async fn update(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let client_id = crate::auth::arg_id(&args, "client_id");
    let values = web::body(&req);
    validate(&g, &values, false).await?;
    let owner = find_owner(&g, client_id).await?;
    if !is_granted_to_update(&g, &values, owner, true).await? {
        let mut failed = Map::from_iter([("status".to_string(), json!("FAILED"))]);
        failed.extend(values.clone());
        activity::log(&g, "updated", "client", Some(client_id), Some(Value::Object(failed)), None).await?;
        return forbidden("Not allowed to update client.");
    }
    let mut data = Map::new();
    for (column, value) in &values {
        if !UPDATABLE.contains(&column.as_str()) {
            return Err(AppError::InvalidOperation(format!("Not allowed to change client column {column}")).into());
        }
        data.insert(column.clone(), if value.as_str() == Some("") { Value::Null } else { value.clone() });
    }
    let mut response_data = Value::Null;
    if let Some(b) = data.get("birthdate").filter(|b| !b.is_null()) {
        if php::empty(b) {
            data.insert("birthdate".into(), Value::Null);
        } else if let Some(d) = b.as_str().and_then(php::parse_date) {
            data.insert("birthdate".into(), d.format("%Y-%m-%d").to_string().into());
            response_data = json!({ "age": php::age(d) });
        }
    }
    if data.get("user_id").is_some_and(|u| !u.is_null()) {
        data.insert("assigned_at".into(), php::now().format("%Y-%m-%d %H:%M:%S").to_string().into());
    }
    let restore_from: Option<Option<NaiveDateTime>> = if data.get("deleted_at").is_some_and(Value::is_null) {
        Some(sqlx::query_scalar("SELECT deleted_at FROM client WHERE id = ?").bind(client_id).fetch_optional(&g.state.db).await?.flatten())
    } else {
        None
    };
    let updated = db::update(&g.state.db, "client", &data, client_id).await?;
    if updated {
        if let Some(Some(deleted_at)) = restore_from {
            let fmt = |d: NaiveDateTime| d.format("%Y-%m-%d %H:%M:%S").to_string();
            sqlx::query("UPDATE note SET deleted_at = NULL WHERE client_id = ? AND deleted_at BETWEEN ? AND ?")
                .bind(client_id)
                .bind(fmt(deleted_at - chrono::Duration::seconds(2)))
                .bind(fmt(deleted_at + chrono::Duration::seconds(2)))
                .execute(&g.state.db)
                .await?;
        }
        activity::log(&g, "updated", "client", Some(client_id), Some(Value::Object(data)), None).await?;
        return Ok(web::json_response(200, &json!({ "status": "success", "data": response_data })));
    }
    let res = web::json_response(200, &json!({ "status": "warning", "message": "The client was not updated.", "data": response_data }));
    Ok(res.with_added_header("Warning", "The client was not updated."))
}

/// DELETE /clients/{client_id}
pub async fn delete(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let client_id = crate::auth::arg_id(&args, "client_id");
    let _owner = find_owner(&g, client_id).await?;
    if !is_granted_to_delete(&g, true).await? {
        return forbidden("Not allowed to delete client.");
    }
    let now = php::now().format("%Y-%m-%d %H:%M:%S").to_string();
    sqlx::query("UPDATE note SET deleted_at = ? WHERE client_id = ? AND deleted_at IS NULL").bind(&now).bind(client_id).execute(&g.state.db).await?;
    let deleted = db::soft_delete(&g.state.db, "client", "id", client_id).await?;
    if deleted {
        activity::log(&g, "deleted", "client", Some(client_id), None, None).await?;
        g.flash("success", g.t("Successfully deleted client."));
        return Ok(web::json_response(200, &json!({ "status": "success", "data": null })));
    }
    let res = web::json_response(200, &json!({ "status": "warning", "message": "Client has not been deleted." }));
    g.flash("warning", "The client was not deleted");
    Ok(res.with_added_header("Warning", "The client has not been deleted."))
}
