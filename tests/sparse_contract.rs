#![allow(missing_docs)]
#![allow(clippy::unwrap_used)]

mod common;

// Contract tests for the sparse retrieval endpoints (spec 010).

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{named_sparse_model_dir, test_app, test_app_sparse, test_app_with_models};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// Send a JSON POST request and return the status code and parsed body.
async fn post_json(app: axum::Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    (status, value)
}

/// Send a GET request and return the status code and parsed body.
async fn get_json(app: axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    (status, value)
}

/// Assert that `value` is a structurally valid CSR encode response for
/// `input_count` inputs.
fn assert_csr_response(value: &Value, input_count: usize, expected_mode: &str) {
    assert!(value["model_id"].is_string(), "model_id must be a string");
    assert!(value["dim"].is_u64(), "dim must be a number");
    assert!(value["dim"].as_u64().unwrap() > 0, "dim must be positive");
    assert_eq!(value["mode"], expected_mode);

    let indptr = value["indptr"].as_array().unwrap();
    let indices = value["indices"].as_array().unwrap();
    let data = value["data"].as_array().unwrap();

    assert_eq!(
        indptr.len(),
        input_count + 1,
        "indptr must have one entry more than there are inputs"
    );
    assert_eq!(indptr[0], 0, "indptr must start at 0");
    assert_eq!(
        indptr.last().unwrap().as_u64().unwrap(),
        indices.len() as u64,
        "indptr must end at the number of indices"
    );
    assert_eq!(
        data.len(),
        indices.len(),
        "data and indices must have equal length"
    );

    let dim = value["dim"].as_u64().unwrap();
    for row in 0..input_count {
        let start = usize::try_from(indptr[row].as_u64().unwrap()).unwrap();
        let end = usize::try_from(indptr[row + 1].as_u64().unwrap()).unwrap();
        assert!(start <= end, "indptr must be non-decreasing");
        let row_indices: Vec<u64> = indices[start..end]
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        // Strictly increasing adjacent pairs reject duplicates and descending
        // indices; empty and singleton rows have no pairs and pass.
        for pair in row_indices.windows(2) {
            assert!(
                pair[0] < pair[1],
                "row {row} indices must be strictly increasing"
            );
        }
        for index in &row_indices {
            assert!(*index < dim, "index {index} must be below dim {dim}");
        }
        for value in &data[start..end] {
            let v = value.as_f64().unwrap();
            assert!(v.is_finite(), "data values must be finite");
            assert!(v >= 0.0, "data values must be non-negative");
        }
    }
}

#[tokio::test]
async fn sparse_encode_document_mode_returns_csr() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": "hello world", "mode": "document"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_csr_response(&value, 1, "document");
}

#[tokio::test]
async fn sparse_encode_batch_rows_match_inputs() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": ["one", "two", "three"], "mode": "document"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_csr_response(&value, 3, "document");
}

#[tokio::test]
async fn sparse_encode_query_mode_returns_csr() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": "how do static embeddings work?", "mode": "query"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_csr_response(&value, 1, "query");
}

#[tokio::test]
async fn sparse_encode_defaults_to_document_mode() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(app, "/sparse/encode", json!({"inputs": "hello"})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["mode"], "document");
}

#[tokio::test]
async fn sparse_encode_document_and_query_rows_differ() {
    let app = test_app_sparse(None).await;

    let (_, document) = post_json(
        app.clone(),
        "/sparse/encode",
        json!({"inputs": "static embeddings are fast", "mode": "document"}),
    )
    .await;
    let (_, query) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": "static embeddings are fast", "mode": "query"}),
    )
    .await;

    let doc_indices: Vec<u64> = document["indices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let query_indices: Vec<u64> = query["indices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();

    // The two modes weight tokens differently; the rows must not be identical.
    let doc_data: Vec<f64> = document["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let query_data: Vec<f64> = query["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();

    let differs = doc_indices != query_indices
        || doc_data
            .iter()
            .zip(query_data.iter())
            .any(|(a, b)| (a - b).abs() > f64::EPSILON);
    assert!(differs, "document and query rows must differ");
}

#[tokio::test]
async fn sparse_encode_invalid_mode_rejected() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": "hello", "mode": "hybrid"}),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "invalid_request");
}

#[tokio::test]
async fn sparse_encode_empty_inputs_rejected() {
    let app = test_app_sparse(None).await;

    // An empty list is zero inputs and must be rejected.
    let (status, value) = post_json(app.clone(), "/sparse/encode", json!({"inputs": []})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "invalid_request");

    // An empty string is one empty input; the TEI family accepts it, so the
    // sparse family does too.
    let (status, value) = post_json(app, "/sparse/encode", json!({"inputs": ""})).await;
    assert_eq!(status, StatusCode::OK);
    assert_csr_response(&value, 1, "document");
}

