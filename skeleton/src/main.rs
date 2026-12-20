//! Entry point (Slim-Skeleton's `public/index.php`).

use slim_skeleton::app::{dependencies, settings::Settings};

#[tokio::main]
async fn main() -> slim::Result<()> {
    let settings = Settings::from_env();
    dependencies::init_logger(&settings);
    let addr = std::env::var("APP_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".into());
    slim_skeleton::create_app(settings).run(&addr).await
}
