# Feature Specification: Sparse Retrieval Model Support

**Feature Branch**: `010-sparse-retrieval`

**Created**: 2026-12-16

**Status**: Draft

**Input**: GitHub issue #188 — "feat: sparse retrieval model support (minishlab
shimmer)". MinishLab's shimmer models are sparse retrieval models (a BM25
replacement built from static embeddings): documents are encoded over the
tokenizer vocabulary as sparse vectors and queries are weighted with per-token
constants. The original blocker (no sparse API in `model2vec-rs`) was resolved
by `model2vec-rs` 0.6.1 (2026-12-12), which the service already depends on.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Encode Documents and Queries with a Sparse Model (Priority: P1)

As a client using lexical retrieval, I want to encode documents and queries
into sparse vectors over the model's vocabulary via HTTP, so that I can index
documents in my vector database / search engine and score queries against them
without running an encoder myself.

**Why this priority**: This is the feature's core value — serving shimmer-style
sparse models at all. Without it, sparse models cannot be used with the
service.

**Independent Test**: Start the service with `minishlab/shimmer`, send a
`/sparse/encode` request with a document and one with a query, and verify both
return valid CSR triples (row boundaries, sorted indices, matching data
lengths) and that the two modes produce different rows for the same text.

**Acceptance Scenarios**:

1. **Given** a running service with a sparse model, **When** `POST /sparse/encode` is called with `{"inputs": "hello world", "mode": "document"}`, **Then** the response is `200` with `model_id`, `dim`, `mode: "document"`, and CSR arrays where `indptr` has one more entry than inputs and delimits per-input rows in input order.
2. **Given** the same model, **When** the same text is encoded with `"mode": "query"`, **Then** the response is `200` and the returned row differs from the document-mode row (different weighting formulas).
3. **Given** a batch of inputs, **When** encoded, **Then** row `i` of the CSR matrix corresponds to input `i`, indices within each row are strictly ascending, and `data` and `indices` have equal length.
4. **Given** a per-model path, **When** `POST /sparse/{model_id}/encode` is called, **Then** exactly the addressed model is used and the response reports its canonical model id.
5. **Given** a relevant and an unrelated document, **When** both are encoded as documents and a related query as a query, **Then** the dot product of the query row with the relevant document row is greater than with the unrelated one.

### User Story 2 - Clear Errors for Mismatched Model Kinds (Priority: P2)

As a client integrating against the service, I want a dense endpoint addressed
with a sparse model (or vice versa) to fail with a specific, actionable error,
so that I immediately know which endpoint family to use instead of debugging a
generic failure.

**Why this priority**: Sparse and dense models can be loaded side by side in
one process; without explicit guardrails, cross-family requests would fail with
confusing inference errors.

**Independent Test**: With a sparse model loaded, call `/embed` and
`/v1/embeddings` addressing it and verify `400` with the standard error body
and a message naming the `/sparse` endpoints; with a dense model loaded, call
`/sparse/encode` addressing it and verify the mirrored error.

**Acceptance Scenarios**:

1. **Given** a sparse model, **When** it is addressed by `/v1/embeddings`, `/embed`, or `/tei/{model_id}/embed`, **Then** the response is `400` with error code `unsupported_model_type` and a message pointing to the sparse endpoints.
2. **Given** a sparse model, **When** `GET /info` or `GET /tei/{model_id}/info` addresses it, **Then** the response is `400` `unsupported_model_type` (dense metadata such as `embedding_dimension`/`pooling` does not apply).
3. **Given** a dense model, **When** it is addressed by `/sparse/encode` or `/sparse/{model_id}/encode`, **Then** the response is `400` `unsupported_model_type` with a message pointing to the dense endpoints.
4. **Given** a mixed deployment (one dense, one sparse model), **When** each model is addressed by its matching endpoint family, **Then** both serve requests successfully in the same process.

