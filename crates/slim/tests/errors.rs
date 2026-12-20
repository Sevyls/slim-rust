//! Ported behaviors of Slim's ErrorMiddlewareTest and ErrorHandlerTest.

use slim::error::{DefaultErrorHandler, ErrorContext};
use slim::prelude::*;

#[derive(Debug)]
struct DomainError;
impl std::fmt::Display for DomainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("domain failure")
    }
}
impl std::error::Error for DomainError {}

fn app() -> App {
    let mut app = App::new();
    app.get("/ok", || async { "ok" });
    app.post("/only-post", || async { "post" });
    app.put("/only-post", || async { "put" });
    app.get("/domain", || async { Err::<Response, _>(DomainError) });
    app.get("/forbidden", || async { Err::<Response, _>(HttpError::forbidden()) });
    app.get("/panic", || async {
        panic!("kaboom");
        #[allow(unreachable_code)]
        ""
    });
    app
}

#[tokio::test]
async fn default_handler_statuses_and_405_allow_header() {
    // SPEC: ERR-2
    let mut app = app();
    app.add_error_middleware(false, false, false);
    let res = app.handle(Request::get("/nope")).await.unwrap();
    assert_eq!(res.status_code(), 404);
    assert!(res.text().contains("<h1>404 Not Found</h1>"));
    let res = app.handle(Request::get("/only-post")).await.unwrap();
    assert_eq!(res.status_code(), 405);
    assert_eq!(res.header_line("Allow"), "POST, PUT");
    // OPTIONS errors answer 200 (CORS preflight) but keep the Allow header.
    let res = app.handle(Request::options("/only-post")).await.unwrap();
    assert_eq!((res.status_code(), res.header_line("Allow")), (200, "POST, PUT".into()));
    assert_eq!(app.handle(Request::get("/domain")).await.unwrap().status_code(), 500);
}

#[tokio::test]
async fn panics_are_caught() {
    // SPEC: ERR-1
    let mut app = app();
    app.add_error_middleware(true, false, false);
    let res = app.handle(Request::get("/panic").with_header("Accept", "application/json")).await.unwrap();
    assert_eq!(res.status_code(), 500);
    let body: serde_json::Value = serde_json::from_str(&res.text()).unwrap();
    assert_eq!(body["message"], "Slim Application Error");
    assert_eq!(body["exception"][0]["type"], "panic");
    assert_eq!(body["exception"][0]["message"], "kaboom");
}

#[tokio::test]
async fn handler_lookup_order() {
    // SPEC: ERR-1
    // SPEC: EXT-6
    let mut app = app();
    let em = app.add_error_middleware(false, false, false);
    em.set_error_handler(&[ErrorMatch::any_http()], |cx: &ErrorContext| {
        Response::new().with_status(cx.error.status()).with_body("any http")
    });
    em.set_error_handler(&[ErrorMatch::status(404), ErrorMatch::status(410)], |_: &ErrorContext| {
        Response::new().with_status(404).with_body("custom 404")
    });
    em.set_error_handler(&[ErrorMatch::of::<DomainError>()], |cx: &ErrorContext| {
        Response::new().with_status(422).with_body(cx.error.to_string())
    });
    em.set_default_error_handler(|_: &ErrorContext| Response::new().with_status(503).with_body("default"));
    assert_eq!(app.handle(Request::get("/nope")).await.unwrap().text(), "custom 404");
    assert_eq!(app.handle(Request::get("/forbidden")).await.unwrap().text(), "any http");
    let res = app.handle(Request::get("/domain")).await.unwrap();
    assert_eq!((res.status_code(), res.text()), (422, "domain failure".into()));
    assert_eq!(app.handle(Request::get("/panic")).await.unwrap().text(), "default");
}

