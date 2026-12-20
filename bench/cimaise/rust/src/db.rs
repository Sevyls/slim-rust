//! `App\Support\Database`: one connection pool for SQLite or MySQL, chosen by
//! the installation's `.env`. Rows decode to the values PDO returns with
//! `ATTR_EMULATE_PREPARES => false` (PHP 8.1+): integers and floats as numbers,
//! MySQL DECIMAL, dates and times as strings, NULL as null.

use crate::env::Env;
use serde_json::{Map, Value};
use sqlx::mysql::{MySql, MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlRow};
use sqlx::sqlite::{
    Sqlite, SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteRow,
};
use sqlx::{Column, Executor, Row, TypeInfo, ValueRef};
use std::path::Path;
use std::time::Duration;

pub type Object = Map<String, Value>;

/// A bound parameter, as PDO receives them from the PHP code.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
}

macro_rules! param_from {
    ($($t:ty => |$v:ident| $e:expr),* $(,)?) => {$(
        impl From<$t> for Param { fn from($v: $t) -> Param { $e } }
    )*};
}
param_from! {
    i64 => |v| Param::Int(v),
    i32 => |v| Param::Int(v.into()),
    u32 => |v| Param::Int(v.into()),
    usize => |v| Param::Int(v as i64),
    f64 => |v| Param::Float(v),
    bool => |v| Param::Int(v.into()),
    String => |v| Param::Text(v),
    &str => |v| Param::Text(v.to_owned()),
    &String => |v| Param::Text(v.clone()),
}
impl<T: Into<Param>> From<Option<T>> for Param {
    fn from(v: Option<T>) -> Param {
        v.map_or(Param::Null, Into::into)
    }
}
impl From<&Value> for Param {
    fn from(v: &Value) -> Param {
        match v {
            Value::Null => Param::Null,
            Value::Bool(b) => Param::Int((*b).into()),
            Value::Number(n) => n.as_i64().map_or_else(|| Param::Float(n.as_f64().unwrap_or(0.0)), Param::Int),
            Value::String(s) => Param::Text(s.clone()),
            other => Param::Text(other.to_string()),
        }
    }
}

/// `params![a, b, c]` builds a `Vec<Param>`.
#[macro_export]
macro_rules! params {
    ($($p:expr),* $(,)?) => { vec![$($crate::db::Param::from($p)),*] };
}

macro_rules! bind {
    ($sql:expr, $params:expr) => {{
        let mut q = sqlx::query($sql);
        for p in $params {
            q = match p {
                Param::Null => q.bind(None::<String>),
                Param::Int(i) => q.bind(*i),
                Param::Float(f) => q.bind(*f),
                Param::Text(s) => q.bind(s.as_str()),
            };
        }
        q
    }};
}

fn sqlite_row(row: &SqliteRow) -> sqlx::Result<Object> {
    let mut out = Object::new();
    for (i, column) in row.columns().iter().enumerate() {
        let raw = row.try_get_raw(i)?;
        let value = if raw.is_null() {
            Value::Null
        } else {
            match raw.type_info().name() {
                "INTEGER" => row.try_get::<i64, _>(i)?.into(),
                "REAL" => row.try_get::<f64, _>(i)?.into(),
                "BLOB" => String::from_utf8_lossy(&row.try_get::<Vec<u8>, _>(i)?).into_owned().into(),
                _ => row.try_get::<String, _>(i)?.into(),
            }
        };
        out.insert(column.name().to_owned(), value);
    }
    Ok(out)
}

