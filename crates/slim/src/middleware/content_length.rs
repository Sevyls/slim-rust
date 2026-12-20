use super::{Middleware, Next};
use crate::error::Result;
use crate::http::{Request, Response};

/// Sets `Content-Length` when the body size is known and the header is missing
/// (Slim `ContentLengthMiddleware`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ContentLengthMiddleware;

impl Middleware for ContentLengthMiddleware {
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        let res = next.handle(req).await?;
        match res.body().size() {
            Some(size) if !res.has_header("Content-Length") => Ok(res.with_header("Content-Length", &size.to_string())),
            _ => Ok(res),
        }
    }
}
