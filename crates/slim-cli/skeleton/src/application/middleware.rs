use slim::prelude::*;
use std::collections::HashMap;

/// Session data, as a request attribute named `session`.
pub type Session = HashMap<String, String>;

/// Starts a (here: empty, in-memory) session for authenticated requests
/// (Slim-Skeleton's `SessionMiddleware`). Replace with a real session store.
pub struct SessionMiddleware;

impl Middleware for SessionMiddleware {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        let req = if req.has_header("Authorization") { req.with_attribute("session", Session::new()) } else { req };
        next.handle(req).await
    }
}