/// MySQL binary-protocol date/time bytes (length byte first) as mysqlnd prints them.
fn mysql_temporal(kind: &str, b: &[u8]) -> String {
    let len = b.first().copied().unwrap_or(0) as usize;
    let at = |i: usize| b.get(i).copied().unwrap_or(0) as u32;
    let micros = |i: usize| u32::from_le_bytes([at(i) as u8, at(i + 1) as u8, at(i + 2) as u8, at(i + 3) as u8]);
    if kind == "TIME" {
        let (neg, days, h, m, s) = if len >= 8 { (at(1) == 1, micros(2), at(6), at(7), at(8)) } else { (false, 0, 0, 0, 0) };
        return format!("{}{:02}:{:02}:{:02}", if neg { "-" } else { "" }, days * 24 + h, m, s);
    }
    let (y, mo, d) = if len >= 4 { (at(1) | at(2) << 8, at(3), at(4)) } else { (0, 0, 0) };
    if kind == "DATE" {
        return format!("{y:04}-{mo:02}-{d:02}");
    }
    let (h, mi, s) = if len >= 7 { (at(5), at(6), at(7)) } else { (0, 0, 0) };
    // ponytail: fractional seconds dropped; the schema declares no DATETIME(n) column.
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

fn mysql_row(row: &MySqlRow) -> sqlx::Result<Object> {
    let mut out = Object::new();
    for (i, column) in row.columns().iter().enumerate() {
        let raw = row.try_get_raw(i)?;
        let value = if raw.is_null() {
            Value::Null
        } else {
            match raw.type_info().name() {
                "BOOLEAN" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" | "YEAR" => {
                    row.try_get_unchecked::<i64, _>(i)?.into()
                }
                n if n.ends_with("UNSIGNED") => row.try_get_unchecked::<u64, _>(i)?.into(),
                "DOUBLE" => row.try_get::<f64, _>(i)?.into(),
                // mysqlnd rounds FLOAT to its 6 significant digits before widening.
                "FLOAT" => row.try_get::<f32, _>(i)?.to_string().parse::<f64>().unwrap_or(0.0).into(),
                kind @ ("DATETIME" | "TIMESTAMP" | "DATE" | "TIME") => {
                    mysql_temporal(kind, &row.try_get_unchecked::<Vec<u8>, _>(i)?).into()
                }
                _ => String::from_utf8_lossy(&row.try_get_unchecked::<Vec<u8>, _>(i)?).into_owned().into(),
            }
        };
        out.insert(column.name().to_owned(), value);
    }
    Ok(out)
}

macro_rules! backend {
    ($m:ident, $db:ty, $row:ident, $last_id:expr) => {
        mod $m {
            use super::*;
            pub async fn all<'e, E: Executor<'e, Database = $db>>(e: E, sql: &str, params: &[Param]) -> sqlx::Result<Vec<Object>> {
                bind!(sql, params).fetch_all(e).await?.iter().map($row).collect()
            }
            pub async fn one<'e, E: Executor<'e, Database = $db>>(e: E, sql: &str, params: &[Param]) -> sqlx::Result<Option<Object>> {
                bind!(sql, params).fetch_optional(e).await?.as_ref().map($row).transpose()
            }
            pub async fn exec<'e, E: Executor<'e, Database = $db>>(e: E, sql: &str, params: &[Param]) -> sqlx::Result<(u64, i64)> {
                let done = bind!(sql, params).execute(e).await?;
                #[allow(clippy::redundant_closure_call)]
                Ok((done.rows_affected(), ($last_id)(&done)))
            }
        }
    };
}
backend!(lite, Sqlite, sqlite_row, |d: &sqlx::sqlite::SqliteQueryResult| d.last_insert_rowid());
backend!(my, MySql, mysql_row, |d: &sqlx::mysql::MySqlQueryResult| d.last_insert_id() as i64);

/// The shared pool (`$container['db']`).
#[derive(Clone, Debug)]
pub enum Db {
    Sqlite(SqlitePool),
    MySql(MySqlPool),
}

