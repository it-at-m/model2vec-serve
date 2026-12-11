#![allow(missing_docs)]
#![allow(clippy::unwrap_used)]

mod common;

// Integration tests for int8-quantized model repositories (the blink int8
// series). int8 safetensors repos carry i8 embedding tensors plus per-token
// weights and a token-to-index mapping instead of the float32 embedding
// table; these tests prove the standard loading path handles them from the
// Hugging Face Hub with zero configuration.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::test_config_per_model;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const INT8_MODEL: &str = "minishlab/blink-8M-int8";

#[tokio::test]
async fn int8_model_loads_and_serves_openai_and_tei() {
    // No explicit max input length: the int8 repo's config.json resolves it
    // per model, exactly like any float32 repository.
    let config = test_config_per_model(
        vec![INT8_MODEL.to_string()],
        Some(INT8_MODEL.to_string()),
        None,
    );
    let state = model2vec_serve::state::AppState::new(config, common::metrics_handle())
        .expect("int8 safetensors repo should load from the Hugging Face Hub");
    let app = model2vec_serve::routes::app(state);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(value["status"], "healthy");
    assert_eq!(value["ready"], true);
    assert_eq!(value["models"][0]["model_id"], INT8_MODEL);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/embeddings")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"input": ["hello world"], "model": INT8_MODEL}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(value["object"], "list");
    assert_eq!(value["model"], INT8_MODEL);
    let data = value["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["object"], "embedding");
    assert_eq!(data[0]["index"], 0);
    let embedding = data[0]["embedding"].as_array().unwrap();
    assert_eq!(
        embedding.len(),
        256,
        "blink-8M-int8 declares a 256-dimensional embedding table"
    );
    assert!(
        embedding.iter().all(serde_json::Value::is_number),
        "embeddings should be numeric despite the int8 repository storage"
    );

    let response = app
        .oneshot(Request::builder().uri("/info").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        value["model_id"], INT8_MODEL,
        "/info should report the int8 repository id"
    );
    assert_eq!(value["embedding_dimension"], 256);
}
