//! Errors: the [`Error`] type returned by handlers and middleware, and [`HttpError`] for
//! Slim-style HTTP status errors. [`ErrorMatch`] replaces PHP's exception subclass matching.
//!
//! See the [error handling chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/ERRORS.md)
//! for middleware setup, status errors, custom handlers, renderers, and logging. Middleware
//! ordering is covered in the [middleware chapter](https://github.com/Sevyls/slim-rust/blob/main/docs/MIDDLEWARE.md).

mod handler;
mod middleware;
pub mod renderers;

pub use handler::{DefaultErrorHandler, ErrorContext, ErrorHandler, ErrorRenderer};
pub use middleware::{ErrorMatch, ErrorMiddleware};

use http::StatusCode;
use std::any::Any;
use std::backtrace::Backtrace;
use std::error::Error as StdError;
use std::fmt;
use std::panic::Location;
use std::sync::Arc;

/// `Result` with [`Error`] as the default error type.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Boxed error trait object.
pub type BoxError = Box<dyn StdError + Send + Sync + 'static>;

/// The framework error: any `std::error::Error`, plus where it was created and a backtrace
/// (the PHP exception's file, line and trace).
///
/// `?` converts any error into it and records the location of the `?`.
pub struct Error {
    inner: BoxError,
    type_name: &'static str,
    location: &'static Location<'static>,
    backtrace: Backtrace,
}

impl Error {
    /// Wraps an error value.
    #[track_caller]
    pub fn new<E: StdError + Send + Sync + 'static>(error: E) -> Self {
        Self::with_type(Box::new(error), std::any::type_name::<E>())
    }

    /// A [`RuntimeError`] with the given message (PHP's `RuntimeException`).
    #[track_caller]
    pub fn msg(message: impl fmt::Display) -> Self {
        Self::new(RuntimeError(message.to_string()))
    }

    /// Wraps an already boxed error. A boxed [`HttpError`] is unboxed so it keeps its status.
    #[track_caller]
    pub fn from_boxed_error(inner: BoxError) -> Self {
        match inner.downcast::<HttpError>() {
            Ok(http) => Self::new(*http),
            Err(other) => Self::with_type(other, "Box<dyn Error>"),
        }
    }

    #[track_caller]
    fn with_type(inner: BoxError, type_name: &'static str) -> Self {
        Self { inner, type_name, location: Location::caller(), backtrace: Backtrace::capture() }
    }

    /// Builds an error from a caught panic payload.
    #[track_caller]
    pub fn from_panic(payload: Box<dyn Any + Send>) -> Self {
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".to_string());
        Self::with_type(Box::new(RuntimeError(message)), "panic")
    }

    /// The wrapped error.
    pub fn inner(&self) -> &(dyn StdError + Send + Sync + 'static) {
        &*self.inner
    }

    /// Unwraps the boxed error.
    pub fn into_inner(self) -> BoxError {
        self.inner
    }

    /// The Rust type name of the wrapped error (`panic` for caught panics).
    pub fn type_name(&self) -> &'static str {
        self.type_name
    }

    /// Where the error was created (`file:line`).
    pub fn location(&self) -> &'static Location<'static> {
        self.location
    }

    /// Captured backtrace (empty unless `RUST_BACKTRACE` is set).
    pub fn backtrace(&self) -> &Backtrace {
        &self.backtrace
    }

    /// Whether the wrapped error is of type `T`.
    pub fn is<T: StdError + 'static>(&self) -> bool {
        self.inner.is::<T>()
    }

    /// Downcasts the wrapped error.
    pub fn downcast_ref<T: StdError + 'static>(&self) -> Option<&T> {
        self.inner.downcast_ref::<T>()
    }

    /// The wrapped [`HttpError`], if any.
    pub fn http(&self) -> Option<&HttpError> {
        self.downcast_ref::<HttpError>()
    }

    /// HTTP status: the [`HttpError`]'s status, otherwise 500.
    pub fn status(&self) -> StatusCode {
        self.http().map_or(StatusCode::INTERNAL_SERVER_ERROR, |e| e.status())
    }
}

impl<E: StdError + Send + Sync + 'static> From<E> for Error {
    #[track_caller]
    fn from(error: E) -> Self {
        Self::new(error)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} at {}", self.type_name, self.inner, self.location)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.inner, f)
    }
}

/// A plain error message, the counterpart of PHP's `RuntimeException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError(pub String);

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl StdError for RuntimeError {}

/// An HTTP error with status, message, title and description: Slim's `HttpException`
/// and its specialized subclasses in one type.
#[derive(Debug, Clone)]
pub struct HttpError {
    status: StatusCode,
    message: String,
    title: String,
    description: String,
    allowed_methods: Vec<String>,
    source: Option<Arc<dyn StdError + Send + Sync + 'static>>,
}

macro_rules! specialized {
    ($($fn:ident $code:literal $msg:literal $title:literal $desc:literal;)*) => {
        $(
            #[doc = concat!("`", $title, "` (Slim's specialized HttpException).")]
            pub fn $fn() -> Self {
                Self::specialized($code, $msg, $title, $desc)
            }
        )*
    };
}

