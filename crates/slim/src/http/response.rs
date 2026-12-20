use super::{Body, header_name, header_value, header_values};
use http::{HeaderMap, StatusCode, Version};
use serde::Serialize;

/// The response (PSR-7 `ResponseInterface` plus the Slim-Http decorator helpers).
#[derive(Debug, Default)]
pub struct Response {
    status: StatusCode,
    version: Version,
    headers: HeaderMap,
    extensions: http::Extensions,
    body: Body,
}

/// Accepts `404` as well as `StatusCode::NOT_FOUND`.
pub trait IntoStatusCode {
    fn into_status_code(self) -> StatusCode;
}

impl IntoStatusCode for StatusCode {
    fn into_status_code(self) -> StatusCode {
        self
    }
}

impl IntoStatusCode for u16 {
    /// # Panics
    /// If the code is outside 100..=999.
    fn into_status_code(self) -> StatusCode {
        StatusCode::from_u16(self).expect("invalid status code")
    }
}

impl Response {
    /// A `200 OK` response with an empty body.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn status_code(&self) -> u16 {
        self.status.as_u16()
    }

    pub fn reason_phrase(&self) -> &'static str {
        self.status.canonical_reason().unwrap_or("")
    }

    pub fn with_status(mut self, status: impl IntoStatusCode) -> Self {
        self.status = status.into_status_code();
        self
    }

    pub fn set_status(&mut self, status: impl IntoStatusCode) -> &mut Self {
        self.status = status.into_status_code();
        self
    }

    pub fn version(&self) -> Version {
        self.version
    }

    pub fn protocol_version(&self) -> &'static str {
        super::protocol_version(self.version)
    }

    pub fn with_version(mut self, version: Version) -> Self {
        self.version = version;
        self
    }

    // --- Headers -------------------------------------------------------------------------

    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    pub fn headers_mut(&mut self) -> &mut HeaderMap {
        &mut self.headers
    }

    pub fn header(&self, name: &str) -> Vec<&str> {
        header_values(&self.headers, name)
    }

    pub fn header_line(&self, name: &str) -> String {
        self.header(name).join(", ")
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers.contains_key(name)
    }

    /// Replaces a header. Panics on an invalid name or value, like PSR-7 throws.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.insert(header_name(name), header_value(value));
        self
    }

    pub fn with_added_header(mut self, name: &str, value: &str) -> Self {
        self.headers.append(header_name(name), header_value(value));
        self
    }

    pub fn without_header(mut self, name: &str) -> Self {
        self.headers.remove(name);
        self
    }

    pub fn extensions(&self) -> &http::Extensions {
        &self.extensions
    }

    pub fn extensions_mut(&mut self) -> &mut http::Extensions {
        &mut self.extensions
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

    /// Appends to the body: `$response->getBody()->write(...)`.
    pub fn write(&mut self, data: impl AsRef<[u8]>) -> &mut Self {
        self.body.write(data);
        self
    }

    /// Body as text. Panics for an uncollected stream body.
    pub fn text(&self) -> String {
        self.body.text()
    }

    // --- Slim-Http helpers ---------------------------------------------------------------

    /// JSON body + `Content-Type: application/json` (`withJson`).
    ///
    /// # Panics
    /// If serialization fails (for example a map with non-string keys).
    pub fn with_json<T: Serialize + ?Sized>(self, data: &T) -> Self {
        let json = serde_json::to_vec(data).expect("with_json: serialization failed");
        self.with_header("Content-Type", "application/json").with_body(json)
    }

    /// `Location` header and 302, unless a redirect status is already set (`withRedirect`).
    pub fn with_redirect(self, url: &str) -> Self {
        let status = if self.status.is_redirection() { self.status } else { StatusCode::FOUND };
        self.with_header("Location", url).with_status(status)
    }

    /// Reads a file into the body and sets its `Content-Type` (`withFile`).
    // ponytail: buffers the whole file and guesses the type from the extension; stream it if files get large.
    pub async fn with_file(self, path: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        let path = path.as_ref();
        let data = tokio::fs::read(path).await?;
        Ok(self.with_header("Content-Type", mime_from_path(path)).with_body(data))
    }

    /// Like [`with_file`](Self::with_file) plus `Content-Disposition: attachment` (`withFileDownload`).
    pub async fn with_file_download(self, path: impl AsRef<std::path::Path>, name: Option<&str>) -> std::io::Result<Self> {
        let path = path.as_ref();
        let name = name
            .map(str::to_string)
            .unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let disposition = format!("attachment; filename=\"{}\"", name.replace('"', ""));
        Ok(self.with_file(path).await?.with_header("Content-Disposition", &disposition))
    }

    pub fn is_empty(&self) -> bool {
        matches!(self.status.as_u16(), 204 | 205 | 304)
    }

    pub fn is_informational(&self) -> bool {
        self.status.is_informational()
    }

    pub fn is_ok(&self) -> bool {
        self.status == StatusCode::OK
    }

    pub fn is_successful(&self) -> bool {
        self.status.is_success()
    }

    pub fn is_redirect(&self) -> bool {
        matches!(self.status.as_u16(), 301 | 302 | 303 | 307 | 308)
    }

    pub fn is_redirection(&self) -> bool {
        self.status.is_redirection()
    }

    pub fn is_forbidden(&self) -> bool {
        self.status == StatusCode::FORBIDDEN
    }

    pub fn is_not_found(&self) -> bool {
        self.status == StatusCode::NOT_FOUND
    }

    pub fn is_client_error(&self) -> bool {
        self.status.is_client_error()
    }

    pub fn is_server_error(&self) -> bool {
        self.status.is_server_error()
    }

    /// Converts into an `http::Response` (for hyper and tower).
    pub fn into_http(self) -> http::Response<Body> {
        let mut res = http::Response::new(self.body);
        *res.status_mut() = self.status;
        *res.version_mut() = self.version;
        *res.headers_mut() = self.headers;
        *res.extensions_mut() = self.extensions;
        res
    }
}

