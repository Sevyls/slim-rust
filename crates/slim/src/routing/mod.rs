//! Routing: route registration, groups, FastRoute dispatch, URL generation, and route context.
//!
//! The [routing chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/ROUTING.md) covers
//! route patterns, matching, groups, names, URL generation, and base paths. For handler inputs
//! and request data, see the [HTTP chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/HTTP.md).

mod context;
pub mod fastroute;
mod parser;
mod route;

pub use context::{BASE_PATH, MatchedRoute, ROUTE, ROUTE_PARSER, ROUTING_RESULTS, RouteContext, RouteInfo, RouteStatus, RoutingResults};
pub use parser::RouteParser;
pub use route::{Route, RouteCollector, RouteCollectorProxy, RouteGroup, Routes};

use crate::error::{HttpError, Result};
use crate::handler::{BoxedHandler, HandlerContext};
use crate::http::{Request, Response};
use crate::middleware::{Kernel, MiddlewareRef, Next, Stack};
use crate::php;
use fastroute::{Dispatch, Router, RouterBuilder};
use http::StatusCode;
use std::sync::Arc;

/// Ordered route arguments (`$args`). `args["id"]` panics on a missing key; use `get` otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteArgs(Vec<(String, String)>);

impl RouteArgs {
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Sets a value, keeping the position of an existing key.
    pub fn set(&mut self, name: &str, value: &str) {
        match self.0.iter_mut().find(|(k, _)| k == name) {
            Some((_, v)) => *v = value.to_string(),
            None => self.0.push((name.to_string(), value.to_string())),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn as_slice(&self) -> &[(String, String)] {
        &self.0
    }

    /// PHP `array_replace($defaults, $matched)`.
    fn replaced_by(&self, matched: Vec<(String, String)>) -> Self {
        let mut out = self.clone();
        for (k, v) in matched {
            out.set(&k, &v);
        }
        out
    }
}

impl std::ops::Index<&str> for RouteArgs {
    type Output = str;
    fn index(&self, name: &str) -> &str {
        self.get(name).unwrap_or_else(|| panic!("undefined route argument: {name}"))
    }
}

pub(crate) type ResponseFactory = Arc<dyn Fn(StatusCode) -> Response + Send + Sync>;

pub(crate) struct CompiledRoute {
    info: Arc<RouteInfo>,
    defaults: RouteArgs,
    stack: Stack,
    kernel: Kernel,
}

/// The compiled router shared by all requests.
pub(crate) struct RouterState {
    pub(crate) router: Router,
    routes: Vec<Option<CompiledRoute>>,
    pub(crate) parser: Arc<RouteParser>,
    base_path: String,
}

impl RouterState {
    pub(crate) fn compile(collector: &RouteCollector, factory: &ResponseFactory) -> Result<Arc<Self>> {
        let base_path = collector.base_path.clone();
        let mut builder = RouterBuilder::default();
        let mut routes = Vec::with_capacity(collector.routes.len());
        for (index, route) in collector.routes.iter().enumerate() {
            let Some(route) = route else {
                routes.push(None);
                continue;
            };
            builder.add(&route.methods, &format!("{base_path}{}", route.pattern), index)?;
            // Execution order: outer group (LIFO) → inner group (LIFO) → route (LIFO) → handler.
            // `Next` runs the vector from the end, so store it innermost first.
            let mut stack: Vec<MiddlewareRef> = route.middleware.clone();
            for group in route.groups.iter().rev() {
                stack.extend(collector.groups[*group].middleware.iter().cloned());
            }
            routes.push(Some(CompiledRoute {
                info: Arc::new(RouteInfo {
                    name: route.name.clone(),
                    pattern: route.pattern.clone(),
                    methods: route.methods.clone(),
                    identifier: route.identifier.clone(),
                }),
                defaults: route.arguments.clone(),
                stack: stack.into(),
                kernel: route_kernel(route.handler.clone(), factory.clone()),
            }));
        }
        let named = collector.routes().filter_map(|r| Some((r.name.clone()?, r.pattern.clone())));
        Ok(Arc::new(Self {
            router: builder.build()?,
            routes,
            parser: Arc::new(RouteParser::new(named, base_path.clone())),
            base_path,
        }))
    }

    /// `RoutingMiddleware::performRouting`.
    pub(crate) fn perform_routing(self: &Arc<Self>, req: Request) -> Result<Request> {
        let req = req.with_attribute(ROUTE_PARSER, self.parser.clone());
        let mut uri = php::rawurldecode(req.uri().path());
        if !uri.starts_with('/') {
            uri.insert(0, '/');
        }
        let method = req.method().as_str().to_string();
        let mut results = RoutingResults {
            state: self.clone(),
            method,
            uri,
            status: RouteStatus::NotFound,
            identifier: None,
            arguments: RouteArgs::default(),
        };
        match self.router.dispatch(&results.method, &results.uri) {
            Dispatch::Found(index, args) => {
                let route = self.routes[index].as_ref().expect("dispatched to a removed route");
                let arguments = route.defaults.replaced_by(args);
                results.status = RouteStatus::Found;
                results.identifier = Some(route.info.identifier.clone());
                results.arguments = arguments.clone();
                let matched = MatchedRoute { info: route.info.clone(), index, arguments };
                Ok(req.with_attribute(ROUTING_RESULTS, results).with_attribute(ROUTE, matched))
            }
            Dispatch::NotFound => Err(HttpError::not_found().into()),
            Dispatch::MethodNotAllowed => Err(HttpError::method_not_allowed(results.allowed_methods()).into()),
        }
    }

    /// The app kernel (`RouteRunner::handle`): routes implicitly if needed, then runs the route pipeline.
    pub(crate) fn kernel(self: &Arc<Self>) -> Kernel {
        let state = self.clone();
        Arc::new(move |req: Request| {
            let state = state.clone();
            Box::pin(async move {
                let req = if req.attributes().contains(ROUTING_RESULTS) { req } else { state.perform_routing(req)? };
                let req = req.with_attribute(BASE_PATH, state.base_path.clone());
                let index = req.attribute::<MatchedRoute>(ROUTE).expect("routing results without route").index;
                let route = state.routes[index].as_ref().expect("dispatched to a removed route");
                Next::new(route.stack.clone(), route.kernel.clone()).handle(req).await
            })
        })
    }
}

/// Innermost step of a route: route args become request attributes, then the handler runs.
fn route_kernel(handler: BoxedHandler, factory: ResponseFactory) -> Kernel {
    Arc::new(move |mut req: Request| {
        let args = req.attribute::<MatchedRoute>(ROUTE).map(|m| m.arguments.clone()).unwrap_or_default();
        for (k, v) in args.iter() {
            req.attributes_mut().insert(k, v.to_string());
        }
        handler(HandlerContext::new(req, factory(StatusCode::OK), args))
    })
}
