use crate::domain::user::SharedUserRepository;
use crate::infrastructure::persistence::InMemoryUserRepository;
use slim::Container;
use std::sync::Arc;

/// Binds repository traits to implementations (`app/repositories.php`).
pub fn register(container: &Container) {
    container.set::<SharedUserRepository>(Arc::new(InMemoryUserRepository::default()));
}
