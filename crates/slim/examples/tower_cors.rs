//! Using a tower-http layer as Slim middleware: `cargo run --example tower_cors --features tower`
use slim::prelude::*;
use tower_http::cors::CorsLayer;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let mut app = App::new();
    app.get("/api/ping", || async { Json(json!({"pong": true})) });
    app.add_layer(CorsLayer::permissive());
    app.add_error_middleware(true, true, true);
    app.run("127.0.0.1:8080").await
}
