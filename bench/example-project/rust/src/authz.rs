//! Authorization module: role hierarchies (lower = more privileges) and privilege names.

use crate::web::Globals;
use sqlx::MySqlPool;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub const ADMIN: &str = "admin";
pub const MANAGING_ADVISOR: &str = "managing_advisor";
pub const ADVISOR: &str = "advisor";
pub const NEWCOMER: &str = "newcomer";

/// `Privilege` enum names.
pub const N: &str = "N";
pub const R: &str = "R";
pub const CR: &str = "CR";
pub const CRU: &str = "CRU";
pub const CRUD: &str = "CRUD";

/// `AuthorizationUserRoleFinderRepository::getRoleHierarchyByUserId` (1000 if the user is unknown).
pub async fn role_hierarchy(db: &MySqlPool, user_id: i64) -> sqlx::Result<i64> {
    let h: Option<Option<i32>> = sqlx::query_scalar(
        "SELECT user_role.hierarchy FROM user LEFT JOIN user_role ON user.user_role_id = user_role.id \
         WHERE user.deleted_at IS NULL AND user.id = ?",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    Ok(h.flatten().map_or(1000, i64::from))
}

pub struct Hierarchies {
    by_name: HashMap<String, i64>,
    pub by_id: HashMap<i64, i64>,
}

type Snapshot = (i64, i64, Arc<Hierarchies>);

#[derive(Default)]
pub(crate) struct RequestCache {
    enabled: AtomicBool,
    snapshot: OnceLock<Snapshot>,
}

impl RequestCache {
    pub fn enable(&self) {
        self.enabled.store(true, Ordering::Relaxed);
    }

    fn get(&self, user_id: i64) -> Option<Snapshot> {
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        self.snapshot.get().filter(|(id, _, _)| *id == user_id).cloned()
    }

    fn remember(&self, snapshot: Snapshot) -> Snapshot {
        if !self.enabled.load(Ordering::Relaxed) {
            return snapshot;
        }
        let cached = self.snapshot.get_or_init(|| snapshot.clone());
        if cached.0 == snapshot.0 { cached.clone() } else { snapshot }
    }
}

impl Hierarchies {
    pub fn of(&self, role: &str) -> i64 {
        self.by_name[role]
    }
}

/// `getUserRolesHierarchies` (both mappings from one query).
pub async fn hierarchies(db: &MySqlPool) -> sqlx::Result<Hierarchies> {
    let rows: Vec<(i32, String, Option<i32>)> = sqlx::query_as("SELECT id, name, hierarchy FROM user_role").fetch_all(db).await?;
    Ok(Hierarchies {
        by_name: rows.iter().map(|(_, n, h)| (n.clone(), h.unwrap_or(0).into())).collect(),
        by_id: rows.iter().map(|(id, _, h)| ((*id).into(), h.unwrap_or(0).into())).collect(),
    })
}

/// `AuthorizedByRoleChecker::isAuthorizedByRole`.
pub async fn is_authorized_by_role(g: &Globals, minimal_role: &str) -> sqlx::Result<bool> {
    if let Some((_, own, h)) = me_and_hierarchies(g).await? {
        return Ok(own <= h.of(minimal_role));
    }
    let own = role_hierarchy(&g.state.db, g.logged_in_user().unwrap_or(0)).await?;
    Ok(own <= hierarchies(&g.state.db).await?.of(minimal_role))
}

/// `UserReadAuthorizationChecker::isGrantedToRead`.
pub async fn is_granted_to_read_user(g: &Globals, user_id: Option<i64>, log: bool) -> sqlx::Result<bool> {
    let Some(me) = g.logged_in_user() else { return Ok(false) };
    let own = role_hierarchy(&g.state.db, me).await?;
    let h = hierarchies(&g.state.db).await?;
    if own <= h.of(MANAGING_ADVISOR) || Some(me) == user_id {
        return Ok(true);
    }
    if log {
        crate::web::log_notice(format!("User {me} tried to read user but isn't allowed."));
    }
    Ok(false)
}

/// The logged-in user and role hierarchies, optionally reused within a read request.
pub async fn me_and_hierarchies(g: &Globals) -> sqlx::Result<Option<Snapshot>> {
    let Some(me) = g.logged_in_user().filter(|&m| m != 0) else { return Ok(None) };
    if let Some(snapshot) = g.authz_cache.get(me) {
        return Ok(Some(snapshot));
    }
    let own = role_hierarchy(&g.state.db, me).await?;
    let snapshot = (me, own, Arc::new(hierarchies(&g.state.db).await?));
    Ok(Some(g.authz_cache.remember(snapshot)))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: EX-1
    #[test]
    fn snapshots_are_opt_in_and_isolated_by_request_and_user() {
        let first = RequestCache::default();
        let second = RequestCache::default();
        let roles = Arc::new(Hierarchies { by_name: HashMap::new(), by_id: HashMap::new() });
        first.remember((1, 2, roles.clone()));
        assert!(first.get(1).is_none());
        first.enable();
        first.remember((1, 2, roles.clone()));
        first.remember((1, 4, roles.clone()));
        assert_eq!(first.get(1).unwrap().1, 2);
        assert!(first.get(2).is_none());
        assert!(second.get(1).is_none());
        second.enable();
        second.remember((1, 4, roles));
        assert_eq!(second.get(1).unwrap().1, 4);
    }
}
