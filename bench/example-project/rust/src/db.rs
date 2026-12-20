//! QueryFactory helpers for the dynamic-column queries (update from request values, soft delete).

use serde_json::{Map, Value};
use sqlx::mysql::MySqlArguments;
use sqlx::query::Query;
use sqlx::{MySql, MySqlPool};

pub fn bind<'q>(q: Query<'q, MySql, MySqlArguments>, v: &Value) -> Query<'q, MySql, MySqlArguments> {
    match v {
        Value::Null => q.bind(None::<String>),
        Value::Bool(b) => q.bind(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => q.bind(i),
            None => q.bind(n.as_f64()),
        },
        Value::String(s) => q.bind(s.clone()),
        other => q.bind(other.to_string()),
    }
}

/// `UPDATE table SET ... WHERE id = ?`; true if a row changed (PDO MySQL rowCount).
pub async fn update(db: &MySqlPool, table: &str, values: &Map<String, Value>, id: i64) -> sqlx::Result<bool> {
    if values.is_empty() {
        return Ok(false);
    }
    let set = values.keys().map(|k| format!("`{k}` = ?")).collect::<Vec<_>>().join(", ");
    let sql = format!("UPDATE `{table}` SET {set} WHERE id = ?");
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    for v in values.values() {
        q = bind(q, v);
    }
    Ok(q.bind(id).execute(db).await?.rows_affected() > 0)
}

/// `softDeleteQuery(table)->where([col => id])`.
pub async fn soft_delete(db: &MySqlPool, table: &str, col: &str, id: i64) -> sqlx::Result<bool> {
    let sql = format!("UPDATE `{table}` SET deleted_at = ? WHERE `{col}` = ?");
    let now = crate::php::now().format("%Y-%m-%d %H:%M:%S").to_string();
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql)).bind(now).bind(id).execute(db).await?.rows_affected() > 0)
}

/// `insertQueryWithData($data)->into(table)`; returns the insert id.
pub async fn insert(db: &MySqlPool, table: &str, values: &Map<String, Value>) -> sqlx::Result<u64> {
    let cols = values.keys().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
    let sql = format!("INSERT INTO `{table}` ({cols}) VALUES ({})", vec!["?"; values.len()].join(", "));
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    for v in values.values() {
        q = bind(q, v);
    }
    Ok(q.execute(db).await?.last_insert_id())
}
