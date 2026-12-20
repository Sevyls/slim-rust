# Getting started with slim-rust

This guide takes you from a checkout to a working Rust application. For the
complete user manual, see the [slim-rust documentation index](README.md). It does not
require PHP, Composer, or knowledge of PHP Slim. The framework follows Slim 4
concepts, but it does not execute PHP code or load PHP packages. An existing PHP
application must be ported.

The [Slim 4 documentation](https://www.slimframework.com/docs/v4/) describes the
original PHP framework. This guide describes this repository's Rust API; where
behavior differs, [SPEC.md](SPEC.md#deviations-from-php-slim) is authoritative.

## 1. Create and run an application

Install a Rust toolchain supporting edition 2024, including `cargo`. Clone this
repository and run the following from its root:

```bash
cargo install --path crates/slim-cli
slim new ../my-app
cd ../my-app
cargo run
```

In another terminal:

```bash
curl -i http://127.0.0.1:8080/
curl -i http://127.0.0.1:8080/users/1
```

The first request returns `Hello world!`; the second returns a JSON user from
the example repository. Stop the server with Ctrl-C.

The example creates the app next to the checkout, outside its Cargo workspace.
When the CLI is built from this checkout, the generator points the generated
app at the local `slimframework` source. A CLI installed from crates.io uses the
matching registry version instead, so generated apps do not depend on the
publisher's checkout. The CLI itself still needs its embedded skeleton files
included in its package before it can be published.

## 2. Add an endpoint

In the generated app, open `src/app/routes.rs`. Inside `register`, add this
route alongside the existing routes:

```rust
app.get("/greeting/{name}", |Path((name,)): Path<(String,)>| async move {
    format!("Hello, {name}!")
});
```

`use slim::prelude::*;` is already present in this file. Restart `cargo run` and
try:

```bash
curl -i http://127.0.0.1:8080/greeting/Ada
```

The response body is `Hello, Ada!`. The router matches the path, extracts
`name`, and passes it to the async handler. Returning a `String` produces a
response; a handler may instead return a `Response` or a fallible result.

### Test without starting a server

Create `tests/greeting.rs` in the generated app. Replace `my_app` if the project
directory had a different name: the Rust library name is the package name with
hyphens replaced by underscores.

```rust
use my_app::{app::settings::Settings, create_app};
use slim::Request;

#[tokio::test]
async fn greets_the_requested_name() {
    let app = create_app(Settings::default());
    let response = app.handle(Request::get("/greeting/Ada")).await.unwrap();

    assert_eq!(response.status_code(), 200);
    assert_eq!(response.text(), "Hello, Ada!");
}
```

Run `cargo test`. `app.handle` executes the same routing and middleware stack
without opening a network port. Network-level behavior can be tested separately
against the running server.

## 3. Understand the generated project

| Location | Responsibility |
|---|---|
| `src/main.rs` | Loads settings, initializes logging, starts the server |
| `src/lib.rs` | Builds the container and registers routes and middleware |
| `src/app/routes.rs` | Maps methods and paths to handlers |
| `src/app/middleware.rs` | Registers application middleware |
| `src/app/settings.rs` | Reads configuration from the environment |
| `src/app/repositories.rs` | Registers repository implementations |
| `src/application/actions/` | Request handlers for application use cases |
| `src/domain/` | Domain types and repository traits |
| `src/infrastructure/` | Repository implementations |
| `tests/` | Tests against the application |

The user endpoints demonstrate the longer path through an action, a repository
trait, and an implementation. The sample repository is **in memory**: it is not
a persistent database. To add persistence, choose a Rust database library,
implement the domain repository interface, configure a connection pool, and
register that implementation. The framework does not select a database or run
migrations for you.

For the skeleton's user endpoints, start with the `UserRepository` trait in
`src/domain/user.rs`, then replace the `SharedUserRepository` binding in
`src/app/repositories.rs`. The sample trait is synchronous and its current
return types cannot represent arbitrary database failures. Adapt the trait and
its actions to propagate storage errors; if you use an asynchronous driver,
adapt the trait and action methods to await database operations. Do not silently
convert a database failure into an empty list or a missing user.

The skeleton's session middleware is also a demonstration. It creates an empty
request attribute when an `Authorization` header is present; it does **not**
validate credentials or provide persistent sessions. Replace it with real
authentication, authorization, and session handling before relying on it.

## 4. Routes and inputs

`App` and route groups provide `get`, `post`, `put`, `patch`, `delete`,
`options`, and `any`. `map` registers multiple methods. Patterns use named
placeholders, optional trailing segments, and regular expressions:

```rust
app.get("/articles/{id:[0-9]+}", show_article);
app.get("/archive[/{year}]", archive);
app.map(&["GET", "POST"], "/search", search);
```

Here `show_article`, `archive`, and `search` stand for handlers supplied by
your app. Rust's regex engine is used: lookaround and backreferences are not
supported. A regex-constrained path that does not match is a routing miss; a
matched path with an invalid typed argument produces a bad-request error.

Handler parameters are extractors. Import them with `use slim::prelude::*;`:

| Parameter | Input |
|---|---|
| `Request` | The request, including headers, URI and attributes |
| `Response` | A response supplied to the handler |
| `RouteArgs` | Matched placeholders |
| `Path<T>` | Placeholders deserialized into a tuple or struct |
| `Query<T>` | Query parameters deserialized into `T` |
| `Form<T>` | URL-encoded body deserialized into `T` |
| `Json<T>` | JSON body deserialized into `T` |
| `Inject<T>` | A shared service of type `T` from the container |

For example, the following route accepts JSON and returns JSON. Add it inside
`register`, and add `use serde::{Deserialize, Serialize};` at the top of
`src/app/routes.rs`:

```rust
#[derive(Deserialize, Serialize)]
struct Message {
    text: String,
}

app.post("/messages", |Json(message): Json<Message>| async move {
    Json(message)
});
```

The generated project already depends on `serde`. Try:

```bash
curl -i -X POST http://127.0.0.1:8080/messages \
  -H 'Content-Type: application/json' \
  -d '{"text":"Hello"}'
```

The response is JSON containing `{"text":"Hello"}`. This example only echoes
the input; it does not store a message. Invalid `Path`, `Query`, `Form`, and
`Json` input produces an HTTP 400 error. Add application-level validation for
requirements such as length or permissions.

For direct access, `req.query_param("q")`, `req.header_line("Accept")`, and
`req.attribute::<T>("key")` read request data. Use `res.write(...)`,
`res.with_status(...)`, `res.with_header(...)`, and `res.with_json(...)` to
build responses. `with_*` methods return the updated value; use that return
value.

The skeleton registers body-parsing middleware. It supports JSON and
URL-encoded forms by default. XML and multipart uploads require the `xml` and
`multipart` Cargo features respectively. `Json<T>` and `Form<T>` extractors
also read the body directly when needed. Set an appropriate body-size limit for
your application; see `BodyParsingMiddleware::set_body_limit`.

## 5. Organize dependencies and errors

The container is keyed by Rust type. Register shared state before handling
requests:

```rust
struct GreetingPrefix(&'static str);

let mut app = App::new();
app.container().set(GreetingPrefix("Welcome"));
app.get("/welcome", |Inject(prefix): Inject<GreetingPrefix>| async move {
    format!("{}!", prefix.0)
});
```

This is a standalone configuration fragment; import `slim::prelude::*`. For
lazy construction use `container.factory(...)`. `Inject<T>` provides an
`Arc<T>`, so shared services must be safe to access concurrently. A missing
binding is reported when it is resolved, not at compile time. Factories are
cached, but concurrent first lookups can call a factory more than once.

For larger endpoints, follow the generated user actions: implement
`FromContainer` and `Action`, then register `resolve::<YourAction>()`. This
keeps domain logic and storage separate from HTTP.

Return `slim::Result<T>` when a handler can fail. For example:

```rust
async fn require_item(Path((id,)): Path<(u32,)>) -> slim::Result<String> {
    if id != 1 {
        return Err(HttpError::not_found().with_message("Item not found").into());
    }
    Ok("Item 1".to_string())
}
```

Register it with `app.get("/items/{id}", require_item)`. Add error middleware
last so it surrounds the rest of the application:

```rust
app.add_routing_middleware();
app.add_body_parsing_middleware();
app.add_error_middleware(false, true, true);
```

The three flags control displaying error details, logging errors, and logging
details. The generated skeleton installs its own JSON error handler. Do not
display internal error details to clients in production.

## 6. Middleware and groups

Middleware can inspect a request, stop processing, or call the next layer and
modify its response. This example adds a response header:

```rust
app.add(|req: Request, next: Next| async move {
    let response = next.handle(req).await?;
    Ok(response.with_header("X-App", "example"))
});
```

Application middleware runs in reverse registration order on the way in; the
last added is outermost. Responses pass back through the layers in the opposite
direction. Middleware can also be added to an individual route or group:

```rust
app.group("/api", |group| {
    group.get("/status", || async { "ok" });
})
.add(|req: Request, next: Next| async move {
    next.handle(req).await
});
```

The skeleton's error middleware is registered after its routing and parsing
middleware. Keep authentication and authorization explicit: the group above is
an ordering example, not an access-control mechanism.

## 7. HTML templates

Templates are optional. `slim-view` uses MiniJinja, whose syntax is similar to
Twig but is not a complete Twig implementation. Add it as a path dependency
alongside `slim` in the generated `Cargo.toml`, using the actual checkout path:

```toml
slim-view = { path = "/absolute/path/to/slim-rust/crates/slim-view" }
```

After defining your routes, configure a view and middleware while building the
app in `src/lib.rs`:

```rust
use slim_view::{View, ViewMiddleware};

let view = View::create("templates");
app.add(ViewMiddleware::new(view));
```

`View::create` uses a path relative to the process working directory. Ensure
the template files exist on the deployed host and select a stable working
directory. A handler can render a file from that directory:

```rust
use slim::prelude::*;
use slim_view::View;

async fn home(req: Request, res: Response) -> slim::Result<Response> {
    View::from_request(&req)?.render(res, "home.html", json!({"name": "Ada"}))
}
```

Register it with `app.get("/page", home)`, and create
`templates/home.html`:

```html
<!doctype html>
<title>Welcome</title>
<h1>Hello, {{ name }}</h1>
```

Add error middleware after the view middleware so template failures are handled.
The view also offers `url_for` and related functions for named routes.

## 8. Configuration and deployment

The skeleton listens on `127.0.0.1:8080` by default; `APP_ADDR` overrides the
address. It reads `DISPLAY_ERROR_DETAILS`, `LOG_ERROR`, `LOG_ERROR_DETAILS`, and
`LOG_LEVEL`. In particular, `DISPLAY_ERROR_DETAILS` defaults to **true** when
running the generated binary; set it to `false` in production.

Build a release binary with `cargo build --release`, then run
`target/release/my-app` (use your package name). Supply configuration and
credentials through your deployment environment or secret manager, not source
code. The server handles HTTP directly; use a properly configured TLS
terminator or reverse proxy for HTTPS. Configure bind addresses, proxy trust,
timeouts, request limits, authentication, observability, and persistence for
your deployment. Do not assume the example skeleton supplies these policies.

Before deploying, run `cargo test` and review the generated error handler,
middleware, session handling, and repository bindings. For framework behavior,
consult [SPEC.md](SPEC.md); for project implementation details, use Rustdoc:

```bash
cargo doc --workspace --no-deps --open
```

Run that command from the slim-rust checkout to browse the framework API.

For detailed topic references, continue with [routing](ROUTING.md),
[HTTP requests and responses](HTTP.md), [middleware](MIDDLEWARE.md),
[error handling](ERRORS.md), [dependency injection](CONTAINER.md),
[templates](VIEWS.md), [deployment](DEPLOYMENT.md), [recipes](RECIPES.md), and
[PHP Slim compatibility](COMPATIBILITY.md).
