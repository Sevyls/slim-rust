//! Ported behaviors of Slim's BodyParsingMiddlewareTest, MethodOverrideMiddlewareTest and
//! ContentLengthMiddlewareTest.

use slim::middleware::{BodyParsingMiddleware, ContentLengthMiddleware, MethodOverrideMiddleware};
use slim::prelude::*;
use slim::{Value, json};

fn echo_app() -> App {
    let mut app = App::new();
    app.map(&["POST", "PUT", "DELETE", "PATCH", "GET"], "/", |req: Request| async move {
        let body = req.parsed_body().cloned().unwrap_or(Value::Null);
        json!({"method": req.method().as_str(), "body": body}).to_string()
    });
    app
}

async fn parse(app: &App, content_type: Option<&str>, body: &'static str) -> Value {
    let mut req = Request::post("/").with_body(body);
    if let Some(ct) = content_type {
        req = req.with_header("Content-Type", ct);
    }
    let res = app.handle(req).await.unwrap();
    serde_json::from_str::<Value>(&res.text()).unwrap()["body"].clone()
}

#[tokio::test]
async fn parses_supported_media_types() {
    // SPEC: BP-1
    // SPEC: BP-2
    // SPEC: BP-3
    let mut app = echo_app();
    app.add_body_parsing_middleware();
    let app = &app;
    assert_eq!(parse(app, Some("application/x-www-form-urlencoded;charset=utf8"), "foo=bar").await, json!({"foo": "bar"}));
    assert_eq!(parse(app, Some("application/x-www-form-urlencoded"), "foo=bar\0baz=1").await, json!({"foo": "bar"}));
    assert_eq!(parse(app, Some("application/x-www-form-urlencoded"), "\0foo=bar").await, json!({}));
    assert_eq!(parse(app, Some("application/json"), r#"{"foo":"bar"}"#).await, json!({"foo": "bar"}));
    assert_eq!(parse(app, Some("application/json\t ; charset=utf8"), r#"{"foo":"bar"}"#).await, json!({"foo": "bar"}));
    assert_eq!(parse(app, Some("application/vnd.api+json;charset=utf8"), r#"[1,2]"#).await, json!([1, 2]));
    assert_eq!(parse(app, Some("APPLICATION/JSON"), r#"{"a":1}"#).await, json!({"a": 1}));
    // Unparseable or unsupported → no parsed body.
    assert_eq!(parse(app, Some("application/json"), "{invalid").await, Value::Null);
    assert_eq!(parse(app, Some("application/json"), r#""foo bar""#).await, Value::Null);
    assert_eq!(parse(app, Some("foo"), "bar").await, Value::Null);
    assert_eq!(parse(app, Some("text/foo+bar"), "bar").await, Value::Null);
    assert_eq!(parse(app, Some(""), "foo=bar").await, Value::Null);
    assert_eq!(parse(app, None, "foo=bar").await, Value::Null);
}

#[tokio::test]
async fn existing_parsed_body_is_kept() {
    // SPEC: BP-1
    let mut app = echo_app();
    app.add_body_parsing_middleware();
    app.add(|req: Request, next: Next| async move { next.handle(req.with_parsed_body(Some(json!({"pre": 1})))).await });
    let req = Request::post("/").with_header("Content-Type", "application/json").with_body(r#"{"a":1}"#);
    let out: Value = serde_json::from_str(&app.handle(req).await.unwrap().text()).unwrap();
    assert_eq!(out["body"], json!({"pre": 1}));
}

#[tokio::test]
async fn custom_parsers_and_registry() {
    // SPEC: BP-4
    // SPEC: APP-5
    // SPEC: EXT-7
    let mut app = echo_app();
    let bp = app.add_body_parsing_middleware();
    bp.register_body_parser("application/json", |_| Some(json!({"custom": true})));
    bp.register_body_parser("text/csv", |b| Some(Value::Array(String::from_utf8_lossy(b).split(',').map(|s| json!(s)).collect())));
    bp.register_body_parser("text/scalar", |_| Some(json!(5)));
    assert!(bp.has_body_parser("text/csv") && !bp.has_body_parser("text/nope"));
    assert!(bp.body_parser("text/csv").is_ok());
    assert_eq!(bp.body_parser("text/nope").err().unwrap().to_string(), "No parser for type text/nope");
    bp.set_body_limit(16);
    assert_eq!(parse(&app, Some("application/json"), "{}").await, json!({"custom": true}));
    assert_eq!(parse(&app, Some("text/csv"), "a,b").await, json!(["a", "b"]));
    let err = app.handle(Request::post("/").with_header("Content-Type", "text/scalar").with_body("x")).await.unwrap_err();
    assert_eq!(err.to_string(), "Request body media type parser return value must be an array, an object, or null");
    let big = Request::post("/").with_header("Content-Type", "text/csv").with_body("x".repeat(17));
    assert_eq!(app.handle(big).await.unwrap_err().status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(BodyParsingMiddleware::new().has_body_parser("application/x-www-form-urlencoded"));
}

#[cfg(feature = "xml")]
#[tokio::test]
async fn parses_xml() {
    // SPEC: BP-2
    let mut app = echo_app();
    app.add_body_parsing_middleware();
    let xml = r#"<person id="1"><name>Josh &amp; co</name><tag>a</tag><tag>b</tag></person>"#;
    let want = json!({"@id": "1", "name": "Josh & co", "tag": ["a", "b"]});
    assert_eq!(parse(&app, Some("application/xml"), xml).await, want);
    assert_eq!(parse(&app, Some("text/xml"), xml).await, want);
    assert_eq!(parse(&app, Some("application/hal+xml"), xml).await, want);
    assert_eq!(parse(&app, Some("application/xml"), "<invalid").await, Value::Null);
    assert_eq!(parse(&app, Some("application/xml"), "<a><b></a>").await, Value::Null);
    let xxe = r#"<!DOCTYPE a [<!ENTITY x SYSTEM "file:///etc/passwd">]><a>&x;</a>"#;
    assert_eq!(parse(&app, Some("application/xml"), xxe).await, Value::Null);
}

#[cfg(feature = "multipart")]
#[tokio::test]
async fn parses_multipart() {
    // SPEC: BP-2
    let mut app = App::new();
    app.post("/", |req: Request| async move {
        let file = req.uploaded_file("upload").unwrap();
        format!("{}|{}|{}", req.parsed_body().unwrap(), file.client_filename.as_deref().unwrap(), String::from_utf8_lossy(&file.data))
    });
    app.add_body_parsing_middleware();
    let body = "--XYZ\r\nContent-Disposition: form-data; name=\"tags[]\"\r\n\r\na\r\n\
                --XYZ\r\nContent-Disposition: form-data; name=\"tags[]\"\r\n\r\nb\r\n\
                --XYZ\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"f.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n\
                --XYZ--\r\n";
    let req = Request::post("/").with_header("Content-Type", "multipart/form-data; boundary=XYZ").with_body(body);
    assert_eq!(app.handle(req).await.unwrap().text(), r#"{"tags":["a","b"]}|f.txt|hello"#);
}

#[tokio::test]
async fn method_override() {
    // SPEC: MO-1
    let mut app = echo_app();
    app.add(MethodOverrideMiddleware);
    app.add_body_parsing_middleware();
    let method = |req: Request| {
        let app = &app;
        async move { serde_json::from_str::<Value>(&app.handle(req).await.unwrap().text()).unwrap()["method"].clone() }
    };
    assert_eq!(method(Request::post("/").with_header("X-Http-Method-Override", "PUT")).await, "PUT");
    assert_eq!(method(Request::get("/").with_header("X-Http-Method-Override", "DELETE")).await, "DELETE");
    let form = |m: &str| Request::post("/").with_header("Content-Type", "application/x-www-form-urlencoded").with_body(format!("_METHOD={m}"));
    assert_eq!(method(form("PATCH")).await, "PATCH");
    assert_eq!(method(form("PATCH").with_header("X-Http-Method-Override", "PUT")).await, "PUT");
    assert_eq!(method(form("")).await, "POST");
    assert_eq!(method(Request::post("/")).await, "POST");
}

#[tokio::test]
async fn content_length() {
    // SPEC: CL-1
    let mut app = App::new();
    app.get("/", || async { "Body" });
    app.get("/preset", |res: Response| async move { res.with_header("Content-Length", "99").with_body("x") });
    app.add(ContentLengthMiddleware);
    assert_eq!(app.handle(Request::get("/")).await.unwrap().header_line("Content-Length"), "4");
    assert_eq!(app.handle(Request::get("/preset")).await.unwrap().header_line("Content-Length"), "99");
}
