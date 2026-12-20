//! Ported behaviors of Slim's AppTest, RouteTest, RouteCollector(Proxy)Test, RouteContextTest,
//! RouteRunnerTest, RoutingMiddlewareTest and MiddlewareDispatcherTest.

use slim::prelude::*;
use slim::routing::{ROUTE, ROUTING_RESULTS, RouteStatus};
use std::sync::{Arc, Mutex};

async fn call(app: &App, req: Request) -> Response {
    app.handle(req).await.unwrap()
}

fn text(body: &'static str) -> impl Fn() -> std::future::Ready<&'static str> + Clone + Send + Sync + 'static {
    move || std::future::ready(body)
}

#[tokio::test]
async fn http_method_shortcuts() {
    // SPEC: APP-1
    let mut app = App::new();
    app.get("/", text("get"));
    app.post("/", text("post"));
    app.put("/", text("put"));
    app.patch("/", text("patch"));
    app.delete("/", text("delete"));
    app.options("/", text("options"));
    app.query("/", text("query"));
    app.any("/any", text("any"));
    app.map(&["PURGE", "get"], "/custom", text("custom"));
    app.map(&["*"], "/wild", text("wild"));
    for m in ["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "QUERY"] {
        let res = call(&app, Request::new(m, "/")).await;
        assert_eq!(res.text(), m.to_lowercase());
    }
    for m in ["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        assert_eq!(call(&app, Request::new(m, "/any")).await.text(), "any");
    }
    assert_eq!(call(&app, Request::new("PURGE", "/custom")).await.text(), "custom");
    assert_eq!(call(&app, Request::new("get", "/custom")).await.text(), "custom");
    assert_eq!(call(&app, Request::new("BREW", "/wild")).await.text(), "wild");
    // Methods are case-sensitive: "GET" does not match the lowercase "get" route.
    let err = app.handle(Request::get("/custom")).await.unwrap_err();
    assert_eq!(err.http().unwrap().allowed_methods(), ["PURGE", "get"]);
}

#[tokio::test]
async fn groups_concatenate_patterns_and_nest() {
    // SPEC: APP-2
    let mut app = App::new();
    app.group("/api", |g| {
        g.get("", text("root"));
        g.get("/", text("slash"));
        g.get("x", text("apix"));
        g.group("/v1", |g| {
            g.get("/users/{id}", |args: RouteArgs| async move { format!("user {}", &args["id"]) });
        });
    });
    assert_eq!(call(&app, Request::get("/api")).await.text(), "root");
    assert_eq!(call(&app, Request::get("/api/")).await.text(), "slash");
    assert_eq!(call(&app, Request::get("/apix")).await.text(), "apix");
    assert_eq!(call(&app, Request::get("/api/v1/users/7")).await.text(), "user 7");
}

#[tokio::test]
async fn redirect_route() {
    // SPEC: APP-3
    let mut app = App::new();
    app.set_base_path("/base");
    app.redirect("/old", "/new", 302);
    app.redirect("/moved", "https://example.com/", 301);
    let res = call(&app, Request::get("/base/old")).await;
    assert_eq!((res.status_code(), res.header_line("Location")), (302, "/new".into()));
    let res = call(&app, Request::get("/base/moved")).await;
    assert_eq!((res.status_code(), res.header_line("Location")), (301, "https://example.com/".into()));
    assert!(app.handle(Request::post("/base/old")).await.is_err());
}

type Log = Arc<Mutex<Vec<String>>>;

fn logger(log: &Log, name: &'static str) -> impl Middleware + Clone {
    let log = log.clone();
    move |req: Request, next: Next| {
        let log = log.clone();
        async move {
            log.lock().unwrap().push(format!("{name}>"));
            let res = next.handle(req).await;
            log.lock().unwrap().push(format!("<{name}"));
            res
        }
    }
}

