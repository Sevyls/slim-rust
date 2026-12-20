use super::{Middleware, Next};
use crate::error::{HttpError, Result};
use crate::http::{Request, Response};
use http::Method;
use serde_json::Value;

/// Overrides the method from `X-Http-Method-Override`, or from a `_METHOD` body param on POST
/// (Slim `MethodOverrideMiddleware`). Add it before `BodyParsingMiddleware` so it runs inside it.
#[derive(Clone, Copy, Debug, Default)]
pub struct MethodOverrideMiddleware;

impl Middleware for MethodOverrideMiddleware {
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        let header = req.header_line("X-Http-Method-Override");
        let method = if !header.is_empty() {
            Some(header)
        } else if req.method().as_str().eq_ignore_ascii_case("POST") {
            match req.parsed_body_param("_METHOD") {
                Some(Value::String(m)) if !m.is_empty() => Some(m.clone()),
                _ => None,
            }
        } else {
            None
        };
        let req = match method {
            Some(m) => {
                let m = Method::from_bytes(m.as_bytes())
                    .map_err(|_| HttpError::bad_request().with_message(format!("Invalid method override: {m}")))?;
                req.with_method(m)
            }
            None => req,
        };
        next.handle(req).await
    }
}
