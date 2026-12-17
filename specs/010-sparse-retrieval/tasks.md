# Tasks: Sparse Retrieval Model Support

**Input**: Design documents from `/specs/010-sparse-retrieval/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`

**Tests**: Tests are mandatory. Every behavior change includes tests written first and failing before implementation.

**Organization**: Tasks are grouped by user story to enable independent implementation and testing of each story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (e.g., US1, US2)
- Include exact file paths in descriptions

---

## Phase 1: Setup (Shared Infrastructure)

- [x] T001 [P] Verify `model2vec-rs` 0.6.1 is resolved in `Cargo.lock` and its sparse API matches `specs/010-sparse-retrieval/research.md` (SparseStaticModel::from_pretrained / encode_query / encode_document / SparseRows / SparseConfig); record any drift.
- [x] T002 Create feature branch `010-sparse-retrieval` from `main`.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Model-kind plumbing that every user story consumes.

- [x] T003 Add `src/model/sparse.rs`: `SparseModel` wrapper loading via `SparseStaticModel::from_pretrained(path, None, None)`; expose `dim()`, config parameter accessors (`k1`, `norm_coefficient`, `length_exponent`, `pool_exponent`), `encode_document(&[String], Option<usize>)` and `encode_query(&[String], Option<usize>)` resolving parameters from the stored config and returning the crate's `SparseRows`; loading fails when `config()` is `None`.
- [x] T004 Introduce `ModelKind` (`Dense`/`Sparse`) in `src/model/mod.rs`: `LoadedModel.kind` replaces the dense-only fields (`model`, `embedding_dimension`, `pooling` move into the dense variant); add `as_dense`/`as_sparse`/`is_sparse` accessors; update `LoadedModel::load` to try dense first, then sparse (combined error on double failure); skip int8 quantization for sparse models with an info log; resolve `max_input_length` for both kinds.
- [x] T005 Update dense call sites for the kind enum: `src/routes/tei.rs` (embed, per-model embed, info, per-model info) and `src/routes/embeddings.rs` (create_embeddings) — resolve the dense variant or map to the new `AppError::UnsupportedModelKind` (T006); `/v1/models` and health paths keep listing/reporting all loaded models unchanged.
- [x] T006 Add `AppError::UnsupportedModelKind` in `src/errors.rs` mapped to `400` / code `unsupported_model_type` per `specs/010-sparse-retrieval/contracts/errors.md`.
- [x] T007 [P] Add the sparse fixture helper to `tests/common/mod.rs`: download `minishlab/shimmer` (allow_patterns `config.json`, `tokenizer.json`, `model.safetensors`) into a local snapshot dir and return its path; provide `test_config_with_sparse`-style helpers consistent with the existing ones.

**Checkpoint**: `cargo test` passes with only dense behavior (regression-safe); kind plumbing compiles cleanly.

---

## Phase 3: User Story 1 - Encode Documents and Queries (Priority: P1) 🎯 MVP

**Goal**: `/sparse/encode` and `/sparse/{model_id}/encode` return CSR triples for document and query modes.

### Tests for User Story 1 (MANDATORY) ⚠️

> **NOTE: Write these tests FIRST, ensure they FAIL before implementation.**

- [x] T008 [P] [US1] Contract tests in `tests/sparse_contract.rs`: single string and batch inputs → `200` with `model_id`/`dim`/`mode`/`indptr`/`indices`/`data`; `indptr.len() == inputs + 1`; indices strictly ascending per row; `data.len() == indices.len()`; indices `< dim`; default mode is `document` (FR-003, FR-004).
- [x] T009 [P] [US1] Integration tests in `tests/sparse_integration.rs`: document vs query rows differ for the same text; dot-product ranking puts the related document above the unrelated one (SC-002); per-model path serves the addressed model (canonical id echoed).

### Implementation for User Story 1

- [x] T010 [US1] Add DTOs in `src/routes/dto.rs`: `SparseEncodeRequest` (`inputs: EmbeddingInput`, `mode: SparseMode` with serde default `document`), `SparseMode` enum (`document`/`query`), `SparseEncodeResponse` (`model_id`, `dim`, `mode`, `indptr: Vec<usize>`, `indices: Vec<u32>`, `data: Vec<f32>`) with utoipa schemas (data-model.md).
- [x] T011 [US1] Add `src/routes/sparse.rs` handlers `sparse_encode` (root/default) and `sparse_per_model_encode`: shared validation (empty inputs, batch limit, 413 mapping like TEI), kind check, encoding via the wrapper, CSR response construction, `RequestModelId` set; utoipa path annotations with the documented schemas and error responses.
- [x] T012 [US1] Register the two encode routes in the protected group in `src/routes/mod.rs` and add paths + schemas to `ApiDoc` (FR-008, FR-010).

