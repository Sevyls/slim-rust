//! The HTTP server: hyper on tokio (Slim's `ResponseEmitter` and `ServerRequestCreator`).

use crate::app::App;
use crate::error::Result;
use crate::http::{Body, Request, Response};
use hyper::body::Incoming;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::graceful::GracefulShutdown;
use std::convert::Infallible;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;

impl App {
    /// Builds the router, binds `addr` and serves until Ctrl-C (`$app->run()`).
    pub async fn run(self, addr: &str) -> Result<()> {
        self.build()?;
        let listener = TcpListener::bind(addr).await?;
        tracing::info!("Slim listening on http://{}", listener.local_addr()?);
        serve(listener, self).await
    }
}

/// Serves `app` on `listener` until Ctrl-C, then finishes open connections.
pub async fn serve(listener: TcpListener, app: App) -> Result<()> {
    serve_with_shutdown(listener, app, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}

/// Serves `app` on `listener` until `shutdown` completes, then finishes open connections.
pub async fn serve_with_shutdown(listener: TcpListener, app: App, shutdown: impl Future<Output = ()>) -> Result<()> {
    let app = Arc::new(app);
    let builder = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
    let graceful = GracefulShutdown::new();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, remote) = match accepted {
                    Ok(conn) => conn,
                    Err(e) => {
                        tracing::warn!("accept failed: {e}");
                        continue;
                    }
                };
                let app = app.clone();
                let service = hyper::service::service_fn(move |req| {
                    let app = app.clone();
                    async move { Ok::<_, Infallible>(handle_hyper(&app, req, remote).await) }
                });
                let conn = graceful.watch(builder.serve_connection_with_upgrades(TokioIo::new(stream), service).into_owned());
                tokio::spawn(async move {
                    if let Err(e) = conn.await {
                        tracing::debug!("connection error: {e}");
                    }
                });
            }
            _ = &mut shutdown => break,
        }
    }
    graceful.shutdown().await;
    Ok(())
}

/// hyper request → [`Request`] → app → hyper response.
pub(crate) async fn handle_hyper(app: &App, req: hyper::Request<Incoming>, remote: SocketAddr) -> http::Response<Body> {
    let uri = absolute_uri(&req);
    respond(app, Request::from(req.map(Body::wrap)).with_uri(uri).with_remote_addr(remote)).await
}

/// Runs the app; an error that no error middleware handled becomes a plain 500.
pub(crate) async fn respond(app: &App, req: Request) -> http::Response<Body> {
    let res = match app.handle(req).await {
        Ok(res) => res,
        Err(e) => {
            tracing::error!("{e:?}");
            Response::new()
                .with_status(500)
                .with_header("Content-Type", "text/plain; charset=utf-8")
                .with_body("Internal Server Error")
        }
    };
    finalize(res).into_http()
}

/// Rebuilds `scheme://host/path?query` like a PSR-7 server request URI.
fn absolute_uri<B>(req: &hyper::Request<B>) -> http::Uri {
    let host = req.uri().authority().map(|a| a.to_string()).or_else(|| {
        req.headers().get(http::header::HOST).and_then(|h| h.to_str().ok()).map(str::to_string)
    });
    let path = req.uri().path_and_query().map_or("/", |p| p.as_str());
    match host {
        Some(host) => format!("http://{host}{path}").parse().unwrap_or_else(|_| req.uri().clone()),
        None => req.uri().clone(),
    }
}

/// Emitter rules: no body for 204/205/304; PHP's default `text/html` content type for untyped bodies.
pub(crate) fn finalize(res: Response) -> Response {
    if res.is_empty() {
        return res.with_body(Body::empty());
    }
    // PHP sends `default_mimetype` whatever the body, so HEAD gets the same header as GET.
    if !res.has_header("Content-Type") {
        return res.with_header("Content-Type", "text/html; charset=UTF-8");
    }
    res
}
