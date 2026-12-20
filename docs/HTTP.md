# HTTP requests and responses

The framework's `Request` and `Response` are concrete Rust types built around
the `http` crate and slim-rust's `Body`. They offer PSR-7-like value semantics,
but do not implement PHP PSR interfaces. Update request and response metadata
with consuming `with_*` methods and keep the returned value.

## Handler signatures and extractors

Handlers may take up to eight parameters. Each parameter implements
`FromRequest`; the order of supported extractors does not matter.

| Extractor | Reads |
|---|---|
| `Request` | The complete request |
| `Response` | A new response from the app's response factory |
| `RouteArgs` | Matched route parameters as strings |
| `Path<T>` | Route parameters deserialized into a tuple or struct |
| `Query<T>` | Query parameters deserialized into `T` |
| `Form<T>` | URL-encoded body deserialized into `T` |
| `Json<T>` | JSON request body deserialized into `T` |
| `Inject<T>` | A shared `Arc<T>` from the app container |
| `Container` | The application's container |

For example:

```rust
use serde::Deserialize;
use slim::prelude::*;

#[derive(Deserialize)]
struct Search {
    q: String,
}

async fn search(Query(query): Query<Search>) -> String {
    format!("Searching for {}", query.q)
}

async fn show_user(Path((id,)): Path<(u64,)>) -> slim::Result<String> {
    Ok(format!("User {id}"))
}
```

Handlers may return `Response`, `String`, `&'static str`, `Json<T>`,
`StatusCode`, `(StatusCode, T)`, `()` or a `Result` of a supported response
type. Use `slim::Result<T>` and `?` for fallible handlers. Invalid typed
extractor input returns a 400 error.

## Request data

Use the request accessors for data that is not represented by a typed extractor:

```rust
async fn inspect(req: Request) -> String {
    let method = req.method().to_string();
    let query = req.query_param("q").unwrap_or("");
    let user_agent = req.header_line("User-Agent");
    format!("{method} {query} ({user_agent})")
}
```

The request exposes its method, URI, headers, query parameters, cookies,
parsed body, uploaded files, remote address, typed attributes and extensions.
Builder-style `with_*` methods return an updated request. Query strings and
cookies are parsed when the server creates the request; query parsing follows
PHP `parse_str` conventions.

Frequently used request accessors include:

| Need | API |
|---|---|
| Read one query value | `query_param("q")` |
| Read parsed body value | `parsed_body_param("name")` |
| Read a cookie | `cookie_param("session")` |
| Read a header | `header_line("Accept")`, `has_header("Accept")` |
| Read a server value | `server_param("REMOTE_ADDR")` |
| Inspect media type | `media_type()`, `media_type_params()`, `content_type()`, `charset()`, `content_length()` |
| Check method / XHR | `is_method("GET")`, `is_get()`, `is_xhr()` |
| Pass state to later middleware | `with_attribute("user", value)` / `attribute::<T>("user")` |

The body starts as a stream. Read it with the asynchronous body APIs when
needed. Buffering is bounded by the supplied limit; the default limit is 8 MiB
and an oversized body produces HTTP 413. Do not collect large or untrusted
bodies without an appropriate limit.

```rust
use slim::prelude::*;

async fn raw_body(mut req: Request) -> slim::Result<String> {
    let bytes = req.body_bytes().await?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}
```

`body()` and `body_mut()` expose the body stream; `with_body` replaces it.
`body_bytes()` buffers it and can be called only while the request is mutable.
Once collected, `Body::as_bytes()` can inspect the buffered bytes.

## Parsed request bodies

`BodyParsingMiddleware` parses JSON objects/arrays and URL-encoded form bodies
by default. The `xml` feature adds XML parsing; the `multipart` feature adds
multipart form parsing and uploaded-file values. JSON scalar values are not
accepted as parsed bodies. Invalid supported input produces no parsed value;
typed extractors may then return a bad-request error.

```rust
let parser = app.add_body_parsing_middleware();
parser.set_body_limit(2 * 1024 * 1024);
```

You can register or replace parsers for a media type with
`register_body_parser`; `has_body_parser` checks registration and
`body_parser` returns the parser or an error. A `+json` media type can use the
JSON parser. The parser result must be an object, array or `None`.

For multipart requests, use `enctype="multipart/form-data"` on HTML forms and
enable `multipart`. Access parsed fields through `parsed_body` and uploaded
files through `uploaded_files` or `uploaded_file`. Uploaded-file contents are
held in memory. `UploadedFile::move_to(path).await` writes that buffered data
to a destination; it is not a streaming upload-to-disk operation. Validate
size, content and destination yourself, generate server-side filenames and
never trust a client-supplied filename as a path.

An `UploadedFile` exposes its form field name, optional client filename and
media type, buffered `data` and `size()`. `move_to` writes those bytes to the
path supplied by the application; it does not sanitize the path or filename.

## Response helpers

Responses have a status, headers and body. Common helpers include
`with_status`, `with_header`, `with_added_header`, `without_header`, `write`,
`with_json` and `with_redirect`:

```rust
use serde::Serialize;
use slim::prelude::*;

#[derive(Serialize)]
struct Created {
    created: bool,
}

async fn created() -> Response {
    let body = Created { created: true };
    Response::new()
        .with_status(201)
        .with_json(&body)
}
```

`with_header` replaces the existing value; `with_added_header` appends one.
Use `header`, `header_line`, `headers` and `has_header` to inspect response
headers. Common status helpers include `status_code`, `is_ok`,
`is_not_found`, `is_redirect` and `is_empty`.
The response body can be streamed by the HTTP body type, but convenience file
helpers currently read the whole file into memory:

```rust
async fn download() -> slim::Result<Response> {
    Ok(Response::new()
        .with_file_download("reports/monthly.csv", Some("monthly.csv"))
        .await?)
}
```

`with_file` sets a content type based on the extension. `with_file_download`
also sets an attachment disposition; the optional name defaults to the
filename. For large files, use a reverse proxy or a streaming integration
rather than these buffering helpers.

## What the server sends

The server sends no body for 204, 205, 304 or HEAD responses. HEAD can match
GET when no dedicated HEAD route is registered; status and headers are
preserved. If a non-empty response has no content type, the server supplies
`text/html; charset=UTF-8`. The Content-Length middleware adds a length only
when the body size is known and the header is absent.

For detailed HTTP edge behavior and the PSR-7 differences, see the **BP**,
**SRV** and **D** sections of [SPEC.md](SPEC.md).
