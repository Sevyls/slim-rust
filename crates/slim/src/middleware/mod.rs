//! Slim-style asynchronous middleware and the LIFO middleware dispatcher.
//!
//! The [middleware chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/MIDDLEWARE.md)
//! explains registration and execution order, route and group middleware, body parsing,
//! method override, and optional Tower integration. Related topics:
//! [HTTP and body parsing](https://github.com/Sevyls/slim-rust/blob/main/docs/HTTP.md) and
//! [error handling](https://github.com/Sevyls/slim-rust/blob/main/docs/ERRORS.md).

mod body_parsing;
mod content_length;
mod method_override;
pub(crate) mod routing;

pub use body_parsing::{BodyParser, BodyParsingMiddleware};
pub use content_length::ContentLengthMiddleware;
pub use method_override::MethodOverrideMiddleware;
pub use routing::RoutingMiddleware;

use crate::container::FromContainer;
use crate::error::{Error, Result};
use crate::http::{Request, Response};
use futures_util::future::BoxFuture;
use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;

/// A middleware (PSR-15 `MiddlewareInterface`). Implement it with an `async fn`, or pass a
/// closure `|req: Request, next: Next| async move { … }`.
///
/// ```
/// use slim::prelude::*;
/// struct PoweredBy;
/// impl Middleware for PoweredBy {
///     async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
///         Ok(next.handle(req).await?.with_header("X-Powered-By", "Slim"))
///     }
/// }
/// ```
pub trait Middleware: Send + Sync + 'static {
    fn process(&self, req: Request, next: Next) -> impl Future<Output = Result<Response>> + Send;
}

impl<F, Fut> Middleware for F
where
    F: Fn(Request, Next) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Response>> + Send + 'static,
{
    fn process(&self, req: Request, next: Next) -> impl Future<Output = Result<Response>> + Send {
        self(req, next)
    }
}

/// Object-safe form of [`Middleware`].
pub(crate) trait DynMiddleware: Send + Sync + 'static {
    fn process_dyn(self: Arc<Self>, req: Request, next: Next) -> BoxFuture<'static, Result<Response>>;
}

impl<M: Middleware> DynMiddleware for M {
    fn process_dyn(self: Arc<Self>, req: Request, next: Next) -> BoxFuture<'static, Result<Response>> {
        Box::pin(async move { self.process(req, next).await })
    }
}

pub(crate) type MiddlewareRef = Arc<dyn DynMiddleware>;
pub(crate) type Stack = Arc<[MiddlewareRef]>;
pub(crate) type Kernel = Arc<dyn Fn(Request) -> BoxFuture<'static, Result<Response>> + Send + Sync>;

/// The rest of the pipeline (PSR-15 `RequestHandlerInterface` passed to a middleware).
#[derive(Clone)]
pub struct Next {
    stack: Stack,
    index: usize,
    kernel: Kernel,
}

impl Next {
    /// Runs `stack` LIFO (last added first) around `kernel`.
    pub(crate) fn new(stack: Stack, kernel: Kernel) -> Self {
        Self { index: stack.len(), stack, kernel }
    }

    /// Passes the request on (`$handler->handle($request)`). May be called more than once.
    pub fn handle(&self, req: Request) -> BoxFuture<'static, Result<Response>> {
        if self.index == 0 {
            return (self.kernel)(req);
        }
        let mw = self.stack[self.index - 1].clone();
        let next = Next { stack: self.stack.clone(), index: self.index - 1, kernel: self.kernel.clone() };
        mw.process_dyn(req, next)
    }
}

/// A middleware built from the container per request, only when reached (Slim's deferred
/// string middleware).
pub(crate) struct Deferred<M>(PhantomData<fn() -> M>);

impl<M> Deferred<M> {
    pub(crate) fn new() -> Self {
        Self(PhantomData)
    }
}

impl<M: Middleware + FromContainer> Middleware for Deferred<M> {
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        let container = req.container().cloned().ok_or_else(|| Error::msg("No container available"))?;
        let middleware = container.resolve::<M>()?;
        middleware.process(req, next).await
    }
}
