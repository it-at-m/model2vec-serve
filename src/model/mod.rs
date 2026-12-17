//! Model inference modules.

pub mod embedding;
pub mod sparse;

use crate::config::resolve_max_input_length;
use crate::errors::AppError;
use embedding::EmbeddingModel;
use sparse::SparseModel;
use std::{collections::HashMap, fmt, path::Path, sync::Arc};

/// The kind of a loaded model, determined at load time.
///
/// The kind decides which endpoint family can serve the model: dense static
/// embedding models serve the `OpenAI` and TEI families, sparse retrieval models
/// serve the `/sparse` family. Requests crossing families are rejected with
/// [`AppError::UnsupportedModelKind`].
#[derive(Clone)]
pub enum ModelKind {
    /// Dense static embedding model (OpenAI/TEI endpoint families).
    Dense {
        /// The loaded dense model instance.
        model: Arc<EmbeddingModel>,
        /// Embedding vector dimension produced by the model.
        embedding_dimension: usize,
        /// Pooling method used by the model.
        pooling: &'static str,
    },
    /// Sparse retrieval model (shimmer-style; `/sparse` endpoint family).
    Sparse {
        /// The loaded sparse model instance.
        model: Arc<SparseModel>,
    },
}

/// Metadata and a loaded model2vec instance for a single model.
#[derive(Clone)]
pub struct LoadedModel {
    /// Canonical identifier used for routing and responses.
    pub model_id: String,
    /// Maximum input length in tokens accepted by this model.
    ///
    /// Resolved per model: an explicit operator limit wins, otherwise the
    /// model's `config.json` `max_length`, otherwise the crate default.
    pub max_input_length: usize,
    /// The model kind with its kind-specific model instance and metadata.
    pub kind: ModelKind,
}

impl fmt::Debug for LoadedModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedModel")
            .field("model_id", &self.model_id)
            .field("max_input_length", &self.max_input_length)
            .field(
                "kind",
                if self.is_sparse() {
                    &"sparse"
                } else {
                    &"dense"
                },
            )
            .finish_non_exhaustive()
    }
}

impl LoadedModel {
    /// Create a new loaded model from a path or Hugging Face identifier.
    ///
    /// `explicit_max_input_length` is the operator-configured global limit;
    /// when `None`, the limit resolves from the model's own configuration.
    /// When `quantize_int8` is set, a dense model's embedding table is
    /// quantized to int8 at load time (see [`EmbeddingModel::load`]); the flag
    /// is ignored for sparse models.
    ///
    /// The model kind is detected by loading: dense first, sparse second. A
    /// model that fails both attempts fails to load with a combined error.
    ///
    /// # Errors
    ///
    /// Returns an error if the model cannot be loaded from the given path as
    /// either a dense or a sparse model, or if the resolved `max_input_length`
    /// is zero (a zero token limit cannot produce embeddings).
    pub fn load(
        path: &str,
        explicit_max_input_length: Option<usize>,
        quantize_int8: bool,
    ) -> anyhow::Result<Self> {
        let model_id = derive_model_id(path);

        match EmbeddingModel::load(path, quantize_int8) {
            Ok(model) => {
                let embedding_dimension = model.dimension();

                if quantize_int8 {
                    tracing::info!(
                        model = %model_id,
                        "quantized model embeddings to int8 (~4x memory reduction; outputs may differ slightly from full precision)"
                    );
                }

                let model_max = model.max_length();
                let max_input_length = Self::resolve_max_input_length(
                    &model_id,
                    explicit_max_input_length,
                    model_max,
                )?;

                Ok(Self {
                    model_id,
                    max_input_length,
                    kind: ModelKind::Dense {
                        model: Arc::new(model),
                        embedding_dimension,
                        pooling: "mean",
                    },
                })
            }
            Err(dense_error) => {
                tracing::debug!(
                    model = %model_id,
                    error = %dense_error,
                    "dense load failed; trying sparse retrieval model"
                );
                let model = SparseModel::load(path).map_err(|sparse_error| {
                    anyhow::anyhow!(
                        "model '{model_id}' could not be loaded as a dense embedding model \
                         ({dense_error}) or as a sparse retrieval model ({sparse_error})"
                    )
                })?;

                tracing::info!(
                    model = %model_id,
                    dim = model.dim(),
                    "loaded sparse retrieval model"
                );

                let model_max = model.max_length();
                let max_input_length = Self::resolve_max_input_length(
                    &model_id,
                    explicit_max_input_length,
                    model_max,
                )?;

                if quantize_int8 {
                    tracing::info!(
                        model = %model_id,
                        "--quantize-int8 does not apply to sparse retrieval models; loading without quantization"
                    );
                }

                Ok(Self {
                    model_id,
                    max_input_length,
                    kind: ModelKind::Sparse {
                        model: Arc::new(model),
                    },
                })
            }
        }
    }

