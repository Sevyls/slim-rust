# Slim for Rust — Port plan for Slim 4 (4.16) and its skeleton ecosystem

## Context

Laravel launched "Laravel Rust" (Dec 1, 2026): Laravel's concepts reimplemented in idiomatic Rust on Tokio/Axum, async end to end, compile-time guardrails, agent skills shipped with every app. The motivation ("a framework is an intelligence cache"): agents should build on a well-known, well-specified framework instead of reinventing routing, middleware and error handling.

Goal: do the same for **Slim 4** (`slimphp/Slim` 4.x, v4.16.0). That means a faithful, idiomatic Rust port of the micro-framework core, plus the parts of the ecosystem a real app needs:
- the Slim-Http request/response helpers
- Twig-View, as a minijinja-based view layer
- Slim-Skeleton, as a template project plus a `slim new` CLI

`/Users/michael/Projekte/slim-rust` is empty, and the toolchain is rustc/cargo 1.100.1.

**Rule: no code before this plan is approved.** The approved plan is written into the repo as `docs/PLAN.md`. The requirement catalogue below is written as `docs/SPEC.md`, and every test references a requirement ID.

### Decisions (from the user)
- HTTP base: **hyper 1 + tokio + `http` crate**, with our own router and middleware dispatcher. Not Axum: Slim's router, URL generation, 405 logic and LIFO stack are core semantics we must own.
- Handler style: **both**. The Slim-style `|req, res, args|` and typed extractors (`Path<T>`, `Json<T>`, `Inject<T>`) use one mechanism, because `Request`, `Response` and `RouteArgs` are themselves extractors.
- Scope: **core + skeleton ecosystem**.
- Language: **English** for all docs and code.

---

## 1. Workspace layout

```
slim-rust/
  Cargo.toml                  # [workspace] members = crates/*, skeleton
  README.md  AGENTS.md
  docs/PLAN.md  docs/SPEC.md  # this plan + requirement catalogue (IDs)
  crates/slim/                # core + Slim-Http helpers
    src/lib.rs                # re-exports, prelude
    src/app.rs                # App: registration, handle(), run(), build()
    src/container.rs          # Container, FromContainer, Inject<T>
    src/handler.rs            # Handler<T>, FromRequest, IntoResponse, resolve::<T>()
    src/http/request.rs       # Request (PSR-7 ServerRequest + Slim-Http decorators)
    src/http/response.rs      # Response (+ with_json/with_redirect/with_file/…)
    src/http/body.rs          # Body (Full | Stream), UploadedFile
    src/middleware/mod.rs     # Middleware trait, Next, dispatcher, deferred
    src/middleware/{routing,error,body_parsing,method_override,content_length}.rs
    src/routing/fastroute.rs  # FastRoute v1 Std parser + dispatcher port
    src/routing/{collector,route,group,parser,context}.rs
    src/error/mod.rs          # Error, HttpError, ErrorMatch
    src/error/handler.rs      # ErrorHandler (negotiation, logging)
    src/error/renderers.rs    # Html/Json/Xml/PlainText renderers
    src/php.rs                # parse_str, http_build_query, rawurldecode, htmlspecialchars
    src/server.rs             # hyper conversion, serve(), graceful shutdown
    examples/hello.rs
    tests/*.rs                # ported Slim test suite (see §7)
  crates/slim-view/           # Twig-View equivalent on minijinja
  crates/slim-cli/            # `slim new <name>` (embeds skeleton/ via include_str!)
  skeleton/                   # Slim-Skeleton port, a workspace member, so it always compiles and is tested
```

## 2. Dependencies (minimal)

| Crate | Deps |
|---|---|
| slim | tokio (rt-multi-thread, net, macros, signal, fs), hyper 1 (server, http1, http2), hyper-util (server-auto, tokio), http, http-body-util, bytes, futures-util, regex, serde, serde_json, percent-encoding, tracing |
| slim, optional (all **opt-in**, default features = none) | quick-xml (feature `xml`), multer (feature `multipart`), tower (feature `tower`). The skeleton enables what it needs |
| slim-view | slim, minijinja (loader) |
| slim-cli | std only (no clap: a single subcommand) |
| skeleton | slim, slim-view?, serde, tracing-subscriber |