**Checkpoint**: US1 is independently functional; quickstart sections 2–4 pass.

---

## Phase 4: User Story 2 - Wrong-Kind Guardrails (Priority: P2)

**Goal**: Cross-family requests fail with `400 unsupported_model_type` and guidance; mixed deployments serve both kinds.

### Tests for User Story 2 (MANDATORY) ⚠️

> **NOTE: Write these tests FIRST, ensure they FAIL before implementation.**

- [x] T013 [P] [US2] Contract tests in `tests/sparse_contract.rs`: sparse model via `/embed`, `/v1/embeddings` (body model selection), `/info` → `400` `unsupported_model_type` with the sparse-endpoint guidance (FR-007); dense model via `/sparse/encode` and `/sparse/{model_id}/encode` → mirrored error; mixed-process test: dense and sparse models both served by their families; `/v1/models` lists both; `/health` reports both ready (FR-009, SC-003).

### Implementation for User Story 2

- [x] T014 [US2] Verify/complete the wrong-kind mapping in all dense call sites (T005) and the sparse handlers (T011): messages exactly per `contracts/errors.md`; ensure `From<anyhow::Error>` still maps unexpected failures to `internal_error`.

**Checkpoint**: US2 complete; dense regression suite unchanged.

---

## Phase 5: User Story 3 - Sparse Metadata (Priority: P3)

**Goal**: `/sparse/info` and `/sparse/{model_id}/info` report model metadata.

### Tests for User Story 3 (MANDATORY) ⚠️

> **NOTE: Write these tests FIRST, ensure they FAIL before implementation.**

- [x] T015 [P] [US3] Contract tests in `tests/sparse_contract.rs`: `GET /sparse/info` → `200` with all seven fields (FR-006); per-model variant with an alias reports the canonical id; unknown path → `404 not_found`; dense default model → `400 unsupported_model_type`.

### Implementation for User Story 3

- [x] T016 [US3] Add `SparseInfoResponse` DTO and the two info handlers in `src/routes/sparse.rs`; register routes and OpenAPI entries in `src/routes/mod.rs`.

**Checkpoint**: US3 complete; quickstart section 5 passes.

---

## Phase 6: User Story 4 - Documentation & Discoverability (Priority: P3)

**Goal**: The sparse API is documented in the OpenAPI docs and the documentation site.

### Tests for User Story 4 (MANDATORY) ⚠️

> **NOTE: Write these tests FIRST, ensure they FAIL before implementation.**

- [x] T017 [P] [US4] Contract test in `tests/sparse_contract.rs`: `GET /docs/openapi.json` contains the four sparse paths and the `SparseEncodeRequest`/`SparseEncodeResponse`/`SparseInfoResponse` schemas (FR-010).

### Implementation for User Story 4

- [x] T018 [P] [US4] Add `docs/api/sparse.md` (endpoints, mode semantics, CSR scoring guidance, errors, examples) and register it in the VitePress nav/config; mention sparse support in `README.md` (FR-010).

**Checkpoint**: US4 complete; docs review finds no gaps.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [x] T019 Run the full validation flow from `specs/010-sparse-retrieval/quickstart.md` sections 1–9.
- [x] T020 Run `cargo fmt -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test`; fix all findings.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies.
- **Foundational (Phase 2)**: T003 → T004 → T005/T006 (T007 parallel); blocks all stories.
- **US1 (Phase 3)**: tests (T008, T009) before implementation (T010 → T011 → T012).
- **US2 (Phase 4)**: depends on T005/T006 and T011 (both handler files).
- **US3 (Phase 5)**: depends on T011/T012 (same module/router).
- **US4 (Phase 6)**: T017 after T012; T018 after the API surface exists.
- **Polish (Phase 7)**: last.

### Parallel Opportunities

- T001, T002, T007 in Phase 1/2.
- Contract and integration tests within a story (different files).
- T018 documentation alongside any late code task.

## Notes

- Commit after each task or logical group.
- Verify tests fail before implementing the corresponding behavior.
- Stop at checkpoints to validate stories independently.
