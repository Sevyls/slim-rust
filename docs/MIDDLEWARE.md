# Middleware

Middleware runs before and after route handling. It can inspect or replace a
request, stop the pipeline early, or modify the response as it travels back.
This is the place for cross-cutting application behavior such as authentication,
authorization, request IDs, logging and response headers. slim-rust does not
ship authentication, CORS or session middleware by default.

## A closure middleware

`Next::handle` calls the next middleware or the application kernel:

```rust
use slim::prelude::*;

app.add(|req: Request, next: Next| async move {
    let mut response = next.handle(req).await?;
    response = response.with_header("X-Request-Handled", "yes");
    Ok(response)
});
```

Middleware can return a response without calling `next` to short-circuit:

```rust
app.add(|req: Request, next: Next| async move {
    if !req.has_header("Authorization") {
        return Ok(Response::new().with_status(401));
    }
    next.handle(req).await
});
```

This only checks for the presence of a header; real authentication must verify
credentials and authorization must check permissions.

For reusable behavior, implement the public `Middleware` trait with
`process(&self, request, next)`. A middleware instance must be safe to share
between concurrent requests; keep request-specific state in the request or in
local variables.

## Execution order

Application middleware is LIFO: the last registered middleware runs first on
the incoming request. Responses return in reverse order. Thus:

```rust
app.add(first);
app.add(second);
app.add(third);
```

executes as `third -> second -> first -> handler`, then unwinds
`handler -> first -> second -> third`.

Middleware can also be added to a route or route group. It only runs when a
route in that scope matches. Group middleware wraps route middleware; nested
groups run outer to inner, and each individual scope is LIFO.

```rust
app.group("/admin", |admin| {
    admin.get("/users", list_users).add(audit);
})
.add(authenticate);
```

The app's registration order and execution order are deliberately different.
For app middleware, register the error middleware last so it is outermost and
can catch errors and panics from the other layers.

## Routing and method override

`add_routing_middleware()` places routing in the middleware stack. Add it when
middleware needs route context before the handler. Otherwise the application
kernel resolves the route immediately before route-scoped middleware.

`MethodOverrideMiddleware` reads `X-Http-Method-Override`; if the header is
absent, it can read a non-empty string `_METHOD` from a parsed POST body. The
header takes precedence and the supplied method is not uppercased. Ensure body
parsing runs before the override middleware and that method override runs
before routing. With LIFO registration this means the body parser is registered
after method override, which is registered after explicit routing.

The two small middleware types can be registered directly:

```rust
use slim::prelude::*;

app.add_routing_middleware();
app.add(MethodOverrideMiddleware);
app.add(BodyParsingMiddleware::new());
```

Because registration is LIFO, the request executes body parsing, method
override, then routing. Add error middleware after these registrations to catch
their errors.

## Body parsing

Register body parsing if the app uses `Request::parsed_body` or `Form<T>` /
`Json<T>` and needs the middleware-populated body. JSON and URL-encoded forms
are built in. XML and multipart require their optional features. Configure the
limit before serving:

```rust
let body_parser = app.add_body_parsing_middleware();
body_parser.set_body_limit(8 * 1024 * 1024);
```

Custom media-type parsers can be registered with `register_body_parser`.
Behavior, suffix handling and invalid-body cases are in [HTTP](HTTP.md#parsed-request-bodies)
and the **BP** requirements in [SPEC.md](SPEC.md).

## Content length

`ContentLengthMiddleware` adds `Content-Length` only when the response body
size is known and the header is missing. Add it where it can observe the final
response body; the framework does not guess a length for an unknown stream.
It can be registered as `app.add(ContentLengthMiddleware)`.

## Tower integration

Enable the optional `tower` feature to use Tower-compatible layers, including
components from tower-http. This is the integration point for external CORS,
compression, tracing, timeout or request-limit policies; configure each layer
for your threat model. The compiled example
[`tower_cors.rs`](../crates/slim/examples/tower_cors.rs) demonstrates CORS.
See [Recipes](RECIPES.md#add-cors) for guidance and caveats.

The same feature exposes `App::into_service()` for mounting an app as a Tower
service. These are adapters, not a second built-in middleware collection.

## Middleware not provided

Output buffering for PHP `echo` has no Rust counterpart: handlers return
response values and do not write to a PHP output buffer. Authentication,
authorization, sessions, CSRF, CORS, compression and rate limiting are not
included in the core. Choose reviewed Rust middleware or implement the public
trait. See [Compatibility](COMPATIBILITY.md).
