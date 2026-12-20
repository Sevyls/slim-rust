//! A small type-keyed dependency container (the PSR-11 role in Slim apps).

use crate::error::{Error, Result};
use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

type AnyArc = Arc<dyn Any + Send + Sync>;
type Factory = Arc<dyn Fn(&Container) -> Result<AnyArc> + Send + Sync>;

#[derive(Clone)]
enum Slot {
    Value(AnyArc),
    Factory(Factory),
}

/// Types the container can build on demand, the "autowiring" for [`Container::resolve`].
pub trait FromContainer: Sized + Send + Sync + 'static {
    fn from_container(container: &Container) -> Result<Self>;
}

/// Type-keyed service container. Cheap to clone (shared inside).
///
/// ```
/// use slim::Container;
/// struct Config { name: &'static str }
/// let c = Container::new();
/// c.set(Config { name: "app" });
/// c.factory(|c| Ok(format!("hello {}", c.get::<Config>()?.name)));
/// assert_eq!(*c.get::<String>().unwrap(), "hello app");
/// ```
#[derive(Clone, Default)]
pub struct Container(Arc<RwLock<HashMap<TypeId, Slot>>>);

impl Container {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a value.
    pub fn set<T: Send + Sync + 'static>(&self, value: T) {
        self.set_arc(Arc::new(value));
    }

    /// Registers an already shared value.
    pub fn set_arc<T: Send + Sync + 'static>(&self, value: Arc<T>) {
        self.0.write().unwrap().insert(TypeId::of::<T>(), Slot::Value(value));
    }

    /// Registers a lazy singleton factory. It runs on the first `get`.
    pub fn factory<T, F>(&self, f: F)
    where
        T: Send + Sync + 'static,
        F: Fn(&Container) -> Result<T> + Send + Sync + 'static,
    {
        let f: Factory = Arc::new(move |c| Ok(Arc::new(f(c)?) as AnyArc));
        self.0.write().unwrap().insert(TypeId::of::<T>(), Slot::Factory(f));
    }

    pub fn has<T: 'static>(&self) -> bool {
        self.0.read().unwrap().contains_key(&TypeId::of::<T>())
    }

    /// A registered entry (factories run once).
    pub fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>> {
        let slot = self.0.read().unwrap().get(&TypeId::of::<T>()).cloned();
        let value = match slot {
            Some(Slot::Value(v)) => v,
            // The lock is released while the factory runs, so factories may call `get`.
            // ponytail: two concurrent first calls may both run the factory; the first stored value wins.
            Some(Slot::Factory(f)) => self.store::<T>(f(self)?),
            None => return Err(Error::msg(format!("Container entry {} not found", type_name::<T>()))),
        };
        Ok(value.downcast::<T>().expect("container type mismatch"))
    }

    /// `get`, or build the type with [`FromContainer`] and keep it as a singleton.
    pub fn resolve<T: FromContainer>(&self) -> Result<Arc<T>> {
        if self.has::<T>() {
            return self.get::<T>();
        }
        let value = self.store::<T>(Arc::new(T::from_container(self)?));
        Ok(value.downcast::<T>().expect("container type mismatch"))
    }

    fn store<T: 'static>(&self, value: AnyArc) -> AnyArc {
        let mut map = self.0.write().unwrap();
        match map.get(&TypeId::of::<T>()) {
            Some(Slot::Value(existing)) => existing.clone(),
            _ => {
                map.insert(TypeId::of::<T>(), Slot::Value(value.clone()));
                value
            }
        }
    }
}

impl std::fmt::Debug for Container {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Container({} entries)", self.0.read().unwrap().len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Repo(usize);
    impl FromContainer for Repo {
        fn from_container(c: &Container) -> Result<Self> {
            Ok(Repo(*c.get::<usize>()?))
        }
    }

    #[test]
    fn factories_are_lazy_singletons_and_resolve_autowires() {
        // SPEC: EXT-3
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let c = Container::new();
        c.factory(|_| {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(7usize)
        });
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        assert_eq!(*c.get::<usize>().unwrap(), 7);
        assert_eq!(*c.get::<usize>().unwrap(), 7);
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        let a = c.resolve::<Repo>().unwrap();
        let b = c.resolve::<Repo>().unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(a.0, 7);
        assert!(c.get::<String>().unwrap_err().to_string().contains("not found"));
    }
}