#[tokio::test]
async fn content_negotiation() {
    // SPEC: ERR-3
    // SPEC: ERR-4
    let mut app = app();
    app.add_error_middleware(false, false, false);
    let ct = |accept: &'static str| {
        let app = &app;
        async move {
            let req = Request::get("/nope").with_header("Accept", accept);
            app.handle(req).await.unwrap().header_line("Content-Type")
        }
    };
    assert_eq!(ct("application/json").await, "application/json");
    assert_eq!(ct("text/html, application/json").await, "text/html");
    assert_eq!(ct("unknown/type, application/json").await, "application/json");
    assert_eq!(ct("text/plain,text/xml").await, "text/xml");
    assert_eq!(ct("text/plain,text/html").await, "text/html");
    assert_eq!(ct("text/plain").await, "text/plain");
    assert_eq!(ct("application/xhtml+xml").await, "application/xml");
    assert_eq!(ct("application/vnd.api+json").await, "application/json");
    assert_eq!(ct("unknown/json+").await, "text/html");
    assert_eq!(ct("application/json;q=0.9").await, "text/html");
    assert_eq!(ct("image/png").await, "text/html");
    let res = app.handle(Request::get("/nope").with_header("Accept", "application/xml")).await.unwrap();
    assert!(res.text().contains("<message><![CDATA[404 Not Found]]></message>"));
}

#[tokio::test]
async fn forced_content_type_and_custom_renderers() {
    // SPEC: ERR-3
    // SPEC: ERR-4
    let mut app = app();
    let em = app.add_error_middleware(false, false, false);
    em.default_error_handler()
        .register_error_renderer("application/x-custom", |e, _| format!("custom: {e}"))
        .set_default_error_renderer("text/plain", |_, _| "fallback".to_string())
        .force_content_type(Some("application/json"));
    let res = app.handle(Request::get("/nope").with_header("Accept", "text/html")).await.unwrap();
    assert_eq!(res.header_line("Content-Type"), "application/json");
    let em_handler = DefaultErrorHandler::new();
    assert_eq!(em_handler.determine_content_type("text/html"), Some("text/html".into()));

    let mut app = self::app();
    let em = app.add_error_middleware(false, false, false);
    em.default_error_handler()
        .register_error_renderer("application/x-custom", |e, _| format!("custom: {e}"))
        .set_default_error_renderer("text/plain", |_, _| "fallback".to_string());
    let res = app.handle(Request::get("/nope").with_header("Accept", "application/x-custom")).await.unwrap();
    assert_eq!((res.header_line("Content-Type"), res.text()), ("application/x-custom".into(), "custom: Not found.".into()));
    let res = app.handle(Request::get("/nope").with_header("Accept", "image/png")).await.unwrap();
    assert_eq!((res.header_line("Content-Type"), res.text()), ("text/plain".into(), "fallback".into()));
}

#[derive(Clone, Default)]
struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn error_logging_with_tip() {
    // SPEC: ERR-5
    let out = Captured::default();
    let writer = out.clone();
    let subscriber = tracing_subscriber_stub::Subscriber::new(writer);
    let _guard = tracing::subscriber::set_default(subscriber);
    let mut app = app();
    app.add_error_middleware(false, true, true);
    app.handle(Request::get("/domain")).await.unwrap();
    let log = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    assert!(log.starts_with("Slim Application Error\nType: errors::DomainError\n"), "{log}");
    assert!(log.contains("Tips: To display error details in HTTP response set \"displayErrorDetails\" to true"));

    out.0.lock().unwrap().clear();
    let mut app = self::app();
    app.add_error_middleware(true, true, false);
    app.handle(Request::get("/domain")).await.unwrap();
    let log = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    assert_eq!(log, "Slim Application Error\n");
}

/// A minimal `tracing` subscriber that writes event messages, so the test needs no extra crate.
mod tracing_subscriber_stub {
    use std::io::Write;
    use std::sync::Mutex;
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata};

    pub struct Subscriber<W>(Mutex<W>);
    impl<W> Subscriber<W> {
        pub fn new(w: W) -> Self {
            Self(Mutex::new(w))
        }
    }
    struct Msg(String);
    impl Visit for Msg {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0 = format!("{value:?}");
            }
        }
    }
    impl<W: Write + Send + 'static> tracing::Subscriber for Subscriber<W> {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, event: &Event<'_>) {
            let mut msg = Msg(String::new());
            event.record(&mut msg);
            self.0.lock().unwrap().write_all(msg.0.as_bytes()).unwrap();
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }
}
