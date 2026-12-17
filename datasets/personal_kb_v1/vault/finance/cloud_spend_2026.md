---
fiscal_year: 2026
currency: USD
tags: [finance, cloud, infrastructure]
---
# 2026 Cloud & Inference Spend Breakdown

| Service | Q1 ($) | Q2 ($) | Q3 ($) | Q4 ($) | Primary Region |
|---|---:|---:|---:|---:|---|
| Postgres 17 Managed Cluster | 6,400 | 6,800 | 7,100 | 7,500 | ap-northeast-1 |
| Edge Gateways (Compute) | 9,200 | 10,400 | 11,800 | 13,100 | global |
| Object Storage & Backups | 5,850 | 6,100 | 6,350 | 6,700 | ap-northeast-1 |
| LLM Starter Trial Inference | 3,150 | 4,200 | 5,450 | 6,900 | api-relay |
| Observability & Logs | 2,900 | 3,100 | 3,300 | 3,600 | eu-central-1 |

## Optimization Notes
- Switching edge telemetry to tail-based sampling ([[architecture/ADR-018-Telemetry-Sampling]]) saved $1,400/quarter starting Q3.
- Q4 hardware lab expansion purchase orders are documented in `docs/q4_procurement_schedule.docx`.
