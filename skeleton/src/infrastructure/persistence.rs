use crate::domain::user::{User, UserNotFound, UserRepository};
use std::collections::BTreeMap;

/// An in-memory user store with Slim-Skeleton's sample users.
pub struct InMemoryUserRepository {
    users: BTreeMap<u64, User>,
}

impl InMemoryUserRepository {
    pub fn new(users: impl IntoIterator<Item = User>) -> Self {
        Self { users: users.into_iter().map(|u| (u.id, u)).collect() }
    }
}

impl Default for InMemoryUserRepository {
    fn default() -> Self {
        Self::new([
            User::new(1, "bill.gates", "Bill", "Gates"),
            User::new(2, "steve.jobs", "Steve", "Jobs"),
            User::new(3, "mark.zuckerberg", "Mark", "Zuckerberg"),
            User::new(4, "evan.spiegel", "Evan", "Spiegel"),
            User::new(5, "jack.dorsey", "Jack", "Dorsey"),
        ])
    }
}

impl UserRepository for InMemoryUserRepository {
    fn find_all(&self) -> Vec<User> {
        self.users.values().cloned().collect()
    }

    fn find_user_of_id(&self, id: u64) -> Result<User, UserNotFound> {
        self.users.get(&id).cloned().ok_or(UserNotFound)
    }
}
