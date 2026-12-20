//! Action helpers shared by all actions (Slim-Skeleton's abstract `Action`, `ActionPayload`
//! and `ActionError`).

pub mod user;

use serde::Serialize;
use slim::{HttpError, Response, RouteArgs};

/// The JSON envelope of every action response.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionPayload {
    pub status_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ActionError>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ActionError {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub description: String,
}

impl ActionError {
    pub const BAD_REQUEST: &'static str = "BAD_REQUEST";
    pub const INSUFFICIENT_PRIVILEGES: &'static str = "INSUFFICIENT_PRIVILEGES";
    pub const NOT_ALLOWED: &'static str = "NOT_ALLOWED";
    pub const NOT_IMPLEMENTED: &'static str = "NOT_IMPLEMENTED";
    pub const RESOURCE_NOT_FOUND: &'static str = "RESOURCE_NOT_FOUND";
    pub const SERVER_ERROR: &'static str = "SERVER_ERROR";
    pub const UNAUTHENTICATED: &'static str = "UNAUTHENTICATED";
    pub const VALIDATION_ERROR: &'static str = "VALIDATION_ERROR";
    pub const VERIFICATION_ERROR: &'static str = "VERIFICATION_ERROR";
}

/// Writes a payload as pretty JSON (4-space indent, like PHP's `JSON_PRETTY_PRINT`).
pub fn respond(mut res: Response, payload: &ActionPayload) -> Response {
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b"    "));
    payload.serialize(&mut ser).expect("payload serializes");
    res.write(out);
    res.with_header("Content-Type", "application/json").with_status(payload.status_code)
}

/// `{"statusCode": status, "data": data}`.
pub fn respond_with_data(res: Response, data: impl Serialize, status: u16) -> slim::Result<Response> {
    let data = serde_json::to_value(data)?;
    Ok(respond(res, &ActionPayload { status_code: status, data: Some(data), error: None }))
}

/// A route argument, or 400 when it is missing.
pub fn resolve_arg<'a>(args: &'a RouteArgs, name: &str) -> slim::Result<&'a str> {
    args.get(name)
        .ok_or_else(|| HttpError::bad_request().with_message(format!("Could not resolve argument `{name}`.")).into())
}

/// Domain "record not found" errors become 404 with the domain message.
pub fn not_found(e: impl std::fmt::Display) -> HttpError {
    HttpError::not_found().with_message(e.to_string())
}
