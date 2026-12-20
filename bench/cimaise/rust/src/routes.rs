//! `app/Config/routes.php`: every route of the main app, with its route middleware.

use crate::page::Site;
use crate::ratelimit::{FileRateLimit, RateLimit};
use crate::{auth, stack, web};
use slim::prelude::*;
use std::sync::Arc;

/// A route handler: `fn(&Site, Request, Response, RouteArgs) -> Result<Response>`.
macro_rules! h {
    ($site:expr, $f:path) => {{
        let site: Arc<Site> = $site.clone();
        move |req: Request, res: Response, args: RouteArgs| {
            let site = site.clone();
            async move { $f(&site, req, res, args).await }
        }
    }};
}

/// Registers the routes and the application middleware of `public/index.php`.
pub fn register(app: &mut App, site: &Arc<Site>) {
    let s = site;
    let root = site.root.clone();

    // Frontend
    app.get("/", h!(s, crate::home::route));
    app.get("/album/{slug}", h!(s, crate::album::route));
    app.post("/album/{slug}/unlock", h!(s, auth::unlock_album)).add(RateLimit::new(&root, "/album/{slug}/unlock", 5, 600, false));
    app.post("/album/{slug}/nsfw-confirm", h!(s, auth::confirm_nsfw))
        .add(RateLimit::new(&root, "/album/{slug}/nsfw-confirm", 10, 300, true));
    app.post("/nsfw-global-confirm", h!(s, auth::confirm_nsfw_global))
        .add(RateLimit::new(&root, "/nsfw-global-confirm", 10, 300, true));
    app.post("/nsfw/confirm", h!(s, auth::confirm_nsfw_global)).add(RateLimit::new(&root, "/nsfw/confirm", 10, 300, true));

    // Admin authentication
    app.get("/login", h!(s, auth::to_login));
    app.get("/admin-login", h!(s, auth::to_login));
    app.get("/admin/login", h!(s, auth::show_login));
    app.post("/admin/login", h!(s, auth::login)).add(FileRateLimit {
        dir: root.join("storage/tmp"),
        pattern: "/admin/login",
        max: 5,
        window: 600,
        prefix: "login",
    });
    app.post("/admin/logout", h!(s, auth::logout)).add(auth::Auth(s.clone()));
    app.post("/admin/profile/update", h!(s, auth::update_profile)).add(auth::Auth(s.clone()));
    app.post("/admin/profile/password", h!(s, auth::change_password)).add(auth::Auth(s.clone()));
    app.get("/admin/csrf-token", h!(s, auth::csrf_token)).add(auth::Auth(s.clone()));

    // Application middleware, innermost first (Slim runs the last added first).
    app.add(stack::Cache::new(s.clone()));
    // ponytail: CompressionMiddleware is not ported (as with COMPRESSION_DISABLE=1); compress at the proxy.
    app.add(web::Csrf);
    // PHP's request already carries $_POST when CsrfMiddleware runs; JSON bodies are
    // parsed innermost there, which `web::form_body` reproduces for the CSRF check.
    app.add_body_parsing_middleware();
    app.add(web::Flash);
    app.add(stack::Errors(s.clone()));
    app.add(web::SecurityHeaders);
    app.add(crate::session::SessionMiddleware { store: s.sessions.clone() });
    app.add(web::TrustedProxy);
    app.add(stack::Installed(s.clone()));
    app.add(stack::UpdateMaintenance(s.clone()));
    app.add(web::DefaultContentType);
}
