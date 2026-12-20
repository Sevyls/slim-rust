//! # slim
//!
//! [Slim 4](https://www.slimframework.com) ported to Rust: a micro-framework with Slim's
//! routing (FastRoute patterns, groups, named routes), LIFO middleware, error handling and
//! body parsing, on hyper and tokio.
//!
//! ## Getting started
//!
//! Build an application by registering routes and middleware, then run it or handle requests
//! directly in tests. See the [complete manual](https://github.com/Sevyls/slim-rust/blob/main/docs/README.md),
//! beginning with [Getting started](https://github.com/Sevyls/slim-rust/blob/main/docs/GUIDE.md)
//! and [Concepts and lifecycle](https://github.com/Sevyls/slim-rust/blob/main/docs/CONCEPTS.md).
//! The manual also covers [routing](https://github.com/Sevyls/slim-rust/blob/main/docs/ROUTING.md),
//! [HTTP requests and responses](https://github.com/Sevyls/slim-rust/blob/main/docs/HTTP.md),
//! [middleware](https://github.com/Sevyls/slim-rust/blob/main/docs/MIDDLEWARE.md),
//! [error handling](https://github.com/Sevyls/slim-rust/blob/main/docs/ERRORS.md),
//! [dependency injection](https://github.com/Sevyls/slim-rust/blob/main/docs/CONTAINER.md),
//! and [templates](https://github.com/Sevyls/slim-rust/blob/main/docs/VIEWS.md).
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
//! ## Crate overview
//!
//! [`App`] owns route registration, middleware, and a type-keyed [`Container`]. Handlers use
//! request extractors such as [`Path`], [`Query`], [`Json`] and [`Inject`], and return values
//! convertible to [`Response`]. [`App::handle`] runs the same pipeline as the server without
//! opening a socket; [`App::run`] serves HTTP.
//!
//! The optional `slim-view` crate adds MiniJinja templates. See the
//! [behavior catalogue and PHP Slim differences](https://github.com/Sevyls/slim-rust/blob/main/docs/SPEC.md)
//! for the behavior of this checkout.
//!
//! ## Dependency injection
//!
//! The container stores shared values by Rust type, supports lazy factories, and can resolve
//! [`FromContainer`] types. Handlers can request a service with [`Inject`], or use
//! [`Container`] directly. The [dependency injection chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/CONTAINER.md)
//! describes service registration, action resolution, and deferred middleware.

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
