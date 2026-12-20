use super::{Attributes, Body, DEFAULT_BODY_LIMIT, UploadedFile, header_name, header_value, header_values};
use crate::app::AppContext;
use crate::container::Container;
use crate::error::Result;
use crate::php;
use crate::routing::RouteParser;
use http::{HeaderMap, Method, Uri, Version};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

/// The server request (PSR-7 `ServerRequestInterface` plus the Slim-Http decorator helpers).
///
/// `with_*` methods consume the request and return the changed one, which gives the same
/// guarantees as PSR-7 immutability without copying.
#[derive(Debug)]
pub struct Request {
    pub(crate) head: http::request::Parts,
    pub(crate) body: Body,
    attributes: Attributes,
    parsed_body: Option<Value>,
    query_params: Value,
    cookie_params: HashMap<String, String>,
    uploaded_files: Vec<UploadedFile>,
    remote_addr: Option<SocketAddr>,
}

impl Default for Request {
    fn default() -> Self {
        Self::new(Method::GET, "/")
    }
}

impl<B: Into<Body>> From<http::Request<B>> for Request {
    fn from(req: http::Request<B>) -> Self {
        let (mut head, body) = req.into_parts();
        if let Some(x) = head.extensions.remove::<Extras>() {
            return Self {
                head,
                body: body.into(),
                attributes: x.attributes,
                parsed_body: x.parsed_body,
                query_params: x.query_params,
                cookie_params: x.cookie_params,
                uploaded_files: x.uploaded_files,
                remote_addr: x.remote_addr,
            };
        }
        let query_params = php::parse_str(head.uri.query().unwrap_or(""));
        let cookie_params = parse_cookies(&head.headers);
        Self {
            head,
            body: body.into(),
            attributes: Attributes::default(),
            parsed_body: None,
            query_params,
            cookie_params,
            uploaded_files: Vec::new(),
            remote_addr: None,
        }
    }
}

/// Request state that `http::Request` has no field for; carried in extensions by
/// [`Request::into_http`] so it survives a round trip through tower middleware.
#[derive(Clone)]
struct Extras {
    attributes: Attributes,
    parsed_body: Option<Value>,
    query_params: Value,
    cookie_params: HashMap<String, String>,
    uploaded_files: Vec<UploadedFile>,
    remote_addr: Option<SocketAddr>,
}

macro_rules! method_ctor {
    ($($fn:ident $m:ident),*) => {$(
        #[doc = concat!("A `", stringify!($m), "` request (handy in tests).")]
        pub fn $fn(uri: &str) -> Self {
            Self::new(Method::$m, uri)
        }
    )*};
}

macro_rules! method_is {
    ($($fn:ident $m:literal),*) => {$(
        #[doc = concat!("`is_method(\"", $m, "\")`.")]
        pub fn $fn(&self) -> bool {
            self.is_method($m)
        }
    )*};
}

impl Request {
    /// Creates a request. Accepts standard and custom methods (`"PURGE"`, `"*"`).
    ///
    /// # Panics
    /// On an invalid URI or method token.
    pub fn new(method: impl AsRef<str>, uri: &str) -> Self {
        let method = Method::from_bytes(method.as_ref().as_bytes()).expect("invalid method");
        let mut req = http::Request::new(Body::empty());
        *req.method_mut() = method;
        *req.uri_mut() = uri.parse().expect("invalid uri");
        req.into()
    }

    method_ctor!(get GET, post POST, put PUT, patch PATCH, delete DELETE, head HEAD, options OPTIONS);

    /// Converts into an `http::Request`. Attributes, parsed body etc. travel in the extensions
    /// and are restored by `Request::from`.
    pub fn into_http(self) -> http::Request<Body> {
        let mut req = http::Request::from_parts(self.head, self.body);
        req.extensions_mut().insert(Extras {
            attributes: self.attributes,
            parsed_body: self.parsed_body,
            query_params: self.query_params,
            cookie_params: self.cookie_params,
            uploaded_files: self.uploaded_files,
            remote_addr: self.remote_addr,
        });
        req
    }

    // --- Request line -------------------------------------------------------------------

    pub fn method(&self) -> &Method {
        &self.head.method
    }

    pub fn with_method(mut self, method: Method) -> Self {
        self.head.method = method;
        self
    }

    pub fn uri(&self) -> &Uri {
        &self.head.uri
    }

    /// Replaces the URI. Like PSR-7, query params are not re-parsed.
    pub fn with_uri(mut self, uri: Uri) -> Self {
        self.head.uri = uri;
        self
    }

