use super::{Middleware, Next};
use crate::error::Result;
use crate::http::{Request, Response};
use crate::routing::RouterState;
use std::sync::Arc;

/// Routes the request so inner middleware can see the route (Slim `RoutingMiddleware`).
/// Added with `App::add_routing_middleware`.
pub struct RoutingMiddleware {
    pub(crate) state: Arc<RouterState>,
}

impl Middleware for RoutingMiddleware {
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        next.handle(self.state.perform_routing(req)?).await
    }
}
