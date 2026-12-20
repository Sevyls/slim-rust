use super::{RouteArgs, RouteParser, RouterState};
use crate::error::{Error, Result};
use crate::http::Request;
use std::sync::Arc;

/// Request attribute names (Slim `RouteContext` constants).
pub const ROUTE: &str = "__route__";
pub const ROUTE_PARSER: &str = "__routeParser__";
pub const ROUTING_RESULTS: &str = "__routingResults__";
pub const BASE_PATH: &str = "__basePath__";

/// Static information about a route, shared by all requests.
#[derive(Debug, Clone)]
pub struct RouteInfo {
    pub name: Option<String>,
    pub pattern: String,
    pub methods: Vec<String>,
    pub identifier: String,
}

/// The route matched for this request, with its prepared arguments (Slim's `Route` as seen
/// through `RouteContext::getRoute()`).
#[derive(Debug, Clone)]
pub struct MatchedRoute {
    pub(crate) info: Arc<RouteInfo>,
    pub(crate) index: usize,
    pub(crate) arguments: RouteArgs,
}

impl MatchedRoute {
    pub fn name(&self) -> Option<&str> {
        self.info.name.as_deref()
    }
    pub fn pattern(&self) -> &str {
        &self.info.pattern
    }
    pub fn methods(&self) -> &[String] {
        &self.info.methods
    }
    pub fn identifier(&self) -> &str {
        &self.info.identifier
    }
    pub fn argument(&self, name: &str) -> Option<&str> {
        self.arguments.get(name)
    }
    pub fn arguments(&self) -> &RouteArgs {
        &self.arguments
    }
}

/// Routing status (Slim `RoutingResults` constants).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteStatus {
    NotFound = 0,
    Found = 1,
    MethodNotAllowed = 2,
}

/// Outcome of routing a request (Slim `RoutingResults`).
#[derive(Clone)]
pub struct RoutingResults {
    pub(crate) state: Arc<RouterState>,
    pub(crate) method: String,
    pub(crate) uri: String,
    pub(crate) status: RouteStatus,
    pub(crate) identifier: Option<String>,
    pub(crate) arguments: RouteArgs,
}

impl RoutingResults {
    pub fn method(&self) -> &str {
        &self.method
    }
    /// The decoded path that was matched.
    pub fn uri(&self) -> &str {
        &self.uri
    }
    pub fn route_status(&self) -> RouteStatus {
        self.status
    }
    pub fn route_identifier(&self) -> Option<&str> {
        self.identifier.as_deref()
    }
    pub fn route_arguments(&self) -> &RouteArgs {
        &self.arguments
    }
    /// Methods with a route matching the URI.
    pub fn allowed_methods(&self) -> Vec<String> {
        self.state.router.allowed_methods(&self.uri)
    }
}

impl std::fmt::Debug for RoutingResults {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoutingResults")
            .field("method", &self.method)
            .field("uri", &self.uri)
            .field("status", &self.status)
            .field("identifier", &self.identifier)
            .finish()
    }
}

/// Routing information of a request (Slim `RouteContext`).
pub struct RouteContext<'a> {
    route: Option<&'a MatchedRoute>,
    route_parser: &'a Arc<RouteParser>,
    routing_results: &'a RoutingResults,
    base_path: Option<&'a String>,
}

impl<'a> RouteContext<'a> {
    pub fn from_request(req: &'a Request) -> Result<Self> {
        let (Some(route_parser), Some(routing_results)) =
            (req.attribute::<Arc<RouteParser>>(ROUTE_PARSER), req.attribute::<RoutingResults>(ROUTING_RESULTS))
        else {
            return Err(Error::msg("Cannot create RouteContext before routing has been completed"));
        };
        Ok(Self {
            route: req.attribute(ROUTE),
            route_parser,
            routing_results,
            base_path: req.attribute(BASE_PATH),
        })
    }

    pub fn route(&self) -> Option<&'a MatchedRoute> {
        self.route
    }
    pub fn route_parser(&self) -> &'a RouteParser {
        self.route_parser
    }
    pub fn routing_results(&self) -> &'a RoutingResults {
        self.routing_results
    }
    /// Only available inside the route pipeline (set by the route runner).
    pub fn base_path(&self) -> Result<&'a str> {
        self.base_path.map(String::as_str).ok_or_else(|| Error::msg("No base path defined."))
    }
}