    /// Path and query (`getRequestTarget`).
    pub fn request_target(&self) -> &str {
        self.head.uri.path_and_query().map_or("/", |p| p.as_str())
    }

    pub fn version(&self) -> Version {
        self.head.version
    }

    pub fn protocol_version(&self) -> &'static str {
        super::protocol_version(self.head.version)
    }

    // --- Headers -------------------------------------------------------------------------

    pub fn headers(&self) -> &HeaderMap {
        &self.head.headers
    }

    pub fn headers_mut(&mut self) -> &mut HeaderMap {
        &mut self.head.headers
    }

    /// All values of a header (`getHeader`).
    pub fn header(&self, name: &str) -> Vec<&str> {
        header_values(&self.head.headers, name)
    }

    /// Values joined with `", "` (`getHeaderLine`).
    pub fn header_line(&self, name: &str) -> String {
        self.header(name).join(", ")
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.head.headers.contains_key(name)
    }

    /// Replaces a header. Panics on an invalid name or value, like PSR-7 throws.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.head.headers.insert(header_name(name), header_value(value));
        if name.eq_ignore_ascii_case("cookie") {
            self.cookie_params = parse_cookies(&self.head.headers);
        }
        self
    }

    pub fn with_added_header(mut self, name: &str, value: &str) -> Self {
        self.head.headers.append(header_name(name), header_value(value));
        self
    }

    pub fn without_header(mut self, name: &str) -> Self {
        self.head.headers.remove(name);
        self
    }

    // --- Body ----------------------------------------------------------------------------

    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn body_mut(&mut self) -> &mut Body {
        &mut self.body
    }

    pub fn with_body(mut self, body: impl Into<Body>) -> Self {
        self.body = body.into();
        self
    }

    /// Buffers the body (up to 8 MiB, else 413) and returns its bytes.
    pub async fn body_bytes(&mut self) -> Result<&[u8]> {
        self.body.collect(DEFAULT_BODY_LIMIT).await
    }

    // --- Attributes ----------------------------------------------------------------------

    /// A typed attribute (`getAttribute`). Route arguments are `String` attributes.
    pub fn attribute<T: 'static>(&self, name: &str) -> Option<&T> {
        self.attributes.get(name)
    }

    pub fn with_attribute<T: Send + Sync + 'static>(mut self, name: &str, value: T) -> Self {
        self.attributes.insert(name, value);
        self
    }

    pub fn without_attribute(mut self, name: &str) -> Self {
        self.attributes.remove(name);
        self
    }

    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }

    pub fn attributes_mut(&mut self) -> &mut Attributes {
        &mut self.attributes
    }

    /// Typed extensions (`http::Extensions`), shared with tower middleware.
    pub fn extensions(&self) -> &http::Extensions {
        &self.head.extensions
    }

    pub fn extensions_mut(&mut self) -> &mut http::Extensions {
        &mut self.head.extensions
    }

    // --- Parsed body, query, cookies, files ------------------------------------------------

    /// `getParsedBody` (filled by `BodyParsingMiddleware`).
    pub fn parsed_body(&self) -> Option<&Value> {
        self.parsed_body.as_ref()
    }

    pub fn with_parsed_body(mut self, data: Option<Value>) -> Self {
        self.parsed_body = data;
        self
    }

    /// One parsed-body field (`getParsedBodyParam`).
    pub fn parsed_body_param(&self, key: &str) -> Option<&Value> {
        self.parsed_body.as_ref()?.get(key)
    }

    /// Query params, parsed like PHP `$_GET` (an object).
    pub fn query_params(&self) -> &Value {
        &self.query_params
    }

    pub fn with_query_params(mut self, query: Value) -> Self {
        self.query_params = query;
        self
    }

    pub fn query_param(&self, key: &str) -> Option<&Value> {
        self.query_params.get(key)
    }

    /// Body param first, then query param (`getParam`).
    pub fn param(&self, key: &str) -> Option<&Value> {
        self.parsed_body_param(key).or_else(|| self.query_param(key))
    }

    /// Query params merged with body params; body wins (`getParams`).
    pub fn params(&self) -> Value {
        let mut out: Map<String, Value> = self.query_params.as_object().cloned().unwrap_or_default();
        if let Some(Value::Object(body)) = &self.parsed_body {
            out.extend(body.clone());
        }
        Value::Object(out)
    }

    pub fn cookie_params(&self) -> &HashMap<String, String> {
        &self.cookie_params
    }

    pub fn cookie_param(&self, key: &str) -> Option<&str> {
        self.cookie_params.get(key).map(String::as_str)
    }

    pub fn with_cookie_params(mut self, cookies: HashMap<String, String>) -> Self {
        self.cookie_params = cookies;
        self
    }

    pub fn uploaded_files(&self) -> &[UploadedFile] {
        &self.uploaded_files
    }

    /// The first uploaded file for a form field.
    pub fn uploaded_file(&self, field: &str) -> Option<&UploadedFile> {
        self.uploaded_files.iter().find(|f| f.field_name == field)
    }

    pub fn with_uploaded_files(mut self, files: Vec<UploadedFile>) -> Self {
        self.uploaded_files = files;
        self
    }

    /// Client address (`REMOTE_ADDR`), set by the server.
    pub fn remote_addr(&self) -> Option<SocketAddr> {
        self.remote_addr
    }

    pub fn with_remote_addr(mut self, addr: SocketAddr) -> Self {
        self.remote_addr = Some(addr);
        self
    }

    // --- Slim-Http helpers ---------------------------------------------------------------

    /// The full `Content-Type` header.
    pub fn content_type(&self) -> Option<&str> {
        self.head.headers.get(http::header::CONTENT_TYPE)?.to_str().ok()
    }

    /// Media type without parameters, lowercased (`application/json`).
    pub fn media_type(&self) -> Option<String> {
        let mt = self.content_type()?.split(';').next()?.trim().to_ascii_lowercase();
        (!mt.is_empty()).then_some(mt)
    }

    /// Content-Type parameters (`charset=utf-8` → `{"charset": "utf-8"}`).
    pub fn media_type_params(&self) -> HashMap<String, String> {
        self.content_type()
            .into_iter()
            .flat_map(|ct| ct.split(';').skip(1))
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect()
    }

    pub fn content_charset(&self) -> Option<String> {
        self.media_type_params().remove("charset")
    }

    pub fn content_length(&self) -> Option<u64> {
        self.head.headers.get(http::header::CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
    }

    /// Case-insensitive method check.
    pub fn is_method(&self, method: &str) -> bool {
        self.head.method.as_str().eq_ignore_ascii_case(method)
    }

    method_is!(is_get "GET", is_post "POST", is_put "PUT", is_patch "PATCH", is_delete "DELETE", is_head "HEAD", is_options "OPTIONS");

    /// `X-Requested-With: XMLHttpRequest`.
    pub fn is_xhr(&self) -> bool {
        self.header_line("X-Requested-With") == "XMLHttpRequest"
    }

    // --- App context ---------------------------------------------------------------------

    /// The application's container (set by `App::handle`).
    pub fn container(&self) -> Option<&Container> {
        self.head.extensions.get::<AppContext>().map(|c| &c.container)
    }

    /// The application's route parser (set by `App::handle`).
    pub fn route_parser(&self) -> Option<&Arc<RouteParser>> {
        self.head.extensions.get::<AppContext>().map(|c| &c.route_parser)
    }

    pub(crate) fn app_context(&self) -> Option<&AppContext> {
        self.head.extensions.get::<AppContext>()
    }
}