Tests need no extra dev-deps: `#[tokio::test]` and a raw `TcpStream` for the server test.

## 3. Core architecture (type mapping PHP → Rust)

| Slim / PSR | Rust |
|---|---|
| PSR-7 `ServerRequestInterface` + Slim-Http `ServerRequest` | `slim::Request`: `http::request::Parts` + `Body` + `Attributes` (string-keyed `Arc<dyn Any+Send+Sync>`) + `parsed_body: Option<serde_json::Value>` + query/cookies/uploaded_files/remote_addr. Immutable `with_*` methods take `self` and return `Self` (ownership gives PSR-7 immutability). Also: `param`, `query_param`, `parsed_body_param`, `cookie_param`, `media_type`, `media_type_params`, `content_type/charset/length`, `is_xhr`, `is_method`/`is_get`/…, `server_param`. |
| PSR-7 `ResponseInterface` + Slim-Http `Response` | `slim::Response`: status, version, `HeaderMap`, `Body`. `write(&mut self, &str)` (= `getBody()->write`), `with_status/with_header/with_added_header/without_header`, `with_json(v, status)`, `with_redirect(url, status)`, `with_file`, `with_file_download`, `is_ok/is_not_found/is_redirect/…`, `is_empty`. |
| PSR-17 factories, `AppFactory`, `ServerRequestCreator`, auto-detection | One concrete type set. `App::new()`, `App::with_container(c)`, `app.set_response_factory(Fn(StatusCode)->Response)`. The request is created in `server.rs` from hyper. |
| PSR-11 container | `Container`: TypeId map. `set<T>(v)`, `factory<T>(Fn(&Container)->Result<T>)` (lazy singleton), `get<T>() -> Result<Arc<T>>`, `has<T>()`. Trait `FromContainer` ("autowiring" by hand). Extractor `Inject<T>`. |
| `CallableResolver`, `"Class:method"` strings | Compile-time types. `resolve::<T>()` creates a handler that lazily gets `T` from the container per call (cached singleton, like PHP-DI). Deferred middleware: `app.add_deferred::<M>()`, resolved only when reached. Unresolvable becomes a compile error instead of a RuntimeException. |
| PSR-15 `MiddlewareInterface` / `RequestHandlerInterface` | `trait Middleware { fn process(&self, Request, Next) -> BoxFuture<Result<Response>> }`, with a blanket impl for `Fn(Request, Next) -> Fut`. `Next::handle(req)` replaces `$handler->handle()`. |
| `MiddlewareDispatcher` | `Arc<[Arc<dyn Middleware>]>` plus an index (no wrapper allocations). LIFO: the middleware added last runs first. Stateless and re-entrant. |
| Invocation strategies | Handler signatures via extractors. `(Request, Response, RouteArgs)` = RequestResponse. `Path<(A,B)>` = RequestResponseArgs (positional). `Path<MyStruct>` = RequestResponseNamedArgs. `Fn(Request)` = RequestHandler. Return type: `impl IntoResponse` (Response, Result, String, &str, Json<T>, StatusCode, (StatusCode, T), ()). |
| Exceptions / `HttpException` hierarchy | `Result<Response, slim::Error>`. `HttpError { status, message, title, description, allowed_methods, source }` with constructors `bad_request() unauthorized() forbidden() not_found() method_not_allowed(methods) gone() too_many_requests() internal_server_error() not_implemented() new(status, msg)`. Panics are caught by ErrorMiddleware (= PHP `Error` throwables / ShutdownHandler). |
| `ResponseEmitter` | hyper. Rules kept: no body for 204/205/304/HEAD; Set-Cookie stays multi-valued (`HeaderMap::append`). |
| `Slim\Logger` / PSR-3 | `tracing::error!` |

### Lifecycle
1. Registration (`&mut App`): routes, groups, middleware, error handlers.
2. **Compile**: either `app.build()?` (fail-fast; `run()` calls it) or lazily on the first `handle()` via `OnceLock`, which is exactly Slim's lazy dispatcher. Registration errors (duplicate route, shadowed static, capturing group, bad brackets) come back as `Err`.
3. `app.handle(req).await -> Result<Response>` (`&self`, no network: the test entry point, like Slim). `app.run(addr).await` serves via hyper with graceful shutdown on Ctrl-C.