/// An open transaction (`beginTransaction()` … `commit()`).
pub enum Tx {
    Sqlite(sqlx::Transaction<'static, Sqlite>),
    MySql(sqlx::Transaction<'static, MySql>),
}

macro_rules! queries {
    ([$($recv:tt)*] $c:ident => $conn:expr) => {
        /// Every row (`fetchAll()`).
        pub async fn all(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<Vec<Object>> {
            match self { Self::Sqlite($c) => lite::all($conn, sql, params).await, Self::MySql($c) => my::all($conn, sql, params).await }
        }
        /// The first row (`fetch()`).
        pub async fn one(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<Option<Object>> {
            match self { Self::Sqlite($c) => lite::one($conn, sql, params).await, Self::MySql($c) => my::one($conn, sql, params).await }
        }
        /// The first column of the first row, or null (`fetchColumn()`).
        pub async fn value(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<Value> {
            Ok(self.one(sql, params).await?.and_then(|r| r.into_iter().next()).map_or(Value::Null, |(_, v)| v))
        }
        /// Rows affected (`Database::execute`).
        pub async fn exec(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<u64> {
            Ok(self.run(sql, params).await?.0)
        }
        /// `lastInsertId()` after an INSERT.
        pub async fn insert(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<i64> {
            Ok(self.run(sql, params).await?.1)
        }
        async fn run(&$($recv)* self, sql: &str, params: &[Param]) -> sqlx::Result<(u64, i64)> {
            match self { Self::Sqlite($c) => lite::exec($conn, sql, params).await, Self::MySql($c) => my::exec($conn, sql, params).await }
        }
    };
}

impl Db {
    queries!([] c => c);

    /// Connects lazily as `bootstrap.php` configures `Database`.
    pub fn from_env(env: &Env, root: &Path) -> Db {
        let size = 2 * std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
        if env.get_or("DB_CONNECTION", "sqlite") == "sqlite" {
            let mut path = env.get_or("DB_DATABASE", &root.join("database/database.sqlite").to_string_lossy());
            if !path.starts_with('/') {
                path = root.join(path).to_string_lossy().into_owned();
            }
            let options = SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
                .foreign_keys(true)
                .busy_timeout(Duration::from_secs(30))
                .journal_mode(SqliteJournalMode::Wal);
            return Db::Sqlite(SqlitePoolOptions::new().max_connections(size).connect_lazy_with(options));
        }
        let host = env.get_or("DB_HOST", "127.0.0.1");
        let mut options = MySqlConnectOptions::new()
            .host(&pinned_ip(env.get("DB_HOST_PINNED_IP")).unwrap_or(host))
            .port(env.get_or("DB_PORT", "3306").trim().parse().unwrap_or(3306))
            .database(&env.get_or("DB_DATABASE", "cimaise"))
            .username(&env.get_or("DB_USERNAME", "root"))
            .charset(&env.get_or("DB_CHARSET", "utf8mb4"))
            .collation(&env.get_or("DB_COLLATION", "utf8mb4_unicode_ci"))
            // PDO keeps the server's sql_mode and time zone.
            .pipes_as_concat(false)
            .no_engine_substitution(false)
            .timezone(None);
        // PDO sends no password for an empty one; sqlx would send an empty password.
        let password = env.get_or("DB_PASSWORD", "");
        if !password.is_empty() {
            options = options.password(&password);
        }
        Db::MySql(MySqlPoolOptions::new().max_connections(size).connect_lazy_with(options))
    }

    pub fn is_sqlite(&self) -> bool {
        matches!(self, Db::Sqlite(_))
    }

    pub async fn begin(&self) -> sqlx::Result<Tx> {
        Ok(match self {
            Db::Sqlite(p) => Tx::Sqlite(p.begin().await?),
            Db::MySql(p) => Tx::MySql(p.begin().await?),
        })
    }

    /// `insertIgnoreKeyword()`.
    pub fn insert_ignore(&self) -> &'static str {
        if self.is_sqlite() { "INSERT OR IGNORE" } else { "INSERT IGNORE" }
    }
    /// `replaceKeyword()`.
    pub fn replace(&self) -> &'static str {
        if self.is_sqlite() { "INSERT OR REPLACE" } else { "REPLACE" }
    }
    /// `nowExpression()`.
    pub fn now(&self) -> &'static str {
        if self.is_sqlite() { "datetime('now')" } else { "NOW()" }
    }
    /// `currentDateExpression()`.
    pub fn current_date(&self) -> &'static str {
        if self.is_sqlite() { "DATE('now')" } else { "CURDATE()" }
    }
    /// `dateSubExpression()`; `interval` comes from code, never from input.
    pub fn date_sub(&self, interval: &str, value: i64) -> String {
        let interval = interval.to_ascii_lowercase();
        if self.is_sqlite() {
            return match interval.as_str() {
                "weeks" | "week" => format!("datetime('now', '-{} days')", value * 7),
                _ => format!("datetime('now', '-{value} {interval}')"),
            };
        }
        let unit = interval.trim_end_matches('s').to_ascii_uppercase();
        format!("DATE_SUB(NOW(), INTERVAL {value} {unit})")
    }
    /// `yearExpression()`.
    pub fn year(&self, column: &str) -> String {
        if self.is_sqlite() { format!("strftime('%Y', {column})") } else { format!("YEAR({column})") }
    }
    /// `dateFormatExpression()`.
    pub fn date_format(&self, column: &str, format: &str) -> String {
        if self.is_sqlite() {
            format!("strftime('{format}', {column})")
        } else {
            format!("DATE_FORMAT({column}, '{}')", format.replace("%W", "%u").replace("%M", "%i"))
        }
    }
    /// `orderByNullsLast()`.
    pub fn nulls_last(&self, column: &str) -> String {
        if self.is_sqlite() {
            format!("CASE WHEN {column} IS NULL THEN 1 ELSE 0 END, {column}")
        } else {
            format!("{column} IS NULL, {column}")
        }
    }
}

impl Tx {
    queries!([mut] c => &mut **c);

    pub async fn commit(self) -> sqlx::Result<()> {
        match self {
            Tx::Sqlite(t) => t.commit().await,
            Tx::MySql(t) => t.commit().await,
        }
    }
}

/// `Database::resolvePinnedIp`: the installer's pinned address, unless it is
/// not an IP or points at a cloud-metadata or link-local host.
fn pinned_ip(pinned: Option<String>) -> Option<String> {
    let pinned = pinned.filter(|p| !p.is_empty())?;
    pinned.parse::<std::net::IpAddr>().ok()?;
    let lower = pinned.to_ascii_lowercase();
    let blocked = ["169.254.169.254", "100.100.100.200", "::ffff:169.254.169.254", "fd00:ec2::254"];
    let prefixes = ["fe80:", "169.254.", "fd00:ec2:", "::ffff:169.254.", "::169.254."];
    if blocked.contains(&lower.as_str()) || prefixes.iter().any(|p| lower.starts_with(p)) {
        return None;
    }
    Some(pinned)
}

/// `?,?,?` for an IN list.
pub fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-8
    #[test]
    fn decodes_mysql_temporals_like_mysqlnd() {
        assert_eq!(mysql_temporal("DATETIME", &[7, 0xEA, 0x07, 12, 2, 9, 5, 7]), "2026-12-02 09:05:07");
        assert_eq!(mysql_temporal("DATETIME", &[4, 0xEA, 0x07, 12, 2]), "2026-12-02 00:00:00");
        assert_eq!(mysql_temporal("DATETIME", &[0]), "0000-00-00 00:00:00");
        assert_eq!(mysql_temporal("DATE", &[4, 0xEA, 0x07, 1, 31]), "2026-01-31");
        assert_eq!(mysql_temporal("TIME", &[8, 1, 1, 0, 0, 0, 2, 3, 4]), "-26:03:04");
    }

    // SPEC: CIM-8
    #[test]
    fn rejects_metadata_pinned_ips() {
        assert_eq!(pinned_ip(Some("10.0.0.5".into())).as_deref(), Some("10.0.0.5"));
        assert_eq!(pinned_ip(Some("169.254.1.2".into())), None);
        assert_eq!(pinned_ip(Some("FD00:EC2::254".into())), None);
        assert_eq!(pinned_ip(Some("db.example".into())), None);
    }

    // SPEC: CIM-8
    #[tokio::test]
    async fn sqlite_rows_and_transactions() {
        let db = Db::Sqlite(SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap());
        db.exec("CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT, score REAL)", &[]).await.unwrap();
        let id = db.insert("INSERT INTO t (name, score) VALUES (?, ?)", &params!["a", 1.5]).await.unwrap();
        assert_eq!(id, 1);
        let mut tx = db.begin().await.unwrap();
        tx.insert("INSERT INTO t (name, score) VALUES (?, ?)", &params![None::<String>, 2.0]).await.unwrap();
        drop(tx); // rolled back
        let rows = db.all("SELECT * FROM t", &[]).await.unwrap();
        assert_eq!(serde_json::to_string(&rows).unwrap(), r#"[{"id":1,"name":"a","score":1.5}]"#);
        assert_eq!(db.value("SELECT COUNT(*) FROM t", &[]).await.unwrap(), 1);
    }
}
