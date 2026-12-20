---
name: slim
description: How to build on the slim Rust framework (a Slim 4 port) in this app: routes, actions, middleware, errors, container, tests. Use for any change to this project's HTTP layer.
---

# slim (Slim 4 for Rust)

The API mirrors Slim 4 with snake_case names. If you know Slim, guess the name: it is usually right.
`use slim::prelude::*;` brings in everything below.

## Routes (`src/app/routes.rs`)
```rust
app.get("/users/{id:[0-9]+}", handler).set_name("user.view");
app.map(&["GET", "POST"], "/form", handler);   // also post/put/patch/delete/options/any
app.group("/admin", |g| { g.get("", list); }).add(auth_middleware);
app.redirect("/old", "/new", 301);
```
Patterns are FastRoute: `{name}`, `{name:regex}` (no capturing groups, no lookaround), optional
trailing `[/{page}]`. Unmatched path → 404, matched path with wrong method → 405 (here every path
matches the CORS `OPTIONS /{routes:.*}` route, so unknown paths are 405).

## Handlers
Any async closure/fn whose parameters are extractors and whose return is `IntoResponse`:
- Slim style: `|req: Request, mut res: Response, args: RouteArgs| async move { res.write("hi"); res }`
- Typed: `Path<T>` (route args, tuple or struct), `Query<T>`, `Form<T>`, `Json<T>`, `Inject<T>` (container), `Container`
- Return `Response`, `String`, `&str`, `Json<T>`, `StatusCode`, `(StatusCode, T)`, or `slim::Result<_>`; `?` works.
- Bad extractor input → 400 automatically.

Endpoints in this app are **actions**: a struct with `FromContainer` + `Action`, registered with
`resolve::<MyAction>()` (built lazily from the container, once). Respond with
`respond_with_data(res, data, 200)` so payloads are `{"statusCode": 200, "data": ...}`.
Copy `src/application/actions/user.rs` for new ones.

## Errors
- Return `Err(HttpError::not_found().with_message("..."))` (also `bad_request`, `unauthorized`,
  `forbidden`, `method_not_allowed`, `gone`, `too_many_requests`, `not_implemented`, `new(status, msg)`).
- Any `std::error::Error` converts with `?`; it becomes 500 `SERVER_ERROR` (message shown only with
  `DISPLAY_ERROR_DETAILS`). Map domain errors to HttpError at the action (`.map_err(not_found)`).
- Panics in handlers are caught and rendered as 500.
- All errors render through `HttpErrorHandler` as `{"statusCode", "error": {"type", "description"}}`.

## Middleware
```rust
app.add(|req: Request, next: Next| async move {
    let res = next.handle(req).await?;
    Ok(res.with_header("X-Powered-By", "slim"))
});
```
Or a struct implementing `Middleware` (`async fn process(&self, req, next)`). Order is LIFO: the
middleware added last runs first; routing/body-parsing/error middleware are added last in
`create_app`, so error middleware is outermost. Group/route middleware: `.add(mw)` on the
group/route.

## Request & response
- `req.attribute::<T>("name")`, `req.with_attribute("name", v)`, `req.query_param("q")`,
  `req.parsed_body()` (JSON/form, a `serde_json::Value`), `req.header_line("X")`, `req.cookie_param("sid")`.
- `RouteContext::from_request(&req)?` → matched route, `route_parser().url_for(name, &[("id","1")], &[])`.
- `res.with_status(201).with_header("X", "y")`, `res.with_json(&v)` (sets JSON content type), `res.with_redirect("/x")` (302).

## Container (`src/app/repositories.rs`)
`container.set(value)`, `container.factory(|c| Ok(Service::new(...)))` (lazy singleton),
`container.get::<T>()?` → `Arc<T>`. Store trait objects as `Arc<dyn Trait>` type aliases
(see `SharedUserRepository`).

## Tests
```rust
let app = create_app(Settings::default());
let res = app.handle(Request::get("/users/1")).await.unwrap();
assert_eq!(res.status_code(), 200);
let body: serde_json::Value = serde_json::from_str(&res.text()).unwrap();
```
Build requests with `Request::post("/x").with_header("Content-Type", "application/json").with_body(r#"{"a":1}"#)`.
Every new endpoint gets a test in `tests/`.
