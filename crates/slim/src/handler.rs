//! Route handlers. Slim's invocation strategies become handler signatures: every parameter is
//! an extractor ([`FromRequest`]), so `|req: Request, res: Response, args: RouteArgs|` (Slim's
//! default `RequestResponse` strategy) and `|Path(id): Path<u32>, Inject(repo): Inject<Repo>|`
//! use the same mechanism.

use crate::container::{Container, FromContainer};
use crate::de;
use crate::error::{Error, HttpError, Result};
use crate::http::{Request, Response};
use crate::routing::RouteArgs;
use futures_util::future::BoxFuture;
use http::StatusCode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::future::Future;
use std::ops::Deref;
use std::sync::Arc;

/// What a handler is extracted from: the request, the prepared response and the route arguments.
pub struct HandlerContext {
    request: Request,
    response: Option<Response>,
    args: RouteArgs,
}

impl HandlerContext {
    pub(crate) fn new(request: Request, response: Response, args: RouteArgs) -> Self {
        Self { request, response: Some(response), args }
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn request_mut(&mut self) -> &mut Request {
        &mut self.request
    }

    pub fn args(&self) -> &RouteArgs {
        &self.args
    }

    /// Takes the request out (later extractors see an empty request).
    pub fn take_request(&mut self) -> Request {
        std::mem::take(&mut self.request)
    }

    /// Takes the response prepared by the response factory.
    pub fn take_response(&mut self) -> Response {
        self.response.take().unwrap_or_else(|| match self.request.app_context() {
            Some(ctx) => (ctx.response_factory)(StatusCode::OK),
            None => Response::new(),
        })
    }
}

/// A handler parameter type.
///
/// Implement it for your own types to add extractors (the Rust form of a custom invocation strategy).
pub trait FromRequest: Sized + Send {
    /// Extractors that take the whole request run after all others, whatever their position.
    const TAKES_REQUEST: bool = false;

    fn from_request(cx: &mut HandlerContext) -> impl Future<Output = Result<Self>> + Send;
}

/// What a handler may return.
pub trait IntoResponse {
    fn into_response(self) -> Result<Response>;
}

/// A route handler: any `Fn` (async) whose parameters are extractors and whose output is [`IntoResponse`].
pub trait Handler<T>: Clone + Send + Sync + 'static {
    fn call(&self, cx: HandlerContext) -> BoxFuture<'static, Result<Response>>;
}

pub(crate) type BoxedHandler = Arc<dyn Fn(HandlerContext) -> BoxFuture<'static, Result<Response>> + Send + Sync>;

pub(crate) fn boxed<H: Handler<T>, T>(handler: H) -> BoxedHandler {
    Arc::new(move |cx| handler.call(cx))
}

macro_rules! impl_handler {
    ($($T:ident $v:ident),*) => {
        impl<F, Fut, R, $($T,)*> Handler<($($T,)*)> for F
        where
            F: Fn($($T),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: IntoResponse,
            $($T: FromRequest + 'static,)*
        {
            #[allow(unused_mut, unused_variables)]
            fn call(&self, cx: HandlerContext) -> BoxFuture<'static, Result<Response>> {
                let f = self.clone();
                Box::pin(async move {
                    let mut cx = cx;
                    $(let $v: Option<$T> = if $T::TAKES_REQUEST { None } else { Some($T::from_request(&mut cx).await?) };)*
                    $(let $v = match $v { Some(v) => v, None => $T::from_request(&mut cx).await? };)*
                    f($($v),*).await.into_response()
                })
            }
        }
    };
}

impl_handler!();
impl_handler!(T1 t1);
impl_handler!(T1 t1, T2 t2);
impl_handler!(T1 t1, T2 t2, T3 t3);
impl_handler!(T1 t1, T2 t2, T3 t3, T4 t4);
impl_handler!(T1 t1, T2 t2, T3 t3, T4 t4, T5 t5);
impl_handler!(T1 t1, T2 t2, T3 t3, T4 t4, T5 t5, T6 t6);
impl_handler!(T1 t1, T2 t2, T3 t3, T4 t4, T5 t5, T6 t6, T7 t7);
impl_handler!(T1 t1, T2 t2, T3 t3, T4 t4, T5 t5, T6 t6, T7 t7, T8 t8);

// --- Extractors ------------------------------------------------------------------------------

impl FromRequest for Request {
    const TAKES_REQUEST: bool = true;
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        Ok(cx.take_request())
    }
}

impl FromRequest for Response {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        Ok(cx.take_response())
    }
}

impl FromRequest for RouteArgs {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        Ok(cx.args.clone())
    }
}

fn bad_request(e: impl std::error::Error + Send + Sync + 'static) -> Error {
    HttpError::bad_request().with_message(e.to_string()).with_source(e).into()
}

/// Route arguments deserialized by name (struct) or position (tuple): Slim's
/// `RequestResponseNamedArgs` / `RequestResponseArgs`. Invalid values give 400.
#[derive(Debug, Clone)]
pub struct Path<T>(pub T);

