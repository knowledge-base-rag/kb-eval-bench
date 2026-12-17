---
id: ADR-018
status: active
effective_date: 2026-06-22
owner: Elena Rossi
tags: [architecture, observability]
---
# ADR-018: Tail-Based OpenTelemetry Sampling

Normal HTTP 200 spans are sampled at 5%.
All traces with HTTP >= 500 or end-to-end latency exceeding 1,800 ms are retained at 100% for 14 days.
