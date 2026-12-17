//! Thin wrapper around the `model2vec-rs` sparse inference module.

use model2vec_rs::sparse::{SparseRows, SparseStaticModel};

/// Encoding parameters resolved from a sparse model's `config.json`.
///
/// The parameters are fixed per model: every client scores with the same
/// semantics the model was configured for (spec 010 — no per-request
/// overrides in v1).
#[derive(Debug, Clone, Copy)]
pub struct SparseParams {
    /// Document saturation parameter (BM25-style `k1`).
    pub k1: f64,
    /// Query weighting exponent applied to each token's own code value.
    pub norm_coefficient: f64,
    /// Document length normalization exponent.
    pub length_exponent: f64,
    /// Document pooling exponent applied to summed token codes.
    pub pool_exponent: f64,
}

/// Wrapper around a loaded `SparseStaticModel`.
///
/// Sparse models (e.g. `minishlab/shimmer`) encode documents and queries into
/// sparse vectors over the tokenizer vocabulary; scoring is the client-side
/// dot product of a document row and a query row.
#[derive(Clone)]
pub struct SparseModel {
    inner: SparseStaticModel,
    dim: usize,
    params: SparseParams,
    max_length: Option<usize>,
}

impl SparseModel {
    /// Load a sparse model from a Hugging Face id or a local path.
    ///
    /// The encoding parameters are read from the model's `config.json`;
    /// loading fails when they cannot be read, since encoding without them
    /// would silently change scoring semantics.
    ///
    /// # Errors
    ///
    /// Returns an error if the model files cannot be found or parsed, or if
    /// the sparse encoding parameters are missing from the configuration.
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let inner = SparseStaticModel::from_pretrained(path, None, None)?;
        let dim = inner.dim();
        let config = inner.config().ok_or_else(|| {
            anyhow::anyhow!(
                "sparse model '{path}' does not declare encoding parameters in its config.json"
            )
        })?;
        let params = SparseParams {
            k1: config.k1,
            norm_coefficient: config.norm_coefficient,
            length_exponent: config.length_exponent,
            pool_exponent: config.pool_exponent,
        };
        let max_length = config.max_length;

        Ok(Self {
            inner,
            dim,
            params,
            max_length,
        })
    }

    /// The model's configured `max_length` from `config.json`, or `None` when
    /// the model declares no limit.
    #[must_use]
    pub fn max_length(&self) -> Option<usize> {
        self.max_length
    }

    /// The encoding parameters from the model's `config.json`.
    #[must_use]
    pub fn params(&self) -> SparseParams {
        self.params
    }

    /// Return the vocabulary dimension (number of CSR columns) of the model.
    ///
    /// Valid sparse indices are in `[0, dim)`.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Encode a batch of inputs as documents into sparse CSR rows.
    ///
    /// `max_length` truncates each input; `None` means no limit (the caller
    /// normally passes the resolved per-model limit).
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying encoding fails (e.g. non-finite
    /// parameters, which cannot occur for config-loaded models).
    pub fn encode_document(
        &self,
        inputs: &[String],
        max_length: Option<usize>,
    ) -> anyhow::Result<SparseRows> {
        self.inner.encode_document(
            inputs,
            max_length,
            self.params.k1,
            self.params.length_exponent,
            self.params.pool_exponent,
        )
    }

    /// Encode a batch of inputs as queries into sparse CSR rows.
    ///
    /// `max_length` truncates each input; `None` means no limit (the caller
    /// normally passes the resolved per-model limit).
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying encoding fails (e.g. non-finite
    /// parameters, which cannot occur for config-loaded models).
    pub fn encode_query(
        &self,
        inputs: &[String],
        max_length: Option<usize>,
    ) -> anyhow::Result<SparseRows> {
        self.inner
            .encode_query(inputs, max_length, self.params.norm_coefficient)
    }
}
