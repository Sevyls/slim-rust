//! A Slim application skeleton (port of slimphp/Slim-Skeleton).
//!
//! - `app/`: settings, dependencies, repositories, middleware and routes
//! - `application/`: actions, error handler, middleware
//! - `domain/`: domain models and repository traits
//! - `infrastructure/`: repository implementations

pub mod app;
pub mod application;
pub mod domain;
pub mod infrastructure;

use app::settings::Settings;
use application::handlers::HttpErrorHandler;
use slim::{App, Container};

/// Builds the application; `main` runs it, tests call `app.handle(...)`.
pub fn create_app(settings: Settings) -> App {
    let container = Container::new();
    let (display, log, log_details) = (settings.display_error_details, settings.log_error, settings.log_error_details);
    container.set(settings);
    app::repositories::register(&container);

    let mut app = App::with_container(container);
    app::middleware::register(&mut app);
    app::routes::register(&mut app);

    app.add_routing_middleware();
    app.add_body_parsing_middleware();
    app.add_error_middleware(display, log, log_details).set_default_error_handler(HttpErrorHandler);
    app
}
