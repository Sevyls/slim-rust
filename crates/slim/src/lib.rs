//! # slim
//!
//! [Slim 4](https://www.slimframework.com) ported to Rust: a micro-framework with Slim's
//! routing (FastRoute patterns, groups, named routes), LIFO middleware, error handling and
//! body parsing, on hyper and tokio.
//!
//! ```no_run
//! use slim::prelude::*;
//!
//! #[tokio::main]
//! async fn main() -> slim::Result<()> {
//!     let mut app = App::new();
//!     app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
//!         res.write(format!("Hello, {}", &args["name"]));
//!         res
//!     });
//!     app.run("127.0.0.1:8080").await
//! }
//! ```
//!
//! See `docs/SPEC.md` for the behavior catalogue and the differences from PHP Slim.

mod app;
mod container;
mod de;
pub mod error;
mod handler;
pub mod http;
pub mod middleware;
pub mod php;
pub mod routing;
mod server;
#[cfg(feature = "tower")]
mod tower;

pub use app::App;
pub use container::{Container, FromContainer};
pub use error::{BoxError, Error, ErrorMatch, ErrorMiddleware, HttpError, Result, RuntimeError};
pub use futures_util::future::BoxFuture;
pub use handler::{Action, Form, FromRequest, Handler, HandlerContext, Inject, IntoResponse, Json, Path, Query, resolve};
pub use http::{Body, Request, Response, UploadedFile};
pub use middleware::{Middleware, Next};
pub use routing::{RouteArgs, RouteContext, RouteParser, Routes};
pub use serde_json::{Value, json};
pub use server::{serve, serve_with_shutdown};
#[cfg(feature = "tower")]
pub use tower::{AppService, NextService};
pub use ::http::{Method, StatusCode, Uri};

/// Everything a typical app needs: `use slim::prelude::*;`
pub mod prelude {
    pub use crate::{
        Action, App, Container, Error, ErrorMatch, Form, FromContainer, HttpError, Inject, IntoResponse, Json, Middleware,
        Next, Path, Query, Request, Response, RouteArgs, RouteContext, Routes, StatusCode, json, resolve,
    };
}

#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct ReadmeDoctests;
