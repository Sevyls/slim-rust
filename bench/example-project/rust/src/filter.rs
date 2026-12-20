//! FilterSetting module: per-user saved filters (client list, dashboard panels, activity filters).

use crate::php;
use crate::web::Globals;
use serde::Serialize;
use serde_json::Value;

pub const CLIENT_LIST: &str = "client-list";
pub const DASHBOARD_USER_ACTIVITY: &str = "dashboard-user-activity";
pub const DASHBOARD_PANEL: &str = "dashboard-panel";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FilterData {
    pub name: String,
    pub param_name: String,
    pub param_value: Option<String>,
    pub category: Option<String>,
    pub authorized: bool,
}

/// Category → (filter id → filter), both in insertion order (a null category is PHP's `""` key).
pub type Grouped = Vec<(String, Vec<(String, FilterData)>)>;

fn push(out: &mut Grouped, id: String, f: FilterData) {
    let cat = f.category.clone().unwrap_or_default();
    match out.iter_mut().find(|(c, _)| *c == cat) {
        Some((_, v)) => v.push((id, f)),
        None => out.push((cat, vec![(id, f)])),
    }
}

/// `FilterSettingFinder::findFiltersFromAuthenticatedUser`.
pub async fn find_for_authenticated_user(g: &Globals, module: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT filter_id FROM user_filter_setting WHERE user_id = ? AND module = ?")
        .bind(g.user_id())
        .bind(module)
        .fetch_all(&g.state.db)
        .await
}

/// `FilterSettingFinder::getActiveAndInactiveFilters` → (active, inactive).
pub async fn active_and_inactive(g: &Globals, mut all: Vec<(String, FilterData)>, module: &str) -> sqlx::Result<(Grouped, Grouped)> {
    let (mut active, mut inactive) = (Grouped::new(), Grouped::new());
    let mut active_ids = vec![];
    for id in find_for_authenticated_user(g, module).await? {
        if let Some(pos) = all.iter().position(|(k, f)| *k == id && f.authorized) {
            let (k, f) = all.remove(pos);
            active_ids.push(Value::String(k.clone()));
            push(&mut active, k, f);
        }
    }
    // PHP lists active ids grouped by category, which can reorder them.
    let ids: Vec<Value> = active.iter().flat_map(|(_, v)| v.iter().map(|(k, _)| Value::String(k.clone()))).collect();
    save_for_authenticated_user(g, &Value::Array(ids), module).await?;
    for (k, f) in all.into_iter().filter(|(_, f)| f.authorized) {
        push(&mut inactive, k, f);
    }
    Ok((active, inactive))
}

/// `FilterSettingSaver::saveFilterSettingForAuthenticatedUser`.
pub async fn save_for_authenticated_user(g: &Globals, filters: &Value, module: &str) -> sqlx::Result<()> {
    let ids: Vec<String> = match filters {
        Value::Array(a) => a.iter().map(php::to_str).collect(),
        Value::Object(o) => o.values().map(php::to_str).collect(),
        _ => vec![],
    };
    replace(&g.state.db, g.logged_in_user(), &ids, module).await
}

async fn replace(db: &sqlx::MySqlPool, me: Option<i64>, ids: &[String], module: &str) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    if let Some(user_id) = me {
        // The user row serializes replacements even when no filter rows exist yet.
        sqlx::query("SELECT id FROM user WHERE id = ? FOR UPDATE").bind(user_id).fetch_optional(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM user_filter_setting WHERE user_id = ? AND module = ?").bind(me).bind(module).execute(&mut *tx).await?;
    if !ids.is_empty() {
        let sql = format!("INSERT INTO user_filter_setting (user_id, filter_id, module) VALUES {}", vec!["(?, ?, ?)"; ids.len()].join(", "));
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for id in ids {
            q = q.bind(me).bind(id).bind(module);
        }
        q.execute(&mut *tx).await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: EX-2
    #[tokio::test]
    #[ignore = "requires the isolated benchmark MySQL fixture"]
    async fn concurrent_replacements_are_atomic() {
        assert_eq!(std::env::var("BENCH_ISOLATED").as_deref(), Ok("1"));
        let url = std::env::var("DATABASE_URL").expect("isolated benchmark DATABASE_URL");
        let db = sqlx::mysql::MySqlPoolOptions::new().max_connections(8).connect(&url).await.unwrap();
        let mut tasks = Vec::new();
        for i in 0..8 {
            let db = db.clone();
            tasks.push(tokio::spawn(async move {
                let ids = match i % 3 {
                    0 => vec![],
                    1 => vec!["a".to_string(), "b".to_string()],
                    _ => vec!["c".to_string(), "d".to_string()],
                };
                for _ in 0..25 {
                    replace(&db, Some(1), &ids, "atomic-test").await?;
                }
                Ok::<_, sqlx::Error>(())
            }));
        }
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT filter_id FROM user_filter_setting WHERE user_id = 1 AND module = 'atomic-test' ORDER BY filter_id",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert!(ids.is_empty() || ids == ["a", "b"] || ids == ["c", "d"], "mixed or partial result: {ids:?}");
        let stable = vec!["a".to_string(), "b".to_string()];
        replace(&db, Some(1), &stable, "atomic-test").await.unwrap();
        let duplicate = vec!["duplicate".to_string(), "duplicate".to_string()];
        assert!(replace(&db, Some(1), &duplicate, "atomic-test").await.is_err());
        let after_failure: Vec<String> = sqlx::query_scalar(
            "SELECT filter_id FROM user_filter_setting WHERE user_id = 1 AND module = 'atomic-test' ORDER BY filter_id",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(after_failure, stable);
    }
}