    /// Resolve the effective maximum input length, logging the resolution.
    ///
    /// Shared by both model kinds; fails when the resolved limit is zero.
    fn resolve_max_input_length(
        model_id: &str,
        explicit_max_input_length: Option<usize>,
        model_max: Option<usize>,
    ) -> anyhow::Result<usize> {
        let max_input_length = resolve_max_input_length(explicit_max_input_length, model_max);
        if max_input_length == 0 {
            return Err(anyhow::anyhow!(
                "model '{model_id}' resolved to max_input_length 0; a zero token limit cannot produce embeddings"
            ));
        }
        match (explicit_max_input_length, model_max) {
            (Some(explicit), Some(configured)) if configured != explicit => {
                tracing::warn!(
                    model = %model_id,
                    override = explicit,
                    configured,
                    "explicit --max-input-length replaces the model's configured max_length"
                );
            }
            _ => {
                tracing::info!(
                    model = %model_id,
                    max_input_length,
                    "resolved model max input length"
                );
            }
        }
        Ok(max_input_length)
    }

    /// The dense model parts, or an error when this is a sparse model.
    ///
    /// The error message names the `/sparse` endpoint family so clients can
    /// self-correct.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::UnsupportedModelKind`] for sparse models.
    pub fn as_dense(&self) -> Result<(&EmbeddingModel, usize, &'static str), AppError> {
        match &self.kind {
            ModelKind::Dense {
                model,
                embedding_dimension,
                pooling,
            } => Ok((model, *embedding_dimension, pooling)),
            ModelKind::Sparse { .. } => Err(AppError::UnsupportedModelKind(format!(
                "model '{}' is a sparse retrieval model; dense embeddings are not available; use the /sparse endpoints instead",
                self.model_id
            ))),
        }
    }

    /// The sparse model, or an error when this is a dense model.
    ///
    /// The error message names the dense endpoint families so clients can
    /// self-correct.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::UnsupportedModelKind`] for dense models.
    pub fn as_sparse(&self) -> Result<&SparseModel, AppError> {
        match &self.kind {
            ModelKind::Sparse { model } => Ok(model),
            ModelKind::Dense { .. } => Err(AppError::UnsupportedModelKind(format!(
                "model '{}' is a dense embedding model; sparse encoding is not available; use the dense embedding endpoints (/v1/embeddings, /embed, /tei/{{model_id}}/embed) instead",
                self.model_id
            ))),
        }
    }

    /// Returns `true` when this model is a sparse retrieval model.
    #[must_use]
    pub fn is_sparse(&self) -> bool {
        matches!(self.kind, ModelKind::Sparse { .. })
    }
}

fn derive_model_id(model: &str) -> String {
    let path = Path::new(model);
    if path.exists() {
        path.file_name().map_or_else(
            || model.to_string(),
            |name| name.to_string_lossy().to_string(),
        )
    } else {
        model.to_string()
    }
}

/// Return the default per-model path identifier for a canonical model
/// identifier: the substring after the final `/`.
///
/// Operators can override this per model via `--model-alias`; see
/// [`ModelRegistry::get_by_path`].
#[must_use]
pub fn path_identifier(model_id: &str) -> String {
    model_id
        .rsplit_once('/')
        .map_or(model_id.to_string(), |(_, last)| last.to_string())
}

/// Registry of all loaded models available for inference.
pub struct ModelRegistry {
    /// Loaded models keyed by canonical identifier.
    models: HashMap<String, LoadedModel>,
    /// Path identifiers mapped to canonical model identifiers.
    path_index: HashMap<String, String>,
    /// Identifier to use when a request does not specify a model.
    default_model_id: String,
    /// Models that failed to load, with their configured path and the error.
    failed_models: Vec<(String, anyhow::Error)>,
}