Per route, the compiled pipeline is: `[outer group mw (LIFO)] → [inner group mw (LIFO)] → [route mw (LIFO)] → handler`, all inside the app stack whose kernel is the RouteRunner. Per-request route data (args) lives in the request, never mutated on the shared Route, which avoids Slim's shared-mutable-route hazard.

### Developer experience: must feel like Slim (acceptance criterion DX-1…DX-4)

These are the PHP and Rust versions side by side. Both snippets become doctests in README/lib.rs, so they cannot rot.

```php
$app = AppFactory::create();
$app->get('/hello/{name}', function ($request, $response, $args) {
    $response->getBody()->write("Hello, {$args['name']}");
    return $response;
});
$app->run();
```
```rust
use slim::prelude::*;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let mut app = App::new();
    app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
        res.write(&format!("Hello, {}", args["name"]));
        res
    });
    app.run("127.0.0.1:8080").await
}
```
Groups, middleware and the typed style:
```rust
app.group("/users", |g| {
    g.get("", list_users);                       // async fn list_users(Inject<Repo>) -> Json<Vec<User>>
    g.get("/{id:[0-9]+}", view_user).set_name("user.view");
}).add(auth);                                    // async fn auth(req: Request, next: Next) -> slim::Result<Response>
app.add(|req: Request, next: Next| async move {
    Ok(next.handle(req).await?.with_header("X-Powered-By", "Slim"))
});
app.add_routing_middleware();
app.add_error_middleware(true, true, true);
```
- DX-1 Hello world fits in ≤ 12 lines, with one `use slim::prelude::*`.
- DX-2 Handlers can return a bare `Response`, `String`, `Json<T>`, so no `Ok::<_, Error>` turbofish is needed. `?` works in handlers that return `slim::Result<…>`.
- DX-3 Same names as Slim, in snake_case (`add_error_middleware`, `url_for`, `set_name`, `RouteContext::from_request`). The README has a Slim → slim-rust cheat sheet.
- DX-4 Unavoidable Rust friction, documented honestly: closure params need type annotations, plus `async move`, `.await`, and `#[tokio::main]`.

### Extensibility: Slim's extension points → Rust (acceptance criterion EXT-1…EXT-8)

| Slim extension point | slim-rust | Notes |
|---|---|---|
| PSR-15 middleware packages (slim/csrf, slim/flash, tuupola/cors, …) | public `Middleware` trait, implementable by any crate | EXT-1: third-party crates ship middleware exactly like PSR-15 packages |
| PSR-15 interop with the wider PHP world | **tower interop** (opt-in feature `tower`): `app.add_layer(L)` adapts any `tower::Layer` (tower-http CORS, compression, timeout, trace, limits). `App` implements `tower::Service`, so it can be mounted in Axum or any tower host | EXT-2: Rust's equivalent of PSR-15 compatibility, with a much larger ecosystem |
| PSR-11: any container (PHP-DI, Pimple) | own `Container` + `FromContainer` trait. Any DI crate can be wrapped by implementing `FromContainer` or by putting it in the container | EXT-3 |
| Custom invocation strategy | implement `FromRequest` for your own types (custom extractors) | EXT-4: more powerful than strategies (per-parameter) |
| Custom return types | implement `IntoResponse` | EXT-5 |
| Custom ErrorHandler / renderers / per-error handlers | `ErrorHandler` trait + `ErrorRenderer` trait, `set_error_handler`, `register_error_renderer`, `set_log_error_renderer` | EXT-6: the skeleton's HttpErrorHandler uses exactly this |
| Custom body parsers | `register_body_parser(media_type, fn)` | EXT-7 |
| PSR-17 ResponseFactory swap | `set_response_factory(fn)` | EXT-8 |
| Swappable RouteCollector / RouteResolver / Dispatcher / MiddlewareDispatcher interfaces | **concrete types, not traits** | The one deliberate gap: few Slim apps replace these. A trait with one implementation is dead weight. Can be added later without breaking the user API |
| Twig extensions | `View::env_mut()` exposes the minijinja Environment (functions, filters, globals) | VIEW-1 |

