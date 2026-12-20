use super::{Error, renderers};
use crate::http::Response;
use crate::routing::ResponseFactory;
use http::{HeaderMap, Method, StatusCode, Uri};
use std::sync::Arc;

/// An error renderer: `(error, display_error_details) -> body` (Slim `ErrorRendererInterface`).
pub type ErrorRenderer = Arc<dyn Fn(&Error, bool) -> String + Send + Sync>;

/// What an error handler gets: a snapshot of the request, the error and the error-middleware flags.
pub struct ErrorContext<'a> {
    pub method: &'a Method,
    pub uri: &'a Uri,
    pub headers: &'a HeaderMap,
    pub error: &'a Error,
    pub display_error_details: bool,
    pub log_errors: bool,
    pub log_error_details: bool,
    pub(crate) response_factory: Option<&'a ResponseFactory>,
}

impl ErrorContext<'_> {
    /// A response from the app's response factory.
    pub fn create_response(&self, status: StatusCode) -> Response {
        match self.response_factory {
            Some(f) => f(status),
            None => Response::new().with_status(status),
        }
    }
}

/// Turns an error into a response (Slim `ErrorHandlerInterface`). Closures
/// `|cx: &ErrorContext| -> Response` implement it.
pub trait ErrorHandler: Send + Sync + 'static {
    fn handle(&self, cx: &ErrorContext<'_>) -> Response;
}

impl<F: Fn(&ErrorContext<'_>) -> Response + Send + Sync + 'static> ErrorHandler for F {
    fn handle(&self, cx: &ErrorContext<'_>) -> Response {
        self(cx)
    }
}

/// Slim's default `ErrorHandler`: status mapping, content negotiation, rendering and logging.
#[derive(Clone)]
pub struct DefaultErrorHandler {
    renderers: Vec<(String, ErrorRenderer)>,
    default_content_type: String,
    default_renderer: ErrorRenderer,
    log_renderer: ErrorRenderer,
    log_renderer_is_plain_text: bool,
    forced_content_type: Option<String>,
}

impl Default for DefaultErrorHandler {
    fn default() -> Self {
        let html: ErrorRenderer = Arc::new(renderers::html);
        let xml: ErrorRenderer = Arc::new(renderers::xml);
        Self {
            renderers: vec![
                ("application/json".into(), Arc::new(renderers::json)),
                ("application/xml".into(), xml.clone()),
                ("text/xml".into(), xml),
                ("text/html".into(), html.clone()),
                ("text/plain".into(), Arc::new(renderers::plain_text)),
            ],
            default_content_type: "text/html".into(),
            default_renderer: html,
            log_renderer: Arc::new(renderers::plain_text),
            log_renderer_is_plain_text: true,
            forced_content_type: None,
        }
    }
}

impl DefaultErrorHandler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces the renderer for a content type.
    pub fn register_error_renderer(
        &mut self,
        content_type: &str,
        renderer: impl Fn(&Error, bool) -> String + Send + Sync + 'static,
    ) -> &mut Self {
        let renderer: ErrorRenderer = Arc::new(renderer);
        match self.renderers.iter_mut().find(|(ct, _)| ct == content_type) {
            Some(slot) => slot.1 = renderer,
            None => self.renderers.push((content_type.into(), renderer)),
        }
        self
    }

    /// Sets the fallback content type and renderer.
    pub fn set_default_error_renderer(
        &mut self,
        content_type: &str,
        renderer: impl Fn(&Error, bool) -> String + Send + Sync + 'static,
    ) -> &mut Self {
        self.default_content_type = content_type.into();
        self.default_renderer = Arc::new(renderer);
        self
    }

    /// Sets the renderer used for log output.
    pub fn set_log_error_renderer(&mut self, renderer: impl Fn(&Error, bool) -> String + Send + Sync + 'static) -> &mut Self {
        self.log_renderer = Arc::new(renderer);
        self.log_renderer_is_plain_text = false;
        self
    }

    /// Always respond with this content type (`None` restores negotiation).
    pub fn force_content_type(&mut self, content_type: Option<&str>) -> &mut Self {
        self.forced_content_type = content_type.map(Into::into);
        self
    }

    fn is_registered(&self, content_type: &str) -> bool {
        self.renderers.iter().any(|(ct, _)| ct == content_type)
    }

    /// Slim's `determineContentType` (entries are trimmed, q-values ignored).
    pub fn determine_content_type(&self, accept: &str) -> Option<String> {
        let selected: Vec<&str> = accept.split(',').map(str::trim).filter(|t| self.is_registered(t)).collect();
        match selected.as_slice() {
            ["text/plain", second, ..] => return Some(second.to_string()),
            [first, ..] => return Some(first.to_string()),
            [] => {}
        }
        let suffix = regex_suffix(accept)?;
        let ct = format!("application/{suffix}");
        self.is_registered(&ct).then_some(ct)
    }

    fn status(cx: &ErrorContext<'_>) -> StatusCode {
        if cx.method.as_str() == "OPTIONS" { StatusCode::OK } else { cx.error.status() }
    }

    fn write_to_error_log(&self, cx: &ErrorContext<'_>) {
        let mut text = (self.log_renderer)(cx.error, cx.log_error_details);
        if self.log_renderer_is_plain_text && !cx.display_error_details {
            text.push_str(
                "\nTips: To display error details in HTTP response set \"displayErrorDetails\" to true in the ErrorHandler constructor.",
            );
        }
        tracing::error!("{text}");
    }
}

/// `\+(json|xml)` anywhere in the Accept header.
fn regex_suffix(accept: &str) -> Option<&'static str> {
    if accept.contains("+json") {
        Some("json")
    } else if accept.contains("+xml") {
        Some("xml")
    } else {
        None
    }
}

impl ErrorHandler for DefaultErrorHandler {
    fn handle(&self, cx: &ErrorContext<'_>) -> Response {
        let status = Self::status(cx);
        let content_type = self.forced_content_type.clone().or_else(|| {
            let accept = cx.headers.get_all(http::header::ACCEPT).iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
            self.determine_content_type(&accept)
        });
        if cx.log_errors {
            self.write_to_error_log(cx);
        }
        let registered = content_type.as_deref().and_then(|ct| self.renderers.iter().find(|(c, _)| c == ct));
        let (content_type, renderer) = match registered {
            Some((ct, r)) => (ct.as_str(), r),
            None => (self.default_content_type.as_str(), &self.default_renderer),
        };
        let mut res = cx.create_response(status).with_header("Content-Type", content_type);
        if let Some(http) = cx.error.http().filter(|h| h.status() == StatusCode::METHOD_NOT_ALLOWED) {
            res = res.with_header("Allow", &http.allowed_methods().join(", "));
        }
        res.write(renderer(cx.error, cx.display_error_details));
        res
    }
}
