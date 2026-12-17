---
status: active
effective_date: 2026-08-15
supersedes: policies/rate_limit_v1.md
tags: [policy, api, rate-limit]
---
# Public API Rate Limits (v2 — Active)

Effective August 15, 2026, this policy replaces v1 (`policies/rate_limit_v1.md`):

- Standard PAT sustained limit: **450 rpm**, with token-bucket burst up to **1,200 rpm** for 10 seconds.
- `/api/v1/vaults/{id}/ask` LLM-backed turns: **60 rpm** per token.
- Enterprise webhook concurrency cap: **24 concurrent deliveries**.
