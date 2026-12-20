# Error handling

Handlers return `slim::Result<T>` when they can fail. The `?` operator
propagates errors through middleware. `HttpError` represents an HTTP status;
other Rust errors normally become 500 responses. Panics are also caught by
`ErrorMiddleware`.

## Register error middleware

Add it last among app middleware so it is the outermost layer:

```rust
app.add_routing_middleware();
app.add_body_parsing_middleware();
app.add_error_middleware(false, true, true);
```

The arguments control whether details are shown in the HTTP response, whether
errors are logged, and whether log messages include details. Do not expose
internal error details to clients in production. The generated skeleton uses
its own JSON error handler; see [Getting started](GUIDE.md#3-understand-the-generated-project).

If no error middleware handles an error, `App::handle` returns `Err`. The
Hyper server logs an unhandled error and sends a plain 500 response. Errors
before the error middleware in the execution pipeline, such as failures
building the router before serving, are not converted by that middleware.

## HTTP errors

Create common errors with `HttpError` constructors:

```rust
async fn show_user(Path((id,)): Path<(u64,)>) -> slim::Result<String> {
    if id != 1 {
        return Err(HttpError::not_found()
            .with_message("User does not exist")
            .into());
    }
    Ok("Ada".to_owned())
}
```

Available built-in statuses are 400, 401, 403, 404, 405, 410, 429, 500 and
501. `HttpError::new(status, message)` supports other status codes. The
constructors also provide Slim-style titles and descriptions; custom messages
do not automatically replace those fields. See the **HE** table in [SPEC.md](SPEC.md).

`ErrorMiddleware::set_error_handler` registers a handler for one or more
`ErrorMatch` values. Matchers support an HTTP status, a Rust error type or any
`HttpError`. Exact matches win before the generic HTTP matcher; the default
handler handles anything not matched. `set_default_error_handler` replaces
that fallback.

## Rendering and content negotiation

The default handler has renderers for HTML, plain text, JSON and XML. It
selects a renderer from `Accept`; `force_content_type` can pin or clear the
choice. Slim-rust trims entries and ignores q-values, so negotiation is not a
complete HTTP quality-value implementation. With no supported match it uses
HTML.

Default renderers escape HTML, return a JSON message (and optionally an error
chain), or produce corresponding text/XML output. Detailed errors can include
source locations and backtraces; treat them as sensitive. Logging uses
`tracing`, not PSR-3. Configure the app's tracing subscriber and error flags
according to the deployment.

`default_error_handler()` exposes the built-in handler for custom renderer
registration, a default renderer and a separate log renderer. Custom renderers
produce the body string for a Rust error. The `ErrorHandler` trait allows
replacing response construction entirely; its `ErrorContext` contains the
error, request snapshot and configuration flags.

For matching precedence, exact headers and renderer output, use **ERR** and
**REN** in [SPEC.md](SPEC.md). For production setup, see [Deployment](DEPLOYMENT.md).