Footprint target (a micro-framework like Slim, no ORM/auth/sessions): **lean core by default**. JSON + form body parsing only. XML, multipart and tower are opt-in features. Core ≈ 4–5k LOC, ~12 direct deps with default features, single binary. CI tests both `--no-default-features` and `--all-features`.

Honest comparison with PHP (also goes into the README): the API is as small as Slim's. Rust adds a compile step (use `cargo watch`), `async`/`.await`, type-annotated closure params, and `Result` instead of exceptions.

---

## 4. Requirement catalogue (becomes docs/SPEC.md; every ID gets ≥1 test)

### APP — App
- APP-1 `get/post/put/patch/delete/options/query` map to one method each. `any` = GET,POST,PUT,PATCH,DELETE,OPTIONS (no HEAD). `map(methods, …)` accepts any string as-is (no uppercasing). `"*"` is the wildcard.
- APP-2 `group(prefix, |g| …)` runs immediately and returns the group for `.add(mw)`. Prefixes concatenate as plain strings (`/api` + `` = `/api`, `/api` + `x` = `/apix`). Groups nest.
- APP-3 `redirect(from, to, status=302)` registers a GET route returning `Location: to`, with no base path applied.
- APP-4 `add(mw)` / `add_middleware` / `add_deferred::<M>()` are LIFO; a deferred middleware is not built if an outer one returns early.
- APP-5 `add_routing_middleware()`, `add_error_middleware(display, log, log_details)`, `add_body_parsing_middleware(parsers)` add the middleware and return a handle to configure it.
- APP-6 `handle()` strips the response body if `method.to_uppercase()=="HEAD"`, keeping status and headers.
- APP-7 Getters: `container()`, `route_collector()`, `route_parser()`, `base_path()` / `set_base_path()`, `response_factory()`.
- APP-8 The app is re-entrant: `handle` can be called recursively and concurrently.
- APP-9 Route arguments are also set as request attributes before the handler runs.

### RT — Routes, collector, groups
- RT-1 Identifiers are `route0, route1, …`, never reused.
- RT-2 `set_name`. `named_route(name)` returns the first registered route with that name, or `Err("Named route does not exist for name: X")`. `remove_named_route`.
- RT-3 `set_argument(s)` are defaults; matched values override them (`array_replace`).
- RT-4 Middleware order: outer group → inner group → route; each level LIFO. Example: `A2→A1→B1→R2→R1→handler`.
- RT-5 `RouteContext::from_request` returns route, route_parser, routing_results, base_path. `Err("Cannot create RouteContext before routing has been completed")`. `base_path()` returns `Err("No base path defined.")` outside the route pipeline. Attribute keys are `__route__`, `__routeParser__`, `__routingResults__`, `__basePath__`.
- RT-6 Implicit routing: without RoutingMiddleware, routing happens in the kernel (RouteRunner). The BASE_PATH attribute is set by the kernel only.
- RT-7 RoutingMiddleware sets the parser and results attributes, plus the route on FOUND. NOT_FOUND → `HttpError 404`. METHOD_NOT_ALLOWED → 405 with allowed methods and message `"Method not allowed. Must be one of: A, B"`.

### FR — FastRoute v1 (pattern + dispatch)
- FR-1 `{name}` uses the default regex `[^/]+`. `{name:regex}` allows balanced braces and slash-crossing (`.*`). Names match `[a-zA-Z_][a-zA-Z0-9_-]*` with whitespace allowed (`{ id }`).
- FR-2 Optional `[...]` only at the end, nestable, expanding to variants. Unmatched optional args are **absent**. Errors: middle `]`, unbalanced brackets, `Empty optional part`.
- FR-3 Errors: capturing group in regex, duplicate placeholder, two routes matching the same path+method, static route shadowed by an earlier variable route.
- FR-4 Matching: static map first (exact), then variable routes in registration order. Case-sensitive. The path is `rawurldecode`d first (`%2F` → `/`, `+` stays). An empty path or one without a leading `/` gets `/` prepended. No trailing-slash normalization.
- FR-5 Fallbacks: exact method → (if `HEAD`, case-sensitive) `GET` → `*` → 405 if any method matches the URI, else 404.
- FR-6 Allowed methods: static matches first, then regex matches, deduplicated in first-occurrence order. May include `*` and the requested method.
- FR-7 The base path is prepended to every pattern at compile time.