#[tokio::test]
async fn app_middleware_is_lifo() {
    // SPEC: APP-4
    // SPEC: MW-1
    let log: Log = Default::default();
    let mut app = App::new();
    let l = log.clone();
    app.get("/", move || {
        let l = l.clone();
        async move {
            l.lock().unwrap().push("handler".into());
            "ok"
        }
    });
    app.add(logger(&log, "0")).add(logger(&log, "1")).add(logger(&log, "2")).add(logger(&log, "3"));
    call(&app, Request::get("/")).await;
    assert_eq!(log.lock().unwrap().join(" "), "3> 2> 1> 0> handler <0 <1 <2 <3");
    // Reusable across requests.
    log.lock().unwrap().clear();
    call(&app, Request::get("/")).await;
    assert_eq!(log.lock().unwrap().len(), 9);
}

#[tokio::test]
async fn empty_stack_runs_kernel() {
    // SPEC: MW-1
    let mut app = App::new();
    app.get("/", text("kernel"));
    assert_eq!(call(&app, Request::get("/")).await.text(), "kernel");
}

#[tokio::test]
async fn middleware_can_call_next_twice() {
    // SPEC: MW-1
    let mut app = App::new();
    app.get("/", text("kernel"));
    app.add(|req: Request, next: Next| async move {
        let first = next.handle(req).await?;
        let second = next.handle(Request::get("/")).await?;
        Ok(Response::new().with_body(format!("{} {}", first.text(), second.text())))
    });
    assert_eq!(call(&app, Request::get("/")).await.text(), "kernel kernel");
    assert_eq!(call(&app, Request::get("/")).await.text(), "kernel kernel");
}

static BUILT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Expensive;
impl FromContainer for Expensive {
    fn from_container(_: &Container) -> slim::Result<Self> {
        BUILT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Expensive)
    }
}
impl Middleware for Expensive {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        Ok(next.handle(req).await?.with_header("X-Deferred", "yes"))
    }
}

