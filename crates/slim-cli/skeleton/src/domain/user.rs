use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: u64,
    pub username: String,
    pub first_name: String,
    pub last_name: String,
}

impl User {
    /// Username is lowercased, names are capitalized (as in Slim-Skeleton).
    pub fn new(id: u64, username: &str, first_name: &str, last_name: &str) -> Self {
        Self { id, username: username.to_lowercase(), first_name: ucfirst(first_name), last_name: ucfirst(last_name) }
    }
}

fn ucfirst(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A domain "record not found" error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserNotFound;

impl std::fmt::Display for UserNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The user you requested does not exist.")
    }
}

impl std::error::Error for UserNotFound {}

pub trait UserRepository: Send + Sync {
    fn find_all(&self) -> Vec<User>;
    fn find_user_of_id(&self, id: u64) -> Result<User, UserNotFound>;
}

/// How the repository is stored in the container.
pub type SharedUserRepository = Arc<dyn UserRepository>;
