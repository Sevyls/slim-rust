# Recipes

These are application patterns built on the framework. slim-rust does not
include a database, authentication system, CORS policy or OpenAPI generator.
Choose compatible Rust crates and configure them explicitly.

## Retrieve the current route

After routing has completed, inspect the matched route in middleware or a
handler:

```rust
let context = RouteContext::from_request(&request)?;
if let Some(route) = context.route() {
    let name = route.name();
    let pattern = route.pattern();
    let id = route.argument("id");
}
```

`RouteContext::from_request` fails before routing. Add
`add_routing_middleware()` if an app middleware layer must inspect route
metadata. See [Routing](ROUTING.md#current-route-and-route-context).

## Add CORS

Use a maintained CORS middleware, for example a `tower-http` layer through the
optional `tower` feature. The repository's
[`tower_cors.rs`](../crates/slim/examples/tower_cors.rs) is a working starting
point.

Choose explicit allowed origins, methods and headers. Do not combine wildcard
origins with credentials. Ensure preflight `OPTIONS` requests are handled and
that error responses receive the intended CORS headers. Middleware order
matters; test preflight, success and error paths from a browser origin.

## Handle multipart uploads

Enable the `multipart` feature and register `BodyParsingMiddleware`. An HTML
form must use `method="post"` and `enctype="multipart/form-data"`. The
middleware exposes ordinary fields as the parsed body and file parts through
`Request::uploaded_files()` / `uploaded_file()`.

The full uploaded content is buffered in memory before `UploadedFile::move_to`
writes it to disk. Set a conservative body-size limit, validate file contents
and enforce an allowlist of types. Generate a server-side filename, store
outside the public web root unless intentional, and avoid using the submitted
filename as a destination path.

## Use a database or ORM

Choose a Rust database driver/ORM and migration tool independently. Create the
pool during app setup, register it in the container, inject it into actions or
handlers, and propagate database errors as `Result` values. Keep connection
pooling and transaction boundaries explicit. The generated repository
demonstrates an abstraction boundary, but its implementation is in memory and
is not a persistence layer.

The framework does not ship a Doctrine equivalent, migration runner, schema,
or database-specific integration. See [Dependency injection](CONTAINER.md).

## Document an API with OpenAPI

There is no built-in route-to-OpenAPI exporter or route annotation system.
Maintain an OpenAPI document with an external Rust tool or as a separate
artifact. Keep route definitions and the specification tested together so
paths, parameters, request schemas and error responses do not drift.

## Normalize trailing slashes

`/items` and `/items/` are distinct paths. Decide which form your application
uses. If both should resolve, register both intentionally or add a middleware
that rewrites/redirects paths while preserving the original method and query.
Do not redirect write methods through a GET-only redirect route.

## Generate route URLs

Name routes and use the route parser:

```rust
let profile = app.route_parser()?.url_for(
    "profile.show",
    &[("user_id", "42")],
    &[("tab", "activity")],
)?;
```

Path placeholder values are inserted without percent encoding. Encode values
that may contain reserved characters before calling the parser. Query values
are encoded with the framework's PHP-compatible query builder behavior. See
[Routing](ROUTING.md#groups-names-and-arguments).
