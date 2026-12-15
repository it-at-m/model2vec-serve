# OpenAI-compatible Embeddings

`model2vec-serve` implements the OpenAI embeddings endpoint so existing clients
can switch to a self-hosted model with only a base-URL change.

## Endpoint

```http
POST /v1/embeddings
```

## Request

### Headers

- `Content-Type: application/json`
- `Authorization: Bearer <api_key>` (when authentication is enabled)

### Body

```json
{
  "input": "Hello world",
  "model": "minishlab/blink-multilingual-64M",
  "encoding_format": "float"
}
```

### Fields

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `input` | `string` or `string[]` | yes | Text(s) to embed |
| `model` | `string` | no | Must match the loaded model id |
| `encoding_format` | `string` | no | `"float"` or `"base64"`; defaults to `"float"` |

### Optional headers (service-specific extension)

`model2vec-serve` supports one additional request header that is **not** part
of the OpenAI contract:

| Header | Value | Effect |
|--------|-------|--------|
| `X-Normalize` | (absent) | Model's configured normalization default — identical to the pre-extension behavior |
| `X-Normalize` | `true` (case-insensitive) | Embeddings are L2-normalized; each vector has length ≈ 1.0 |
| `X-Normalize` | `false` (case-insensitive) | Embeddings are the raw mean-pooled vectors |
| `X-Normalize` | any other value | `400 invalid_request` with the standard error body |

Example:

```bash
curl -X POST http://localhost:8080/v1/embeddings \
  -H 'Content-Type: application/json' \
  -H 'X-Normalize: false' \
  -d '{"input": "Hello world"}'
```

Duplicate `X-Normalize` values in one request are also rejected with
`400 invalid_request`. The header has no effect on the TEI-compatible
endpoints, which accept a `normalize` body field instead. This extension is
documented as an approved deviation from the OpenAI contract in
`specs/009-openai-normalize-header/contracts/openai_embeddings.md`.

## Response

### Status

`200 OK`

### Body

```json
{
  "object": "list",
  "data": [
    {
      "object": "embedding",
      "index": 0,
      "embedding": [0.0123, -0.0456, "..."]
    }
  ],
  "model": "minishlab/blink-multilingual-64M",
  "usage": {
    "prompt_tokens": 2,
    "total_tokens": 2
  }
}
```

When `input` is an array, `data` contains one embedding object per input in the
same order.

### Field descriptions

| Field | Type | Description |
|-------|------|-------------|
| `object` | `string` | Always `"list"` |
| `data` | `EmbeddingObject[]` | One entry per input |
| `model` | `string` | Loaded model identifier |
| `usage.prompt_tokens` | `number` | Estimated tokens in the input |
| `usage.total_tokens` | `number` | Same as `prompt_tokens` |

## Validation rules

- `input` must be non-empty.
- Batch size must not exceed `--max-batch-size`.
- `encoding_format` must be `"float"` or `"base64"`.
- If `model` is supplied, it must match a loaded model id.
- If `model` is omitted, the configured default model is used.

## Errors

| Status | `error` code | Cause |
|--------|--------------|-------|
| `400` | `invalid_request` | Empty input, unsupported encoding, mismatched model, batch too large |
| `401` | `unauthorized` | Missing or invalid API key |
| `422` | `unprocessable_entity` | Malformed JSON |
| `500` | `internal_error` | Model inference failure |

See [Errors](./errors.md) for the error body shape.

## `GET /v1/models`

Lists all loaded models in the standard OpenAI model list format.

### Response

**Status**: `200 OK`

```json
{
  "object": "list",
  "data": [
    {
      "id": "minishlab/blink-multilingual-64M",
      "object": "model",
      "created": 1686935002,
      "owned_by": "minishlab"
    }
  ]
}
```

## Example with curl

```bash
# List models
curl http://localhost:8080/v1/models

# Request embeddings
curl -X POST http://localhost:8080/v1/embeddings \
  -H "Content-Type: application/json" \
  -d '{"input":["Hello","World"],"model":"minishlab/blink-multilingual-64M"}'
```
