//! Note module: client notes (list, create, update, delete, read redirect) and their privileges.

use crate::authz::{self, ADVISOR, CR, CRU, CRUD, MANAGING_ADVISOR, N, NEWCOMER, R};
use crate::validation::Validator;
use crate::web::{self, AppError, Globals, forbidden};
use crate::{activity, client, db, php, user};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::{Map, Value, json};
use slim::{Request, Response, RouteArgs};

const LOREM: &str = "Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed diam nonumy eirmod tempor \ninvidunt ut labore et dolore magna aliquyam erat, sed diam voluptua. At vero eos et accusam et justo \nduo dolores et ea rebum. Stet clita kasd gubergren, no sea takimata sanctus est Lorem ipsum dolor sit \namet. Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed diam nonumy eirmod tempor invidunt \nut labore et dolore magna aliquyam erat, sed diam voluptua. At vero eos et accusam et justo duo dolores \net ea rebum. Stet clita kasd gubergren, no sea takimata sanctus est Lorem ipsum dolor sit amet.";

// --- Authorization (the checkers use `(int)$session->get('user_id')`) ----------------------------

fn denied(g: &Globals, log: bool, what: &str) {
    if log {
        web::log_notice(format!("User {} tried to {what} note but isn't allowed", g.user_id().unwrap_or(0)));
    }
}

pub async fn is_granted_to_create(g: &Globals, is_main: i64, _client_owner: Option<i64>, log: bool) -> sqlx::Result<bool> {
    if let Some((_, own, h)) = authz::me_and_hierarchies(g).await?
        && ((is_main == 0 && own <= h.of(NEWCOMER)) || (is_main == 1 && own <= h.of(ADVISOR)))
    {
        return Ok(true);
    }
    denied(g, log, "create");
    Ok(false)
}

async fn is_granted_to_read(g: &Globals, note_owner: Option<i64>, client_owner: Option<i64>, hidden: Option<i64>, deleted: bool, log: bool) -> sqlx::Result<bool> {
    if let Some((me, own, h)) = authz::me_and_hierarchies(g).await?
        && own <= h.of(NEWCOMER)
        && (!deleted || own <= h.of(MANAGING_ADVISOR))
        && (matches!(hidden, None | Some(0)) || own <= h.of(ADVISOR) || Some(me) == client_owner || Some(me) == note_owner)
    {
        return Ok(true);
    }
    denied(g, log, "read");
    Ok(false)
}

async fn is_granted_to_update(g: &Globals, is_main: i64, note_owner: Option<i64>, log: bool) -> sqlx::Result<bool> {
    if let Some((me, own, h)) = authz::me_and_hierarchies(g).await?
        && ((is_main == 0 && (Some(me) == note_owner || own <= h.of(MANAGING_ADVISOR))) || (is_main == 1 && own <= h.of(ADVISOR)))
    {
        return Ok(true);
    }
    denied(g, log, "update");
    Ok(false)
}

async fn is_granted_to_delete(g: &Globals, note_owner: Option<i64>, log: bool) -> sqlx::Result<bool> {
    if let Some((me, own, h)) = authz::me_and_hierarchies(g).await?
        && (Some(me) == note_owner || own <= h.of(MANAGING_ADVISOR))
    {
        return Ok(true);
    }
    denied(g, log, "delete");
    Ok(false)
}

/// `NotePrivilegeDeterminer::getMainNotePrivilege`.
pub async fn main_note_privilege(g: &Globals, note_owner: Option<i64>, client_owner: Option<i64>) -> sqlx::Result<&'static str> {
    if is_granted_to_update(g, 1, note_owner, false).await? {
        return Ok(CRU);
    }
    if is_granted_to_create(g, 1, client_owner, false).await? {
        return Ok(CR);
    }
    // PHP passes `false` as $isDeleted here, so `$log` keeps its default (true).
    if is_granted_to_read(g, note_owner, client_owner, Some(0), false, true).await? {
        return Ok(R);
    }
    Ok(N)
}

/// `NotePrivilegeDeterminer::getNotePrivilege`.
async fn note_privilege(g: &Globals, note_owner: i64, client_owner: Option<i64>, hidden: Option<i64>, deleted: bool) -> sqlx::Result<&'static str> {
    if is_granted_to_delete(g, Some(note_owner), false).await? {
        return Ok(CRUD);
    }
    if is_granted_to_update(g, 0, Some(note_owner), false).await? {
        return Ok(CRU);
    }
    if is_granted_to_read(g, Some(note_owner), client_owner, hidden, deleted, false).await? {
        return Ok(R);
    }
    Ok(N)
}

