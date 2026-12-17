---
id: ADR-014
status: active
effective_date: 2026-04-12
owner: Lin Wei
tags: [architecture, storage, cobalt]
---
# ADR-014: Hot/Warm/Cold Storage Tiering

## Context
Telemetry volume across Helios Meridian clusters grew to 18.4 TB/month in Q1 2026.

## Decision
We adopt a three-tier storage layout governed by [[specs/spec_cobalt]]:
- Hot NVMe tier retains 14 days of raw traces with replication factor 3.
- Warm Parquet tier retains 90 days in regional object storage (Tokyo and Frankfurt).
- Cold Glacier archive retains 730 days with 6-hour restore SLA.

## Consequences
Monthly storage spend dropped from $14,200 to $5,850 (a $8,350 monthly reduction).
Cross-region failover details live in [[runbooks/failover_nordic]].
