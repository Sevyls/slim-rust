# Routing

Routes map HTTP methods and path patterns to asynchronous handlers. slim-rust
uses Slim/FastRoute-style patterns, compiled when the app is built. See
[HTTP](HTTP.md) for handler extractors and [middleware](MIDDLEWARE.md) for
route-scoped middleware.

## Register routes

The `App` and route-group proxy offer `get`, `post`, `put`, `patch`, `delete`,
`options`, `any`, `map` and `redirect`. `map` accepts an explicit list of
methods:

```rust
app.get("/users", list_users);
app.post("/users", create_user);
app.map(&["GET", "POST"], "/search", search);
app.redirect("/old", "/new", 301);
```

`any` covers GET, POST, PUT, PATCH, DELETE and OPTIONS; it does not include
HEAD. There is no dedicated `head` helper: register HEAD with `map`. A HEAD
request can also fall back to a GET route. `redirect` registers a GET route and
sets a `Location` header; its destination is used as given.

## Patterns and matching

Use `{name}` for a named path segment, `{name:regex}` to constrain it, and
trailing square-bracket groups for optional suffixes:

```rust
app.get("/users/{id:[0-9]+}", show_user);
app.get("/archive[/{year}[/{month}]]", archive);
app.get("/files[/{path:.*}]", show_file);
```

Parameters use names matching `[a-zA-Z_][a-zA-Z0-9_-]*`. A default parameter
matches one or more characters other than `/`. Optional groups may be nested,
but may only appear at the end of a pattern. A parameter that does not match
an optional group is absent. Regexes use Rust's `regex` crate: capturing groups,
lookaround and backreferences are unsupported. Use non-capturing groups such as
`(?:...)` where needed.

Matching is case-sensitive. Static paths are checked before variable paths;
variable routes are checked in registration order. A trailing slash is
significant (`/users` and `/users/` are different). The path is percent-decoded
before matching (`%2F` becomes `/`; `+` remains `+`). A missing path produces
404; a matching path with no matching method produces 405 and an `Allow`
header. HEAD falls back to GET; wildcard routes use `*`.

Invalid patterns, duplicate routes, capturing groups and static routes shadowed
by earlier variable routes are reported during `build()` or first handling,
not silently ignored.

## Groups, names and arguments

Groups concatenate prefixes and can be nested. Prefixes are plain strings, so
include separators deliberately:

```rust
app.group("/api", |api| {
    api.get("/users/{id}", show_user).set_name("users.show");
    api.get("/health", health);
})
.add(authenticate);
```

The group above registers `/api/users/{id}` and `/api/health`. Groups and
individual routes can have middleware; the ordering is described in
[Middleware](MIDDLEWARE.md#execution-order).
Placeholders in a group prefix are available to routes nested inside it:

```rust
app.group("/users/{user_id:[0-9]+}", |user| {
    user.get("/posts/{post_id:[0-9]+}", show_post);
});
```

Name a route to build links or inspect the matched route:

```rust
let url = app.route_parser()?.url_for("users.show", &[("id", "42")], &[])?;
```

`RouteParser` also offers `relative_url_for` and `full_url_for`. URL path
parameter values are inserted as provided; they are not percent-encoded or
checked against the route regex. Encode untrusted values before generating
URLs. Query values use PHP `http_build_query`-style encoding (spaces become
`+`, null values are omitted, and nested values use bracket notation).

Routes can define defaults with `set_argument` and `set_arguments`; matched
values override defaults. `named_route` looks up a name and
`remove_named_route` removes one.

## Base paths

If the app is mounted below a URL prefix, configure it before building:

```rust
app.set_base_path("/service");
app.get("/users", list_users);
```

The route then matches under `/service/users`, and generated URLs include the
base path. The path is explicit; it is not inferred from the current working
directory or proxy headers.

## Current route and route context

Route arguments are available through `RouteArgs` and typed `Path<T>`. They are
also copied into request attributes. After routing, `RouteContext` provides the
matched route, parser and routing results:

```rust
let context = RouteContext::from_request(&request)?;
if let Some(route) = context.route() {
    let route_name = route.name();
    let matched_pattern = route.pattern();
}
```

`route()` returns `Option<MatchedRoute>` because the URI may not have matched a
route. The context is unavailable before routing has completed. Middleware that
needs it should ensure routing has already run; add `add_routing_middleware()`
at the appropriate position in the stack.

For exact dispatch, URL generation and error behavior, see the **RT**, **FR**
and **URL** requirements in [SPEC.md](SPEC.md).
