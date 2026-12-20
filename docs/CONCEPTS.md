# Concepts and lifecycle

Slim is a small HTTP dispatcher: it accepts a request, selects a route, runs
the handler and returns a response. slim-rust keeps that shape and Slim's
conventions, while using Rust types, async handlers, `Result` and Hyper/Tokio.
For a complete working first app, start with [Getting started](GUIDE.md).

## Application lifecycle

An application normally passes through these phases:

1. **Create and configure:** construct `App`, register services, routes,
   middleware, error handlers and optional body parsing.
2. **Build:** `app.build()?` compiles and validates route definitions. `run()`
   builds automatically. `handle()` can also compile lazily on its first call.
3. **Handle requests:** `app.handle(request).await` runs the application
   without opening a socket. It is the convenient entry point for tests.
4. **Serve HTTP:** `app.run("127.0.0.1:8080").await` binds a TCP listener,
   accepts HTTP/1.1 and HTTP/2 connections and shuts down gracefully on
   Ctrl-C. `serve` and `serve_with_shutdown` allow a caller-owned listener and
   shutdown signal.

```rust,no_run
use slim::prelude::*;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let mut app = App::new();
    app.get("/", || async { "Hello!" });
    app.add_error_middleware(false, true, true);
    app.run("127.0.0.1:8080").await
}
```

Route registration and middleware changes require mutable access to `App`.
The router and middleware stack are compiled and cached; changing registrations
invalidates that cache. Once requests are in flight, the shared app is
immutable. `handle(&self, ...)` can be called concurrently.

## Request pipeline

An HTTP request is converted by the Hyper server to `Request`, then enters the
application middleware stack. The inner kernel resolves the route and invokes
the matching route middleware and handler. The resulting `Response` flows back
out through middleware and is converted to an HTTP response.

Application middleware uses LIFO order: the last registered middleware runs
first on the request and last on the response. Group middleware wraps route
middleware; see [Middleware](MIDDLEWARE.md#execution-order).

`add_routing_middleware()` makes routing an explicit middleware stage, which is
useful when other middleware needs route context or routing results. If it is
not registered, the kernel routes immediately before route middleware and the
handler. The error middleware must wrap the stages whose failures it should
handle.

## Rust types replace PHP runtime conventions

Handlers are asynchronous functions or closures. Parameters are extracted from
the request through types such as `Path<T>`, `Query<T>`, `Json<T>` and
`Inject<T>`. A handler returns a type implementing `IntoResponse`, or
`slim::Result<T>` when it can fail. The compiler checks the handler signature;
there is no string callable resolver, closure `$this` binding or PHP exception
dispatch.

`Request` and `Response` are concrete Rust types with PSR-7-like methods. They
are not implementations of PHP's PSR interfaces. Ownership and consuming
`with_*` methods provide value-style updates. See [HTTP requests and responses](HTTP.md).

## Bring your own application components

The framework handles HTTP dispatch. Applications choose their own database,
ORM, migrations, authentication, sessions, validation, logging setup and
observability integrations. Shared dependencies can be registered in the
type-keyed container; third-party Tower layers can be used with the optional
`tower` feature. See [Dependency injection](CONTAINER.md),
[Middleware](MIDDLEWARE.md) and [Recipes](RECIPES.md).

## Project structure

For a typical generated application, `src/main.rs` starts the server,
`src/lib.rs` assembles dependencies and routes, route modules connect paths to
handlers, and tests call `App::handle` directly. The generated skeleton is an
example structure, not a required architecture. It includes an in-memory
repository and demonstration session middleware; replace these before using
them for real persistence or authentication. See [Getting started](GUIDE.md#3-understand-the-generated-project).