### URL — RouteParser
- URL-1 `relative_url_for(name, data, query)` tries variants from most to least specific. Values are inserted raw (no encoding, no regex check). Extra data is ignored. Missing data → `Err("Missing data for URL segment: X")`, naming the least specific variant's placeholder.
- URL-2 The query string is built with `http_build_query` semantics (space `+`, nested `a[b]=c`, null dropped, bool → 1/0).
- URL-3 `url_for` = base path + relative. `full_url_for(uri, …)` = `scheme:` + `//authority` (port omitted when it is the default) + `url_for`.

### MW — Middleware dispatcher
- MW-1 An empty stack runs the kernel. LIFO (pre-order `3,2,1,0`, post-order `0,1,2,3`). Re-entrant, and reusable across requests.
- MW-2 Deferred middleware resolves from the container per request (cached), only when reached.

### ERR — ErrorMiddleware / ErrorHandler
- ERR-1 ErrorMiddleware catches `Err` and panics, then dispatches to a handler: exact match (status for HttpError, TypeId for custom errors) → "subclass" matchers (`ErrorMatch::any_http()`, insertion order) → default. `set_error_handler(match | [matches], handler)`, `set_default_error_handler`.
- ERR-2 Status: request method `== "OPTIONS"` (case-sensitive) → 200; HttpError → its status; else 500. A 405 adds `Allow: A, B` (also on OPTIONS/200).
- ERR-3 Content negotiation: split Accept on `,` and **trim** (deviation: Slim does not trim), with no q-values. Keep exact registered types in Accept order. If the first is `text/plain` and more than one matched, use the second. Else, if the header matches `\+(json|xml)`, use `application/json|xml`. Else the default (`text/html`). Negotiation runs on every request. `force_content_type(Some/None)`.
- ERR-4 Renderers registry: `application/json`, `application/xml`, `text/xml`, `text/html`, `text/plain`. `register_error_renderer(ct, r)`, `set_default_error_renderer(ct, r)`, `set_log_error_renderer(r)`. The response header is `Content-type: <negotiated or default>`.
- ERR-5 Logging if `log_errors`: plain-text render (with `log_error_details`). If the log renderer is PlainText **and** `!display_error_details`, append the "Tips: To display error details…" line. Emitted via `tracing::error!`.

### REN — Renderers (byte-compatible with Slim where meaningful)
- REN-1 Title/description: an HttpError uses its own. Otherwise `"Slim Application Error"` / `"A website error has occurred. Sorry for the temporary inconvenience."`.
- REN-2 HTML: the exact Slim document (doctype, inline CSS, `<h1>`, Go Back link). Without details: `<p>description</p>`. With details: Type/Code/Message/File/Line + Trace. Everything `htmlspecialchars`-escaped. Top error only.
- REN-3 JSON: `{"message": title}`, plus `"exception": [{type, code, message, file, line}…]` over the `source()` chain when details are on. Pretty-printed with 4 spaces, slashes not escaped.
- REN-4 XML: Slim's exact layout, CDATA for messages, `]]>` escaped as `]]]]><![CDATA[>`.
- REN-5 PlainText: `title\n` plus `Type/Code/Message/File/Line/Trace` and `\nPrevious Error:\n…` per source. No escaping.
- REN-6 Details mapping: type = `type_name`/Debug name, code = status or 0, message = Display, file/line = `#[track_caller]` location captured in `Error::new`/`From` (so `?` records the location), trace = `std::backtrace::Backtrace::capture()` (honors `RUST_BACKTRACE`).

### HTTP-ERR — HttpError table (code, message, title, description verbatim from Slim)
- HE-1 400, 401, 403, 404, 405, 410, 429, 500, 501, with messages like `"Not found."` and titles like `"404 Not Found"`, plus Slim's exact descriptions. A custom message keeps the default title. `set_title`/`set_description` are available. A plain `HttpError::new(status, msg)` has an empty title and description.

