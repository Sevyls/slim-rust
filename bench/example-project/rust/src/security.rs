//! Security module: login and email throttling from the authentication_log / email_log tables.

use crate::web::{AppError, Delay, Globals, SecurityType};
use chrono::NaiveDateTime;
use serde_json::Value;

const TIMESPAN: i64 = 3600;
/// `login_throttle_rule` after krsort.
const LOGIN_RULE: [(i64, Delay); 3] = [(12, Delay::Captcha), (9, Delay::Seconds(120)), (4, Delay::Seconds(10))];
const LOGIN_FAILURE_PERCENTAGE: i64 = 20;
/// `user_email_throttle_rule` after krsort.
const EMAIL_RULE: [(i64, Delay); 3] = [(20, Delay::Captcha), (10, Delay::Seconds(4)), (5, Delay::Seconds(2))];
const GLOBAL_DAILY_EMAILS: i64 = 300;
const GLOBAL_MONTHLY_EMAILS: i64 = 900;

fn err(delay: Delay, kind: SecurityType, msg: &str) -> slim::Error {
    AppError::Security(delay, kind, msg.into()).into()
}

// ponytail: reCAPTCHA verification always fails (the app ships a placeholder secret, so Google
// rejects it too); add an HTTP client call to siteverify for a real key.
fn verify_captcha(kind: SecurityType) -> slim::Result<()> {
    Err(err(Delay::Captcha, kind, "reCAPTCHA verification failed"))
}

async fn login_summary(g: &Globals, col: &str, value: &str) -> sqlx::Result<(i64, i64)> {
    let sql = format!(
        "SELECT CAST(COALESCE(SUM(is_success), 0) AS SIGNED), COUNT(id) FROM authentication_log \
         WHERE created_at > DATE_SUB(NOW(), INTERVAL ? SECOND) AND {col} = ?"
    );
    let (successes, total): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(TIMESPAN).bind(value).fetch_one(&g.state.db).await?;
    Ok((successes, total - successes))
}

fn unix(dt: Option<NaiveDateTime>) -> i64 {
    use chrono::TimeZone;
    let dt = dt.unwrap_or_else(crate::php::now);
    chrono::Local.from_local_datetime(&dt).earliest().map_or(0, |d| d.timestamp())
}

/// `SecurityLoginChecker::performLoginSecurityCheck`.
pub async fn login_check(g: &Globals, email: &str, captcha: Option<&Value>) -> slim::Result<()> {
    match login_checks(g, email).await {
        Err(e) if e.downcast_ref::<AppError>().is_some() && captcha.is_some() => verify_captcha(SecurityType::UserLogin),
        other => other,
    }
}

async fn login_checks(g: &Globals, email: &str) -> slim::Result<()> {
    let (_, ip, _) = g.network();
    let by_email = if email.is_empty() { (0, 0) } else { login_summary(g, "email", email).await? };
    let by_ip = match ip.as_deref().filter(|i| !i.is_empty()) {
        Some(ip) => login_summary(g, "ip_address", ip).await?,
        None => (0, 0),
    };
    for (limit, delay) in LOGIN_RULE {
        let hit = |n: i64| n >= limit && n != 0;
        if hit(by_ip.1) || hit(by_email.1) || hit(by_ip.0) || hit(by_email.0) {
            let latest: Option<NaiveDateTime> = match &ip {
                Some(ip) => sqlx::query_scalar("SELECT created_at FROM authentication_log WHERE (email = ? OR ip_address = ?) ORDER BY id DESC LIMIT 1")
                    .bind(email).bind(ip).fetch_optional(&g.state.db).await?.flatten(),
                None => sqlx::query_scalar("SELECT created_at FROM authentication_log WHERE email = ? ORDER BY id DESC LIMIT 1")
                    .bind(email).fetch_optional(&g.state.db).await?.flatten(),
            };
            let now = chrono::Local::now().timestamp();
            let msg = "Exceeded maximum of tolerated login requests";
            match delay {
                Delay::Seconds(d) => {
                    let next = d + unix(latest);
                    if now < next {
                        return Err(err(Delay::Seconds(next - now), SecurityType::UserLogin, msg));
                    }
                }
                Delay::Captcha => return Err(err(Delay::Captcha, SecurityType::UserLogin, &format!("{msg} with captcha"))),
            }
        }
    }
    let (total, successes): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(id), CAST(COALESCE(SUM(is_success), 0) AS SIGNED) FROM authentication_log WHERE created_at > DATE_SUB(NOW(), INTERVAL 1 MONTH)",
    )
    .fetch_one(&g.state.db)
    .await?;
    let threshold = (total as f64 / 100.0 * LOGIN_FAILURE_PERCENTAGE as f64).floor() as i64;
    if (total - successes) >= threshold && threshold > 20 {
        return Err(err(Delay::Captcha, SecurityType::GlobalLogin, "Maximum amount of tolerated unrestricted login requests reached site-wide."));
    }
    Ok(())
}

/// `SecurityEmailChecker::performEmailAbuseCheck`.
pub async fn email_abuse_check(g: &Globals, email: Option<&str>, captcha: Option<&Value>, user_id: Option<i64>) -> slim::Result<()> {
    let Some(email) = email else { return Ok(()) };
    if captcha.is_some_and(|c| !c.is_null()) {
        verify_captcha(SecurityType::UserEmail)?;
    }
    let db = &g.state.db;
    let amount: i64 = match user_id {
        Some(uid) => sqlx::query_scalar("SELECT COUNT(id) FROM email_log WHERE created_at > DATE_SUB(NOW(), INTERVAL ? SECOND) AND (to_email = ? OR user_id = ?)")
            .bind(TIMESPAN).bind(email).bind(uid).fetch_one(db).await?,
        None => sqlx::query_scalar("SELECT COUNT(id) FROM email_log WHERE created_at > DATE_SUB(NOW(), INTERVAL ? SECOND) AND to_email = ?")
            .bind(TIMESPAN).bind(email).fetch_one(db).await?,
    };
    let msg = "Exceeded maximum of tolerated emails.";
    for (limit, delay) in EMAIL_RULE {
        if amount >= limit {
            let latest: Option<NaiveDateTime> = sqlx::query_scalar("SELECT created_at FROM email_log WHERE to_email = ? ORDER BY created_at DESC LIMIT 1")
                .bind(email).fetch_optional(db).await?.flatten();
            match delay {
                Delay::Seconds(d) => {
                    let next = d + latest.map_or(0, |l| unix(Some(l)));
                    let now = chrono::Local::now().timestamp();
                    if now < next {
                        return Err(err(Delay::Seconds(next - now), SecurityType::UserEmail, msg));
                    }
                }
                Delay::Captcha => return Err(err(Delay::Captcha, SecurityType::UserEmail, msg)),
            }
        }
    }
    for (days, threshold, msg) in [
        (1, GLOBAL_DAILY_EMAILS, "Maximum amount of unrestricted email sending daily reached site-wide."),
        (30, GLOBAL_MONTHLY_EMAILS, "Maximum amount of unrestricted email sending monthly reached site-wide."),
    ] {
        let sent: i64 = sqlx::query_scalar("SELECT COUNT(id) FROM email_log WHERE created_at > DATE_SUB(NOW(), INTERVAL ? DAY)")
            .bind(days).fetch_one(db).await?;
        if sent >= threshold {
            return Err(err(Delay::Captcha, SecurityType::GlobalEmail, msg));
        }
    }
    Ok(())
}
