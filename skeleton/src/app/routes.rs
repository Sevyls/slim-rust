use crate::application::actions::user::{ListUsersAction, ViewUserAction};
use slim::prelude::*;

/// Routes (`app/routes.php`).
pub fn register(app: &mut App) {
    // CORS pre-flight requests.
    app.options("/{routes:.*}", |res: Response| async move { res });

    app.get("/", |_req: Request, mut res: Response| async move {
        res.write("Hello world!");
        res
    });

    app.group("/users", |group| {
        group.get("", resolve::<ListUsersAction>());
        group.get("/{id}", resolve::<ViewUserAction>());
    });
}
