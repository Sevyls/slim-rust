//! Ported Slim-Skeleton tests: actions, user actions, domain and repository.

use serde_json::{Value, json};
use slim::Request;
use slim_skeleton::app::settings::Settings;
use slim_skeleton::create_app;
use slim_skeleton::domain::user::{User, UserNotFound, UserRepository};
use slim_skeleton::infrastructure::persistence::InMemoryUserRepository;

async fn get(path: &str) -> (u16, String, String) {
    let app = create_app(Settings::default());
    let res = app.handle(Request::get(path)).await.unwrap();
    (res.status_code(), res.header_line("Content-Type"), res.text())
}

#[tokio::test]
async fn home_and_preflight() {
    // SPEC: SK-1
    assert_eq!(get("/").await.2, "Hello world!");
    let app = create_app(Settings::default());
    let res = app.handle(Request::options("/any/path")).await.unwrap();
    assert_eq!(res.status_code(), 200);
}

#[tokio::test]
async fn list_users() {
    // SPEC: SK-2
    let (status, ct, body) = get("/users").await;
    assert_eq!((status, ct.as_str()), (200, "application/json"));
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["statusCode"], 200);
    assert_eq!(body["data"][0], json!({"id": 1, "username": "bill.gates", "firstName": "Bill", "lastName": "Gates"}));
    assert_eq!(body["data"].as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn view_user_and_not_found() {
    // SPEC: SK-2
    let (status, _, body) = get("/users/2").await;
    assert_eq!(status, 200);
    assert!(body.starts_with("{\n    \"statusCode\": 200,\n    \"data\": {\n        \"id\": 2,"));
    let (status, ct, body) = get("/users/99").await;
    assert_eq!((status, ct.as_str()), (404, "application/json"));
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        body,
        json!({"statusCode": 404, "error": {"type": "RESOURCE_NOT_FOUND", "description": "The user you requested does not exist."}})
    );
}

#[tokio::test]
async fn error_handler_maps_http_errors() {
    // SPEC: SK-1
    // As in Slim-Skeleton, the catch-all OPTIONS route makes unknown paths 405, not 404.
    let (status, _, body) = get("/nope").await;
    assert_eq!(status, 405);
    assert!(body.contains("Method not allowed. Must be one of: OPTIONS"));
    let app = create_app(Settings::default());
    let res = app.handle(Request::delete("/users")).await.unwrap();
    assert_eq!(res.status_code(), 405);
    assert!(res.text().contains("\"type\": \"NOT_ALLOWED\""));
    let (status, _, body) = get("/users/abc").await;
    assert_eq!(status, 400);
    assert!(body.contains("Invalid user id `abc`."));
}

#[test]
fn domain_and_repository() {
    let user = User::new(1, "Bill.Gates", "bill", "gates");
    assert_eq!((user.username.as_str(), user.first_name.as_str()), ("bill.gates", "Bill"));
    let repo = InMemoryUserRepository::new([user.clone()]);
    assert_eq!(repo.find_all(), std::slice::from_ref(&user));
    assert_eq!(repo.find_user_of_id(1), Ok(user));
    assert_eq!(repo.find_user_of_id(2), Err(UserNotFound));
}

#[tokio::test]
async fn session_middleware() {
    // SPEC: SK-1
    use slim::prelude::*;
    use slim_skeleton::application::middleware::{Session, SessionMiddleware};
    let mut app = App::new();
    app.get("/", |req: Request| async move { req.attribute::<Session>("session").is_some().to_string() });
    app.add(SessionMiddleware);
    assert_eq!(app.handle(Request::get("/")).await.unwrap().text(), "false");
    assert_eq!(app.handle(Request::get("/").with_header("Authorization", "Bearer x")).await.unwrap().text(), "true");
}
