# slim-rust

[Slim 4](https://www.slimframework.com) concepts and core behavior ported to Rust:
FastRoute-style patterns, groups, named routes, LIFO middleware, error middleware
with content negotiation and body parsing, running async on [Hyper](https://hyper.rs/)
and [Tokio](https://tokio.rs/).
Rust-specific differences and unsupported PHP features are documented in the
[compatibility guide](docs/COMPATIBILITY.md) and [SPEC](docs/SPEC.md).

> A framework is an intelligence cache. If you (or your agent) know Slim, you already know this.

| Crate | What it ports |
|---|---|
| [`crates/slim`](crates/slim) | `slimphp/Slim` 4.x core + `slim/http` request/response helpers |
| [`crates/slim-view`](crates/slim-view) | Optional MiniJinja views with selected Twig-like usage; not a full Twig port |
| [`crates/slim-cli`](crates/slim-cli) | `composer create-project slim/slim-skeleton` → `slim new` |
| [`skeleton`](skeleton) | `slim/slim-skeleton` (actions, domain, repositories, JSON errors, tests, agent skill) |

## Quick start

```bash
cargo install slim-cli --version 0.1.1
slim new my-app && cd my-app && cargo run
curl http://127.0.0.1:8080/users/1
```

## Hello world

```php
$app = AppFactory::create();
$app->get('/hello/{name}', function ($request, $response, $args) {
    $response->getBody()->write("Hello, {$args['name']}");
    return $response;
});
$app->run();
```

```rust,no_run
use slim::prelude::*;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let mut app = App::new();
    app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
        res.write(format!("Hello, {}", &args["name"]));
        res
    });
    app.run("127.0.0.1:8080").await
}
```

## Groups, middleware, typed handlers

The Slim-style `(req, res, args)` signature and typed extractors are one mechanism: each handler
parameter is an extractor, and `Request`, `Response` and `RouteArgs` are extractors too.

```rust
use slim::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct User { id: u32, name: String }

#[derive(Deserialize)]
struct Page { page: Option<u32> }

struct Db;

async fn list_users(Query(q): Query<Page>, _db: Inject<Db>) -> Json<Vec<User>> {
    let _page = q.page.unwrap_or(1);
    Json(vec![User { id: 1, name: "Ada".into() }])
}

async fn view_user(Path((id,)): Path<(u32,)>) -> slim::Result<Json<User>> {
    if id != 1 {
        return Err(HttpError::not_found().with_message("No such user").into());
    }
    Ok(Json(User { id, name: "Ada".into() }))
}

async fn auth(req: Request, next: Next) -> slim::Result<Response> {
    if !req.has_header("Authorization") {
        return Err(HttpError::unauthorized().into());
    }
    next.handle(req).await
}

# async fn run() -> slim::Result<()> {
let mut app = App::new();
app.container().set(Db);
app.group("/users", |g| {
    g.get("", list_users);
    g.get("/{id:[0-9]+}", view_user).set_name("user.view");
})
.add(auth);
app.add(|req: Request, next: Next| async move {
    Ok(next.handle(req).await?.with_header("X-Powered-By", "slim"))
});
app.add_routing_middleware();
app.add_body_parsing_middleware();
app.add_error_middleware(true, true, true);

let res = app.handle(Request::get("/users/1").with_header("Authorization", "x")).await?;
assert_eq!(res.text(), r#"{"id":1,"name":"Ada"}"#);
assert_eq!(app.route_parser()?.url_for("user.view", &[("id", "1")], &[])?, "/users/1");
# Ok(()) }
```

`app.handle(request)` needs no network, so tests call it directly, as in Slim.

## Slim → slim-rust cheat sheet

| Slim (PHP) | slim-rust |
|---|---|
| `AppFactory::create()` / `AppFactory::createFromContainer($c)` | `App::new()` / `App::with_container(c)` |
| `$app->get/post/put/patch/delete/options/any/map/redirect(...)` | `app.get/post/put/patch/delete/options/any/map/redirect(...)` |
| `$app->group('/x', function (RouteCollectorProxy $g) {...})` | `app.group("/x", \|g\| {...})` |
| `->setName('n')`, `->setArgument('k', 'v')`, `->add($mw)` | `.set_name("n")`, `.set_argument("k", "v")`, `.add(mw)` |
| `$app->add($mw)`, `$app->add(Mw::class)` | `app.add(mw)`, `app.add_deferred::<Mw>()` |
| `$app->addRoutingMiddleware()` / `addBodyParsingMiddleware()` / `addErrorMiddleware(...)` | `add_routing_middleware()` / `add_body_parsing_middleware()` / `add_error_middleware(...)` |
| `$app->setBasePath('/api')` | `app.set_base_path("/api")` |
| `$handler->handle($request)` | `next.handle(req).await` |
| `$args['id']` | `args["id"]` or `Path<T>` |
| `$request->getQueryParams()`, `getParsedBody()`, `getAttribute('x')` | `req.query_params()`, `req.parsed_body()`, `req.attribute::<T>("x")` |
| `$request->withAttribute('x', $v)` | `req.with_attribute("x", v)` |
| `$response->getBody()->write('x')` | `res.write("x")` |
| `$response->withStatus(201)->withHeader('X', 'y')` | `res.with_status(201).with_header("X", "y")` |
| `$response->withJson($data)` (slim/http) | `res.with_json(&data)` or return `Json(data)` |
| `RouteContext::fromRequest($request)->getRoute()` | `RouteContext::from_request(&req)?.route()` |
| `$routeParser->urlFor('n', $data, $query)` | `parser.url_for("n", &[("id", "1")], &[("q", "x")])?` |
| `throw new HttpNotFoundException($request)` | `return Err(HttpError::not_found().into())` |
| `$errorMiddleware->setErrorHandler(HttpNotFoundException::class, $h)` | `em.set_error_handler(&[ErrorMatch::status(404)], h)` |
| `$container->get(Repo::class)` | `container.get::<Repo>()?` or the `Inject<Repo>` extractor |
| `'App\Action\ListUsers'` (container-resolved callable) | `resolve::<ListUsersAction>()` |
| Twig-View `Twig::create`, `TwigMiddleware`, `{{ url_for(...) }}` | `View::create`, `ViewMiddleware`, `{{ url_for(...) }}` |

## Features (lean core)

The default features are none: JSON and form body parsing only.

| Feature | Adds |
|---|---|
| `xml` | `application/xml` / `text/xml` body parsing (quick-xml, no entity expansion) |
| `multipart` | `multipart/form-data` parsing and uploaded files |
| `tower` | `app.add_layer(layer)` for any tower / tower-http layer; `app.into_service()` to mount in Axum or any tower host |

## Compared to Slim in PHP

The API is as small as Slim's. Rust adds:
- a compile step (use `cargo watch -x run`)
- `async move` / `.await` and `#[tokio::main]`
- type annotations on closure parameters
- `Result` and `?` instead of exceptions (panics in handlers are still caught and rendered as 500)

You get back type-checked handlers and DI (a missing container binding fails at the first request,
not deep inside a page), one static binary, and no per-request bootstrap.

## Performance

On the measured single-machine workloads, slim-rust handled 3.1–4.5× as many
requests per second as Slim with PHP-FPM on simple routes. The optimized
slim-example-project reads measured 1.35–2.24× at eight sessions. Cimaise's
cached anonymous pages measured 3.2–5.2×; returning-visitor pages measured
1.1–1.4×. These are short individual runs with different deployment, session
and cache behavior; they do not establish performance for all workloads.
See the [benchmark overview](bench/RESULTS.md#performance-overview) for the
measurements, parity checks and limitations.

## Docs

- [Published documentation](https://sevyls.github.io/slim-rust/): user handbook and Rust API reference
- [Slim-rust documentation](docs/README.md): complete user guide, feature reference and
  compatibility notes
- [Getting started](docs/GUIDE.md): build, test and deploy a first slim-rust application
- [docs/PLAN.md](docs/PLAN.md): architecture and the PHP → Rust type mapping
- [docs/SPEC.md](docs/SPEC.md): the requirement catalogue (every ID is covered by a test, checked by
  `scripts/spec-coverage.sh`) and the deliberate deviations from Slim
- [bench/RESULTS.md](bench/RESULTS.md): framework and real-application benchmarks
- [AGENTS.md](AGENTS.md): working on this repo

## License

slim-rust is licensed under the [MIT License](LICENSE). The separate
[Cimaise benchmark port](bench/cimaise/rust/) is licensed under
[GPL-3.0-only](bench/cimaise/rust/LICENSE). Third-party reference projects
retain their own licenses. See [Third-party notices](THIRD_PARTY_NOTICES.md)
for upstream source and attribution details.
