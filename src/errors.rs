//! Structured application errors and their HTTP response mapping.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use thiserror::Error;

/// Application-level error variants.
#[derive(Debug, Error)]
pub enum AppError {
    /// Client sent an invalid request.
    #[error("invalid request: {0}")]
    BadRequest(String),

    /// The request body exceeded the size limit.
    #[error("payload too large: {0}")]
    PayloadTooLarge(String),

    /// Authentication failed or was missing.
    #[error("unauthorized")]
    Unauthorized,

    /// The requested model or embedding operation failed.
    #[error("model error: {0}")]
    ModelError(String),

    /// The requested model is not loaded or unavailable.
    #[error("model not found: {0}")]
    ModelNotFound(String),

    /// The model addressed by a per-model route path does not exist. The
    /// payload is the request path of the route (e.g. `/tei/{id}` or
    /// `/sparse/{id}`).
    #[error("no model is served at '{0}'")]
    ModelRouteNotFound(String),

    /// The addressed model is loaded but its kind (dense or sparse) does not
    /// match the endpoint family.
    #[error("unsupported model type: {0}")]
    UnsupportedModelKind(String),

    /// An unexpected internal failure occurred.
    #[error("internal server error")]
    Internal,
}

/// JSON body returned for every error response.
#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    message: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, error_code) = match &self {
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "invalid_request"),
            AppError::PayloadTooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::ModelNotFound(_) => (StatusCode::BAD_REQUEST, "model_not_found"),
            AppError::ModelRouteNotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::UnsupportedModelKind(_) => {
                (StatusCode::BAD_REQUEST, "unsupported_model_type")
            }
            AppError::ModelError(_) | AppError::Internal => {
                (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
            }
        };

        let body = ErrorBody {
            error: error_code,
            message: self.to_string(),
        };

        (status, Json(body)).into_response()
    }
}

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        tracing::error!("internal error: {err:?}");
        Self::Internal
    }
}