// --- Finders -------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct NoteRow {
    id: i32,
    user_id: i32,
    client_id: i32,
    message: Option<String>,
    is_main: i8,
    created_at: NaiveDateTime,
}

/// `NoteFinder::findNote`.
async fn find_note(g: &Globals, id: i64) -> sqlx::Result<Option<NoteRow>> {
    sqlx::query_as("SELECT id, user_id, client_id, message, is_main, created_at FROM note WHERE deleted_at IS NULL AND id = ?")
        .bind(id)
        .fetch_optional(&g.state.db)
        .await
}

#[derive(sqlx::FromRow)]
struct ListRow {
    id: i32,
    client_id: i32,
    message: Option<String>,
    hidden: Option<i8>,
    updated_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
    deleted_at: Option<NaiveDateTime>,
    user_id: i32,
    user_full_name: Option<String>,
    client_full_name: Option<String>,
}

/// `NoteResultData::jsonSerialize`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteResult {
    id: Option<i32>,
    user_id: Option<i32>,
    client_id: Option<i32>,
    message: Option<String>,
    hidden: Option<i64>,
    created_at: Option<String>,
    updated_at: Option<String>,
    user_full_name: Option<String>,
    client_full_name: Option<String>,
    privilege: &'static str,
    is_client_message: i32,
}

const FIELDS: &str = "`note`.`id` AS `id`, `note`.`client_id` AS `client_id`, `note`.`message` AS `message`, `note`.`hidden` AS `hidden`, `note`.`updated_at` AS `updated_at`, `note`.`created_at` AS `created_at`, `note`.`deleted_at` AS `deleted_at`, `note`.`user_id` AS `user_id`";

/// PHP emulates prepares, and MySQL orders ties differently for the binary protocol, so the
/// ordered list queries go out as cakephp's exact SQL text. Only integers are inlined.
async fn text_rows(g: &Globals, sql: String) -> sqlx::Result<Vec<ListRow>> {
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).fetch_all(&g.state.db).await?;
    rows.iter().map(<ListRow as sqlx::FromRow<_>>::from_row).collect()
}

/// `setNotePrivilegeAndRemoveMessageOfHidden` + hydration.
async fn results(g: &Globals, rows: Vec<ListRow>, client_owner: Option<i64>) -> sqlx::Result<Vec<NoteResult>> {
    let mut out = vec![];
    for r in rows {
        let mut hidden = r.hidden.map(i64::from);
        let privilege = note_privilege(g, r.user_id.into(), client_owner, hidden, r.deleted_at.is_some()).await?;
        let mut message = r.message;
        if !privilege.contains('R') {
            let n = message.as_deref().map_or(0, str::len).min(LOREM.len());
            message = Some(collapse_whitespace(&LOREM[..n]));
            hidden = Some(1);
        }
        let date = |d: NaiveDateTime| php::date_long_short(g.locale(), d);
        out.push(NoteResult {
            id: Some(r.id),
            user_id: Some(r.user_id),
            client_id: Some(r.client_id),
            message,
            hidden,
            created_at: Some(date(r.created_at)),
            updated_at: r.updated_at.map(date),
            user_full_name: r.user_full_name,
            client_full_name: r.client_full_name,
            privilege,
            is_client_message: 0,
        });
    }
    Ok(out)
}

/// `preg_replace('/\s\s+/', ' ', $s)`.
fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    for c in s.chars() {
        if c.is_ascii_whitespace() || c == '\x0b' {
            run.push(c);
            continue;
        }
        out.push_str(if run.len() > 1 { " " } else { &run });
        run.clear();
        out.push(c);
    }
    out.push_str(if run.len() > 1 { " " } else { &run });
    out
}

fn numeric_error() -> slim::Result<Response> {
    Ok(web::json_response(422, &json!({ "status": "error", "message": "Value has to be numeric." })))
}

