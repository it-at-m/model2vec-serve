#![allow(missing_docs)]
#![allow(clippy::unwrap_used)]

mod common;

// Integration tests for sparse retrieval model serving (spec 010).

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{
    metrics_handle, model_dir, named_sparse_model_dir, sparse_model_dir, test_app_sparse,
    test_app_with_models,
};
use http_body_util::BodyExt;
use model2vec_serve::{config::Config, routes::app, state::AppState};
use serde_json::{Value, json};
use std::collections::HashMap;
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

/// Extract row `row` of the CSR response as an index → value map.
fn row(value: &Value, row: usize) -> HashMap<u64, f64> {
    let indptr = value["indptr"].as_array().unwrap();
    let indices = value["indices"].as_array().unwrap();
    let data = value["data"].as_array().unwrap();

    let start = usize::try_from(indptr[row].as_u64().unwrap()).unwrap();
    let end = usize::try_from(indptr[row + 1].as_u64().unwrap()).unwrap();

    indices[start..end]
        .iter()
        .zip(data[start..end].iter())
        .map(|(i, v)| (i.as_u64().unwrap(), v.as_f64().unwrap()))
        .collect()
}

/// Dot product of two sparse rows.
fn dot(a: &HashMap<u64, f64>, b: &HashMap<u64, f64>) -> f64 {
    a.iter()
        .filter_map(|(index, value)| b.get(index).map(|other| value * other))
        .sum()
}

#[tokio::test]
async fn sparse_encode_ranks_related_document_higher() {
    let app = test_app_sparse(None).await;

    let (_, documents) = post_json(
        app.clone(),
        "/sparse/encode",
        json!({"inputs": [
            "Static embeddings encode text without a neural network.",
            "It is dangerous to go alone!"
        ], "mode": "document"}),
    )
    .await;
    let (_, query) = post_json(
        app,
        "/sparse/encode",
        json!({"inputs": "how do static embeddings work?", "mode": "query"}),
    )
    .await;

    assert_eq!(documents["model_id"], query["model_id"]);

    let related = dot(&row(&query, 0), &row(&documents, 0));
    let unrelated = dot(&row(&query, 0), &row(&documents, 1));

    assert!(
        related > unrelated,
        "related score {related} must exceed unrelated score {unrelated}"
    );
}

#[tokio::test]
async fn sparse_encode_is_deterministic() {
    let app = test_app_sparse(None).await;

    let request = json!({"inputs": ["determinism check"], "mode": "document"});
    let (_, first) = post_json(app.clone(), "/sparse/encode", request.clone()).await;
    let (_, second) = post_json(app, "/sparse/encode", request).await;

    assert_eq!(first, second);
}

#[tokio::test]
async fn sparse_model_loads_with_quantize_flag() {
    let model = sparse_model_dir();
    let config = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        models: vec![model.clone()],
        default_model: Some(model),
        model_owner: "minishlab".to_string(),
        model_alias: Vec::new(),
        api_key: None,
        max_batch_size: 32,
        max_input_length: Some(512),
        log_level: "warn".to_string(),
        request_timeout_seconds: 30,
        tls_cert: None,
        quantize_int8: true,
        tls_key: None,
    };
    let state = AppState::new(config, metrics_handle()).expect("sparse model must load");
    let app = app(state);

    let (status, value) = post_json(app, "/sparse/encode", json!({"inputs": "hello"})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["mode"], "document");
}

#[tokio::test]
async fn mixed_deployment_serves_both_kinds() {
    let (sparse, _fixture) = named_sparse_model_dir("shimmer-mixed");
    let dense = model_dir();
    let app = test_app_with_models(vec![dense.clone(), sparse.clone()], Some(dense), None).await;

    // Dense default model serves the TEI family.
    let (status, _) = post_json(app.clone(), "/embed", json!({"inputs": "hello"})).await;
    assert_eq!(status, StatusCode::OK);

    // Sparse model serves the sparse family via its path identifier.
    let (status, value) = post_json(
        app.clone(),
        "/sparse/shimmer-mixed/encode",
        json!({"inputs": "hello", "mode": "query"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["model_id"], "shimmer-mixed");

    // /v1/models lists both kinds.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/models")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let models: Value = serde_json::from_slice(&bytes).unwrap();
    let ids: Vec<&str> = models["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains(&"shimmer-mixed"),
        "models must list the sparse model"
    );

    // /health reports both models as ready.
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let health: Value = serde_json::from_slice(&bytes).unwrap();
    let statuses = health["models"].as_array().unwrap();
    assert_eq!(statuses.len(), 2, "both models must be reported");
    for status in statuses {
        assert_eq!(status["status"], "ready");
    }
}
