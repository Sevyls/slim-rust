# Dependency injection

The optional app container stores values by Rust `TypeId`. It is not a
PSR-11-compatible string-keyed container. The framework does not require the
container; handlers can use ordinary Rust parameters or captured state where
that is more appropriate.

## Register and retrieve shared values

Register a value before requests are handled, then retrieve it by type:

```rust
use slim::prelude::*;

struct Greeting(&'static str);

let mut app = App::new();
app.container().set(Greeting("Hello"));

app.get("/", |Inject(greeting): Inject<Greeting>| async move {
    format!("{}!", greeting.0)
});
```

`Inject<T>` supplies an `Arc<T>`, allowing the app to share a service across
concurrent requests. Services therefore need to satisfy the thread-safety
requirements of the container. `Container::get::<T>()` returns a `Result<Arc<T>>`;
`has::<T>()` checks whether a type is registered. Missing values are reported
when resolved, not at compile time.

The container also supports lazy factories:

```rust
use slim::prelude::*;

app.container().factory(|_container| {
    Ok(Greeting("Welcome"))
});
```

Factories are cached after successful construction. Concurrent first lookups
may run the factory more than once; the first stored value wins. Do not rely on
a factory being an exactly-once side-effect hook.

## Resolve request actions

For larger applications, the skeleton demonstrates an action type that
implements `FromContainer` and the framework's `Action` trait. Register it with
`resolve::<MyAction>()`; its dependencies are resolved from the container and
the constructed action is cached for handling. This keeps endpoint logic
separate from route registration without requiring a PHP-style callable string.
See the generated project and [Getting started](GUIDE.md#3-understand-the-generated-project).

## Deferred middleware

`app.add_deferred::<MyMiddleware>()` constructs middleware from the container
when it is first reached. An outer middleware that returns early prevents an
inner deferred middleware from being constructed. Middleware instances are
shared after resolution; do not put per-request mutable state inside them.

## External dependency containers

There is no required container package and no automatic adapter for another
container. Applications can register a wrapper/service in the built-in
container, implement `FromContainer` for their types, or avoid container use.
Database pools, caches, clients and configuration are application
dependencies, not framework-managed resources.
