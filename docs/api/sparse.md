# Sparse Retrieval API

`model2vec-serve` can serve sparse retrieval models such as
[minishlab/shimmer](https://huggingface.co/minishlab/shimmer) — a BM25
replacement built from static embeddings. Sparse models encode documents and
queries into sparse vectors over the tokenizer vocabulary; scoring is the dot
product of a document row and a query row.

Sparse models are detected automatically at startup (a model that is not a
dense embedding model is loaded as a sparse retrieval model), and can run
side by side with dense models in one process. Dense endpoints reject sparse
models with `400 unsupported_model_type` and vice versa.

## `POST /sparse/encode`

Encodes inputs with the configured default model, which must be a sparse model.

### Headers

- `Content-Type: application/json`
- `Authorization: Bearer <api_key>` (when authentication is enabled)

### Body

```json
{
  "inputs": "Static embeddings encode text without a neural network.",
  "mode": "document"
}
```

- `inputs` may be a single string or a list of strings.
- `mode` is optional: `"document"` (default) pools token codes with BM25-style
  saturation and length normalization — use it when indexing documents.
  `"query"` weights each token by the square root of its count times its own
  code value raised to the configured `norm_coefficient` exponent (tokens
  whose own code value is not positive get zero weight) — use it for search
  queries.

### Response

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

The response is one CSR matrix covering all inputs in order:

| Field | Type | Description |
|-------|------|-------------|
| `model_id` | `string` | Canonical model identifier |
| `dim` | `number` | Vocabulary size; all indices are below this value |
| `mode` | `string` | The applied encoding mode |
| `indptr` | `number[]` | Row offsets; length is inputs + 1 |
| `indices` | `number[]` | Column indices, ascending within each row |
| `data` | `number[]` | Values; same length as `indices` |

Row `i` corresponds to input `i`: columns `indices[indptr[i]..indptr[i+1]]`
with values `data[indptr[i]..indptr[i+1]]`.

### Scoring

Score a document against a query with the dot product of their rows:

```python
import requests

def encode(texts, mode):
    response = requests.post(
        "http://localhost:8080/sparse/encode",
        json={"inputs": texts, "mode": mode},
    )
    response.raise_for_status()
    return response.json()

documents = encode(["Static embeddings are fast.", "It is dangerous to go alone!"], "document")
query = encode(["how do static embeddings work?"], "query")

def row(matrix, i):
    start, end = matrix["indptr"][i], matrix["indptr"][i + 1]
    return dict(zip(matrix["indices"][start:end], matrix["data"][start:end]))

q = row(query, 0)
scores = [sum(w * row(documents, i).get(t, 0.0) for t, w in q.items()) for i in range(2)]
```

## `POST /sparse/{model_id}/encode`

Encodes inputs with exactly the model addressed by the path. `{model_id}` is
the model's path identifier (an operator-configured alias or the last segment
of the model identifier), following the same convention as the TEI per-model
endpoints. Request and response are identical to `POST /sparse/encode`; the
response reports the canonical model id.

Unknown paths return `404 not_found`.

## `GET /sparse/info`

Returns metadata for the default model.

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

The four encoding parameters are read from the model's `config.json` (a
missing `pool_exponent` defaults to `0.7` in `model2vec-rs` 0.6.1) and are
always applied server-side; requests cannot override them. This guarantees
every client scores with the semantics the model was configured for.

## `GET /sparse/{model_id}/info`

Returns metadata for exactly the model addressed by the path (canonical id in
the response, even when an alias is used).

## Validation rules

- An empty `inputs` list is rejected with `400 invalid_request`; a single
  empty string is one empty input and is accepted (mirroring `/embed`).
- Batch size must not exceed `--max-batch-size`.
- `mode` must be `document` or `query`; other values are rejected with
  `400 invalid_request`.
- Request bodies above the size limit return `413 payload_too_large`.
- Dense models addressed on `/sparse/...` return
  `400 unsupported_model_type`.

## Interaction with the dense endpoints

- Sparse models appear in `GET /v1/models` and `GET /health` like any loaded
  model.
- Dense endpoints (`/v1/embeddings`, `/embed`, `/tei/{model_id}/embed`,
  `/info`, `/tei/{model_id}/info`) reject sparse models with
  `400 unsupported_model_type` and a message pointing to the sparse
  endpoints.
- `--quantize-int8` does not apply to sparse models; they always load
  unquantized.

See [errors](./errors.md) for the full error code table.