### User Story 3 - Sparse Model Metadata (Priority: P3)

As a client, I want to retrieve a sparse model's vocabulary size and encoding
parameters, so that I can size my index and reproduce scoring without guessing.

**Why this priority**: Metadata completes the API but does not block encoding.

**Independent Test**: `GET /sparse/info` (and the per-model variant) returns
the model id, resolved max input length, vocabulary dimension, and the four
encoding parameters from the model's `config.json`.

**Acceptance Scenarios**:

1. **Given** a loaded sparse model, **When** `GET /sparse/info` is called, **Then** the response contains `model_id`, `max_input_length`, `dim`, `k1`, `norm_coefficient`, `length_exponent`, and `pool_exponent`.
2. **Given** the per-model path, **When** `GET /sparse/{model_id}/info` is called, **Then** the metadata describes exactly the addressed model (canonical id, even when an alias is used).

### User Story 4 - Documented, Discoverable Sparse API (Priority: P3)

As a developer evaluating the service, I want the sparse endpoints documented
in the API documentation and interactive OpenAPI docs, so that I can discover
and integrate them without reading the source.

**Why this priority**: Documentation does not block the feature's value but is
required by the project's documentation workflow.

**Independent Test**: Consult `/docs` (OpenAPI) and the documentation site and
verify the sparse endpoints, request/response shapes, and the `mode` field are
described.

**Acceptance Scenarios**:

1. **Given** the interactive OpenAPI docs, **When** inspected, **Then** the four sparse paths and their schemas appear with descriptions.
2. **Given** the documentation site, **When** the sparse API page is read, **Then** it documents request/response shapes, the `mode` semantics (document vs query), scoring guidance (dot product), and error behavior.

### Edge Cases

- The default model is sparse: root dense endpoints (`/v1/embeddings`, `/embed`, `/info`) consistently return `400 unsupported_model_type` with guidance; `/sparse/encode` serves the default model normally.
- The default model is dense: `/sparse/encode` returns `400 unsupported_model_type` with guidance; dense endpoints are unaffected.
- `--quantize-int8` is enabled: sparse models load unquantized (the flag is dense-only) with an info log; the rest of the process behaves unchanged.
- A sparse model's `config.json` declares no `max_length`: the resolved limit falls back to the service default (512), exactly as for dense models.
- Unknown `{model_id}` path on sparse routes: `404 not_found`, same as the TEI family.
- Empty `inputs` list, oversized batches, oversized bodies: the same validation errors and status codes as the TEI embed endpoints (`400 invalid_request`, `413 payload_too_large`); a single empty string is one empty input and is accepted, mirroring TEI.
- An unrecognized `mode` value: `400 invalid_request` naming the accepted values.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The service MUST load sparse retrieval models (models whose safetensors store CSR sparse codes, e.g. `minishlab/shimmer`) from Hugging Face ids or local paths. Detection MUST be automatic at load time: dense loading is attempted first, sparse loading second; a model that fails both fails to load with a combined error.
- **FR-002**: `POST /sparse/encode` MUST encode inputs with the default model; `POST /sparse/{model_id}/encode` MUST encode inputs with the model addressed by the path identifier (operator alias or last path segment, per the existing convention).
- **FR-003**: The encode request body MUST accept `inputs` (a single string or a list of strings) and an optional `mode` (`"document"` or `"query"`; default `"document"`). Empty inputs, batches above `--max-batch-size`, and unrecognized `mode` values MUST be rejected with `400 invalid_request`; oversized bodies with `413 payload_too_large`.
- **FR-004**: The encode response MUST be a single CSR matrix covering all inputs in order: `indptr` (length `inputs + 1`), `indices` (ascending within each row), `data` (same length as `indices`), plus `model_id` (canonical), `dim` (vocabulary size), and the echoed `mode`.
- **FR-005**: Encoding MUST apply the model's configured parameters from its `config.json` (`k1`, `norm_coefficient`, `length_exponent`, `pool_exponent`; a missing `pool_exponent` defaults to `0.7` in `model2vec-rs` 0.6.1) and the resolved max input length (operator override, else model `max_length`, else the service default). Per-request parameter overrides are out of scope for v1.
- **FR-006**: `GET /sparse/info` and `GET /sparse/{model_id}/info` MUST return `model_id`, `max_input_length`, `dim`, `k1`, `norm_coefficient`, `length_exponent`, and `pool_exponent` for the addressed sparse model.
- **FR-007**: Dense-serving endpoints (`/v1/embeddings`, `/embed`, `/tei/{model_id}/embed`, `/info`, `/tei/{model_id}/info`) MUST reject sparse models with `400` and error code `unsupported_model_type`, with a message naming the sparse alternative. Sparse endpoints MUST reject dense models symmetrically.
- **FR-008**: The sparse endpoints MUST require a valid `Authorization: Bearer` header when `--api-key` is set, joining the existing protected group; `/health`, `/ready`, `/metrics` remain public.
- **FR-009**: `/v1/models` MUST list sparse and dense models alike with an unchanged response shape; `/health` and `/ready` MUST report both kinds as ready when loaded.
- **FR-010**: The sparse endpoints and schemas MUST appear in the interactive OpenAPI docs and be documented in the documentation site, including `mode` semantics and dot-product scoring guidance.
- **FR-011**: Prometheus request metrics MUST record sparse endpoint requests with the resolved model label, matching the existing metric series conventions.
- **FR-012**: `--quantize-int8` MUST NOT attempt to quantize sparse models; the flag is dense-only and MUST be skipped for them with an info log.

