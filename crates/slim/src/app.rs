use crate::container::{Container, FromContainer};
use crate::error::{Error, ErrorMiddleware, Result};
use crate::handler::Handler;
use crate::http::{Body, Request, Response};
use crate::middleware::{BodyParsingMiddleware, Deferred, Kernel, Middleware, MiddlewareRef, Next, RoutingMiddleware, Stack};
use crate::routing::{ResponseFactory, Route, RouteCollector, RouteCollectorProxy, RouteGroup, RouteParser, RouterState, Routes};
use http::StatusCode;
use std::sync::{Arc, OnceLock};

/// Per-app data every request carries in its extensions.
#[derive(Clone)]
pub(crate) struct AppContext {
    pub(crate) container: Container,
    pub(crate) response_factory: ResponseFactory,
    pub(crate) route_parser: Arc<RouteParser>,
}

enum Entry {
    Middleware(MiddlewareRef),
    Routing,
    Error(ErrorMiddleware),
    BodyParsing(BodyParsingMiddleware),
}

struct Compiled {
    stack: Stack,
    kernel: Kernel,
    context: AppContext,
}

/// The application (Slim `App`): routes, middleware, container, and the entry points
/// [`handle`](App::handle) and [`run`](App::run).
///
/// ```
/// use slim::prelude::*;
///
/// # async fn demo() -> slim::Result<()> {
/// let mut app = App::new();
/// app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
///     res.write(format!("Hello, {}", &args["name"]));
///     res
/// });
/// let res = app.handle(Request::get("/hello/world")).await?;
/// assert_eq!(res.text(), "Hello, world");
/// # Ok(()) }
/// # tokio_test(demo());
/// # fn tokio_test(f: impl std::future::Future<Output = slim::Result<()>>) {
/// #     tokio::runtime::Runtime::new().unwrap().block_on(f).unwrap();
/// # }
/// ```
pub struct App {
    collector: RouteCollector,
    middleware: Vec<Entry>,
    container: Container,
    response_factory: ResponseFactory,
    compiled: OnceLock<std::result::Result<Compiled, String>>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    /// `AppFactory::create()`.
    pub fn new() -> Self {
        Self::with_container(Container::new())
    }

    /// `AppFactory::createFromContainer()`.
    pub fn with_container(container: Container) -> Self {
        Self {
            collector: RouteCollector::default(),
            middleware: Vec::new(),
            container,
            response_factory: Arc::new(|status| Response::new().with_status(status)),
            compiled: OnceLock::new(),
        }
    }

    /// Any change to routes or middleware recompiles the router on the next request.
    fn changed(&mut self) {
        self.compiled.take();
    }

    pub fn container(&self) -> &Container {
        &self.container
    }

    /// Replaces how base responses are created (PSR-17 response factory).
    pub fn set_response_factory(&mut self, factory: impl Fn(StatusCode) -> Response + Send + Sync + 'static) -> &mut Self {
        self.response_factory = Arc::new(factory);
        self.changed();
        self
    }

    /// A response from the response factory.
    pub fn create_response(&self, status: StatusCode) -> Response {
        (self.response_factory)(status)
    }

    pub fn route_collector(&self) -> &RouteCollector {
        &self.collector
    }

    pub fn route_collector_mut(&mut self) -> &mut RouteCollector {
        self.changed();
        &mut self.collector
    }

    pub fn base_path(&self) -> &str {
        &self.collector.base_path
    }

    /// Prefix for all route patterns and generated URLs (for apps served from a subdirectory).
    pub fn set_base_path(&mut self, base_path: impl Into<String>) -> &mut Self {
        self.collector.base_path = base_path.into();
        self.changed();
        self
    }

    /// URL generation for named routes.
    pub fn route_parser(&self) -> Result<Arc<RouteParser>> {
        Ok(self.compiled()?.context.route_parser.clone())
    }

    // --- Middleware ----------------------------------------------------------------------

