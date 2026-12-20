//! UserActivity module: the activity log every mutation writes, and the grouped activity list.

use crate::authz::{self, ADMIN, MANAGING_ADVISOR};
use crate::web::{self, G, Globals};
use crate::{filter, php, user};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::Value;
use slim::{Request, Response};

/// `UserActivityLogger::logUserActivity`.
pub async fn log(g: &Globals, action: &str, table: &str, row_id: Option<i64>, data: Option<Value>, user_id: Option<i64>) -> sqlx::Result<u64> {
    let (me, ip, ua) = g.network();
    let data = data.filter(|d| !matches!(d, Value::Array(a) if a.is_empty())).filter(|d| !matches!(d, Value::Object(o) if o.is_empty()));
    let r = sqlx::query("INSERT INTO user_activity (user_id, action, `table`, row_id, data, ip_address, user_agent) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(me.or(user_id))
        .bind(action)
        .bind(table)
        .bind(row_id)
        .bind(data.map(|d| php::json_default(&d)))
        .bind(ip)
        .bind(ua)
        .execute(&g.state.db)
        .await?;
    Ok(r.last_insert_id())
}

/// `UserActivity::getDisplayName`.
fn display_name(g: &Globals, action: &str) -> String {
    g.t(action)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i32,
    user_id: Option<i32>,
    action: String,
    table: Option<String>,
    row_id: Option<i32>,
    data: Option<String>,
    datetime: NaiveDateTime,
    ip_address: Option<String>,
    user_agent: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivityData {
    id: i32,
    user_id: Option<i32>,
    action: String,
    table: Option<String>,
    row_id: Option<i32>,
    data: Option<Value>,
    datetime: php::PhpDateTime,
    ip_address: Option<String>,
    user_agent: Option<String>,
    page_url: Option<String>,
    time_and_action_name: String,
}

/// `UserActivityReadAuthorizationChecker::isGrantedToReadUserActivity`.
pub async fn is_granted_to_read(g: &Globals, user_id: i64, log: bool) -> sqlx::Result<bool> {
    let Some(me) = g.logged_in_user() else { return Ok(false) };
    let db = &g.state.db;
    let (own, h) = match authz::me_and_hierarchies(g).await? {
        Some((_, own, h)) => (own, h),
        None => (authz::role_hierarchy(db, me).await?, std::sync::Arc::new(authz::hierarchies(db).await?)),
    };
    let other = authz::role_hierarchy(db, user_id).await?;
    if (own <= h.of(MANAGING_ADVISOR) && other >= h.of(MANAGING_ADVISOR)) || own <= h.of(ADMIN) || me == user_id {
        return Ok(true);
    }
    if log {
        web::log_notice(format!("User {me} tried to read activity of user {user_id} but isn't allowed."));
    }
    Ok(false)
}

/// `UserActivityListFinder::findUserActivityReport`.
async fn report(req: &Request, g: &Globals, user_ids: &Value) -> slim::Result<serde_json::Map<String, Value>> {
    let mut out = serde_json::Map::new();
    let ids: Vec<Value> = match user_ids {
        Value::Array(a) if !a.is_empty() => a.clone(),
        Value::Object(o) if !o.is_empty() => o.values().cloned().collect(),
        v if php::to_str(v).is_empty() || php::to_str(v) == "0" => return Ok(out),
        v => vec![v.clone()],
    };
    let mut granted = Vec::new();
    for id in &ids {
        let id = php::to_int(id);
        if is_granted_to_read(g, id, true).await? {
            granted.push(id);
        }
    }
    if granted.is_empty() {
        return Ok(out);
    }
    // PHP emulates prepares (text protocol); MySQL orders datetime ties differently for binary
    // prepared statements, so this query goes out as the same text as cakephp's. The ids are integers.
    let in_list = granted.iter().map(|id| format!("'{id}'")).collect::<Vec<_>>().join(",");
    let sql = format!("SELECT * FROM `user_activity` WHERE `user_id` IN ({in_list}) ORDER BY `datetime` DESC");
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).fetch_all(&g.state.db).await?;
    let rows = rows.iter().map(<Row as sqlx::FromRow<_>>::from_row).collect::<Result<Vec<Row>, _>>()?;
    for r in rows {
        let table = r.table.clone().unwrap_or_default();
        let row_id = r.row_id.map(|i| i.to_string()).unwrap_or_default();
        let page_url = web::url_for(req, &format!("{table}-read-page"), &[(&format!("{table}_id"), &row_id)], &[]).ok();
        let mut name = format!("{}: {}", r.datetime.format("%H:%M"), php::ucfirst(&display_name(g, &r.action)));
        if ids.len() > 1 {
            let u = user::find_user(&g.state.db, r.user_id.unwrap_or(0).into()).await?.unwrap_or_default();
            name = format!("<span style=\"color: var(--black-white-text-color)\">{}</span> • {name}", u.full_name());
        }
        let day = php::ucfirst(&php::date_full(g.locale(), r.datetime.date()));
        let data = ActivityData {
            id: r.id,
            user_id: r.user_id,
            action: r.action,
            table: r.table,
            row_id: r.row_id,
            data: r.data.and_then(|d| serde_json::from_str(&d).ok()),
            datetime: php::PhpDateTime::new(r.datetime),
            ip_address: r.ip_address,
            user_agent: r.user_agent,
            page_url,
            time_and_action_name: name,
        };
        match out.entry(day).or_insert_with(|| Value::Array(vec![])) {
            Value::Array(a) => a.push(serde_json::to_value(data)?),
            _ => unreachable!(),
        }
    }
    Ok(out)
}

/// GET /users/activity
pub async fn fetch_list(req: Request) -> slim::Result<Response> {
    let g: G = web::g(&req);
    let q = web::query(&req);
    let result = report(&req, &g, q.get("user").unwrap_or(&Value::Null)).await?;
    if let Some(ids) = q.get("filterIds") {
        filter::save_for_authenticated_user(&g, ids, filter::DASHBOARD_USER_ACTIVITY).await?;
    }
    Ok(web::json_response(200, &result))
}
