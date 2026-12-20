# slim-rust documentation

This manual explains how to build Rust applications with slim-rust. It follows
the main user-facing topics in the [Slim 4 documentation](https://www.slimframework.com/docs/v4/),
but describes the Rust implementation rather than translating PHP examples.
slim-rust does not run PHP, implement PHP interfaces, or provide a drop-in
migration target for an existing PHP application.

## Start here

1. [Getting started](GUIDE.md) — install the CLI from crates.io, generate an
   app, add routes, run tests and build a binary.
2. [Concepts and lifecycle](CONCEPTS.md) — how `App`, route registration,
   compilation, request handling and the server fit together.
3. Use the topic references below as needed.

## Topic reference

| Topic | What it covers |
|---|---|
| [Routing](ROUTING.md) | Methods, patterns, groups, route middleware, names, URL generation and matching behavior |
| [HTTP requests and responses](HTTP.md) | Extractors, request data, body parsing, uploads, response helpers and HTTP emission |
| [Middleware](MIDDLEWARE.md) | Writing and ordering app, route, group, built-in and Tower middleware |
| [Error handling](ERRORS.md) | `Result`, `HttpError`, error middleware, custom handlers, renderers and logging |
| [Dependency injection](CONTAINER.md) | Typed services, factories, handlers/actions and deferred middleware |
| [Templates](VIEWS.md) | Optional `slim-view` / MiniJinja integration and its Twig differences |
| [Deployment](DEPLOYMENT.md) | Build and run, process management, TLS termination and production checks |
| [Recipes](RECIPES.md) | Current route, CORS, uploads, database integration, OpenAPI and trailing slashes |
| [PHP Slim compatibility](COMPATIBILITY.md) | Concept mapping, intentional differences and migration boundaries |

## Coverage relative to Slim 4

The official Slim docs group their user material into Start, Concepts, Objects,
Middleware, Features, Cookbook and Deployment. The table maps those subjects to
this manual and calls out material with no Rust equivalent.

| Slim 4 docs area | slim-rust documentation |
|---|---|
| Start: installation, web servers, Slim 3 → 4 upgrade | [Getting started](GUIDE.md), [Deployment](DEPLOYMENT.md), [Compatibility](COMPATIBILITY.md); the Rust server replaces PHP-FPM/front-controller setup, and this is not an in-place PHP upgrade |
| Concepts: lifecycle, middleware, value objects, DI | [Concepts](CONCEPTS.md), [Middleware](MIDDLEWARE.md), [HTTP](HTTP.md), [Dependency injection](CONTAINER.md); Rust types replace PSR interfaces and PSR-11 |
| Objects: application, request, response, routing | [Concepts](CONCEPTS.md), [HTTP](HTTP.md), [Routing](ROUTING.md) |
| Middleware: body parsing, content length, errors, method override, routing | [Middleware](MIDDLEWARE.md), [Errors](ERRORS.md), [HTTP](HTTP.md) |
| Middleware: output buffering | Not applicable: Rust handlers return response values; PHP `echo` capture is not implemented |
| Features: templates, Twig-View, PHP-View | [Templates](VIEWS.md); MiniJinja is available but not a complete Twig port; PHP templates are not supported |
| Cookbook: Doctrine/database, CORS, OpenAPI, current route, patterns, uploads | [Recipes](RECIPES.md), [Routing](ROUTING.md), [HTTP](HTTP.md); database and OpenAPI tooling are application choices |
| Deployment | [Deployment](DEPLOYMENT.md) |
| Contributors: guidelines and branching | [Contributing](CONTRIBUTING.md); PHP-specific PSR-12 and upstream branch strategy do not apply |

Slim's contributor guide and PHP-specific extension instructions do not define
application behavior in this Rust port. Framework internals and requirements
are described by [Contributing](CONTRIBUTING.md), [PLAN.md](PLAN.md) and
[SPEC.md](SPEC.md).

## Source of truth and examples

The public API is Rustdoc for the crate version being used. The behavior of this
checkout, including deliberately different behavior from PHP Slim, is tracked
in [SPEC.md](SPEC.md). Some implementation details and benchmark-specific
limitations in that specification are not general framework APIs.

The snippets here are Rust examples. The getting-started guide uses published
crates.io packages. A dependency shown with a `path` refers to local source; see
[Compatibility](COMPATIBILITY.md#distribution-and-project-setup) before
moving an application using local paths to another machine.
