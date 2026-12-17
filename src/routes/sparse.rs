//! Sparse retrieval endpoints for shimmer-style models.

use crate::{
    errors::AppError,
    model::LoadedModel,
    routes::dto::{
        ErrorResponse, SparseEncodeRequest, SparseEncodeResponse, SparseInfoResponse, SparseMode,
    },
    state::AppState,
    telemetry::RequestModelId,
};
use axum::{
    Extension, Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
};
use std::sync::Arc;

/// Unwrap the JSON body of a sparse encode request, converting an Axum
/// [`JsonRejection`] into the standard JSON error envelope before request
/// handling proceeds.
///
/// The buffering rejection keeps its own status: a body that exceeds the
/// request size limit is still reported as `413 Payload Too Large` instead of
/// the blanket `400 invalid_request`. Every other rejection (e.g. an
/// unrecognized `mode` value) maps to `400 invalid_request`.
///
/// # Errors
///
/// Returns [`AppError::PayloadTooLarge`] when the body exceeds the request
/// size limit and [`AppError::BadRequest`] when the body cannot be
/// deserialized into [`SparseEncodeRequest`].
fn extract_sparse_request(
    request: Result<Json<SparseEncodeRequest>, JsonRejection>,
) -> Result<SparseEncodeRequest, AppError> {
    let Json(request) = request.map_err(|rejection| match rejection {
        // Preserve the buffering rejection status (413 for an oversized body).
        JsonRejection::BytesRejection(rejection)
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE =>
        {
            AppError::PayloadTooLarge(rejection.body_text())
        }
        rejection => AppError::BadRequest(rejection.body_text()),
    })?;
    Ok(request)
}

/// Shared input validation for sparse encode requests.
///
/// # Errors
///
/// Returns [`AppError::BadRequest`] when `inputs` is empty or exceeds the
/// configured maximum batch size.
fn validate_sparse_request(
    state: &AppState,
    request: &SparseEncodeRequest,
) -> Result<(), AppError> {
    if request.inputs.is_empty() {
        return Err(AppError::BadRequest("inputs cannot be empty".to_string()));
    }

    if request.inputs.len() > state.config.max_batch_size {
        return Err(AppError::BadRequest(format!(
            "batch size exceeds maximum of {}",
            state.config.max_batch_size
        )));
    }

    Ok(())
}

/// Encode the request with the addressed sparse model and build the response.
///
/// Rejects dense models with [`AppError::UnsupportedModelKind`]; the error
/// message names the dense endpoint families so clients can self-correct.
///
/// # Errors
///
/// Returns [`AppError::UnsupportedModelKind`] for a dense model and
/// [`AppError::ModelError`] if sparse encoding fails or produces non-finite
/// values.
fn encode_sparse_response(
    loaded: &LoadedModel,
    request: &SparseEncodeRequest,
) -> Result<SparseEncodeResponse, AppError> {
    let model = loaded.as_sparse()?;
    let inputs = request.inputs.as_strings();

    let rows = match request.mode {
        SparseMode::Document => model.encode_document(&inputs, Some(loaded.max_input_length)),
        SparseMode::Query => model.encode_query(&inputs, Some(loaded.max_input_length)),
    }
    .map_err(|err| AppError::ModelError(format!("sparse encoding failed: {err}")))?;

    if rows.data.iter().any(|value| !value.is_finite()) {
        return Err(AppError::ModelError(
            "sparse encoding produced non-finite values".to_string(),
        ));
    }

    Ok(SparseEncodeResponse {
        model_id: loaded.model_id.clone(),
        dim: model.dim(),
        mode: request.mode,
        indptr: rows.indptr,
        indices: rows.indices,
        data: rows.data,
    })
}

/// Sparse encode endpoint serving the default model.
///
/// # Errors
///
/// Returns `AppError::BadRequest` for invalid input or a dense default model,
/// `AppError::PayloadTooLarge` when the body exceeds the size limit,
/// `AppError::Unauthorized` when authentication is enabled and fails, or
/// `AppError::ModelError`/`AppError::Internal` if inference fails.
#[utoipa::path(
    post,
    path = "/sparse/encode",
    tag = "sparse",
    request_body = SparseEncodeRequest,
    responses(
        (status = 200, description = "Sparse rows generated", body = SparseEncodeResponse),
        (status = 400, description = "Invalid request or dense default model", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 413, description = "Request body exceeds the size limit", body = ErrorResponse),
        (status = 500, description = "Model inference error", body = ErrorResponse)
    )
)]
pub async fn sparse_encode(
    State(state): State<Arc<AppState>>,
    Extension(model_id_ext): Extension<RequestModelId>,
    request: Result<Json<SparseEncodeRequest>, JsonRejection>,
) -> Result<Json<SparseEncodeResponse>, AppError> {
    let request = extract_sparse_request(request)?;
    validate_sparse_request(&state, &request)?;

    let loaded = state.registry.resolve(None)?;
    model_id_ext.set(loaded.model_id.clone());

    let response = encode_sparse_response(loaded, &request)?;

    Ok(Json(response))
}

