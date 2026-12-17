# Data Model: Sparse Retrieval Model Support

## Entities

### Model Kind

Every loaded model has exactly one kind, fixed at load time.

| Variant | Contents | Served by |
|---------|----------|-----------|
| `Dense` | `Arc<EmbeddingModel>`, `embedding_dimension: usize`, `pooling: &'static str` (`"mean"`) | `/v1/embeddings`, `/embed`, `/tei/{model_id}/embed`, `/info`, `/tei/{model_id}/info` |
| `Sparse` | `Arc<SparseModel>` (wraps `SparseStaticModel`, `dim`, resolved config) | `/sparse/encode`, `/sparse/{model_id}/encode`, `/sparse/info`, `/sparse/{model_id}/info` |

`LoadedModel` keeps `model_id` (canonical), `max_input_length` (resolved), and
`kind`. Accessors: `as_dense() ->
Result<(&EmbeddingModel, usize, &'static str), AppError>`,
`as_sparse() -> Result<&SparseModel, AppError>`, `is_sparse() -> bool`.

### SparseModel (load-time wrapper)

Wraps `model2vec_rs::sparse::SparseStaticModel` loaded via
`from_pretrained(path, None, None)`.

| Field | Type | Source |
|-------|------|--------|
| dim | `usize` | `SparseStaticModel::dim()` — vocabulary size, number of CSR columns |
| k1 | `f64` | `config.json` via `SparseConfig::k1` |
| norm_coefficient | `f64` | `config.json` via `SparseConfig::norm_coefficient` |
| length_exponent | `f64` | `config.json` via `SparseConfig::length_exponent` |
| pool_exponent | `f64` | `config.json` via `SparseConfig::pool_exponent`; defaults to `0.7` in `model2vec-rs` 0.6.1 when `config.json` omits it |

Loading fails if `config()` is `None` (parameters unavailable); the model is
then recorded as failed like any unloadable model. `max_input_length` on
`LoadedModel` resolves per the existing precedence: operator override → model
`config.json` `max_length` → `DEFAULT_MAX_INPUT_LENGTH` (512).

### Sparse Encode Request

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| inputs | `string \| string[]` | yes | Text(s) to encode; single string is a batch of one. |
| mode | `"document" \| "query"` | no (default `"document"`) | Encoding formula: document pooling with BM25-style saturation, or query weighting. |

**Validation rules**:

- `inputs` as an empty list (zero inputs) → `400 invalid_request`.
- A single empty string is one empty input and is accepted, mirroring the TEI
  embed endpoints.
- Batch size above `--max-batch-size` → `400 invalid_request`.
- `mode` other than `document`/`query` → `400 invalid_request` (serde enum
  rejection surfaces as the standard error body via the JSON rejection path).
- Body above the size limit → `413 payload_too_large`.
- Body must deserialize; wrong types → `400 invalid_request`.

### Sparse Encode Response

One CSR matrix for the whole batch, rows in input order.

| Field | Type | Description |
|-------|------|-------------|
| model_id | `String` | Canonical model identifier (not the path alias). |
| dim | `usize` | Vocabulary size; valid indices are `[0, dim)`. |
| mode | `"document" \| "query"` | Echo of the applied mode. |
| indptr | `usize[]` | Row offsets; length `inputs + 1`; first `0`, last `len(indices)`. |
| indices | `u32[]` | Column indices, strictly ascending within each row. |
| data | `f32[]` | Non-negative values; `data.len() == indices.len()`. |

Row `i` of the matrix is `indices[indptr[i]..indptr[i+1]]` and
`data[indptr[i]..indptr[i+1]]`. Scoring is the dot product of a document row
and a query row.

### Sparse Info Response

| Field | Type | Description |
|-------|------|-------------|
| model_id | `String` | Canonical model identifier. |
| max_input_length | `usize` | Resolved limit (same precedence as dense). |
| dim | `usize` | Vocabulary size. |
| k1 | `f64` | Document saturation parameter from `config.json`. |
| norm_coefficient | `f64` | Query weighting exponent from `config.json`. |
| length_exponent | `f64` | Document length normalization exponent from `config.json`. |
| pool_exponent | `f64` | Document pooling exponent from `config.json`. |

## State Transitions

Not applicable — requests are stateless; model kinds are fixed at load time.

## Relationships

- `ModelKind` determines which endpoint family can serve a model; wrong-kind
  requests map to `AppError::UnsupportedModelKind` (`400
  unsupported_model_type`).
- Sparse requests flow: handler → validation → `SparseModel::encode_document`
  / `encode_query` (resolving parameters from the wrapper's config copy) →
  `SparseRows` → CSR response DTO.
- Metrics labeling uses the existing `RequestModelId` extension; sparse
  handlers set it like the dense handlers.
