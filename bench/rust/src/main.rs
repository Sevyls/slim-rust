//! Benchmark demo: the same app as `bench/php/public/index.php`.

use slim::prelude::*;
use std::sync::Arc;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let users: Arc<Vec<serde_json::Value>> = Arc::new(
        [(1, "bill.gates", "Bill", "Gates"), (2, "steve.jobs", "Steve", "Jobs"), (3, "mark.zuckerberg", "Mark", "Zuckerberg")]
            .map(|(id, username, first, last)| json!({"id": id, "username": username, "firstName": first, "lastName": last}))
            .into(),
    );

    let mut app = App::new();
    app.get("/", |_req: Request, mut res: Response| async move {
        res.write("Hello world!");
        res
    });
    app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
        res.write(format!("Hello, {}", &args["name"]));
        res
    });
    app.get("/users/{id}", move |_req: Request, res: Response, args: RouteArgs| {
        let users = users.clone();
        async move {
            let id: usize = args["id"].parse().unwrap_or(0);
            match id.checked_sub(1).and_then(|i| users.get(i)) {
                Some(user) => Ok(res.with_json(user)),
                None => Err(HttpError::not_found()),
            }
        }
    });
    app.post("/echo", |req: Request, res: Response| async move { res.with_json(&req.parsed_body().cloned()) });

    app.add(|req: Request, next: Next| async move { Ok(next.handle(req).await?.with_header("X-Powered-By", "Slim")) });
    app.add_routing_middleware();
    app.add_body_parsing_middleware();
    app.add_error_middleware(false, false, false);

    app.run(&std::env::var("ADDR").unwrap_or_else(|_| "127.0.0.1:8081".into())).await
}