impl HttpError {
    /// A plain HTTP error with an empty title and description (Slim's base `HttpException`).
    pub fn new(status: impl TryInto<StatusCode>, message: impl Into<String>) -> Self {
        Self {
            status: status.try_into().unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message: message.into(),
            title: String::new(),
            description: String::new(),
            allowed_methods: Vec::new(),
            source: None,
        }
    }

    fn specialized(code: u16, message: &str, title: &str, description: &str) -> Self {
        let mut e = Self::new(code, message);
        e.title = title.into();
        e.description = description.into();
        e
    }

    specialized! {
        bad_request 400 "Bad request." "400 Bad Request" "The server cannot or will not process the request due to an apparent client error.";
        unauthorized 401 "Unauthorized." "401 Unauthorized" "The request requires valid user authentication.";
        forbidden 403 "Forbidden." "403 Forbidden" "You are not permitted to perform the requested operation.";
        not_found 404 "Not found." "404 Not Found" "The requested resource could not be found. Please verify the URI and try again.";
        gone 410 "Gone." "410 Gone" "The target resource is no longer available at the origin server.";
        payload_too_large 413 "Payload too large." "413 Payload Too Large" "The request is larger than the server is willing or able to process.";
        too_many_requests 429 "Too many requests." "429 Too Many Requests" "The client application has surpassed its rate limit, or number of requests they can send in a given period of time.";
        internal_server_error 500 "Internal server error." "500 Internal Server Error" "Unexpected condition encountered preventing server from fulfilling request.";
        not_implemented 501 "Not implemented." "501 Not Implemented" "The server does not support the functionality required to fulfill the request.";
    }

    /// `405 Method Not Allowed` listing the allowed methods.
    pub fn method_not_allowed<S: Into<String>>(allowed: impl IntoIterator<Item = S>) -> Self {
        let mut e = Self::specialized(
            405,
            "Method not allowed.",
            "405 Method Not Allowed",
            "The request method is not supported for the requested resource.",
        );
        e.set_allowed_methods(allowed);
        e
    }

    /// Replaces the message and keeps title and description.
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = message.into();
        self
    }

    /// Attaches the underlying cause (PHP's `$previous`).
    pub fn with_source<E: StdError + Send + Sync + 'static>(mut self, source: E) -> Self {
        self.source = Some(Arc::new(source));
        self
    }

    /// Sets the allowed methods and the message `Method not allowed. Must be one of: …`.
    pub fn set_allowed_methods<S: Into<String>>(&mut self, methods: impl IntoIterator<Item = S>) -> &mut Self {
        self.allowed_methods = methods.into_iter().map(Into::into).collect();
        self.message = format!("Method not allowed. Must be one of: {}", self.allowed_methods.join(", "));
        self
    }

    pub fn set_title(&mut self, title: impl Into<String>) -> &mut Self {
        self.title = title.into();
        self
    }

    pub fn set_description(&mut self, description: impl Into<String>) -> &mut Self {
        self.description = description.into();
        self
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn allowed_methods(&self) -> &[String] {
        &self.allowed_methods
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl StdError for HttpError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.source.as_deref().map(|e| e as &(dyn StdError + 'static))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specialized_errors_match_slim() {
        // SPEC: HE-1
        let e = HttpError::not_found();
        assert_eq!((e.status().as_u16(), e.message(), e.title()), (404, "Not found.", "404 Not Found"));
        let e = HttpError::bad_request().with_message("Custom");
        assert_eq!((e.message(), e.title()), ("Custom", "400 Bad Request"));
        let e = HttpError::method_not_allowed(["GET", "POST"]);
        assert_eq!(e.message(), "Method not allowed. Must be one of: GET, POST");
        assert_eq!(e.allowed_methods(), ["GET", "POST"]);
        let e = HttpError::new(418, "teapot");
        assert_eq!((e.title(), e.description()), ("", ""));
        for (e, code) in [
            (HttpError::unauthorized(), 401),
            (HttpError::forbidden(), 403),
            (HttpError::gone(), 410),
            (HttpError::too_many_requests(), 429),
            (HttpError::internal_server_error(), 500),
            (HttpError::not_implemented(), 501),
        ] {
            assert_eq!(e.status().as_u16(), code);
            assert!(e.title().starts_with(&code.to_string()));
        }
    }

    #[test]
    fn question_mark_records_location() {
        // SPEC: REN-6
        fn fails() -> Result<()> {
            Err(HttpError::forbidden())?;
            Ok(())
        }
        let line = line!() - 3;
        let e = fails().unwrap_err();
        assert_eq!(e.location().line(), line);
        assert_eq!(e.status(), StatusCode::FORBIDDEN);
        assert_eq!(e.type_name(), "slim::error::HttpError");
        assert_eq!(Error::msg("x").type_name(), "slim::error::RuntimeError");
    }
}