### Key Entities *(include if data involved)*

- **Model kind**: every loaded model is either dense (static embeddings, served by the OpenAI/TEI families) or sparse (CSR codes over the vocabulary, served by the `/sparse` family); the kind is determined at load time and immutable.
- **Sparse encode request**: `inputs` (string or list) plus optional `mode`; stateless, never persisted.
- **Sparse encode response**: one CSR matrix (`indptr`, `indices`, `data`) for the whole batch plus `model_id`, `dim`, and the echoed `mode`.
- **Sparse model metadata**: vocabulary dimension and the four encoding parameters read from the model's `config.json`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `/sparse/encode` on a real sparse model returns a structurally valid CSR matrix for single and batch inputs (row count matches inputs, indices sorted, `data`/`indices` lengths equal, all indices below `dim`).
- **SC-002**: The same text encoded in `document` and `query` mode produces different rows; a relevant document outscores an unrelated one for a related query under dot-product scoring.
- **SC-003**: Every wrong-kind request tested returns `400 unsupported_model_type` with guidance to the matching family, and the dense regression suite passes unchanged (mixed-kind deployments do not alter existing behavior).
- **SC-004**: Sparse metadata endpoints report the model's configured parameters as resolved from `config.json` (a missing `pool_exponent` surfaces as the `model2vec-rs` 0.6.1 default `0.7`).
- **SC-005**: The OpenAPI docs and documentation site describe the sparse API with zero open documentation gaps found in review; `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test` pass.

## Assumptions

- `model2vec-rs` 0.6.1 (already resolved in `Cargo.lock`) provides
  `SparseStaticModel::from_pretrained`, `encode_query`, `encode_document`,
  `SparseRows`, and `SparseConfig`; no dependency upgrade is required.
- v1 exposes encode-only endpoints; clients score with dot products. A
  server-side index/search endpoint family is future work and must not be
  precluded by the v1 contract.
- Shimmer-style models ship a `config.json` containing the sparse encoding
  parameters; a sparse candidate whose parameters cannot be read fails to load
  with an operator-facing error.
- Sparse models produce no dense vectors; dense endpoints never serve them, and
  the `embedding_dimension`/`pooling` metadata does not apply to them.