#[tokio::test]
async fn deferred_middleware_is_lazy_and_cached() {
    // SPEC: MW-2
    // SPEC: APP-4
    let mut app = App::new();
    app.get("/", text("ok"));
    app.add_deferred::<Expensive>();
    app.add(|req: Request, next: Next| async move {
        if req.uri().path() == "/short" { Ok(Response::new().with_status(204)) } else { next.handle(req).await }
    });
    call(&app, Request::get("/short")).await;
    assert_eq!(BUILT.load(std::sync::atomic::Ordering::SeqCst), 0);
    let res = call(&app, Request::get("/")).await;
    assert_eq!(res.header_line("X-Deferred"), "yes");
    call(&app, Request::get("/")).await;
    assert_eq!(BUILT.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn head_strips_body_and_falls_back_to_get() {
    // SPEC: APP-6
    // SPEC: FR-5
    let mut app = App::new();
    app.get("/", |res: Response| async move { res.with_header("X-Foo", "bar").with_body("body") });
    let res = call(&app, Request::head("/")).await;
    assert_eq!(res.status_code(), 200);
    assert_eq!(res.header_line("X-Foo"), "bar");
    assert!(res.body().is_empty());
}

#[tokio::test]
async fn getters_and_base_path() {
    // SPEC: APP-7
    // SPEC: FR-7
    let c = Container::new();
    c.set(42u32);
    let mut app = App::with_container(c);
    app.set_base_path("/sub");
    app.get("/hello/{name}", text("x")).set_name("hello");
    assert_eq!(*app.container().get::<u32>().unwrap(), 42);
    assert_eq!(app.base_path(), "/sub");
    assert_eq!(app.route_parser().unwrap().url_for("hello", &[("name", "a")], &[]).unwrap(), "/sub/hello/a");
    assert_eq!(app.create_response(StatusCode::CREATED).status_code(), 201);
    assert_eq!(call(&app, Request::get("/sub/hello/a")).await.text(), "x");
    assert!(app.handle(Request::get("/hello/a")).await.is_err());
}

#[tokio::test]
async fn reentrant_and_concurrent() {
    // SPEC: APP-8
    let app = Arc::new(Mutex::new(None::<Arc<App>>));
    let mut inner = App::new();
    let slot = app.clone();
    inner.get("/outer", move || {
        let slot = slot.clone();
        async move {
            let app = slot.lock().unwrap().clone().unwrap();
            let res = app.handle(Request::get("/inner")).await?;
            Ok::<_, Error>(format!("outer+{}", res.text()))
        }
    });
    inner.get("/inner", text("inner"));
    let inner = Arc::new(inner);
    *app.lock().unwrap() = Some(inner.clone());
    assert_eq!(call(&inner, Request::get("/outer")).await.text(), "outer+inner");
    let handles: Vec<_> = (0..16)
        .map(|_| {
            let a = inner.clone();
            tokio::spawn(async move { a.handle(Request::get("/inner")).await.unwrap().text() })
        })
        .collect();
    for h in handles {
        assert_eq!(h.await.unwrap(), "inner");
    }
}

#[tokio::test]
async fn args_become_request_attributes() {
    // SPEC: APP-9
    let mut app = App::new();
    app.get("/u/{id}", |req: Request| async move { req.attribute::<String>("id").unwrap().clone() });
    assert_eq!(call(&app, Request::get("/u/abc")).await.text(), "abc");
}

#[tokio::test]
async fn slim_style_and_typed_handlers() {
    // SPEC: DX-2
    // SPEC: EXT-4
    #[derive(serde::Deserialize)]
    struct Ids {
        a: u32,
        b: u32,
    }
    #[derive(serde::Deserialize)]
    struct Paging {
        page: Option<u32>,
    }
    let mut app = App::new();
    app.get("/sum/{a}/{b}", |Path((a, b)): Path<(u32, u32)>| async move { (a + b).to_string() });
    app.get("/mul/{a}/{b}", |Path(ids): Path<Ids>| async move { (ids.a * ids.b).to_string() });
    app.get("/one/{id}", |Path(id): Path<u64>, Query(q): Query<Paging>| async move { format!("{id}:{:?}", q.page) });
    app.post("/echo", |res: Response, Json(v): Json<serde_json::Value>| async move { res.with_json(&v) });
    app.get("/status", || async { StatusCode::ACCEPTED });
    app.get("/tuple", || async { (StatusCode::CREATED, "made") });
    app.get("/err", || async { Err::<Response, _>(HttpError::gone()) });
    assert_eq!(call(&app, Request::get("/sum/2/3")).await.text(), "5");
    assert_eq!(call(&app, Request::get("/mul/2/3")).await.text(), "6");
    assert_eq!(call(&app, Request::get("/one/9?page=2")).await.text(), "9:Some(2)");
    let res = call(&app, Request::post("/echo").with_body(r#"{"x":[1,2]}"#)).await;
    assert_eq!(res.text(), r#"{"x":[1,2]}"#);
    assert_eq!(call(&app, Request::get("/status")).await.status_code(), 202);
    let res = call(&app, Request::get("/tuple")).await;
    assert_eq!((res.status_code(), res.text()), (201, "made".into()));
    assert_eq!(app.handle(Request::get("/err")).await.unwrap_err().status(), StatusCode::GONE);
    let err = app.handle(Request::get("/sum/x/3")).await.unwrap_err();
    assert_eq!(err.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn request_extractor_position_does_not_matter() {
    // SPEC: EXT-4
    let mut app = App::new();
    app.post("/{id}", |req: Request, Json(n): Json<u32>, Path(id): Path<String>| async move {
        format!("{id}:{n}:{}", req.body().text())
    });
    assert_eq!(call(&app, Request::post("/a").with_body("5")).await.text(), "a:5:5");
}

struct Greeter {
    greeting: String,
}
impl FromContainer for Greeter {
    fn from_container(c: &Container) -> slim::Result<Self> {
        Ok(Greeter { greeting: (*c.get::<String>()?).clone() })
    }
}
impl Action for Greeter {
    async fn handle(&self, _req: Request, mut res: Response, args: RouteArgs) -> slim::Result<Response> {
        res.write(format!("{} {}", self.greeting, &args["name"]));
        Ok(res)
    }
}

#[tokio::test]
async fn container_actions_and_inject() {
    // SPEC: EXT-3
    let mut app = App::new();
    app.container().set("Hello".to_string());
    app.get("/greet/{name}", resolve::<Greeter>());
    app.get("/inject", |Inject(s): Inject<String>| async move { format!("{s}!") });
    app.get("/missing", |Inject(n): Inject<u8>| async move { n.to_string() });
    assert_eq!(call(&app, Request::get("/greet/Ann")).await.text(), "Hello Ann");
    assert_eq!(call(&app, Request::get("/inject")).await.text(), "Hello!");
    assert!(app.handle(Request::get("/missing")).await.is_err());
}

#[tokio::test]
async fn response_factory_is_used_for_handler_responses() {
    // SPEC: EXT-8
    let mut app = App::new();
    app.set_response_factory(|status| Response::new().with_status(status).with_header("X-Factory", "1"));
    app.get("/", |res: Response| async move { res });
    assert_eq!(call(&app, Request::get("/")).await.header_line("X-Factory"), "1");
}

// --- Routes -------------------------------------------------------------------------------------

#[tokio::test]
async fn identifiers_names_and_lookup() {
    // SPEC: RT-1
    // SPEC: RT-2
    let mut app = App::new();
    app.get("/a", text("a")).set_name("dup");
    app.get("/b", text("b")).set_name("dup");
    app.get("/c", text("c")).set_name("c");
    let ids: Vec<_> = app.route_collector().routes().map(|r| r.identifier().to_string()).collect();
    assert_eq!(ids, ["route0", "route1", "route2"]);
    assert_eq!(app.route_collector().named_route("dup").unwrap().pattern(), "/a");
    assert_eq!(app.route_collector().lookup_route("route2").unwrap().name(), Some("c"));
    assert_eq!(
        app.route_collector().named_route("nope").err().unwrap().to_string(),
        "Named route does not exist for name: nope"
    );
    assert_eq!(
        app.route_collector().lookup_route("route9").err().unwrap().to_string(),
        "Route not found, looks like your route cache is stale."
    );
    app.route_collector_mut().remove_named_route("c").unwrap();
    assert!(app.handle(Request::get("/c")).await.is_err());
    app.get("/d", text("d"));
    assert_eq!(app.route_collector().routes().last().unwrap().identifier(), "route3");
}

#[tokio::test]
async fn default_arguments_are_overridden_by_matches() {
    // SPEC: RT-3
    let mut app = App::new();
    app.get("/p[/{page}]", |args: RouteArgs| async move { format!("{}/{}", &args["page"], &args["sort"]) })
        .set_argument("page", "1")
        .set_argument("sort", "asc");
    assert_eq!(call(&app, Request::get("/p")).await.text(), "1/asc");
    assert_eq!(call(&app, Request::get("/p/5")).await.text(), "5/asc");
}

#[tokio::test]
async fn group_and_route_middleware_order() {
    // SPEC: RT-4
    let log: Log = Default::default();
    let mut app = App::new();
    app.add(logger(&log, "App"));
    let l = log.clone();
    app.group("/a", |g| {
        g.group("/b", |g| {
            let h = l.clone();
            g.get("/c", move || {
                let l = h.clone();
                async move {
                    l.lock().unwrap().push("handler".into());
                    "ok"
                }
            })
            .add(logger(&l, "R1"))
            .add(logger(&l, "R2"));
        })
        .add(logger(&l, "B1"));
    })
    .add(logger(&log, "A1"))
    .add(logger(&log, "A2"));
    call(&app, Request::get("/a/b/c")).await;
    assert_eq!(log.lock().unwrap().join(" "), "App> A2> A1> B1> R2> R1> handler <R1 <R2 <B1 <A1 <A2 <App");
}

#[tokio::test]
async fn route_context_and_routing_middleware() {
    // SPEC: RT-5
    // SPEC: RT-7
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let mut app = App::new();
    app.set_base_path("/base");
    app.get("/users/{id}", |req: Request| async move {
        let ctx = RouteContext::from_request(&req)?;
        let route = ctx.route().unwrap();
        Ok::<_, Error>(format!(
            "{}|{}|{}|{}|{}",
            route.name().unwrap(),
            route.argument("id").unwrap(),
            ctx.base_path()?,
            ctx.route_parser().url_for("user", &[("id", "9")], &[])?,
            ctx.routing_results().uri()
        ))
    })
    .set_name("user");
    let s = seen.clone();
    // Added before the routing middleware → runs inside it and sees the route, but no base path.
    app.add(move |req: Request, next: Next| {
        let s = s.clone();
        async move {
            let ctx = RouteContext::from_request(&req)?;
            s.lock().unwrap().push(ctx.route().unwrap().pattern().to_string());
            assert_eq!(ctx.base_path().unwrap_err().to_string(), "No base path defined.");
            next.handle(req).await
        }
    });
    app.add_routing_middleware();
    let s = seen.clone();
    // Added after → runs before routing.
    app.add(move |req: Request, next: Next| {
        let s = s.clone();
        async move {
            let err = RouteContext::from_request(&req).err().unwrap().to_string();
            s.lock().unwrap().push(err);
            next.handle(req).await
        }
    });
    let res = call(&app, Request::get("/base/users/7")).await;
    assert_eq!(res.text(), "user|7|/base|/base/users/9|/base/users/7");
    assert_eq!(
        *seen.lock().unwrap(),
        ["Cannot create RouteContext before routing has been completed", "/users/{id}"]
    );
}

#[tokio::test]
async fn routing_results_and_errors() {
    // SPEC: RT-6
    // SPEC: RT-7
    let mut app = App::new();
    app.get("/x", |req: Request| async move {
        let results = req.attribute::<slim::routing::RoutingResults>(ROUTING_RESULTS).unwrap();
        assert_eq!(results.route_status(), RouteStatus::Found);
        assert_eq!(results.route_identifier(), Some("route0"));
        assert!(req.attributes().contains(ROUTE));
        "ok"
    });
    app.post("/x", text("post"));
    // Implicit routing (no routing middleware).
    assert_eq!(call(&app, Request::get("/x")).await.text(), "ok");
    let err = app.handle(Request::get("/nope")).await.unwrap_err();
    assert_eq!(err.http().unwrap().status(), StatusCode::NOT_FOUND);
    let err = app.handle(Request::put("/x")).await.unwrap_err();
    let http = err.http().unwrap();
    assert_eq!(http.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(http.message(), "Method not allowed. Must be one of: GET, POST");
}

#[tokio::test]
async fn path_decoding_and_international_characters() {
    // SPEC: FR-4
    let mut app = App::new();
    app.get("/ünïcode/{name}", |args: RouteArgs| async move { args["name"].to_string() });
    app.get("/files/{path:.*}", |args: RouteArgs| async move { args["path"].to_string() });
    assert_eq!(call(&app, Request::get("/%C3%BCn%C3%AFcode/J%C3%B6rg%20M")).await.text(), "Jörg M");
    assert_eq!(call(&app, Request::get("/files/a%2Fb+c")).await.text(), "a/b+c");
    assert!(app.handle(Request::get("/files")).await.is_err());
}

#[tokio::test]
async fn invalid_routes_fail_build_and_requests() {
    // SPEC: FR-3
    let mut app = App::new();
    app.get("/{id}", text("a"));
    app.get("/{other}", text("b"));
    let err = app.build().unwrap_err().to_string();
    assert_eq!(err, "Cannot register two routes matching \"/([^/]+)\" for method \"GET\"");
    assert!(app.handle(Request::get("/1")).await.is_err());
}

/// A user-defined responder (EXT-5) and a user-defined middleware type (EXT-1).
struct Created(&'static str);

impl IntoResponse for Created {
    fn into_response(self) -> slim::Result<Response> {
        Ok(Response::new().with_status(201).with_header("Location", self.0))
    }
}

struct PoweredBy;

impl Middleware for PoweredBy {
    async fn process(&self, req: Request, next: Next) -> slim::Result<Response> {
        Ok(next.handle(req).await?.with_header("X-Powered-By", "slim"))
    }
}

#[tokio::test]
async fn custom_responders_and_middleware_types() {
    // SPEC: EXT-1
    // SPEC: EXT-5
    let mut app = App::new();
    app.post("/things", || async { Created("/things/1") });
    app.add(PoweredBy);
    let res = app.handle(Request::post("/things")).await.unwrap();
    assert_eq!((res.status_code(), res.header_line("Location")), (201, "/things/1".into()));
    assert_eq!(res.header_line("X-Powered-By"), "slim");
}