    /// App middleware. The middleware added last runs first.
    pub fn add<M: Middleware>(&mut self, middleware: M) -> &mut Self {
        self.middleware.push(Entry::Middleware(Arc::new(middleware)));
        self.changed();
        self
    }

    /// App middleware built from the container per request, only when reached.
    pub fn add_deferred<M: Middleware + FromContainer>(&mut self) -> &mut Self {
        self.add(Deferred::<M>::new())
    }

    /// Routes at this point of the stack. Middleware added before it can see the route.
    /// Without it, routing happens right before the route's own middleware.
    pub fn add_routing_middleware(&mut self) -> &mut Self {
        self.middleware.push(Entry::Routing);
        self.changed();
        self
    }

    /// Adds Slim's error middleware and returns it for configuration. Add it last.
    pub fn add_error_middleware(&mut self, display_error_details: bool, log_errors: bool, log_error_details: bool) -> &mut ErrorMiddleware {
        self.middleware.push(Entry::Error(ErrorMiddleware::new(display_error_details, log_errors, log_error_details)));
        self.changed();
        match self.middleware.last_mut() {
            Some(Entry::Error(m)) => m,
            _ => unreachable!(),
        }
    }

    /// Adds the body parsing middleware and returns it for configuration.
    pub fn add_body_parsing_middleware(&mut self) -> &mut BodyParsingMiddleware {
        self.middleware.push(Entry::BodyParsing(BodyParsingMiddleware::new()));
        self.changed();
        match self.middleware.last_mut() {
            Some(Entry::BodyParsing(m)) => m,
            _ => unreachable!(),
        }
    }

    // --- Running -------------------------------------------------------------------------

    /// Compiles the router now and reports invalid routes. Otherwise this happens on the first request.
    pub fn build(&self) -> Result<()> {
        self.compiled().map(|_| ())
    }

    fn compiled(&self) -> Result<&Compiled> {
        match self.compiled.get_or_init(|| self.compile().map_err(|e| e.to_string())) {
            Ok(c) => Ok(c),
            Err(message) => Err(Error::msg(message.clone())),
        }
    }

    fn compile(&self) -> Result<Compiled> {
        let state = RouterState::compile(&self.collector, &self.response_factory)?;
        let stack: Vec<MiddlewareRef> = self
            .middleware
            .iter()
            .map(|entry| -> MiddlewareRef {
                match entry {
                    Entry::Middleware(m) => m.clone(),
                    Entry::Routing => Arc::new(RoutingMiddleware { state: state.clone() }),
                    Entry::Error(m) => Arc::new(m.clone()),
                    Entry::BodyParsing(m) => Arc::new(m.clone()),
                }
            })
            .collect();
        Ok(Compiled {
            stack: stack.into(),
            kernel: state.kernel(),
            context: AppContext {
                container: self.container.clone(),
                response_factory: self.response_factory.clone(),
                route_parser: state.parser.clone(),
            },
        })
    }

    /// Runs a request through the app (PSR-15 `handle`). Used by the server and by tests.
    /// HEAD responses get an empty body; status and headers stay.
    pub async fn handle(&self, mut req: Request) -> Result<Response> {
        let compiled = self.compiled()?;
        let is_head = req.method().as_str().eq_ignore_ascii_case("HEAD");
        req.extensions_mut().insert(compiled.context.clone());
        let res = Next::new(compiled.stack.clone(), compiled.kernel.clone()).handle(req).await?;
        Ok(if is_head { res.with_body(Body::empty()) } else { res })
    }
}

impl Routes for App {
    fn map<H: Handler<T>, T>(&mut self, methods: &[&str], pattern: &str, handler: H) -> &mut Route {
        self.changed();
        self.collector.map(methods, pattern, handler)
    }

    fn group(&mut self, prefix: &str, f: impl FnOnce(&mut RouteCollectorProxy<'_>)) -> &mut RouteGroup {
        self.changed();
        self.collector.group(prefix, f)
    }
}