impl<B: Into<Body>> From<http::Response<B>> for Response {
    fn from(res: http::Response<B>) -> Self {
        let (parts, body) = res.into_parts();
        Self {
            status: parts.status,
            version: parts.version,
            headers: parts.headers,
            extensions: parts.extensions,
            body: body.into(),
        }
    }
}

fn mime_from_path(path: &std::path::Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slim_http_response_helpers() {
        let mut res = Response::new();
        res.write("Hello").write(" world");
        assert_eq!(res.text(), "Hello world");
        let res = res.with_status(201).with_header("X-A", "1").with_added_header("Set-Cookie", "a=1").with_added_header("Set-Cookie", "b=2");
        assert_eq!(res.status_code(), 201);
        assert_eq!(res.header("set-cookie"), ["a=1", "b=2"]);
        assert_eq!(res.reason_phrase(), "Created");
        let res = Response::new().with_json(&serde_json::json!({"a": 1}));
        assert_eq!(res.header_line("Content-Type"), "application/json");
        assert_eq!(res.text(), r#"{"a":1}"#);
        let res = Response::new().with_redirect("/login");
        assert!(res.is_redirect());
        assert_eq!(res.header_line("location"), "/login");
        assert_eq!(Response::new().with_status(301).with_redirect("/x").status_code(), 301);
        assert!(Response::new().with_status(204).is_empty());
    }

    #[tokio::test]
    async fn file_download() {
        let path = std::env::temp_dir().join("slim_rust_test_download.txt");
        tokio::fs::write(&path, "data").await.unwrap();
        let res = Response::new().with_file_download(&path, Some("report.txt")).await.unwrap();
        assert_eq!(res.header_line("content-disposition"), "attachment; filename=\"report.txt\"");
        assert_eq!(res.header_line("content-type"), "text/plain; charset=utf-8");
        assert_eq!(res.text(), "data");
    }
}
