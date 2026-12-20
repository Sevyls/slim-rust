# slimframework

A Rust microframework inspired by Slim 4, with async routing, middleware,
request extractors and error handling on [Hyper](https://hyper.rs/) and
[Tokio](https://tokio.rs/).

## Installation

```toml
[dependencies]
slimframework = "0.1.2"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

The package is named `slimframework`; its Rust library is named `slim`.

## Example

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

## Optional features

No optional Cargo features are enabled by default. Routing, middleware and
JSON and URL-encoded form body parsing remain available. Enable extra features
only when needed:

- `xml`: parse XML request bodies.
- `multipart`: parse multipart forms and uploaded files.
- `tower`: integrate Tower layers and services.

For example:

```toml
slimframework = { version = "0.1.2", features = ["multipart", "tower"] }
```

See the [user guide](https://auss.dev/slim-rust/),
[API reference](https://docs.rs/slimframework) and
[compatibility guide](https://auss.dev/slim-rust/COMPATIBILITY.html).
This is a Rust implementation of selected Slim concepts, not a PHP runtime or
a drop-in replacement for PHP applications.

Licensed under the [MIT License](https://github.com/Sevyls/slim-rust/blob/main/LICENSE).