#[tokio::test]
async fn sparse_encode_oversized_batch_rejected() {
    let app = test_app_sparse(None).await;

    let inputs: Vec<String> = (0..33).map(|i| format!("input {i}")).collect();
    let (status, value) = post_json(app, "/sparse/encode", json!({"inputs": inputs})).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "invalid_request");
    assert!(value["message"].as_str().unwrap().contains("batch size"));
}

#[tokio::test]
async fn sparse_per_model_encode_serves_addressed_model() {
    let path_id = "shimmer-fixture";
    let (model, _fixture) = named_sparse_model_dir(path_id);
    let app = test_app_with_models(vec![model.clone()], Some(model), None).await;

    let (status, value) = post_json(
        app,
        "/sparse/shimmer-fixture/encode",
        json!({"inputs": "hello"}),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_csr_response(&value, 1, "document");
    assert_eq!(value["model_id"], "shimmer-fixture");
}

#[tokio::test]
async fn sparse_per_model_encode_unknown_path_rejected() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(
        app,
        "/sparse/does-not-exist/encode",
        json!({"inputs": "hello"}),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
}

#[tokio::test]
async fn sparse_info_returns_metadata() {
    let app = test_app_sparse(None).await;

    let (status, value) = get_json(app, "/sparse/info").await;

    assert_eq!(status, StatusCode::OK);
    assert!(value["model_id"].is_string());
    assert!(value["max_input_length"].is_u64());
    assert!(value["dim"].is_u64());
    assert!(value["k1"].is_number());
    assert!(value["norm_coefficient"].is_number());
    assert!(value["length_exponent"].is_number());
    assert!(value["pool_exponent"].is_number());
}

#[tokio::test]
async fn sparse_per_model_info_reports_canonical_id() {
    let path_id = "shimmer-fixture";
    let (model, _fixture) = named_sparse_model_dir(path_id);
    let app = test_app_with_models(vec![model.clone()], Some(model), None).await;

    let (status, value) = get_json(app, "/sparse/shimmer-fixture/info").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["model_id"], "shimmer-fixture");
    assert!(value["k1"].is_number());
}

#[tokio::test]
async fn sparse_per_model_info_unknown_path_rejected() {
    let app = test_app_sparse(None).await;

    let (status, value) = get_json(app, "/sparse/does-not-exist/info").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
}

#[tokio::test]
async fn sparse_endpoints_reject_dense_model() {
    let app = test_app(None).await;

    let (status, value) =
        post_json(app.clone(), "/sparse/encode", json!({"inputs": "hello"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "unsupported_model_type");
    assert!(
        value["message"]
            .as_str()
            .unwrap()
            .contains("dense embedding model")
    );

    let (status, value) = get_json(app, "/sparse/info").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "unsupported_model_type");
}

#[tokio::test]
async fn dense_endpoints_reject_sparse_model() {
    let app = test_app_sparse(None).await;

    let (status, value) = post_json(app.clone(), "/embed", json!({"inputs": "hello"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "unsupported_model_type");
    assert!(value["message"].as_str().unwrap().contains("/sparse"));

    let (status, value) = post_json(
        app.clone(),
        "/v1/embeddings",
        json!({"input": "hello", "model": null}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "unsupported_model_type");

    let (status, value) = get_json(app, "/info").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "unsupported_model_type");
}

#[tokio::test]
async fn sparse_endpoints_require_auth_when_configured() {
    let app = test_app_sparse(Some("secret-key".to_string())).await;

    let (status, value) =
        post_json(app.clone(), "/sparse/encode", json!({"inputs": "hello"})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(value["error"], "unauthorized");

    let (status, value) = get_json(app.clone(), "/sparse/info").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(value["error"], "unauthorized");

    // Authenticated requests succeed.
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sparse/encode")
                .header("Content-Type", "application/json")
                .header("Authorization", "Bearer secret-key")
                .body(Body::from(json!({"inputs": "hello"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn openapi_documents_sparse_endpoints() {
    let app = test_app_sparse(None).await;

    let (status, value) = get_json(app, "/docs/openapi.json").await;

    assert_eq!(status, StatusCode::OK);
    let text = value.to_string();
    for path in [
        "/sparse/encode",
        "/sparse/{model_id}/encode",
        "/sparse/info",
        "/sparse/{model_id}/info",
    ] {
        assert!(text.contains(path), "OpenAPI must document {path}");
    }
    for schema in [
        "SparseEncodeRequest",
        "SparseEncodeResponse",
        "SparseInfoResponse",
    ] {
        assert!(text.contains(schema), "OpenAPI must document {schema}");
    }
}