impl ModelRegistry {
    /// Build a registry from a list of model paths and a default model identifier.
    ///
    /// Models are loaded concurrently. Models that fail to load are recorded and
    /// skipped; the registry succeeds as long as at least one model loads.
    ///
    /// `explicit_max_input_length` is the operator-configured global token
    /// limit; when `None`, each model's limit resolves from its own
    /// configuration (see [`LoadedModel::load`]). When `quantize_int8` is
    /// set, every model's embedding table is quantized to int8 at load time.
    ///
    /// # Errors
    ///
    /// Returns an error if no models are configured or if none of the configured
    /// models can be loaded.
    pub fn load(
        model_paths: &[String],
        default_model_id: Option<String>,
        explicit_max_input_length: Option<usize>,
        model_alias: &[(String, String)],
        quantize_int8: bool,
    ) -> anyhow::Result<Self> {
        if model_paths.is_empty() {
            return Err(anyhow::anyhow!("at least one model must be configured"));
        }

        let mut loaded = Vec::with_capacity(model_paths.len());
        let mut errors = Vec::new();

        std::thread::scope(|s| {
            let handles: Vec<_> = model_paths
                .iter()
                .map(|path| {
                    let path = path.clone();
                    s.spawn(move || {
                        (
                            path.clone(),
                            LoadedModel::load(&path, explicit_max_input_length, quantize_int8),
                        )
                    })
                })
                .collect();

            for handle in handles {
                match handle.join() {
                    Ok((path, result)) => match result {
                        Ok(model) => loaded.push(model),
                        Err(err) => {
                            tracing::error!(model = %path, error = %err, "failed to load model");
                            errors.push((path, err));
                        }
                    },
                    Err(err) => {
                        tracing::error!(error = ?err, "model loading thread panicked");
                        errors.push((
                            "unknown".to_string(),
                            anyhow::anyhow!("loading thread panicked"),
                        ));
                    }
                }
            }
        });

        if loaded.is_empty() {
            return Err(anyhow::anyhow!(
                "none of the configured models could be loaded: {errors:?}"
            ));
        }

        let default_model_id = match default_model_id {
            Some(path) => {
                let id = derive_model_id(&path);
                if !loaded.iter().any(|m| m.model_id == id) {
                    return Err(anyhow::anyhow!("default model '{id}' is not loaded"));
                }
                id
            }
            None => loaded
                .first()
                .map(|m| m.model_id.clone())
                .ok_or_else(|| anyhow::anyhow!("no default model available"))?,
        };

        let mut models = HashMap::with_capacity(loaded.len());
        for model in loaded {
            let model_id = model.model_id.clone();
            if models.insert(model_id.clone(), model).is_some() {
                return Err(anyhow::anyhow!("duplicate model identifier '{model_id}'"));
            }
        }

        let path_index = build_path_index(model_paths, &models, model_alias)?;

        Ok(Self {
            models,
            path_index,
            default_model_id,
            failed_models: errors,
        })
    }

    /// Return the default model identifier.
    #[must_use]
    pub fn default_model_id(&self) -> &str {
        &self.default_model_id
    }

    /// Look up a model by identifier.
    ///
    /// Returns `None` if the identifier is not loaded.
    #[must_use]
    pub fn get(&self, model_id: &str) -> Option<&LoadedModel> {
        self.models.get(model_id)
    }

    /// Look up a model by its per-model path identifier.
    ///
    /// The path identifier is the model's configured alias, or the default
    /// derived by [`path_identifier`] when no alias is configured. Uniqueness
    /// of path identifiers is enforced at startup.
    #[must_use]
    pub fn get_by_path(&self, path_id: &str) -> Option<&LoadedModel> {
        self.path_index
            .get(path_id)
            .and_then(|model_id| self.models.get(model_id))
    }

    /// Return the per-model path identifier for a canonical model identifier.
    #[must_use]
    pub fn path_identifier_for(&self, model_id: &str) -> Option<&str> {
        self.path_index
            .iter()
            .find(|(_, model)| model.as_str() == model_id)
            .map(|(path, _)| path.as_str())
    }

    /// Look up a model by identifier, falling back to the default when `None` is passed.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::ModelNotFound`] if the requested or default model is
    /// not loaded.
    pub fn resolve(&self, model_id: Option<&str>) -> Result<&LoadedModel, AppError> {
        let id = model_id.unwrap_or(&self.default_model_id);
        self.models
            .get(id)
            .ok_or_else(|| AppError::ModelNotFound(format!("model '{id}' is not loaded")))
    }