impl<T: DeserializeOwned + Send> FromRequest for Path<T> {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        de::from_pairs(cx.args.as_slice()).map(Path).map_err(bad_request)
    }
}

/// Query string deserialized into `T`. Invalid values give 400.
#[derive(Debug, Clone)]
pub struct Query<T>(pub T);

impl<T: DeserializeOwned + Send> FromRequest for Query<T> {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        let pairs = de::urlencoded_pairs(cx.request.uri().query().unwrap_or(""));
        de::from_pairs(&pairs).map(Query).map_err(bad_request)
    }
}

/// `application/x-www-form-urlencoded` body deserialized into `T`. Invalid values give 400.
#[derive(Debug, Clone)]
pub struct Form<T>(pub T);

impl<T: DeserializeOwned + Send> FromRequest for Form<T> {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        let body = String::from_utf8_lossy(cx.request.body_bytes().await?).into_owned();
        de::from_pairs(&de::urlencoded_pairs(&body)).map(Form).map_err(bad_request)
    }
}

/// JSON request body (the parsed body if `BodyParsingMiddleware` ran) or a JSON response.
#[derive(Debug, Clone)]
pub struct Json<T>(pub T);

impl<T: DeserializeOwned + Send> FromRequest for Json<T> {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        let parsed = match cx.request.parsed_body() {
            Some(v) => serde_json::from_value(v.clone()),
            None => serde_json::from_slice(cx.request.body_bytes().await?),
        };
        parsed.map(Json).map_err(bad_request)
    }
}

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Result<Response> {
        let body = serde_json::to_vec(&self.0)?;
        Ok(Response::new().with_header("Content-Type", "application/json").with_body(body))
    }
}

/// A service from the container (`$container->get(Foo::class)`).
#[derive(Debug)]
pub struct Inject<T>(pub Arc<T>);

impl<T> Deref for Inject<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Send + Sync + 'static> FromRequest for Inject<T> {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        let container = cx.request.container().ok_or_else(|| Error::msg("No container available"))?;
        container.get::<T>().map(Inject)
    }
}

impl FromRequest for Container {
    async fn from_request(cx: &mut HandlerContext) -> Result<Self> {
        cx.request.container().cloned().ok_or_else(|| Error::msg("No container available"))
    }
}

// --- Responders ------------------------------------------------------------------------------

impl IntoResponse for Response {
    fn into_response(self) -> Result<Response> {
        Ok(self)
    }
}

impl IntoResponse for String {
    fn into_response(self) -> Result<Response> {
        Ok(Response::new().with_header("Content-Type", "text/plain; charset=utf-8").with_body(self))
    }
}

impl IntoResponse for &'static str {
    fn into_response(self) -> Result<Response> {
        self.to_string().into_response()
    }
}

impl IntoResponse for () {
    fn into_response(self) -> Result<Response> {
        Ok(Response::new())
    }
}

impl IntoResponse for StatusCode {
    fn into_response(self) -> Result<Response> {
        Ok(Response::new().with_status(self))
    }
}

impl<T: IntoResponse> IntoResponse for (StatusCode, T) {
    fn into_response(self) -> Result<Response> {
        Ok(self.1.into_response()?.with_status(self.0))
    }
}

impl<T: IntoResponse, E: Into<Error>> IntoResponse for std::result::Result<T, E> {
    fn into_response(self) -> Result<Response> {
        self.map_err(Into::into)?.into_response()
    }
}

// --- Container-resolved actions ----------------------------------------------------------------

/// An invokable action class resolved from the container (Slim's `Foo::class` route callables).
///
/// ```
/// use slim::prelude::*;
/// struct Hello;
/// impl FromContainer for Hello {
///     fn from_container(_: &Container) -> slim::Result<Self> { Ok(Hello) }
/// }
/// impl Action for Hello {
///     async fn handle(&self, _req: Request, mut res: Response, _args: RouteArgs) -> slim::Result<Response> {
///         res.write("hi");
///         Ok(res)
///     }
/// }
/// let mut app = App::new();
/// app.get("/", resolve::<Hello>());
/// ```
pub trait Action: Send + Sync + 'static {
    fn handle(&self, req: Request, res: Response, args: RouteArgs) -> impl Future<Output = Result<Response>> + Send;
}

/// A handler that resolves `T` from the container (a cached singleton) and calls [`Action::handle`].
pub fn resolve<T: Action + FromContainer>()
-> impl Fn(Request, Response, RouteArgs) -> BoxFuture<'static, Result<Response>> + Clone + Send + Sync + 'static {
    |req: Request, res: Response, args: RouteArgs| -> BoxFuture<'static, Result<Response>> {
        Box::pin(async move {
            let container = req.container().cloned().ok_or_else(|| Error::msg("No container available"))?;
            let action = container.resolve::<T>()?;
            action.handle(req, res, args).await
        })
    }
}
