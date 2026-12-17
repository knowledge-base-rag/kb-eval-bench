---
status: active
component: Cobalt
tags: [spec, storage, cobalt]
---
# Spec-Cobalt: Regional Replication & Integrity Layer

Cobalt enforces chunk-level BLAKE3 checksums prior to object-store commit.
- Minimum erasure coding stripe: `8+4 Reed-Solomon`
- Maximum cross-region replication lag budget: **3.2 seconds** (p99)
- Upstream colocation & bandwidth guarantees are governed by [[vendors/vendor_sla_2026]].
- Backup power audit details are archived in `docs/compliance_audit_summary.pdf`.
