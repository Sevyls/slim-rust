use crate::application::middleware::SessionMiddleware;
use slim::App;

/// App-wide middleware (`app/middleware.php`).
pub fn register(app: &mut App) {
    app.add(SessionMiddleware);
}
