# slim-rust requirement catalogue

This is the behavioral specification of Slim 4.16 (`slimphp/Slim` 4.x) as ported to Rust.
Every requirement ID is referenced by at least one test via a `// SPEC: <ID>` comment.
`scripts/spec-coverage.sh` checks this.

## CIM — Cimaise benchmark application
- **CIM-1** `GET /api/image-generation-revision` returns JSON with `revision`: the 32-character lowercase hexadecimal marker stored in `storage/image-jobs/revision`, trimmed using PHP 8.2–8.5 default characters, or `"0"` when the file is absent or its contents are invalid. The response has `Cache-Control: no-store`. Unexpected file I/O errors are surfaced instead of silently treated as a missing marker.
- **CIM-2** `GET /site.webmanifest` reads SEO and PWA settings from an explicitly configured SQLite database, discovers and caches existing public icons, and returns PHP-compatible pretty-printed JSON with dynamic asset cache headers. The configured base path prefixes icon URLs, start URL and scope. Missing configuration and database or filesystem errors are surfaced.
- **CIM-3** `GET /feed.xml` and `/feed/atom` syndicate the 30 newest published albums that are neither password-protected nor NSFW, with cover previews, escaped XML, canonical URLs, publication dates and cache headers.
- **CIM-4** `GET /api/home/gallery` progressively loads public homepage images, supports masonry and album-diverse modes, exclusion lists and limits, exposes only public image variants and applies private API cache headers when enabled. Hidden, unpublished, password-protected and NSFW albums are excluded for anonymous visitors.
- **CIM-5** The original Cimaise Twig templates (all but the installer's) are translated to minijinja when loaded and render with Twig 3 on PHP 8 semantics: operator precedence, PHP string conversion and `htmlspecialchars` escaping, `json_encode` flags, variables assigned in a `for` body that persist across iterations and after the loop, arrow functions, `_self` macros, `include … with`, and the app's Twig functions and filters (`trans`, `csp_nonce`, `vite_asset`, `safe_html`, `date_format`, …).
- **CIM-6** `GET /` renders the home page for an anonymous visitor (`frontend/home.twig`, or the modern, parallax, snap and gallery variants): the latest eligible albums with covers and tags, navigation limited to categories with loaded images, and 12 album-diverse images chosen with PHP's date-seeded Mt19937 so that the order equals PHP's, plus SEO data and the Twig globals. Responses carry PHP's HTML cache and security headers and a fresh CSP nonce.
- **CIM-7** `GET /album/{slug}` renders the album page (`frontend/gallery.twig`, or the hero and magazine variants) with the album's or the default gallery template, responsive sources, lightbox URLs, caption HTML, equipment, breadcrumbs and share links. Unknown or unpublished slugs render the 404 page with no-store headers; password-protected and NSFW albums render their gates with `private, no-store`.
- **CIM-9** For GET and HEAD requests, the home and album handlers and rendered error pages can reuse the settings snapshot loaded by the cache middleware. Requests without that snapshot load settings normally, and database failures are returned.
- **CIM-10** For SQLite, eligible cookie-less, query-less anonymous GETs of the home and public album pages can reuse bounded finished HTML for at most 600 seconds. Every reuse substitutes the current CSP nonce and validates database changes, image revision and pending state, and the UTC day. Responses containing a session CSRF token, cookies, restricted cache headers, errors, or a nonce placeholder are not stored. Cookie-bearing and session-dependent requests bypass the cache, and database errors are returned.

## EX — Slim example benchmark application
- **EX-1** Dashboard, client and note read handlers reuse the authenticated user's role hierarchy within that request. Each request fetches its own snapshot; a failed fetch is not cached, and mutation handlers continue to check current database state.
- **EX-2** Replacing a user's saved filters is atomic, and concurrent replacements for an existing user are serialized. Failed replacements roll back instead of leaving a partially replaced set.

## APP — App
- **APP-1** `get/post/put/patch/delete/options/query` map one method each. `any` = `GET, POST, PUT, PATCH, DELETE, OPTIONS` (no HEAD). `map(methods, …)` accepts any method string as-is, with no uppercasing. `"*"` is a wildcard method.
- **APP-2** `group(prefix, |g| …)` runs the closure immediately and returns the group, so `.add(mw)` can be chained. Prefixes are concatenated as plain strings: `/api` + `""` = `/api`, `/api` + `x` = `/apix`. Groups nest.
- **APP-3** `redirect(from, to, status = 302)` registers a GET route that returns `Location: to`. The base path is not applied to `to`.
- **APP-4** `add(mw)` and `add_deferred::<M>()` are LIFO (last added runs first). A deferred middleware is not constructed if an outer middleware returns early.
- **APP-5** `add_routing_middleware()`, `add_error_middleware(display, log, log_details)` and `add_body_parsing_middleware()` add the middleware and return a handle for configuring it.
- **APP-6** `handle()` empties the response body when `method.to_uppercase() == "HEAD"`. Status and headers are kept.
- **APP-7** Getters: `container()`, `route_parser()`, `base_path()` / `set_base_path()`, `response_factory()`.
- **APP-8** The app is re-entrant: `handle` may be called recursively and concurrently.
- **APP-9** Route arguments are set as request attributes before the handler is invoked.

## RT — Routes, collector, groups
- **RT-1** Route identifiers are `route0, route1, …`. They are never reused.
- **RT-2** `set_name(name)`. `named_route(name)` returns the first registered route with that name, otherwise the error `Named route does not exist for name: {name}`. `remove_named_route(name)` removes it.
- **RT-3** `set_argument(s)` sets default arguments. Matched values override them (PHP `array_replace`).
- **RT-4** Middleware order is outer group → inner group → route, and each level is LIFO. Example: `A2 → A1 → B1 → R2 → R1 → handler`.
- **RT-5** `RouteContext::from_request(&req)` gives access to the route, route parser, routing results and base path.
  - Before routing it fails with `Cannot create RouteContext before routing has been completed`.
  - `base_path()` fails with `No base path defined.` outside the route pipeline.
  - Attribute keys: `__route__`, `__routeParser__`, `__routingResults__`, `__basePath__`.
- **RT-6** Implicit routing: without RoutingMiddleware, routing happens in the kernel (RouteRunner). Only the kernel sets `__basePath__`.
- **RT-7** RoutingMiddleware sets the parser and results attributes, plus the route on FOUND.
  - NOT_FOUND → HttpError 404.
  - METHOD_NOT_ALLOWED → HttpError 405 with the allowed methods and the message `Method not allowed. Must be one of: A, B`.

## FR — FastRoute v1 pattern syntax and dispatch
- **FR-1** `{name}` uses the default regex `[^/]+`. `{name:regex}` may contain balanced braces and may cross slashes (`.*`). Names match `[a-zA-Z_][a-zA-Z0-9_-]*`, and whitespace inside the braces is allowed (`{ id }`).
- **FR-2** Optional segments `[...]` may only appear at the end. They can nest and expand into variants. An optional argument that does not match is **absent**. Errors:
  - `Optional segments can only occur at the end of a route`
  - `Number of opening '[' and closing ']' does not match`
  - `Empty optional part`
- **FR-3** Registration errors:
  - `Regex "{r}" for parameter "{p}" contains a capturing group`
  - `Cannot use the same placeholder "{p}" twice`
  - `Cannot register two routes matching "{x}" for method "{m}"`
  - `Static route "{s}" is shadowed by previously defined variable route "{r}" for method "{m}"`
- **FR-4** Matching:
  - The static map is checked first (exact match), then variable routes in registration order.
  - Matching is case-sensitive.
  - The path is `rawurldecode`d first: `%2F` becomes `/`, `+` stays `+`.
  - An empty path, or one without a leading `/`, gets `/` prepended.
  - Trailing slashes are not normalized.
- **FR-5** Method fallback: exact method → `GET` (only if the method is exactly `HEAD`) → `*` → 405 if any method matches the URI, else 404.
- **FR-6** Allowed methods: static matches first, then regex matches, deduplicated in first-occurrence order. The list may contain `*` and the requested method.
- **FR-7** The base path is prepended to every pattern when the router is compiled.

## URL — RouteParser
- **URL-1** `relative_url_for(name, data, query)` tries variants from most to least specific.
  - Values are inserted raw, with no encoding and no regex check. Extra data is ignored.
  - Missing data fails with `Missing data for URL segment: {name}`, naming the placeholder from the least specific variant.
- **URL-2** The query string follows `http_build_query` semantics: space → `+`, nested `a[b]=c`, null dropped, bool → `1`/`0`.
- **URL-3** `url_for` = base path + relative URL. `full_url_for(uri, …)` = `scheme:` + `//authority` (the default port is omitted) + `url_for`.

## MW — Middleware dispatcher
- **MW-1** An empty stack runs the kernel. Order is LIFO: before the handler `3,2,1,0`, after it `0,1,2,3`. The dispatcher is re-entrant and reusable.
- **MW-2** Deferred middleware is resolved from the container per request (cached) and only when it is reached.

## ERR — ErrorMiddleware / ErrorHandler
- **ERR-1** ErrorMiddleware catches `Err` results and panics. Handler lookup order:
  1. exact match (status for `HttpError`, TypeId for other error types)
  2. "subclass" matchers (`ErrorMatch::AnyHttp`), in insertion order
  3. the default handler

  API: `set_error_handler(matches, handler)`, `set_default_error_handler(handler)`.
- **ERR-2** Status code:
  - The method equals `OPTIONS` (case-sensitive) → 200.
  - Otherwise an `HttpError` uses its own status.
  - Anything else → 500.

  A 405 adds `Allow: A, B`, on the OPTIONS/200 path too.
- **ERR-3** Content negotiation:
  - Split `Accept` on `,` and trim each entry (Slim does not trim; see deviation D6). q-values are ignored.
  - Keep the entries that exactly match a registered type, in Accept order. If the first match is `text/plain` and there is more than one match, use the second.
  - Otherwise, if the header matches `\+(json|xml)`, use `application/json` or `application/xml` when that type is registered.
  - Otherwise use the default type (`text/html`).
  - Negotiation runs per request. `force_content_type(Some/None)` overrides it.
- **ERR-4** Renderer registry: `application/json`, `application/xml`, `text/xml`, `text/html`, `text/plain`. API: `register_error_renderer`, `set_default_error_renderer` (sets both the type and the renderer), `set_log_error_renderer`. The response header is `Content-Type: {negotiated type, or the default}`.
- **ERR-5** When `log_errors` is on, the error is logged with the log renderer (default PlainText, with details if `log_error_details`). If the log renderer is the built-in PlainText one **and** `display_error_details` is false, this line is appended:
  `\nTips: To display error details in HTTP response set "displayErrorDetails" to true in the ErrorHandler constructor.`
  Emitted with `tracing::error!`.

## REN — Error renderers
- **REN-1** Title and description: an `HttpError` uses its own (empty by default). Anything else uses `Slim Application Error` and `A website error has occurred. Sorry for the temporary inconvenience.`
- **REN-2** HTML renders the exact Slim document.
  - Without details: `<p>{description}</p>`.
  - With details: `<p>The application could not run because of the following error:</p><h2>Details</h2>`, then Type/Code/Message/File/Line divs and `<h2>Trace</h2><pre>…</pre>`.
  - Everything is escaped like `htmlspecialchars(ENT_QUOTES)`. Only the top-level error is shown.
- **REN-3** JSON: `{"message": title}`. With details, it adds `"exception": [{type, code, message, file, line}, …]` covering the `source()` chain. 4-space pretty printing; slashes are not escaped.
- **REN-4** XML follows Slim's exact layout. Messages go in CDATA, with `]]>` escaped as `]]]]><![CDATA[>`.
- **REN-5** Plain text: `{title}\n`. With details: `Type/Code/Message/File/Line/Trace`, plus `\nPrevious Error:\n…` for each source. No escaping.
- **REN-6** Detail fields:
  - type: the Rust type name
  - code: the HTTP status for `HttpError`, otherwise 0
  - message: `Display`
  - file/line: `#[track_caller]` location of `Error::new`/`From` (so `?` records its own location)
  - trace: `std::backtrace::Backtrace::capture()`

## HE — HttpError table
- **HE-1** Built-in HTTP errors:

| status | message | title | description |
|---|---|---|---|
| 400 | Bad request. | 400 Bad Request | The server cannot or will not process the request due to an apparent client error. |
| 401 | Unauthorized. | 401 Unauthorized | The request requires valid user authentication. |
| 403 | Forbidden. | 403 Forbidden | You are not permitted to perform the requested operation. |
| 404 | Not found. | 404 Not Found | The requested resource could not be found. Please verify the URI and try again. |
| 405 | Method not allowed. | 405 Method Not Allowed | The request method is not supported for the requested resource. |
| 410 | Gone. | 410 Gone | The target resource is no longer available at the origin server. |
| 429 | Too many requests. | 429 Too Many Requests | The client application has surpassed its rate limit, or number of requests they can send in a given period of time. |
| 500 | Internal server error. | 500 Internal Server Error | Unexpected condition encountered preventing server from fulfilling request. |
| 501 | Not implemented. | 501 Not Implemented | The server does not support the functionality required to fulfill the request. |

A custom message keeps the default title. `set_title` and `set_description` exist. `HttpError::new(status, msg)` has an empty title and description.

## BP — BodyParsingMiddleware
- **BP-1** The body is parsed only when the parsed body is empty (None, or an empty array/object). Media type = `first Content-Type value .split(';')[0].trim().to_lowercase()`; an empty value means no media type.
- **BP-2** Parsers:
  - `application/json`: invalid JSON or a non-array/object value → None.
  - `application/x-www-form-urlencoded`: cut at the first NUL, then PHP `parse_str`.
  - `application/xml` and `text/xml` (feature `xml`): invalid XML → None.
  - `multipart/form-data` (feature `multipart`): fields go to the parsed body, files to `uploaded_files`.
- **BP-3** Suffix fallback: `+json` → `application/json`, `+xml` → `application/xml`. In general `text/foo+bar` → `application/bar`, which is unregistered, so the result is None.
- **BP-4** `register_body_parser` overrides an existing parser. `has_body_parser`. `body_parser(ct)` fails with `No parser for type {ct}`. A body over the size limit (default 8 MiB) → HttpError 413.

## MO / CL — Small middleware
- **MO-1** A non-empty `X-Http-Method-Override` header sets the method, whatever the original method was; the header wins over the body. Otherwise a POST whose parsed body has a non-empty string `_METHOD` uses that value. No uppercasing.
- **CL-1** If the body size is known and `Content-Length` is missing, set it.

## SRV — Server
- **SRV-1** `run(addr)` / `serve(listener, app)` uses hyper-util auto (HTTP/1.1 + h2), runs one task per connection, and shuts down gracefully on Ctrl-C.
- **SRV-2** A hyper request becomes a `Request` with remote_addr, query (PHP `parse_str`) and cookies. An `Err` without ErrorMiddleware becomes a plain 500, and the error is logged.
- **SRV-3** No body is sent for 204/205/304/HEAD. Content-Type and Content-Length are kept. Multiple `Set-Cookie` values are preserved.

## DX / EXT — Usability and extensibility
- **DX-1** Hello world fits in at most 12 lines with a single `use slim::prelude::*`.
- **DX-2** Handlers may return a bare `Response`, `String`, `&'static str`, `Json<T>`, `StatusCode`, or a `Result` of these.
- **EXT-1** The `Middleware` trait is public and can be implemented by any crate.
- **EXT-2** (feature `tower`) `add_layer(L)` accepts any `tower::Layer`. `App::into_service()` returns an `AppService` that implements `tower::Service<http::Request<B>>`, so the app mounts in Axum or any tower host.
- **EXT-3** `FromContainer` / `Inject<T>`.
- **EXT-4** Custom extractors via `FromRequest`.
- **EXT-5** Custom return types via `IntoResponse`.
- **EXT-6** Custom error handlers and renderers.
- **EXT-7** Custom body parsers.
- **EXT-8** `set_response_factory`.

## VIEW — slim-view (Twig-View 3.x on minijinja)
- **VIEW-1** `View::create(dir)`, `fetch`, `fetch_block`, `fetch_from_string`, and `render(res, tpl, ctx)` (writes the body and sets `text/html; charset=utf-8`). `env_mut()` gives access to the environment.
- **VIEW-2** `ViewMiddleware::new(view)` stores a request-bound view under the attribute `view`. Retrieve it with `View::from_request(&req)`.
- **VIEW-3** Template functions: `url_for`, `full_url_for`, `is_current_url`, `current_url(with_query)`, `get_uri`, `base_path`.

## SK — Skeleton and CLI
- **SK-1** `skeleton/` mirrors Slim-Skeleton: settings, dependencies, repositories, middleware, routes, actions, HttpErrorHandler, domain, in-memory persistence.
- **SK-2** Skeleton tests: `/` returns hello, `/users` lists users, `/users/1` shows a user, an unknown user → JSON ActionError 404.
- **SK-3** `slim new <dir>` writes the embedded skeleton, renames the package, and uses the checkout's core path when available; otherwise it uses the matching `slimframework` registry version.
- **SK-4** The skeleton ships `AGENTS.md` and `.claude/skills/slim/SKILL.md`; the CLI package contains the same skeleton files and content.

## Deviations from PHP Slim
- **D1** No PSR-17 auto-detection, no Slim-Http decorator toggle, no route cache file.
- **D2** String callables, `Class:method` and closure `$this` binding are replaced by typed handlers, `resolve::<T>()` and `Inject<T>`.
- **D3** Invocation strategies are replaced by handler signatures. Route arguments are always mirrored into request attributes.
- **D4** The exception class hierarchy is replaced by `ErrorMatch` (status / TypeId / any HTTP error).
- **D5** ErrorHandler gets a request snapshot (method, URI, headers) instead of `HttpException::getRequest()`.
- **D6** Accept header entries are trimmed.
- **D7** OutputBufferingMiddleware and emitter chunking / `connection_status` are dropped (PHP-only).
- **D8** Route regexes use the `regex` crate: no lookaround and no backreferences.
- **D9** Handlers are async. The request body is a stream, buffered on demand up to a size limit.
- **D10** An XML parsed body is a `serde_json::Value` (element → object, text → string).
- **D11** The logger is replaced by `tracing`.
- **D12** Router compile errors are returned by `App::build()`. `run()` calls `build()` first. If `build()` was never called, `handle()` returns the compile error as `Err` (the server turns it into a plain 500).
- **D13** The compiled router and middleware stack are cached. Any registration through `&mut App` (routes, groups, middleware) drops the cache, and the next `handle()` recompiles. Because `handle()` takes `&self`, nothing can be registered while requests are in flight.
- **D14** Cimaise's image revision endpoint propagates unexpected file I/O errors instead of suppressing them, to make storage failures visible; a missing file still produces `"0"`.
- **D15** Cimaise's manifest settings are read from SQLite on each request rather than PHP's five-minute settings cache; database and icon-cache write failures are surfaced instead of falling back to defaults or being suppressed. MySQL support is not implemented yet.
- **D16** Cimaise's feeds use the configured `APP_TIMEZONE` and accept SQLite date/time or RFC 3339 timestamps; unsupported or invalid timestamps are reported instead of PHP's `strtotime` fallback. Forwarded proxy headers are not yet interpreted. Feed settings are read on each request rather than from PHP's five-minute cache.
- **D17** Cimaise's progressive gallery currently supports anonymous SQLite requests only; admin sessions, NSFW consent and PHP's per-client rate limiter are not implemented. Default-mode image selection is randomized independently of PHP. Invalid array-valued parameters and database errors are reported rather than silently coerced or suppressed.
- **D18** Cimaise's finished-HTML cache is process-local, limited to 64 MiB and 2,000 entries, and only enabled for SQLite. It invalidates on any SQLite database commit, image revision or pending-state change, and UTC date change, rather than using PHP's page-data validators and persistent disk entries. There is no page-data cache or page-cache-derived ETag/early 304; eligible pages use a nonce-neutral body ETag instead. Translation files and templates remain loaded in-process as described by the port. MySQL requests always render.
- **D19** Cimaise features outside the benchmark corpus fail with an error instead of rendering differently: the grid home templates and `?template=` previews, custom gallery and page templates, the template switcher, published album block layouts, custom metadata fields and film references. LQIP placeholders, uploaded fonts, the Google Fonts resource hint and header tags are not ported. Album pages skip PHP's related-albums query, whose result is never rendered.
- **D20** The example benchmark's read handlers reuse the first successful authorization hierarchy lookup during a request. Concurrent role changes may therefore become visible on the next request rather than between two checks in the same request; mutation handlers do not use this cache.
- **D21** Cimaise's public GET/HEAD handlers reuse the settings snapshot loaded by the cache middleware. A concurrent settings change after that lookup becomes visible on the next request instead of a later lookup in the same request.
- **D22** The example benchmark serializes a user's filter replacements in a transaction. Unlike PHP's separate delete and insert, overlapping replacements do not normally fail on duplicate keys or expose an intermediate empty set; a failed insert rolls back the deletion.

## Not applicable (PHP-only tests)
OutputBufferingMiddlewareTest, the echo-capture tests in RouteTest, Psr17FactoryProviderTest, Psr17FactoryTest, ServerRequestCreatorFactoryTest, SlimHttpServerRequestCreatorTest, the string-notation cases in CallableResolverTest, and the ResponseEmitterTest cases for chunking and connection status.
