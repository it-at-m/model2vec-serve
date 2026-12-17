# Implementation Plan: Sparse Retrieval Model Support

## Technical Context

- **Language/Version**: Rust 2024 edition, MSRV 1.98
- **Inference crate**: `model2vec-rs` 0.6.1 (already in `Cargo.lock`; sparse
  module verified against docs.rs — see research.md)
- **HTTP framework**: axum 0.8 with tower middleware, utoipa 6 OpenAPI
- **Testing**: contract tests (shape/errors) + integration tests (real shimmer
  model via `hf-hub` dev-dependency), following the existing `tests/` layout
- **Spec source of truth**: `specs/010-sparse-retrieval/spec.md`

## Architecture Decisions (summary)

Full rationale in `research.md`:

1. Dedicated `/sparse` endpoint family (root default-model + per-model paths),
   one encode endpoint with `mode: "document" | "query"` (default document).
2. Response is one CSR matrix per request (`indptr`/`indices`/`data` plus
   `model_id`, `dim`, echoed `mode`).
3. Model kind detection: dense-first load, sparse fallback, combined error.
4. `ModelKind` enum inside `LoadedModel`; single registry, single path index.
5. New `AppError::UnsupportedModelKind` → `400 unsupported_model_type`.
6. Encoding parameters from the model's `config.json` only; no overrides in v1.
7. `--quantize-int8` skipped for sparse models.

## Project Structure

```
src/
├── model/
│   ├── mod.rs              # ModelKind enum; LoadedModel.kind; accessors;
│   │                       #   registry loads dense-first/sparse-fallback
│   ├── embedding.rs        # unchanged dense wrapper
│   └── sparse.rs           # NEW: SparseModel wrapper (load, dim, config copy,
│                           #   encode_document, encode_query)
├── errors.rs               # NEW variant UnsupportedModelKind → 400 code
├── routes/
│   ├── dto.rs              # NEW: SparseEncodeRequest, SparseMode,
│   │                       #   SparseEncodeResponse, SparseInfoResponse
│   ├── sparse.rs           # NEW: 4 handlers + shared validation
│   └── mod.rs              # router entries (protected group), OpenAPI paths
└── state.rs                # unchanged
tests/
├── common/mod.rs           # NEW: sparse fixture helper (shimmer download)
├── sparse_contract.rs      # NEW: shapes, validation, wrong-kind, auth, OpenAPI
└── sparse_integration.rs   # NEW: end-to-end encode + ranking sanity
docs/
└── api/sparse.md           # NEW: documentation page (+ nav/config entry)
```

## Data Flow

1. Startup: `ModelRegistry::load` → per model, `LoadedModel::load` tries dense
   then sparse; the kind is recorded; path identifiers and the default model
   are validated exactly as before (uniqueness across kinds).
2. `POST /sparse/encode`: parse body → validate inputs/mode/batch → resolve
   default model → require sparse kind (else `unsupported_model_type`) →
   `SparseModel::encode_document/query(&inputs, Some(max_input_length))` →
   `SparseRows` → CSR response DTO; `RequestModelId` set before response.
3. `POST /sparse/{model_id}/encode`: same, resolving via `get_by_path`
   (`404 not_found` when absent).
4. Dense handlers: after resolving the loaded model, require dense kind (else
   `unsupported_model_type`); everything else unchanged.
5. `/sparse/info` handlers: require sparse kind, report wrapper metadata.

## Implementation Notes

- The sparse wrapper copies `SparseConfig` values out at load time (the crate
  returns `Option<&SparseConfig>`); encode methods resolve parameters from the
  copy and error if somehow absent.
- `encode_*` take `&[S]` with `S: AsRef<str> + Sync`; pass `&inputs`
  (`Vec<String>`) directly.
- JSON types: `indices` serialize as `u32`, `indptr` as `usize`, `data` as
  `f32` — all JSON-safe.
- utoipa: tag `sparse`; register the four paths and four schemas in `ApiDoc`.
- Metrics: sparse handlers set `RequestModelId` exactly like TEI handlers;
  no metric series changes.
- Auth: sparse routes join the existing protected `api` router group.
- No changes to `config.rs` (no new CLI flags), `docker-compose.yml`, or the
  Helm chart (models are already operator-configured).

## Validation Gates

- `cargo test` (contract + integration + all pre-existing suites)
- `cargo fmt -- --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- Manual quickstart run (`quickstart.md` sections 1–8)
- Docs build (`docs/` VitePress) if available locally