/// GET /notes
pub async fn fetch_list(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    let p = web::query(&req);
    let db = &g.state.db;
    let notes = if let Some(n) = p.get("most-recent") {
        if !php::is_numeric(n) {
            return numeric_error();
        }
        let sql = format!(
            "SELECT {FIELDS}, (CONCAT(IFNULL(user.first_name, \"\"), ' ', IFNULL(`user`.`last_name`, \"\"))) AS `user_full_name`, \
             (CONCAT(IFNULL(client.first_name, \"\"), ' ', IFNULL(`client`.`last_name`, \"\"))) AS `client_full_name` FROM `note` \
             INNER JOIN `user`  ON note.user_id = user.id LEFT JOIN `client` `client` ON note.client_id = client.id \
             WHERE ((`note`.`deleted_at`) IS NULL AND `note`.`is_main` = '0') ORDER BY `note`.`updated_at` DESC, `note`.`created_at` DESC LIMIT {}",
            php::to_int(n)
        );
        let rows = text_rows(&g, sql).await?;
        results(&g, rows, None).await?
    } else if let Some(c) = p.get("client_id") {
        if !php::is_numeric(c) {
            return numeric_error();
        }
        let client_id = php::to_int(c);
        let sql = format!(
            "SELECT {FIELDS}, (CONCAT(COALESCE(`user`.`first_name`, ''), ' ', COALESCE(`user`.`last_name`, ''))) AS `user_full_name`, \
             CAST(NULL AS CHAR) AS `client_full_name` FROM `note` LEFT JOIN `user` `user` ON note.user_id = user.id \
             LEFT JOIN `client` `client` ON note.client_id = client.id WHERE (`note`.`client_id` = '{client_id}' AND `note`.`is_main` = '0' \
             AND ((`note`.`deleted_at`) IS NULL OR `note`.`deleted_at` = `client`.`deleted_at`)) ORDER BY `note`.`created_at` DESC"
        );
        let rows = text_rows(&g, sql).await?;
        let owner = client::find_owner(&g, client_id).await?;
        let mut notes = results(&g, rows, owner).await?;
        #[allow(clippy::type_complexity)]
        let c: Option<(Option<String>, Option<String>, Option<String>, Option<i32>, NaiveDateTime, Option<NaiveDateTime>)> =
            sqlx::query_as("SELECT client_message, first_name, last_name, user_id, created_at, deleted_at FROM client WHERE id = ?")
                .bind(client_id)
                .fetch_optional(db)
                .await?;
        if let Some((Some(msg), first, last, owner, created, deleted)) = c
            && !msg.is_empty()
            && msg != "0"
            && client::is_granted_to_read(&g, owner.map(i64::from), deleted.is_some(), true).await?
        {
            notes.push(NoteResult {
                id: None,
                user_id: None,
                client_id: None,
                message: Some(msg),
                hidden: None,
                created_at: Some(php::date_long_short(g.locale(), created)),
                updated_at: None,
                user_full_name: Some(format!("{} {}", first.unwrap_or_default(), last.unwrap_or_default())),
                client_full_name: None,
                privilege: R,
                is_client_message: 1,
            });
        }
        notes
    } else if let Some(u) = p.get("user") {
        if !php::is_numeric(u) {
            return numeric_error();
        }
        let sql = format!(
            "SELECT {FIELDS}, (CONCAT(`user`.`first_name`, ' ', `user`.`last_name`)) AS `user_full_name`, CAST(NULL AS CHAR) AS `client_full_name` \
             FROM `note` INNER JOIN `user`  ON note.user_id = user.id WHERE (`note`.`user_id` = '{}' AND `note`.`is_main` = '0' AND (`note`.`deleted_at`) IS NULL)",
            php::to_int(u)
        );
        let rows = text_rows(&g, sql).await?;
        results(&g, rows, None).await?
    } else {
        vec![]
    };
    Ok(web::json_response(200, &notes))
}

/// GET /notes/{note_id}
pub async fn read_page(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    match find_note(&g, crate::auth::arg_id(&args, "note_id")).await? {
        Some(n) => {
            let url = web::url_for(&req, "client-read-page", &[("client_id", &n.client_id.to_string())], &[])?;
            Ok(web::redirect(&format!("{url}#note-{}-container", n.id)))
        }
        None => {
            g.flash("error", g.t("The note was not not found."));
            Ok(web::redirect(&web::url_for(&req, "client-list-page", &[], &[])?))
        }
    }
}

/// `NoteValidator::validateNoteValues`.
async fn validate(g: &Globals, values: &Map<String, Value>, create: bool) -> slim::Result<()> {
    let is_main = values.get("is_main").map_or(0, php::to_int) == 1;
    let main_exists = if is_main && create {
        let client_id = values.get("client_id").map_or(0, php::to_int);
        web::log_error(format!("Attempt to create main note but it already exists. Client: {client_id}"));
        sqlx::query_scalar::<_, i32>("SELECT id FROM note WHERE deleted_at IS NULL AND client_id = ? AND is_main = 1")
            .bind(client_id)
            .fetch_optional(&g.state.db)
            .await?
            .is_some()
    } else {
        false
    };
    let req = || Some(g.t("Field is required"));
    let mut v = Validator::new();
    v.require_presence("message", create, req())
        .max_length("message", 1000, g.tf("Maximum length is %d", &["1000"]))
        .require_presence("is_main", create, req())
        .rule("is_main", g.t("Request body is empty"), |_, data| !(data.len() == 1 && data.keys().next().map(String::as_str) == Some("is_main")))
        .require_presence("client_id", create, req());
    if is_main {
        v.allow_empty_string("message");
        if create {
            v.rule("is_main", g.t("Main note already exists"), move |_, _| !main_exists);
        }
    } else {
        v.min_length("message", 4, g.tf("Minimum length is %d", &["4"]));
    }
    Ok(v.check(values)?)
}

