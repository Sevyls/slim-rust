# Templates and views

Slim itself treats the HTTP response as the view. slim-rust follows that
principle: a handler can build HTML directly or use the optional `slim-view`
crate to render a template into a response.

`slim-view` uses MiniJinja. Its syntax is similar to Twig, but it is not Twig
and does not implement all Twig extensions, filters, loaders or runtime
semantics. Existing Twig templates may need changes. PHP templates and
`slim/php-view` are not supported; application code and templates are Rust /
MiniJinja, not PHP.

## Add the view middleware

Add `slim-view` as a dependency beside `slim`. While this project is distributed
from a checkout, use the actual checkout path:

```toml
slim = { package = "slimframework", path = "/path/to/slim-rust/crates/slim" }
slim-view = { path = "/path/to/slim-rust/crates/slim-view" }
```

Create a view and register its middleware while assembling the application:

```rust
use slim_view::{View, ViewMiddleware};

let view = View::create("templates");
app.add(ViewMiddleware::new(view));
```

The template directory is resolved relative to the process working directory.
Use a stable working directory in development and deployment.

## Render a template

The middleware makes a request-bound view available to handlers:

```rust
use serde::Serialize;
use slim::prelude::*;
use slim_view::View;

#[derive(Serialize)]
struct HomeContext {
    name: &'static str,
}

async fn home(req: Request, res: Response) -> slim::Result<Response> {
    let view = View::from_request(&req)?;
    view.render(res, "home.html", HomeContext { name: "Ada" })
}
```

Register the handler with `app.get("/", home)` and create
`templates/home.html`:

```html
<!doctype html>
<html lang="en">
  <meta charset="utf-8">
  <title>Welcome</title>
  <h1>Hello, {{ name }}</h1>
</html>
```

`render` writes the rendered template into the response and sets
`text/html; charset=utf-8`. `fetch` returns rendered text without a response;
`fetch_block` renders one named block and `fetch_from_string` renders a
template source string.

## Route helpers and customization

The view environment exposes `url_for`, `full_url_for`, `is_current_url`,
`current_url`, `get_uri` and `base_path`. These helpers need the view middleware
and routing context. Name routes before using `url_for`; see [Routing](ROUTING.md).

Use `View::env_mut()` to register MiniJinja functions, filters, globals or
other environment configuration. Consult the MiniJinja documentation for
escaping, autoescaping and environment options. Keep HTML output escaped by
default and explicitly mark trusted HTML only when it has been safely
sanitized.

Template fetching and rendering return `slim::Result`; place error handling
outside the view middleware so failures become application responses. See
[Error handling](ERRORS.md).
