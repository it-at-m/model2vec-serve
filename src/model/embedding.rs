//! Thin wrapper around the `model2vec-rs` inference crate.

use model2vec_rs::model::StaticModel;

/// Wrapper around a loaded `StaticModel`.
#[derive(Clone)]
pub struct EmbeddingModel {
    inner: StaticModel,
    dimension: usize,
}

impl EmbeddingModel {
    /// Load a model from a Hugging Face id or a local path.
    ///
    /// The embedding dimension is taken directly from the model metadata via
    /// `StaticModel::dim()`; no probe inference is performed.
    ///
    /// When `quantize_int8` is set, the f32 embedding table is quantized to
    /// int8 right after loading (`~4x` less memory; token weights are folded
    /// into the rows). The shape is preserved, so the detected dimension is
    /// unaffected. Models that are already int8 are returned unchanged.
    ///
    /// # Errors
    ///
    /// Returns an error if the model files cannot be found or parsed.
    pub fn load(path: &str, quantize_int8: bool) -> anyhow::Result<Self> {
        let inner = StaticModel::from_pretrained(path, None, None, None)?;
        let inner = if quantize_int8 {
            inner.quantize_int8()
        } else {
            inner
        };
        let dimension = inner.dim();

        Ok(Self { inner, dimension })
    }

    /// The model's configured `max_length` from `config.json`, or `None` when
    /// the model declares no limit.
    #[must_use]
    pub fn max_length(&self) -> Option<usize> {
        self.inner.max_length()
    }

    /// The model's configured L2-normalization setting.
    #[must_use]
    pub fn normalize(&self) -> bool {
        self.inner.normalize()
    }

    /// Return the embedding dimension of the loaded model.
    #[must_use]
    pub fn dimension(&self) -> usize {
        self.dimension
    }

    /// Encode a batch of input strings into embeddings.
    ///
    /// `normalize` overrides the model's configured normalization for this
    /// call; `None` keeps the model's configured behavior.
    ///
    /// # Panics
    ///
    /// Never panics; returns an empty vector only if the input is empty.
    ///
    /// Internally this delegates to the flat encoding API, which returns one
    /// row-major buffer for all inputs; the buffer is then split into
    /// per-input rows. `batch_size` is kept in the signature for callers, but
    /// the flat API processes all inputs in a single call — batching at this
    /// layer remains the callers' concern.
    #[must_use]
    pub fn encode(
        &self,
        inputs: &[String],
        max_length: usize,
        batch_size: usize,
        normalize: Option<bool>,
    ) -> Vec<Vec<f32>> {
        let _ = batch_size;
        if inputs.is_empty() {
            return Vec::new();
        }

        let flat = self
            .inner
            .encode_flat_with_args(inputs, Some(max_length), normalize);

        flat.chunks_exact(self.dimension)
            .map(<[f32]>::to_vec)
            .collect()
    }

    /// Encode a single input string.
    ///
    /// `normalize` overrides the model's configured normalization for this
    /// call; `None` keeps the model's configured behavior.
    #[must_use]
    pub fn encode_single(
        &self,
        input: &str,
        max_length: Option<usize>,
        normalize: Option<bool>,
    ) -> Vec<f32> {
        self.inner
            .encode_with_args(&[input.to_owned()], max_length, 1, normalize)
            .into_iter()
            .next()
            .unwrap_or_default()
    }
}
