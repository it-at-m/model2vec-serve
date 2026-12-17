# Research: Sparse Retrieval Model Support

## Decision: Dependency state — no upgrade needed

- **Decision**: Build on `model2vec-rs` 0.6.1, which is already resolved in
  `Cargo.lock` (the `Cargo.toml` requirement `"0.6"` covers it).
- **Rationale**: Issue #188 was filed on 2026-12-11 assuming sparse support was
  missing; `model2vec-rs` 0.6.1 (2026-12-12) shipped it (PRs #96 "feat: add
  sparse" and #99 "feat: add from pretrained for sparse model"). The Rust API
  is the same one the Python bindings expose.

### Relevant crate API (verified against docs.rs 0.6.1)

```rust
model2vec_rs::sparse::SparseStaticModel
  fn from_pretrained<P: AsRef<Path>>(repo_or_path: P, token: Option<&str>, subfolder: Option<&str>)
      -> anyhow::Result<Self>   // reads encoding params from config.json
  fn encode_query<S: AsRef<str> + Sync>(&self, sentences: &[S], max_length: Option<usize>,
      norm_coefficient: f64) -> anyhow::Result<SparseRows>
  fn encode_document<S: AsRef<str> + Sync>(&self, sentences: &[S], max_length: Option<usize>,
      k1: f64, length_exponent: f64, pool_exponent: f64) -> anyhow::Result<SparseRows>
  fn dim(&self) -> usize                       // vocabulary size (square codes matrix)
  fn config(&self) -> Option<&SparseConfig>    // Some for from_pretrained models
model2vec_rs::sparse::SparseRows { indptr: Vec<usize>, indices: Vec<u32>, data: Vec<f32> }
model2vec_rs::sparse::SparseConfig { max_length: Option<usize>, k1: f64,
  norm_coefficient: f64, length_exponent: f64, pool_exponent: f64 }
```

- Scoring is the dot product of a document row and a query row (BM25-like
  saturation; the model card documents this). The service does not score.

## Decision: Endpoint family — dedicated `/sparse` API with a `mode` field

- **Decision**: A new endpoint family: `POST /sparse/encode`,
  `POST /sparse/{model_id}/encode`, `GET /sparse/info`,
  `GET /sparse/{model_id}/info`. One encode endpoint with an optional
  `mode: "document" | "query"` field (default `"document"`).
- **Rationale**:
  - Shimmer distinguishes document and query encoding (different formulas);
    a single endpoint with an explicit mode keeps the route surface small
    while making the semantic difference visible in every request.
  - A dedicated family avoids overloading the TEI compatibility claim: TEI's
    `/embed_sparse` (SPLADE-style models) returns per-input `{index: value}`
    JSON objects and has no query/document distinction, so a "TEI-compatible"
    sparse endpoint would be neither shape-compatible nor mode-correct.
  - The path/per-model convention mirrors the TEI family exactly (spec 005):
    root = default model, `/sparse/{model_id}/...` = addressed model, aliases
    apply, responses report canonical ids.
- **Alternatives considered**:
  - Mirror TEI `/embed_sparse` with `{index: value}` responses — rejected:
    response shape incompatible with TEI anyway once `mode` is added, and the
    object form is far more verbose than CSR triples for large vocabularies.
  - Two endpoints (`/sparse/encode_document`, `/sparse/encode_query`) —
    rejected for v1: doubles the routes for no validation simplification (the
    bodies are identical apart from the mode); can be added later as aliases
    without breaking anything.

## Decision: Response format — batch CSR triples

- **Decision**: The response is one CSR matrix for the whole batch:
  `{model_id, dim, mode, indptr, indices, data}` with
  `indptr.len() == inputs.len() + 1`; row `i` is
  `indices[indptr[i]..indptr[i+1]]` / `data[indptr[i]..indptr[i+1]]`.
- **Rationale**: This is the crate's native output (`SparseRows`) with no
  transformation; it is the most compact JSON representation; and it maps
  directly onto what sparse-aware clients need (SciPy `csr_matrix`, Qdrant/
  Weaviate/OpenSearch-style sparse vectors take per-row index/value pairs,
  which the indptr delimits). `dim` lets clients size matrices without a
  second call; `model_id` follows the canonical-id convention.
- **Alternatives considered**:
  - Per-input objects `[{indices, values}, ...]` — rejected: more verbose and
    requires per-row splitting clients could do themselves from indptr.
  - Echoing nothing but the arrays — rejected: `dim` and `model_id` are cheap
    and save clients a metadata round-trip; `mode` echo protects against
    client-side mode mix-ups.

## Decision: Model kind detection — dense first, sparse fallback

- **Decision**: At load time each configured model is loaded as dense first
  (`StaticModel::from_pretrained`); if that fails, sparse loading
  (`SparseStaticModel::from_pretrained`) is attempted; if both fail, the model
  is recorded as failed with a combined error message.
- **Rationale**: Shimmer's safetensors store CSR arrays
  (`embeddings.indptr`/`indices`/`data`) and no dense `embeddings` tensor, so
  dense loading fails for sparse models; dense models always load dense-first,
  preserving 100% of existing behavior (SC-003 regression safety). No new CLI
  flag and no config sniffing.
- **Alternatives considered**:
  - Sniffing `config.json` for sparse keys — rejected: fragile against
    upstream config format changes; the safetensors content is the real
    discriminator and the loader already validates it.
  - An explicit `--sparse` flag or per-model kind suffix — rejected: operator
    burden with no benefit when detection is reliable; can be added later if a
    model ever loads ambiguously.

## Decision: Registry representation — kind enum inside `LoadedModel`

- **Decision**: `LoadedModel` carries `model_id`, `max_input_length`, and a
  `kind` field: `ModelKind::Dense { model, embedding_dimension, pooling }` or
  `ModelKind::Sparse { model }`, with `as_dense()`/`as_sparse()` accessors.
  One registry, one path index, one default model across both kinds.
- **Rationale**: Keeps every existing registry invariant intact (unique path
  identifiers across kinds, single default model, unified health statuses,
  `/v1/models` lists everything). Dense call sites change minimally
  (`loaded.as_dense()?`), and the wrong-kind rejection lives in
  exactly one place per family.
- **Alternatives considered**:
  - Two parallel registries (dense map + sparse map) — rejected: duplicates
    alias/uniqueness/default bookkeeping and risks the two views drifting.
  - A sparse-only process mode (`--sparse` flag) — rejected: prevents the
    documented multi-model story (one process serving both kinds).

## Decision: Error handling — new `unsupported_model_type` code

- **Decision**: Add `AppError::UnsupportedModelKind` mapped to `400` with code
  `unsupported_model_type`; messages always name the matching endpoint family.
- **Rationale**: `invalid_request` would be true but uninformative; a distinct
  code lets clients react programmatically (e.g. retry against `/sparse`).
  The status stays `400` because the client picked a valid route with an
  inappropriate model — a request problem, not a routing problem (which would
  be `404`).
- **Alternatives considered**:
  - Reusing `model_not_found` — rejected: the model *is* loaded; "not found"
    would send clients hunting for a typo.
  - `409 conflict` — rejected: nothing conflicts; the request is simply not
    applicable to that model.

## Decision: Encoding parameters — config is authoritative, no overrides in v1

- **Decision**: `k1`, `norm_coefficient`, `length_exponent`, `pool_exponent`
  come from the model's `config.json` (the crate exposes them via `config()`
  for `from_pretrained` models; a missing `pool_exponent` defaults to `0.7`
  in `model2vec-rs` 0.6.1, and the defaulted value is what encoding applies
  and the metadata returns); the request cannot override them.
  `max_length` resolves like the dense limit: operator `--max-input-length`
  override, else model `max_length`, else the 512 service default, and is
  passed to the crate as `Some(limit)`.
- **Rationale**: Keeping scoring parameters server-controlled guarantees every
  client scores with the same semantics the model was trained for; overrides
  can be added later without breaking the v1 contract. Consistent truncation
  behavior with dense endpoints avoids surprising length-dependent outputs.
- **Alternatives considered**: Optional per-request parameter overrides —
  rejected for v1: extra schema surface, and a mismatched `k1` between index
  time and query time silently corrupts ranking.

## Decision: `--quantize-int8` interaction

- **Decision**: Quantization applies to dense models only; sparse models skip
  it with an info log and load normally.
- **Rationale**: int8 quantization targets the dense embedding table; sparse
  codes are already compact (~851 KB for shimmer) and have no int8 pathway in
  the crate. Failing the load would make an unrelated global flag break sparse
  deployments.
