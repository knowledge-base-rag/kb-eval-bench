---
id: ADR-016
status: active
effective_date: 2026-05-19
owner: Lin Wei
tags: [architecture, embeddings, search]
---
# ADR-016: Client-Side Hybrid Semantic Search

## Decision
All dense embeddings run locally on the user's workstation or NAS using `intfloat/multilingual-e5-small` (384 dimensions, int8 quantized cache).
Asymmetric prefixes (`query: ` and `passage: `) are mandatory for E5-family models, with a calibrated cosine floor of `0.78`.
BM25 and dense cosine rankings fuse via Reciprocal Rank Fusion (`k = 60`).
