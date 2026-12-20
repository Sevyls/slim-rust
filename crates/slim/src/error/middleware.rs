use super::{DefaultErrorHandler, Error, ErrorContext, ErrorHandler, Result};
use crate::http::{Request, Response};
use crate::middleware::{Middleware, Next};
use futures_util::FutureExt;
use std::error::Error as StdError;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

/// Which errors a handler registered with [`ErrorMiddleware::set_error_handler`] receives.
/// This replaces PHP's exception class names.
#[derive(Clone, Copy)]
pub enum ErrorMatch {
    /// An [`HttpError`](crate::HttpError) with this status (`HttpNotFoundException::class` is `status(404)`).
    Status(u16),
    /// A specific error type.
    Type(fn(&Error) -> bool),
    /// Any [`HttpError`](crate::HttpError) (`HttpException::class` with `handleSubclasses`). Checked after exact matches.
    AnyHttp,
}

impl ErrorMatch {
    pub fn status(status: u16) -> Self {
        Self::Status(status)
    }

    pub fn of<E: StdError + 'static>() -> Self {
        Self::Type(|e| e.is::<E>())
    }

    pub fn any_http() -> Self {
        Self::AnyHttp
    }

    fn matches_exactly(&self, e: &Error) -> bool {
        match self {
            Self::Status(s) => e.http().is_some_and(|h| h.status().as_u16() == *s),
            Self::Type(f) => f(e),
            Self::AnyHttp => false,
        }
    }
}

/// Catches errors and panics from the inner pipeline and turns them into responses
/// (Slim `ErrorMiddleware`). Add it last so it is the outermost middleware.
#[derive(Clone)]
pub struct ErrorMiddleware {
    display_error_details: bool,
    log_errors: bool,
    log_error_details: bool,
    handlers: Vec<(ErrorMatch, Arc<dyn ErrorHandler>)>,
    default_handler: Option<Arc<dyn ErrorHandler>>,
    builtin: DefaultErrorHandler,
}

impl ErrorMiddleware {
    pub fn new(display_error_details: bool, log_errors: bool, log_error_details: bool) -> Self {
        Self {
            display_error_details,
            log_errors,
            log_error_details,
            handlers: Vec::new(),
            default_handler: None,
            builtin: DefaultErrorHandler::default(),
        }
    }

    /// Routes matching errors to `handler`.
    pub fn set_error_handler(&mut self, matches: &[ErrorMatch], handler: impl ErrorHandler) -> &mut Self {
        let handler: Arc<dyn ErrorHandler> = Arc::new(handler);
        for m in matches {
            self.handlers.push((*m, handler.clone()));
        }
        self
    }

    /// Replaces Slim's default error handler.
    pub fn set_default_error_handler(&mut self, handler: impl ErrorHandler) -> &mut Self {
        self.default_handler = Some(Arc::new(handler));
        self
    }

    /// The built-in default handler, to configure renderers or force a content type
    /// (`$errorMiddleware->getDefaultErrorHandler()`).
    pub fn default_error_handler(&mut self) -> &mut DefaultErrorHandler {
        &mut self.builtin
    }

    /// Lookup: exact matches (status / type), then [`ErrorMatch::AnyHttp`], then the default.
    pub fn error_handler(&self, e: &Error) -> &dyn ErrorHandler {
        let exact = self.handlers.iter().find(|(m, _)| m.matches_exactly(e));
        let any_http = || self.handlers.iter().find(|(m, _)| matches!(m, ErrorMatch::AnyHttp) && e.http().is_some());
        match exact.or_else(any_http) {
            Some((_, h)) => h.as_ref(),
            None => self.default_handler.as_deref().unwrap_or(&self.builtin),
        }
    }
}

impl Middleware for ErrorMiddleware {
    async fn process(&self, req: Request, next: Next) -> Result<Response> {
        let method = req.method().clone();
        let uri = req.uri().clone();
        let headers = req.headers().clone();
        let factory = req.app_context().map(|c| c.response_factory.clone());
        let outcome = AssertUnwindSafe(async move { next.handle(req).await }).catch_unwind().await;
        let error = match outcome {
            Ok(Ok(res)) => return Ok(res),
            Ok(Err(e)) => e,
            Err(panic) => Error::from_panic(panic),
        };
        let cx = ErrorContext {
            method: &method,
            uri: &uri,
            headers: &headers,
            error: &error,
            display_error_details: self.display_error_details,
            log_errors: self.log_errors,
            log_error_details: self.log_error_details,
            response_factory: factory.as_ref(),
        };
        Ok(self.error_handler(&error).handle(&cx))
    }
}