/// Sparse encode endpoint for exactly the model addressed by the path.
///
/// The model is selected exclusively by the `{model_id}` path segment (an
/// operator-configured alias or the model identifier's last segment); the
/// response reports the canonical model id.
///
/// # Errors
///
/// Returns `AppError::ModelRouteNotFound` when no loaded model matches the
/// path identifier, `AppError::BadRequest` for invalid input or a dense model,
/// `AppError::PayloadTooLarge` when the body exceeds the size limit,
/// `AppError::Unauthorized` when authentication is enabled and fails, or
/// `AppError::ModelError`/`AppError::Internal` if inference fails.
#[utoipa::path(
    post,
    path = "/sparse/{model_id}/encode",
    tag = "sparse",
    params(
        ("model_id" = String, Path, description = "Model path identifier"),
    ),
    request_body = SparseEncodeRequest,
    responses(
        (status = 200, description = "Sparse rows generated", body = SparseEncodeResponse),
        (status = 400, description = "Invalid request or dense model", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Unknown model path", body = ErrorResponse),
        (status = 413, description = "Request body exceeds the size limit", body = ErrorResponse),
        (status = 500, description = "Model inference error", body = ErrorResponse)
    )
)]
pub async fn sparse_per_model_encode(
    State(state): State<Arc<AppState>>,
    Extension(model_id_ext): Extension<RequestModelId>,
    Path(path_id): Path<String>,
    request: Result<Json<SparseEncodeRequest>, JsonRejection>,
) -> Result<Json<SparseEncodeResponse>, AppError> {
    let request = extract_sparse_request(request)?;
    validate_sparse_request(&state, &request)?;

    let loaded = state
        .registry
        .get_by_path(&path_id)
        .ok_or_else(|| AppError::ModelRouteNotFound(format!("/sparse/{path_id}")))?;
    model_id_ext.set(loaded.model_id.clone());

    let response = encode_sparse_response(loaded, &request)?;

    Ok(Json(response))
}

/// Sparse metadata for the default model.
///
/// # Errors
///
/// Returns `AppError::ModelNotFound` when the default model is not loaded,
/// `AppError::UnsupportedModelKind` when it is a dense model, or
/// `AppError::Unauthorized` when authentication is enabled and fails.
#[utoipa::path(
    get,
    path = "/sparse/info",
    tag = "sparse",
    responses(
        (status = 200, description = "Sparse model information", body = SparseInfoResponse),
        (status = 400, description = "Dense default model", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse)
    )
)]
pub async fn sparse_info(
    State(state): State<Arc<AppState>>,
    Extension(model_id_ext): Extension<RequestModelId>,
) -> Result<Json<SparseInfoResponse>, AppError> {
    let loaded = state.registry.resolve(None)?;
    sparse_info_response(loaded, &model_id_ext)
}

/// Sparse metadata for exactly the model addressed by the path.
///
/// # Errors
///
/// Returns `AppError::ModelRouteNotFound` when no loaded model matches the
/// path identifier, `AppError::UnsupportedModelKind` when it is a dense model,
/// or `AppError::Unauthorized` when authentication is enabled and fails.
#[utoipa::path(
    get,
    path = "/sparse/{model_id}/info",
    tag = "sparse",
    params(
        ("model_id" = String, Path, description = "Model path identifier"),
    ),
    responses(
        (status = 200, description = "Sparse model information", body = SparseInfoResponse),
        (status = 400, description = "Dense model", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Unknown model path", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse)
    )
)]
pub async fn sparse_per_model_info(
    State(state): State<Arc<AppState>>,
    Extension(model_id_ext): Extension<RequestModelId>,
    Path(path_id): Path<String>,
) -> Result<Json<SparseInfoResponse>, AppError> {
    let loaded = state
        .registry
        .get_by_path(&path_id)
        .ok_or_else(|| AppError::ModelRouteNotFound(format!("/sparse/{path_id}")))?;
    sparse_info_response(loaded, &model_id_ext)
}

/// Build the sparse metadata response for a loaded model.
///
/// # Errors
///
/// Returns [`AppError::UnsupportedModelKind`] for a dense model.
fn sparse_info_response(
    loaded: &LoadedModel,
    model_id_ext: &RequestModelId,
) -> Result<Json<SparseInfoResponse>, AppError> {
    model_id_ext.set(loaded.model_id.clone());

    let model = loaded.as_sparse()?;
    let params = model.params();

    Ok(Json(SparseInfoResponse {
        model_id: loaded.model_id.clone(),
        max_input_length: loaded.max_input_length,
        dim: model.dim(),
        k1: params.k1,
        norm_coefficient: params.norm_coefficient,
        length_exponent: params.length_exponent,
        pool_exponent: params.pool_exponent,
    }))
}
