use super::actions::{ActionError, ActionPayload, respond};
use slim::error::{ErrorContext, ErrorHandler, renderers};
use slim::{Response, StatusCode};

/// Renders every error as a JSON `ActionPayload` (Slim-Skeleton's `HttpErrorHandler`).
pub struct HttpErrorHandler;

impl ErrorHandler for HttpErrorHandler {
    fn handle(&self, cx: &ErrorContext<'_>) -> Response {
        if cx.log_errors {
            tracing::error!("{}", renderers::plain_text(cx.error, cx.log_error_details));
        }
        let mut status = StatusCode::INTERNAL_SERVER_ERROR;
        let mut error = ActionError {
            kind: ActionError::SERVER_ERROR,
            description: "An internal error has occurred while processing your request.".into(),
        };
        if let Some(http) = cx.error.http() {
            status = http.status();
            error.description = http.message().to_string();
            error.kind = match status.as_u16() {
                404 => ActionError::RESOURCE_NOT_FOUND,
                405 => ActionError::NOT_ALLOWED,
                401 => ActionError::UNAUTHENTICATED,
                403 => ActionError::INSUFFICIENT_PRIVILEGES,
                400 => ActionError::BAD_REQUEST,
                501 => ActionError::NOT_IMPLEMENTED,
                _ => error.kind,
            };
        } else if cx.display_error_details {
            error.description = cx.error.to_string();
        }
        let payload = ActionPayload { status_code: status.as_u16(), data: None, error: Some(error) };
        respond(cx.create_response(status), &payload)
    }
}
