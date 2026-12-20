use super::RouteArgs;
use crate::container::FromContainer;
use crate::handler::{BoxedHandler, Handler, boxed};
use crate::http::Response;
use crate::middleware::{Deferred, Middleware, MiddlewareRef};
use std::sync::Arc;

/// A registered route (Slim `Route`): methods, pattern, handler, name, default arguments, middleware.
pub struct Route {
    pub(crate) methods: Vec<String>,
    pub(crate) pattern: String,
    pub(crate) handler: BoxedHandler,
    pub(crate) name: Option<String>,
    pub(crate) identifier: String,
    pub(crate) arguments: RouteArgs,
    pub(crate) middleware: Vec<MiddlewareRef>,
    pub(crate) groups: Vec<usize>,
}

impl Route {
    pub fn set_name(&mut self, name: impl Into<String>) -> &mut Self {
        self.name = Some(name.into());
        self
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    pub fn set_pattern(&mut self, pattern: impl Into<String>) -> &mut Self {
        self.pattern = pattern.into();
        self
    }

    pub fn methods(&self) -> &[String] {
        &self.methods
    }

    /// `route0`, `route1`, …
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    /// A default argument; matched values override it.
    pub fn set_argument(&mut self, name: &str, value: &str) -> &mut Self {
        self.arguments.set(name, value);
        self
    }

    pub fn set_arguments(&mut self, arguments: &[(&str, &str)]) -> &mut Self {
        self.arguments = RouteArgs::from_pairs(arguments);
        self
    }

    pub fn argument(&self, name: &str) -> Option<&str> {
        self.arguments.get(name)
    }

    pub fn arguments(&self) -> &RouteArgs {
        &self.arguments
    }

    /// Replaces the handler (`setCallable`).
    pub fn set_handler<H: Handler<T>, T>(&mut self, handler: H) -> &mut Self {
        self.handler = boxed(handler);
        self
    }

    /// Route middleware (LIFO).
    pub fn add<M: Middleware>(&mut self, middleware: M) -> &mut Self {
        self.middleware.push(Arc::new(middleware));
        self
    }

    /// Route middleware resolved from the container on use.
    pub fn add_deferred<M: Middleware + FromContainer>(&mut self) -> &mut Self {
        self.add(Deferred::<M>::new())
    }
}

/// A route group (Slim `RouteGroup`): a pattern prefix and middleware for all its routes.
pub struct RouteGroup {
    pub(crate) pattern: String,
    pub(crate) middleware: Vec<MiddlewareRef>,
}

impl RouteGroup {
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Group middleware (LIFO, wraps the routes' own middleware).
    pub fn add<M: Middleware>(&mut self, middleware: M) -> &mut Self {
        self.middleware.push(Arc::new(middleware));
        self
    }

    pub fn add_deferred<M: Middleware + FromContainer>(&mut self) -> &mut Self {
        self.add(Deferred::<M>::new())
    }
}

/// All routes and groups (Slim `RouteCollector`).
#[derive(Default)]
pub struct RouteCollector {
    pub(crate) routes: Vec<Option<Route>>,
    pub(crate) groups: Vec<RouteGroup>,
    group_stack: Vec<usize>,
    pub(crate) base_path: String,
}

impl RouteCollector {
    pub fn map<H: Handler<T>, T>(&mut self, methods: &[&str], pattern: &str, handler: H) -> &mut Route {
        let id = self.routes.len();
        self.routes.push(Some(Route {
            methods: methods.iter().map(|m| m.to_string()).collect(),
            pattern: pattern.to_string(),
            handler: boxed(handler),
            name: None,
            identifier: format!("route{id}"),
            arguments: RouteArgs::default(),
            middleware: Vec::new(),
            groups: self.group_stack.clone(),
        }));
        self.routes[id].as_mut().unwrap()
    }

