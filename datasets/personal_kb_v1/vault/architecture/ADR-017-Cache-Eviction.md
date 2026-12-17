---
id: ADR-017
status: active
effective_date: 2026-06-08
owner: David Brooks
tags: [architecture, cache]
---
# ADR-017: Edge Metadata Cache Eviction

We use an S3-FIFO cache with a hard memory ceiling of 512 MiB per gateway instance.
TTL for vault capability metadata is 45 seconds; revocation events broadcast via Postgres `LISTEN/NOTIFY` within 250 ms.