fn parse_cookies(headers: &HeaderMap) -> HashMap<String, String> {
    headers
        .get_all(http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), php::urldecode(v.trim())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psr7_and_slim_http_helpers() {
        let req = Request::post("/x?a=1&b[]=2")
            .with_header("Content-Type", "application/json; charset=UTF-8")
            .with_header("Cookie", "sid=abc; theme=dark%20mode")
            .with_added_header("Accept", "text/html")
            .with_added_header("Accept", "application/json")
            .with_header("X-Requested-With", "XMLHttpRequest")
            .with_parsed_body(Some(serde_json::json!({"a": "body"})));
        assert_eq!(req.media_type().as_deref(), Some("application/json"));
        assert_eq!(req.content_charset().as_deref(), Some("UTF-8"));
        assert_eq!(req.header_line("accept"), "text/html, application/json");
        assert_eq!(req.cookie_param("theme"), Some("dark mode"));
        assert_eq!(req.query_param("b"), Some(&serde_json::json!(["2"])));
        assert_eq!(req.param("a"), Some(&serde_json::json!("body")));
        assert_eq!(req.params(), serde_json::json!({"a": "body", "b": ["2"]}));
        assert!(req.is_post() && req.is_xhr() && !req.is_get());
        assert_eq!(req.request_target(), "/x?a=1&b[]=2");
        let req = req.with_attribute("n", 5u8).without_header("cookie");
        assert_eq!(req.attribute::<u8>("n"), Some(&5));
        assert!(!req.has_header("Cookie"));
    }
}