### BP — BodyParsingMiddleware
- BP-1 Parse only if the parsed body is empty (None / empty array/object). The media type is the first Content-Type value, `split(';')[0].trim().to_lowercase()`. Empty → none.
- BP-2 Parsers: `application/json` (non-array/object or invalid → None). `application/x-www-form-urlencoded` (cut at the first NUL, then PHP `parse_str` with brackets → nested Value). `application/xml` + `text/xml` (feature `xml`; invalid → None; no entity expansion). `multipart/form-data` (feature `multipart`: fields → parsed body, files → `uploaded_files`; PHP did this natively).
- BP-3 Suffix fallback: `+json` / `+xml` → `application/{suffix}` (`text/foo+bar` → `application/bar`, unregistered → None).
- BP-4 `register_body_parser` (overrides), `has_body_parser`, `body_parser(ct)` → `Err("No parser for type X")`. Body size limit (default 8 MiB, configurable) → 413.

### MO / CL — Small middleware
- MO-1 A non-empty `X-Http-Method-Override` sets the method (any original method; the header beats the body). Else, POST with a non-empty string `_METHOD` in the parsed body sets the method. No uppercasing.
- CL-1 ContentLength: if the body size is known and Content-Length is missing, set it.

### SRV — Server
- SRV-1 `run(addr)` / `serve(listener, app)` on hyper-util auto (HTTP/1.1 + h2), one task per connection, graceful shutdown on Ctrl-C.
- SRV-2 hyper `Request<Incoming>` → `Request` (remote_addr, query parsed with `parse_str`, cookies parsed). `Err` without ErrorMiddleware → plain 500 with the error logged.
- SRV-3 No body for 204/205/304/HEAD. Content-Type/Content-Length are kept on empty bodies. Multi-value Set-Cookie works.

### VIEW — slim-view (Twig-View 3.x)
- VIEW-1 `View::create(dir, settings)`, `fetch`, `fetch_block` (minijinja `render_block`), `fetch_from_string`, `render(res, tpl, ctx) -> Response` (writes the body, sets text/html), `env_mut()`.
- VIEW-2 `ViewMiddleware::new(view)` stores the view under attribute `"view"`. `View::from_request(&req)` gives a request-bound view.
- VIEW-3 Template functions `url_for`, `full_url_for`, `is_current_url`, `current_url(with_query)`, `get_uri`, `base_path`, with Twig-View semantics. The request runtime is passed through a hidden context value, so the shared Environment stays immutable and thread-safe.

### SK — Skeleton + CLI
- SK-1 `skeleton/` mirrors Slim-Skeleton:
  - `app/{settings,dependencies,repositories,middleware,routes}.rs`
  - `application/actions/{action.rs (ActionPayload/ActionError, respond_with_data, resolve_arg), user/{list,view}.rs}`
  - `handlers/http_error_handler.rs` (JSON ActionError mapping from HttpError statuses, exactly as in the PHP version)
  - `middleware/session.rs`
  - `domain/user/{user.rs, repository.rs, not_found.rs}`
  - `infrastructure/persistence/user/in_memory.rs`
  - `settings` from env with defaults (displayErrorDetails, logError, logErrorDetails, logger)
  - routes: `OPTIONS /{routes:.*}`, `GET /` "Hello world!", group `/users` with `''` and `/{id}`
- SK-2 Skeleton tests port Slim-Skeleton's tests (action payload, list/view user, 404 for an unknown user).
- SK-3 `slim new <name>` writes the embedded skeleton and renames the package. It uses this checkout's `slimframework` path when available, otherwise the matching registry version.
- SK-4 `AGENTS.md` + `.claude/skills/slim/SKILL.md` in the skeleton: conventions for agents (where routes and actions go, the handler/extractor rules, error types, how to test via `app.handle`). This is the "intelligence cache" part, as Laravel Rust does.

---

## 5. Deliberate deviations (documented in docs/SPEC.md §Deviations)

1. No PSR-17 auto-detection, Slim-Http decorator toggle, or route cache file: Rust has one type set and routes compile in microseconds.
2. String callables / `Class:method` / closure `$this`-binding → typed handlers, `resolve::<T>()`, `Inject<T>`.
3. Invocation strategies → handler signatures. Per-route `setInvocationStrategy` is not needed. Args always go to attributes.
4. Exception class hierarchy → `ErrorMatch` (status / TypeId / any-http).
5. ErrorHandler gets a request snapshot (method, uri, headers) instead of `HttpException::getRequest()`. `ponytail:` header clone per request; carry the full request if a handler needs route attributes.
6. Accept entries are trimmed (a Slim bug).
7. OutputBufferingMiddleware and emitter chunking/`connection_status` are dropped (PHP-only).
8. `regex` crate: no lookaround or backreferences in route regexes (documented; byte mode like PCRE without `/u`).
9. Async handlers. The request body is a stream, buffered on demand with a size limit.
10. XML parsed bodies map into `serde_json::Value`, since SimpleXMLElement has no Rust analogue.
11. Logger injection → `tracing` subscriber.

