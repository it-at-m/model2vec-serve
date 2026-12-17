# Contract: Sparse Encode Endpoints

Sparse retrieval model serving (shimmer-style models). The endpoints encode
documents and queries into sparse vectors over the model's vocabulary; scoring
is the client's dot product of a document row and a query row.

## Path identifier

`{model_id}` in the paths below is the model's **path identifier** — the same
convention as the TEI family: the operator-configured alias
(`--model-alias KEY=ALIAS`) or, otherwise, the last segment of the model
identifier. Responses always report the canonical model id. Path identifiers
are unique across **all** loaded models, dense and sparse alike.

## `POST /sparse/encode`

Encodes inputs with the **default model**. The default model must be a sparse
model; a dense default model yields `400 unsupported_model_type`.

**Headers**:
- `Content-Type: application/json`
- `Authorization: Bearer <api_key>` (when authentication is enabled)

**Body**:

```json
{
  "inputs": "Static embeddings encode text without a neural network.",
  "mode": "document"
}
```

- `inputs`: a single string or a list of strings (batch).
- `mode`: optional, `"document"` (default) or `"query"`.

**Response**:

**Status**: `200 OK`

```json
{
  "model_id": "minishlab/shimmer",
  "dim": 76821,
  "mode": "document",
  "indptr": [0, 3],
  "indices": [3, 17, 42],
  "data": [0.83, 1.21, 0.4]
}
```

Row `i` corresponds to input `i`:
columns `indices[indptr[i]..indptr[i+1]]` with values
`data[indptr[i]..indptr[i+1]]`, indices strictly ascending per row,
`indptr.len() == number_of_inputs + 1`. All indices are `< dim`. Values are
non-negative.

**Scoring**: `score(q, d) = Σ_j value(q, j) · value(d, j)` over the columns
`j` present in both rows, where `value(row, j)` is the `data` entry at the
position of `j` within that row's `indices`/`data` range.

**Errors**: `400 invalid_request` (empty/oversized inputs, unrecognized
`mode`), `400 unsupported_model_type` (dense default model), `401
unauthorized`, `413 payload_too_large`, `500 internal_error`. See
[errors.md](./errors.md).

## `POST /sparse/{model_id}/encode`

Encodes inputs with exactly the model addressed by the path. Request and
response are identical to `POST /sparse/encode`; `model_id` in the response is
the addressed model's canonical id.

**Errors**: additionally `404 not_found` (unknown `{model_id}`).

## `GET /sparse/info`

Returns sparse metadata for the **default model**.

**Response**:

**Status**: `200 OK`

```json
{
  "model_id": "minishlab/shimmer",
  "max_input_length": 512,
  "dim": 76821,
  "k1": 1.2,
  "norm_coefficient": 0.7,
  "length_exponent": 0.7,
  "pool_exponent": 2.0
}
```

The parameter values are the model's `config.json` values, except that a
missing `pool_exponent` defaults to `0.7` in `model2vec-rs` 0.6.1 (the
defaulted value is what encoding applies and the metadata returns);
`max_input_length` follows the dense resolution precedence (operator override →
model `max_length` → service default 512).

**Errors**: `400 unsupported_model_type` (default model is dense),
`401 unauthorized`, `500 internal_error`.

## `GET /sparse/{model_id}/info`

Returns sparse metadata for exactly the model addressed by the path (canonical
id in the response, even when an alias is used).

**Errors**: additionally `404 not_found` (unknown `{model_id}`).

## Interaction with the dense families

- Sparse models appear in `/v1/models` and `/health` like any loaded model;
  those responses are unchanged in shape.
- Dense endpoints (`/v1/embeddings`, `/embed`, `/tei/{model_id}/embed`,
  `/info`, `/tei/{model_id}/info`) reject sparse models with `400
  unsupported_model_type`; see [errors.md](./errors.md).
- Sparse endpoints reject dense models symmetrically.
- `--quantize-int8` does not affect sparse models (dense-only optimization).

## Versioning note

v1 is encode-only: the service holds no document index and performs no scoring.
A future server-side index/search family must be additive (new paths); these
contracts do not preclude it.
