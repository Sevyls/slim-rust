//! tower interop (feature `tower`): any `tower::Layer` as app middleware, and the app as a
//! `tower::Service` that can be mounted in other tower-based servers.

use crate::app::App;
use crate::error::{BoxError, Error, Result};
use crate::http::{Body, Request, Response};
use crate::middleware::{Middleware, Next};
use bytes::Bytes;
use futures_util::future::BoxFuture;
use std::convert::Infallible;
use std::marker::PhantomData;
use std::sync::Arc;
use std::task::{Context, Poll};
use tower::{Layer, Service};

/// Carries a full [`Error`] through tower's `BoxError` so it comes back intact.
#[derive(Debug)]
struct Passthrough(Error);

impl std::fmt::Display for Passthrough {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Passthrough {}

fn to_error(e: impl Into<BoxError>) -> Error {
    match e.into().downcast::<Passthrough>() {
        Ok(p) => p.0,
        Err(other) => Error::from_boxed_error(other),
    }
}

/// The inner pipeline as a `tower::Service`, wrapped by layers added with [`App::add_layer`].
#[derive(Clone)]
pub struct NextService(Next);

impl Service<http::Request<Body>> for NextService {
    type Response = http::Response<Body>;
    type Error = BoxError;
    type Future = BoxFuture<'static, std::result::Result<http::Response<Body>, BoxError>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<std::result::Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: http::Request<Body>) -> Self::Future {
        let next = self.0.clone();
        Box::pin(async move {
            match next.handle(Request::from(req)).await {
                Ok(res) => Ok(res.into_http()),
                Err(e) => Err(Box::new(Passthrough(e)) as BoxError),
            }
        })
    }
}

struct LayerMiddleware<L, B>(L, PhantomData<fn() -> B>);

impl<L, B> Middleware for LayerMiddleware<L, B>
where
    L: Layer<NextService> + Send + Sync + 'static,
    L::Service: Service<http::Request<Body>, Response = http::Response<B>> + Send,
    <L::Service as Service<http::Request<Body>>>::Error: Into<BoxError>,
    <L::Service as Service<http::Request<Body>>>::Future: Send,
    B: http_body::Body<Data = Bytes> + Send + Sync + 'static,
    B::Error: Into<BoxError>,
{
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        // ponytail: builds the layered service per request; cache it if a layer is expensive to build.
        let mut service = self.0.layer(NextService(next));
        std::future::poll_fn(|cx| service.poll_ready(cx)).await.map_err(to_error)?;
        let res = service.call(req.into_http()).await.map_err(to_error)?;
        Ok(Response::from(res.map(Body::wrap)))
    }
}

impl App {
    /// Adds a `tower::Layer` (for example from tower-http) as app middleware.
    pub fn add_layer<L, B>(&mut self, layer: L) -> &mut Self
    where
        L: Layer<NextService> + Send + Sync + 'static,
        L::Service: Service<http::Request<Body>, Response = http::Response<B>> + Send,
        <L::Service as Service<http::Request<Body>>>::Error: Into<BoxError>,
        <L::Service as Service<http::Request<Body>>>::Future: Send,
        B: http_body::Body<Data = Bytes> + Send + Sync + 'static,
        B::Error: Into<BoxError>,
    {
        self.add(LayerMiddleware(layer, PhantomData))
    }

    /// The app as a `tower::Service`, to mount it in another tower/hyper/Axum server.
    pub fn into_service(self) -> AppService {
        AppService(Arc::new(self))
    }
}

/// [`App`] as a `tower::Service`. Errors that no error middleware handled become a plain 500.
#[derive(Clone)]
pub struct AppService(Arc<App>);

impl<B> Service<http::Request<B>> for AppService
where
    B: http_body::Body<Data = Bytes> + Send + Sync + 'static,
    B::Error: Into<BoxError>,
{
    type Response = http::Response<Body>;
    type Error = Infallible;
    type Future = BoxFuture<'static, std::result::Result<http::Response<Body>, Infallible>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<std::result::Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: http::Request<B>) -> Self::Future {
        let app = self.0.clone();
        Box::pin(async move { Ok(crate::server::respond(&app, Request::from(req.map(Body::wrap))).await) })
    }
}