/// `NoteCreator::createNote` → (note id, user full name, formatted creation date).
pub async fn create_note(g: &Globals, mut values: Map<String, Value>) -> slim::Result<(i64, String, String)> {
    values.insert("user_id".into(), g.logged_in_user().into());
    validate(g, &values, true).await?;
    if !is_granted_to_create(g, values.get("is_main").map_or(0, php::to_int), None, true).await? {
        return forbidden(&g.tf("Not allowed to create %s", &[&g.t("note")]));
    }
    let note_id = db::insert(&g.state.db, "note", &values).await? as i64;
    if note_id != 0 {
        activity::log(g, "created", "note", Some(note_id), Some(Value::Object(values)), None).await?;
    }
    let me = user::find_user(&g.state.db, g.logged_in_user().unwrap_or(0)).await?.unwrap_or_default();
    let created = find_note(g, note_id).await?.map_or_else(php::now, |n| n.created_at);
    Ok((note_id, me.full_name(), php::date_long_short(g.locale(), created)))
}

/// POST /notes
pub async fn create(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let (id, name, date) = create_note(&g, web::body(&req)).await?;
    if id != 0 {
        let data = json!({ "status": "success", "data": { "userFullName": name, "noteId": id, "createdDateFormatted": date } });
        return Ok(web::json_response(201, &data));
    }
    let res = web::json_response(200, &json!({ "status": "warning", "message": "Note not created" }));
    Ok(res.with_added_header("Warning", "The note could not be created"))
}

/// PUT /notes/{note_id}
pub async fn update(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let note_id = crate::auth::arg_id(&args, "note_id");
    let mut values = web::body(&req);
    let from_db = find_note(&g, note_id).await?;
    let is_main = from_db.as_ref().map(|n| i64::from(n.is_main));
    values.insert("is_main".into(), is_main.into());
    validate(&g, &values, false).await?;
    if !is_granted_to_update(&g, is_main.unwrap_or(0), from_db.as_ref().map(|n| n.user_id.into()), true).await? {
        return forbidden("Not allowed to change note.");
    }
    let mut data = Map::new();
    for key in ["message", "hidden"] {
        if let Some(v) = values.get(key).filter(|v| !v.is_null()) {
            data.insert(key.into(), if key == "hidden" { php::to_int(v).into() } else { v.clone() });
        }
    }
    let updated = !data.is_empty() && db::update(&g.state.db, "note", &data, note_id).await?;
    activity::log(&g, "updated", "note", Some(note_id), Some(Value::Object(data)), None).await?;
    if updated {
        return Ok(web::json_response(200, &json!({ "status": "success", "data": null })));
    }
    let res = web::json_response(200, &json!({ "status": "warning", "message": "The note was not updated." }));
    Ok(res.with_added_header("Warning", "The note was not updated."))
}

/// DELETE /notes/{note_id}
pub async fn delete(req: Request, args: RouteArgs) -> slim::Result<Response> {
    let g = web::g(&req);
    let note_id = crate::auth::arg_id(&args, "note_id");
    let from_db = find_note(&g, note_id).await?;
    if from_db.as_ref().is_some_and(|n| n.is_main == 1) {
        return Err(AppError::InvalidOperation("The main note cannot be deleted.".into()).into());
    }
    if !is_granted_to_delete(&g, from_db.as_ref().map(|n| n.user_id.into()), true).await? {
        return forbidden("Not allowed to delete note.");
    }
    let deleted = db::soft_delete(&g.state.db, "note", "id", note_id).await?;
    if deleted {
        let message = from_db.and_then(|n| n.message);
        activity::log(&g, "deleted", "note", Some(note_id), Some(json!({ "message": message })), None).await?;
        return Ok(web::json_response(200, &json!({ "status": "success", "data": null })));
    }
    let res = web::json_response(200, &json!({ "status": "warning", "message": "Note has not been deleted." }));
    Ok(res.with_added_header("Warning", "The note was not deleted"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn collapse() {
        assert_eq!(super::collapse_whitespace("a \nb c  d"), "a b c d");
    }
}
