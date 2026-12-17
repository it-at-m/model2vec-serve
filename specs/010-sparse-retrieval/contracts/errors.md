# Contract: Error Handling Additions

Extends the base error contract
(`specs/001-model2vec-embedding-api/contracts/errors.md` and
`specs/005-tei-explicit-model-paths/contracts/errors.md`) with one new code for
sparse retrieval support. All other codes, statuses, and body shapes are
unchanged.

## Error body

Every error response remains:

```json
{
  "error": "code",
  "message": "..."
}
```

## New code

| Code | Status | Meaning | Message pattern |
|------|--------|---------|-----------------|
| `unsupported_model_type` | `400` | The addressed model is loaded but its kind (dense/sparse) does not match the endpoint family. | Dense endpoint with a sparse model: `unsupported model type: model '{id}' is a sparse retrieval model; dense embeddings are not available; use the /sparse endpoints instead`. Sparse endpoint with a dense model: `unsupported model type: model '{id}' is a dense embedding model; sparse encoding is not available; use the dense embedding endpoints (/v1/embeddings, /embed, /tei/{model_id}/embed) instead`. |

`GET /info` and `GET /tei/{model_id}/info` use the same code for sparse models
(dense metadata such as `embedding_dimension`/`pooling` does not apply), with
the dense-endpoint guidance message.

## Unchanged codes (applicable to the sparse family)

| Code | Status | Occurrence on sparse endpoints |
|------|--------|-------------------------------|
| `invalid_request` | `400` | Empty `inputs`, batch above `--max-batch-size`, unrecognized `mode`, malformed body. |
| `payload_too_large` | `413` | Body above the request size limit. |
| `unauthorized` | `401` | Missing/invalid bearer token when `--api-key` is set. |
| `not_found` | `404` | Unknown `{model_id}` path on the per-model sparse routes. |
| `internal_error` | `500` | Model inference failure or unexpected internal error. |

## Notes

- Wrong-kind errors are `400`, not `404`: the route exists and the model is
  loaded; the request is not applicable to that model.
- A dense model addressed by a sparse route is `unsupported_model_type`
  (`400`), not `invalid_request`; see the new code above.
- Error messages never expose internal paths, stack traces, or secrets; the
  sparse messages name endpoint families so clients can self-correct.
- `AppError::UnsupportedModelKind` is the new Rust variant backing the new
  code; `From<anyhow::Error>` still maps unexpected failures to
  `internal_error`.
