// SPEC: DX-1
use slim::prelude::*;

#[tokio::main]
async fn main() -> slim::Result<()> {
    let mut app = App::new();
    app.get("/hello/{name}", |_req: Request, mut res: Response, args: RouteArgs| async move {
        res.write(format!("Hello, {}", &args["name"]));
        res
    });
    app.run("127.0.0.1:8080").await
}
