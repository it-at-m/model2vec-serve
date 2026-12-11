#![allow(missing_docs)]
#![allow(clippy::unwrap_used)]

mod common;

// Integration test for the `--quantize-int8` runtime quantization option.
//
// Loads the same fixture model twice — once at full precision and once with
// int8 quantization enabled — and compares the embeddings produced by both
// services. The models are downloaded from Hugging Face Hub by the shared
// fixture helpers.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{metrics_handle, test_config};
use http_body_util::BodyExt;
use model2vec_serve::{routes::app, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const INPUTS: [&str; 3] = [
    "hello world",
    "The quick brown fox jumps over the lazy dog.",
    "Ein kleines deutsches Beispiel für Quantisierung.",
];

/// Post `input` to `/v1/embeddings` and return the parsed response body.
async fn embed(app: axum::Router, input: &[&str]) -> Value {
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/embeddings")
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"input": input}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn quantized_embeddings_match_full_precision_within_tolerance() {
    let f32_state =
        AppState::new(test_config(None), metrics_handle()).expect("failed to load f32 model");

    let mut quantized_config = test_config(None);
    quantized_config.quantize_int8 = true;
    let quantized_state =
        AppState::new(quantized_config, metrics_handle()).expect("failed to load quantized model");

    let f32_response = embed(app(f32_state), &INPUTS).await;
    let quantized_response = embed(app(quantized_state), &INPUTS).await;

    let f32_data = f32_response["data"].as_array().unwrap();
    let quantized_data = quantized_response["data"].as_array().unwrap();
    assert_eq!(f32_data.len(), INPUTS.len());
    assert_eq!(quantized_data.len(), INPUTS.len());

    for (index, (f32_item, quantized_item)) in
        f32_data.iter().zip(quantized_data.iter()).enumerate()
    {
        let f32_vector = f32_item["embedding"].as_array().unwrap();
        let quantized_vector = quantized_item["embedding"].as_array().unwrap();

        // Quantization preserves the embedding shape.
        assert_eq!(
            f32_vector.len(),
            quantized_vector.len(),
            "dimension mismatch for input {index}"
        );

        // The int8 tables quantize token embeddings to integer levels, so
        // outputs are close to but not bit-identical with the f32 model.
        // Measured against the potion-base-2M fixture, the worst per-value
        // deviation is about 0.0015, far below the 0.05 tolerance; the
        // headroom masks gross errors without hiding small quantization
        // noise.
        let max_abs_diff = f32_vector
            .iter()
            .zip(quantized_vector.iter())
            .map(|(a, b)| (a.as_f64().unwrap() - b.as_f64().unwrap()).abs())
            .fold(0.0_f64, f64::max);

        assert!(
            max_abs_diff < 0.05,
            "input {index}: max abs diff {max_abs_diff} exceeds tolerance"
        );
    }
}
