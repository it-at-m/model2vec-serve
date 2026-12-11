#![allow(missing_docs)]
#![allow(clippy::unwrap_used)]

mod common;

// Tests for the model wrapper itself: dimension detection and the
// flat-encoding batch path.

use common::model_dir;
use model2vec_serve::model::embedding::EmbeddingModel;

/// potion-base-2M declares `hidden_dim: 64` in its `config.json`; `load` must
/// report the dimension from model metadata without any probe inference.
#[test]
fn load_reports_metadata_dimension() {
    let model = EmbeddingModel::load(&model_dir(), false).unwrap();
    assert_eq!(model.dimension(), 64);
}

/// Batch `encode` rows must equal the per-sentence `encode_single` results
/// for every normalization mode, proving the flat-buffer chunking refactor
/// produces identical values.
#[test]
fn batch_encode_matches_single_encode() {
    let model = EmbeddingModel::load(&model_dir(), false).unwrap();
    let inputs: Vec<String> = vec![
        "hello world".to_string(),
        "the quick brown fox jumps over the lazy dog".to_string(),
        String::new(),
    ];

    for normalize in [None, Some(true), Some(false)] {
        let batched = model.encode(&inputs, 512, inputs.len(), normalize);
        assert_eq!(batched.len(), inputs.len());
        for (row, input) in batched.iter().zip(&inputs) {
            assert_eq!(row, &model.encode_single(input, Some(512), normalize));
        }
    }
}

/// Every batch row has exactly the model's embedding dimension, including
/// when the flat buffer must be split across many inputs.
#[test]
fn batch_encode_rows_have_model_dimension() {
    let model = EmbeddingModel::load(&model_dir(), false).unwrap();
    let inputs: Vec<String> = (0..7).map(|i| format!("input number {i}")).collect();

    let batched = model.encode(&inputs, 512, inputs.len(), None);
    assert_eq!(batched.len(), inputs.len());
    assert!(batched.iter().all(|row| row.len() == model.dimension()));
}

/// An empty input list yields an empty result without touching the model.
#[test]
fn encode_empty_input_is_empty() {
    let model = EmbeddingModel::load(&model_dir(), false).unwrap();
    let inputs: Vec<String> = Vec::new();
    assert_eq!(model.encode(&inputs, 512, 1, None), Vec::<Vec<f32>>::new());
}
