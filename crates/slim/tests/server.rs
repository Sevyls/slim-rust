//! The hyper server end to end over raw TCP (ResponseEmitterTest rules).

use slim::prelude::*;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn start(app: App) -> (std::net::SocketAddr, tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<slim::Result<()>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(slim::serve_with_shutdown(listener, app, async {
        let _ = rx.await;
    }));
    (addr, tx, task)
}

async fn raw(addr: std::net::SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut out)).await.unwrap().unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

fn get(method: &str, path: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nHost: example.test:8080\r\nConnection: close\r\n\r\n")
}

#[tokio::test]
async fn serves_requests_with_emitter_rules() {
    // SPEC: SRV-1
    // SPEC: SRV-2
    // SPEC: SRV-3
    let mut app = App::new();
    app.get("/hello/{name}", |req: Request, mut res: Response, args: RouteArgs| async move {
        res.write(format!("Hello, {} from {}", &args["name"], req.uri()));
        res.with_added_header("Set-Cookie", "a=1").with_added_header("Set-Cookie", "b=2")
    });
    app.get("/ip", |req: Request| async move { req.remote_addr().unwrap().ip().to_string() });
    app.get("/empty", |res: Response| async move { res.with_status(204).with_header("Content-Type", "text/plain").with_body("ignored") });
    app.get("/fail", || async { Err::<Response, _>(Error::msg("boom")) });
    let (addr, stop, task) = start(app).await;

    let res = raw(addr, &get("GET", "/hello/W%C3%B6rld?x=1")).await;
    assert!(res.starts_with("HTTP/1.1 200 OK\r\n"), "{res}");
    assert!(res.contains("content-type: text/html; charset=UTF-8\r\n"));
    assert!(res.contains("set-cookie: a=1\r\nset-cookie: b=2\r\n"));
    assert!(res.ends_with("Hello, Wörld from http://example.test:8080/hello/W%C3%B6rld?x=1"));

    let res = raw(addr, &get("HEAD", "/hello/x")).await;
    assert!(res.starts_with("HTTP/1.1 200 OK\r\n") && res.ends_with("\r\n\r\n"), "{res}");
    assert!(res.contains("content-type: text/html; charset=UTF-8\r\n"), "{res}");

    assert!(raw(addr, &get("GET", "/ip")).await.ends_with("127.0.0.1"));

    let res = raw(addr, &get("GET", "/empty")).await;
    assert!(res.starts_with("HTTP/1.1 204 No Content\r\n") && res.contains("content-type: text/plain") && !res.contains("ignored"), "{res}");

    let res = raw(addr, &get("GET", "/fail")).await;
    assert!(res.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && res.ends_with("Internal Server Error"), "{res}");

    stop.send(()).unwrap();
    task.await.unwrap().unwrap();
}

#[cfg(feature = "tower")]
#[tokio::test]
async fn tower_layers_and_service() {
    // SPEC: EXT-2
    use tower::ServiceExt;
    use tower_http::cors::CorsLayer;
    let mut app = App::new();
    app.get("/", || async { "hi" });
    app.get("/teapot", || async { Err::<Response, _>(HttpError::new(418, "teapot")) });
    app.add(|req: Request, next: Next| async move {
        // Attributes survive the round trip through the tower layer.
        next.handle(req.with_attribute("seen", true)).await
    });
    app.add_layer(CorsLayer::permissive());
    app.add(|req: Request, next: Next| async move {
        let res = next.handle(req).await?;
        Ok(res.with_header("X-Outer", "1"))
    });
    let res = app.handle(Request::get("/").with_header("Origin", "https://a.test")).await.unwrap();
    assert_eq!(res.header_line("access-control-allow-origin"), "*");
    assert_eq!(res.header_line("x-outer"), "1");
    let err = app.handle(Request::get("/teapot")).await.unwrap_err();
    assert_eq!(err.status().as_u16(), 418);
    assert_eq!(err.type_name(), "slim::error::HttpError");

    let svc = app.into_service();
    let res = svc.oneshot(http::Request::new(String::new())).await.unwrap();
    assert_eq!(res.status(), 200);
}