    /// Registers a group and collects its routes right away.
    pub fn group(&mut self, pattern: &str, f: impl FnOnce(&mut RouteCollectorProxy<'_>)) -> &mut RouteGroup {
        let id = self.groups.len();
        self.groups.push(RouteGroup { pattern: pattern.to_string(), middleware: Vec::new() });
        self.group_stack.push(id);
        f(&mut RouteCollectorProxy { collector: self, prefix: pattern.to_string() });
        self.group_stack.pop();
        &mut self.groups[id]
    }

    /// All routes in registration order.
    pub fn routes(&self) -> impl Iterator<Item = &Route> {
        self.routes.iter().flatten()
    }

    /// The first route registered with `name` (`getNamedRoute`).
    pub fn named_route(&self, name: &str) -> crate::Result<&Route> {
        self.routes()
            .find(|r| r.name.as_deref() == Some(name))
            .ok_or_else(|| crate::Error::msg(format!("Named route does not exist for name: {name}")))
    }

    pub fn named_route_mut(&mut self, name: &str) -> crate::Result<&mut Route> {
        self.routes
            .iter_mut()
            .flatten()
            .find(|r| r.name.as_deref() == Some(name))
            .ok_or_else(|| crate::Error::msg(format!("Named route does not exist for name: {name}")))
    }

    /// Removes the first route with `name`. Identifiers are not reused.
    pub fn remove_named_route(&mut self, name: &str) -> crate::Result<()> {
        let pos = self
            .routes
            .iter()
            .position(|r| r.as_ref().is_some_and(|r| r.name.as_deref() == Some(name)))
            .ok_or_else(|| crate::Error::msg(format!("Named route does not exist for name: {name}")))?;
        self.routes[pos] = None;
        Ok(())
    }

    /// A route by identifier (`lookupRoute`).
    pub fn lookup_route(&self, identifier: &str) -> crate::Result<&Route> {
        self.routes()
            .find(|r| r.identifier == identifier)
            .ok_or_else(|| crate::Error::msg("Route not found, looks like your route cache is stale."))
    }
}

/// Route registration methods shared by `App` and groups (Slim `RouteCollectorProxy`).
pub trait Routes {
    /// Registers a route for the given methods. Methods are used as-is; `"*"` matches any method.
    fn map<H: Handler<T>, T>(&mut self, methods: &[&str], pattern: &str, handler: H) -> &mut Route;

    /// A group: `prefix` is prepended to every route registered inside `f`.
    fn group(&mut self, prefix: &str, f: impl FnOnce(&mut RouteCollectorProxy<'_>)) -> &mut RouteGroup;

    fn get<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["GET"], pattern, handler)
    }
    fn post<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["POST"], pattern, handler)
    }
    fn put<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["PUT"], pattern, handler)
    }
    fn patch<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["PATCH"], pattern, handler)
    }
    fn delete<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["DELETE"], pattern, handler)
    }
    fn options<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["OPTIONS"], pattern, handler)
    }
    /// The HTTP `QUERY` method (Slim 4.16).
    fn query<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["QUERY"], pattern, handler)
    }
    /// GET, POST, PUT, PATCH, DELETE and OPTIONS.
    fn any<H: Handler<T>, T>(&mut self, pattern: &str, handler: H) -> &mut Route {
        self.map(&["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"], pattern, handler)
    }
    /// A GET route answering with `Location: to` and `status` (Slim's default is 302).
    fn redirect(&mut self, from: &str, to: &str, status: u16) -> &mut Route {
        let to = to.to_string();
        self.get(from, move |res: Response| {
            let to = to.clone();
            async move { res.with_status(status).with_header("Location", &to) }
        })
    }
}

impl Routes for RouteCollector {
    fn map<H: Handler<T>, T>(&mut self, methods: &[&str], pattern: &str, handler: H) -> &mut Route {
        RouteCollector::map(self, methods, pattern, handler)
    }
    fn group(&mut self, prefix: &str, f: impl FnOnce(&mut RouteCollectorProxy<'_>)) -> &mut RouteGroup {
        RouteCollector::group(self, prefix, f)
    }
}

/// The object passed to a group closure; prefixes patterns with the group pattern.
pub struct RouteCollectorProxy<'a> {
    collector: &'a mut RouteCollector,
    prefix: String,
}

impl RouteCollectorProxy<'_> {
    /// The combined group prefix.
    pub fn group_pattern(&self) -> &str {
        &self.prefix
    }
}

impl Routes for RouteCollectorProxy<'_> {
    fn map<H: Handler<T>, T>(&mut self, methods: &[&str], pattern: &str, handler: H) -> &mut Route {
        let pattern = format!("{}{pattern}", self.prefix);
        self.collector.map(methods, &pattern, handler)
    }
    fn group(&mut self, prefix: &str, f: impl FnOnce(&mut RouteCollectorProxy<'_>)) -> &mut RouteGroup {
        let prefix = format!("{}{prefix}", self.prefix);
        self.collector.group(&prefix, f)
    }
}
