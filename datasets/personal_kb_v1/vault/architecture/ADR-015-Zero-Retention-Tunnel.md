---
id: ADR-015
status: active
effective_date: 2026-05-01
owner: Kenji Sato
tags: [architecture, privacy, tunnel]
---
# ADR-015: Outbound Zero-Retention Tunnel Protocol

## Summary
Customer vaults never upload raw note bodies or attachment blobs to the control plane.
The local daemon initiates an outbound TLS 1.3 SSE stream on port 443 and executes search/read RPCs locally.

## Protocol Constants
- Protocol version: `2`
- Heartbeat interval: `30 seconds`
- Maximum single RPC payload: `16 MiB`
- Server-side persisted customer note bytes: `0 bytes`
- Trace metadata TTL: `30 days`