    /// Return an iterator over all loaded models.
    pub fn iter(&self) -> impl Iterator<Item = &LoadedModel> {
        self.models.values()
    }

    /// Return per-model status information for health checks.
    ///
    /// Includes both successfully loaded models and models that failed to load.
    #[must_use]
    pub fn model_statuses(&self) -> Vec<ModelStatus> {
        let mut statuses: Vec<ModelStatus> = self
            .models
            .values()
            .map(|m| ModelStatus {
                model_id: m.model_id.clone(),
                status: "ready",
                message: "model loaded".to_string(),
            })
            .collect();

        statuses.extend(self.failed_models.iter().map(|(path, _err)| ModelStatus {
            model_id: path.clone(),
            status: "failed",
            message: "model failed to load".to_string(),
        }));

        statuses
    }

    /// Return the number of models that loaded successfully.
    #[must_use]
    pub fn loaded_count(&self) -> usize {
        self.models.len()
    }
}

/// Derive the per-model path identifier for every loaded model and validate
/// uniqueness.
///
/// A model's path identifier is its configured alias, or the default from
/// [`path_identifier`] when no alias matches. Alias keys are normalized to
/// the canonical model identifier they target (either the `--model` value's
/// derived identifier or a canonical identifier directly); each key must
/// match exactly one model, each model must have at most one alias, and path
/// identifiers must be unique across all loaded models.
///
/// # Errors
///
/// Returns an error when a `KEY=ALIAS` key is duplicated, when an alias key
/// matches no configured model, when one model has multiple aliases, or when
/// two loaded models resolve to the same path identifier.
fn build_path_index(
    model_paths: &[String],
    models: &HashMap<String, LoadedModel>,
    model_alias: &[(String, String)],
) -> anyhow::Result<HashMap<String, String>> {
    let mut aliases: HashMap<&str, &str> = HashMap::with_capacity(model_alias.len());
    for (key, alias) in model_alias {
        if aliases.insert(key.as_str(), alias.as_str()).is_some() {
            return Err(anyhow::anyhow!("duplicate model alias key '{key}'"));
        }
    }

    let derived_by_path: HashMap<&str, String> = model_paths
        .iter()
        .map(|path| (path.as_str(), derive_model_id(path)))
        .collect();

    let mut alias_by_model: HashMap<&str, Vec<&str>> = HashMap::with_capacity(aliases.len());
    for (key, alias) in &aliases {
        let target = derived_by_path.get(*key).map(String::as_str).or_else(|| {
            models
                .keys()
                .find(|model_id| model_id.as_str() == *key)
                .map(String::as_str)
        });
        let Some(target) = target else {
            return Err(anyhow::anyhow!(
                "model alias key '{key}' does not match any configured model; use a model identifier or local path from --model"
            ));
        };
        alias_by_model.entry(target).or_default().push(*alias);
    }

    for (model_id, model_aliases) in &alias_by_model {
        if model_aliases.len() > 1 {
            return Err(anyhow::anyhow!(
                "model '{model_id}' has multiple path aliases ({}); configure exactly one --model-alias per model",
                model_aliases.join(", ")
            ));
        }
    }

    let mut path_index: HashMap<String, String> = HashMap::with_capacity(models.len());
    for model in models.values() {
        let path_id = alias_by_model
            .get(model.model_id.as_str())
            .and_then(|model_aliases| model_aliases.first())
            .map_or_else(
                || path_identifier(&model.model_id),
                |alias| (*alias).to_string(),
            );

        if let Some(existing) = path_index.insert(path_id.clone(), model.model_id.clone()) {
            return Err(anyhow::anyhow!(
                "models '{existing}' and '{}' resolve to the same per-model path identifier '{path_id}'; configure distinct aliases via --model-alias",
                model.model_id
            ));
        }
    }

    Ok(path_index)
}

/// Per-model status exposed by the health endpoint.
#[derive(Debug, Clone)]
pub struct ModelStatus {
    /// Model identifier.
    pub model_id: String,
    /// Load status: `ready` or `failed`.
    pub status: &'static str,
    /// Human-readable status message.
    pub message: String,
}