---

## 6. Implementation phases (each ends green: `cargo test --workspace && cargo clippy --all-targets -- -D warnings`)

- **P0 Docs & scaffold**: `docs/PLAN.md` (this plan), `docs/SPEC.md` (the catalogue above, expanded with exact strings), workspace `Cargo.toml`, empty crates, README, AGENTS.md.
- **P1 HTTP primitives**: Request, Response, Body, Attributes, UploadedFile, `php.rs` (parse_str / build_query / rawurldecode / htmlspecialchars), Error/HttpError (HE-1, REN-6 capture).
- **P2 Routing engine**: `fastroute.rs` (Std parser, dispatcher using `RegexSet` for the first match in registration order plus a per-route `Regex` for captures, static map, fallbacks, allowed methods, errors) and RouteParser. Tests FR-*, URL-*, ported from FastRoute + RouteParserTest + DispatcherTest.
- **P3 App core**: Container, Handler/extractors/IntoResponse, Middleware/Next/dispatcher, Route/Group/Collector/proxy (`Routes` trait shared by App and group proxy), RoutingMiddleware, RouteRunner, RouteContext, compile step, HEAD stripping. Tests APP-*, RT-*, MW-* (AppTest, RouteTest, MiddlewareDispatcherTest, RoutingMiddlewareTest, RouteContextTest, RouteCollector*Test).
- **P4 Errors**: ErrorMiddleware (incl. panic catch), ErrorHandler negotiation and logging, 4 renderers byte-compatible with Slim. Tests ERR-*, REN-* (ErrorHandlerTest, ErrorMiddlewareTest, AbstractErrorRendererTest, HttpExceptionTest).
- **P5 Built-in middleware**: BodyParsing (json/form/xml/multipart, limit), MethodOverride, ContentLength. Tests BP-*, MO-*, CL-*.
- **P6 Server + tower interop**: hyper serve, conversion, graceful shutdown, empty-body rules. `add_layer` adapter and `impl tower::Service for App`. `examples/hello.rs`, `examples/tower_cors.rs` (tower-http as a dev-dep). A raw-TCP integration test (SRV-*, EXT-2).
- **P7 slim-view**: View, ViewMiddleware, template functions (VIEW-*).
- **P8 Skeleton + CLI + agent skill** (SK-*).
- **P9 Parity audit**: a script/grep confirms every SPEC ID is referenced by ≥1 test (`// SPEC: FR-5` comments). `cargo doc` builds with no warnings. Final README with a quick start.

## 7. Verification
- `cargo test --workspace`: the ported Slim test behaviors (inventory: AppTest, RouteTest, RouteParserTest, Dispatcher/FastRouteDispatcherTest, RouteCollector(Proxy)Test, RouteContextTest, RouteRunnerTest, RoutingMiddlewareTest, MiddlewareDispatcherTest, ErrorHandlerTest, ErrorMiddlewareTest, AbstractErrorRendererTest, HttpExceptionTest, BodyParsing/MethodOverride/ContentLengthMiddlewareTest, ResponseEmitterTest rules). PHP-only tests (OutputBuffering, echo capture, PSR-17 detection, CallableResolver strings) are listed as N/A in SPEC.md.
- `grep -o 'SPEC: [A-Z-]*[0-9]*'` coverage check against SPEC.md IDs.
- Manual end-to-end: `cargo run -p skeleton`, then curl `/` (Hello world!), `/users`, `/users/1`, `/users/99` (404 JSON ActionError), `POST /` (405 + Allow), `HEAD /` (empty body), `Accept: application/xml` against the core default handler.
- `cargo run -p slim-cli -- new /tmp-scratch/demo && cargo build` in the generated project.
