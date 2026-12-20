# PHP Slim compatibility and migration

slim-rust ports Slim 4 concepts and selected behavior to Rust. It is not a
PHP runtime, a PHP compatibility layer or a drop-in replacement. Applications,
handlers, middleware and templates must be written or ported to Rust.

## Concept mapping

| Slim 4 / PHP | slim-rust |
|---|---|
| Composer package | Cargo crate / local checkout |
| `AppFactory::create()` | `App::new()` |
| `App::run()` | `App::run(addr).await` |
| Route closure `(Request, Response, args)` | Async handler with typed request extractors |
| PHP callable strings and container autowiring | Typed handler/action and `resolve::<T>()` |
| Exceptions | `Result` / `?` and `HttpError` |
| PSR-7 request/response interfaces | Concrete slim-rust `Request` / `Response` with similar helpers |
| PSR-11 service container | Optional TypeId-keyed `Container` |
| PSR-15 middleware | `Middleware` trait or async closure; optional Tower interop |
| Twig-View | Optional MiniJinja-backed `slim-view` |
| PHP-View | No direct equivalent |
| PHP output buffering / `echo` capture | Not implemented; return a response/body from the handler |

Rust handlers are async, closure parameters often need type annotations, and
errors are explicit return values. Route parameters can be extracted into
Rust types; invalid typed input is a bad request. Request body parsing is
bounded and may require an explicit middleware or feature.

## Behavior differences

The documented contract and complete deliberate deviations are in
[SPEC.md](SPEC.md#deviations-from-php-slim). Key differences include:

- Route regexes use Rust's `regex` crate: no lookaround or backreferences.
- Route callable resolution, PHP class/method strings, closure `$this` binding
  and invocation strategies are replaced with typed handlers, extractors,
  `Inject<T>` and `resolve::<T>()`.
- There is no PSR-17 auto-detection or selectable PSR-7 implementation. The
  server constructs the concrete request from Hyper.
- There is no persistent route-cache file. slim-rust compiles and caches the
  router in the running process.
- The response emitter and HTTP server are Hyper/Tokio, not PHP globals and
  output buffers. PHP-only output-buffering and emitter chunking behavior is
  absent.
- XML parsed bodies are represented as `serde_json::Value`; they are not PHP
  arrays or XML object trees.
- Error logging uses `tracing`; error handling is based on Rust errors and
  matchers rather than an exception subclass hierarchy.
- Templates use MiniJinja and are not guaranteed to behave like Twig 3.

Do not infer compatibility from matching method names alone. Consult the
relevant chapter and SPEC entry before relying on PHP edge-case behavior.

## Distribution and project setup

When built from a source checkout, the CLI generator uses that checkout's
`slimframework` path. When installed as a published CLI, it writes a dependency
on the matching `slimframework` registry version. `slim-view` examples in this
repository use a path dependency; published applications should use its
registry package when available. Publishing the core crate is still required
before registry-generated apps can build. The CLI package also needs its
embedded skeleton files included within its package before it can be published.

For current installation and project structure, see [Getting started](GUIDE.md).

## Moving an existing PHP Slim app

There is no automatic PHP-to-Rust upgrade command. Treat a port as an
application rewrite:

1. Inventory routes, request/response behavior, middleware order, error
   formats, dependencies, storage and templates.
2. Reimplement each handler as an async Rust function or action and define
   typed request models.
3. Replace PHP/PSR components with Rust crates and explicit container
   bindings; replace Twig with MiniJinja or another Rust view system.
4. Port error semantics, authentication and authorization deliberately.
5. Add request-level parity tests for status, headers, body and persistence
   behavior before replacing the PHP service.

Slim's PHP 3-to-4 upgrade guide concerns PHP API changes and does not directly
apply to this port.
