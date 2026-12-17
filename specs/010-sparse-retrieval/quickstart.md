# Quickstart: Sparse Retrieval Model Support

End-to-end validation for the `/sparse` endpoint family. All commands run from
the repository root.

## 1. Run the service with a sparse model

```bash
cargo run --release -- --model minishlab/shimmer --port 8080
```

The log should show the model resolving as a sparse model (no int8/quantization
lines for it) and the service binding port 8080.

## 2. Encode a document

```bash
curl -s http://localhost:8080/sparse/encode \
  -H 'Content-Type: application/json' \
  -d '{"inputs": "Static embeddings encode text without a neural network.", "mode": "document"}'
```

Expected: `200` with `model_id` = `minishlab/shimmer`, a `dim` greater than
zero, `mode: "document"`, `indptr` of length `2`, `indices` strictly ascending,
and `data` of the same length as `indices`.

## 3. Encode a query and compare

Encode the same text in both modes so the comparison isolates the weighting
formulas:

```bash
curl -s http://localhost:8080/sparse/encode \
  -H 'Content-Type: application/json' \
  -d '{"inputs": "how do static embeddings work?", "mode": "document"}'

curl -s http://localhost:8080/sparse/encode \
  -H 'Content-Type: application/json' \
  -d '{"inputs": "how do static embeddings work?", "mode": "query"}'
```

Expected: both return `200`; the query response has `mode: "query"`. The query
row differs from the document-mode row for the same text (different weighting
formulas).

## 4. Score documents against the query (dot product)

```bash
curl -s http://localhost:8080/sparse/encode \
  -H 'Content-Type: application/json' \
  -d '{"inputs": ["Static embeddings encode text without a neural network.", "It is dangerous to go alone!"], "mode": "document"}'
```

Take row 0 and row 1 from `indptr`/`indices`/`data`, dot each with the query
row from step 3, and verify the related document outscores the unrelated one.

## 5. Sparse metadata

```bash
curl -s http://localhost:8080/sparse/info
```

Expected: `200` with `model_id`, `max_input_length`, `dim`, `k1`,
`norm_coefficient`, `length_exponent`, `pool_exponent`.

## 6. Wrong-kind guardrails

The server from section 1 serves the sparse default; restart it with a dense
default model for the first check:

```bash
# Stop the section 1 server, then run with a dense default model:
cargo run --release -- --model minishlab/potion-base-2M --port 8080
```

```bash
# Dense default model → sparse endpoint must refuse
curl -s http://localhost:8080/sparse/encode \
  -H 'Content-Type: application/json' \
  -d '{"inputs": "hello"}'
# → 400 {"error": "unsupported_model_type", "message": "... use the dense embedding endpoints ..."}
```

Restore the sparse default from section 1 before the second check:

```bash
# Stop the dense-default server, then run the section 1 command again:
cargo run --release -- --model minishlab/shimmer --port 8080
```

```bash
# Sparse model → dense endpoint must refuse
curl -s http://localhost:8080/embed \
  -H 'Content-Type: application/json' \
  -d '{"inputs": "hello"}'
# → 400 {"error": "unsupported_model_type", "message": "... use the /sparse endpoints ..."}
```

## 7. Mixed deployment

Stop the server started in section 1 (restarted in section 6) before launching
this server — it still holds port 8080:

```bash
cargo run --release -- \
  --model minishlab/blink-multilingual-64M \
  --model minishlab/shimmer \
  --default-model minishlab/blink-multilingual-64M \
  --port 8080
```

Verify in one process:

- `POST /embed` (default dense model) works.
- `POST /sparse/shimmer/encode` works for the sparse model.
- `GET /v1/models` lists both models.
- `GET /health` reports both as `ready`.

## 8. Validation and error paths

- `{"inputs": []}` → `400 invalid_request`.
- Batch above `--max-batch-size` → `400 invalid_request`.
- `"mode": "hybrid"` → `400 invalid_request`.
- Unknown path model: `POST /sparse/nope/encode` → `404 not_found`.
- With `--api-key test`: requests without the bearer token → `401 unauthorized`.
- `GET /docs` shows the four sparse paths and their schemas.

## 9. Automated checks

```bash
cargo test
cargo fmt -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

The sparse contract and integration tests
(`tests/sparse_contract.rs`, `tests/sparse_integration.rs`) cover steps 2–8
against a downloaded shimmer fixture.
