---
status: active
effective_date: 2026-06-01
supersedes: policies/retention_v1.md
tags: [policy, compliance, retention]
---
# Audit Log Retention Policy (v2 — Active)

Effective June 1, 2026, this policy supersedes v1 (`policies/retention_v1.md`).

- Metadata-only API audit logs are retained for **90 days** (reduced from 180 days to minimize metadata footprint).
- Encrypted cold compliance snapshots are retained for **540 days** in regional archival storage.
- User-deleted vault metadata is hard-purged within **72 hours**.
