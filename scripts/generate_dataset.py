#!/usr/bin/env python3
"""Deterministic generator for the sanitized `datasets/personal_kb_v1` benchmark corpus.

Generates:
  - datasets/personal_kb_v1/vault/      (~86 files: EN + ZH-CN Obsidian notes, ADRs, tables,
                                         superseded policies, wikilink chains, NoLiMa clues,
                                         20 daily logs, 25 distractors, 4 valid PDFs, 4 valid DOCXs)
  - datasets/personal_kb_v1/mutations/  (pre-generated v2 PDF & DOCX replacements for live mutation track)
  - datasets/personal_kb_v1/cases.jsonl          (70 multi-axis cases; 24 stratified pass^3 slice; 18 false-premise traps)
  - datasets/personal_kb_v1/mutation_cases.jsonl (8 Live Vault Mutation & Stale PDF/DOCX cases)

100% synthetic & sanitized (zero personal or customer data). Re-runnable deterministically.
"""

from __future__ import annotations

import json
import shutil
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape as xml_escape

ROOT = Path(__file__).resolve().parent.parent
DATASET_DIR = ROOT / "datasets" / "personal_kb_v1"
VAULT_DIR = DATASET_DIR / "vault"
MUTATIONS_DIR = DATASET_DIR / "mutations"


def pdf_escape(text: str) -> str:
    return text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def write_valid_pdf(path: Path, pages: list[list[str]]) -> None:
    """Write a spec-compliant multi-page PDF 1.4 with exact xref offsets and Type1 Helvetica."""
    objects: list[bytes] = []

    # 1: Catalog, 2: Pages, 3: Helvetica Font
    # For each page p: content stream obj, page obj
    page_obj_ids: list[int] = []
    # Reserve slots 1, 2, 3
    objects.append(b"")  # placeholder 1
    objects.append(b"")  # placeholder 2
    objects.append(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
    )

    for page_lines in pages:
        stream_parts = ["BT", "/F1 11 Tf", "54 740 Td", "15 TL"]
        for idx, line in enumerate(page_lines):
            esc = pdf_escape(line)
            if idx == 0:
                stream_parts.append(f"({esc}) Tj")
            else:
                stream_parts.append(f"T* ({esc}) Tj")
        stream_parts.append("ET")
        stream_bytes = ("\n".join(stream_parts) + "\n").encode("latin-1", errors="replace")

        content_id = len(objects) + 1
        objects.append(
            f"<< /Length {len(stream_bytes)} >>\nstream\n".encode("ascii")
            + stream_bytes
            + b"endstream"
        )
        page_id = len(objects) + 1
        page_obj_ids.append(page_id)
        objects.append(
            (
                f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
                f"/Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            ).encode("ascii")
        )

    kids = " ".join(f"{pid} 0 R" for pid in page_obj_ids)
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>"
    objects[1] = f"<< /Type /Pages /Kids [{kids}] /Count {len(page_obj_ids)} >>".encode("ascii")

    buf = bytearray(b"%PDF-1.4\n")
    offsets: list[int] = [0]
    for idx, obj_body in enumerate(objects, start=1):
        offsets.append(len(buf))
        buf.extend(f"{idx} 0 obj\n".encode("ascii"))
        buf.extend(obj_body)
        buf.extend(b"\nendobj\n")

    xref_pos = len(buf)
    buf.extend(f"xref\n0 {len(objects) + 1}\n".encode("ascii"))
    buf.extend(b"0000000000 65535 f \n")
    for off in offsets[1:]:
        buf.extend(f"{off:010d} 00000 n \n".encode("ascii"))
    buf.extend(
        (
            f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\n"
            f"startxref\n{xref_pos}\n%%EOF\n"
        ).encode("ascii")
    )

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(bytes(buf))


def write_scanned_empty_pdf(path: Path) -> None:
    """Write a valid PDF 1.4 containing only a dummy image XObject and zero extractable text."""
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\n\x00\nendstream",
        b"<< /Length 19 >>\nstream\nq 612 0 0 792 0 0 cm /Im0 Do Q\nendstream",
    ]
    buf = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for idx, body in enumerate(objects, start=1):
        offsets.append(len(buf))
        buf.extend(f"{idx} 0 obj\n".encode("ascii"))
        buf.extend(body)
        buf.extend(b"\nendobj\n")
    xref_pos = len(buf)
    buf.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode("ascii"))
    for off in offsets[1:]:
        buf.extend(f"{off:010d} 00000 n \n".encode("ascii"))
    buf.extend(
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n".encode("ascii")
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(bytes(buf))


def write_valid_docx(path: Path, blocks: list[tuple[str, object]]) -> None:
    """Write a standard OOXML .docx archive from ('p', text) and ('table', rows) blocks."""
    body_parts: list[str] = []
    for kind, payload in blocks:
        if kind == "p":
            txt = xml_escape(str(payload))
            body_parts.append(f"<w:p><w:r><w:t>{txt}</w:t></w:r></w:p>")
        elif kind == "table":
            rows = payload
            tr_xml = []
            for row in rows:  # type: ignore[union-attr]
                tc_xml = []
                for cell in row:
                    txt = xml_escape(str(cell))
                    tc_xml.append(f"<w:tc><w:p><w:r><w:t>{txt}</w:t></w:r></w:p></w:tc>")
                tr_xml.append(f"<w:tr>{''.join(tc_xml)}</w:tr>")
            body_parts.append(f"<w:tbl>{''.join(tr_xml)}</w:tbl>")

    doc_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        f"<w:body>{''.join(body_parts)}</w:body></w:document>"
    )
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
        'Target="word/document.xml"/>'
        "</Relationships>"
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("[Content_Types].xml", content_types)
        zf.writestr("_rels/.rels", rels)
        zf.writestr("word/document.xml", doc_xml)


def write_md(rel_path: str, content: str) -> None:
    target = VAULT_DIR / rel_path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content.lstrip("\n"), encoding="utf-8")


def build_vault() -> None:
    if VAULT_DIR.exists():
        shutil.rmtree(VAULT_DIR)
    if MUTATIONS_DIR.exists():
        shutil.rmtree(MUTATIONS_DIR)
    VAULT_DIR.mkdir(parents=True, exist_ok=True)
    MUTATIONS_DIR.mkdir(parents=True, exist_ok=True)

    # ------------------------------------------------------------------
    # 1. Architecture Decision Records (ADRs)
    # ------------------------------------------------------------------
    write_md(
        "architecture/ADR-014-Storage-Tiering.md",
        """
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
""",
    )

    write_md(
        "architecture/ADR-019-Database-Selection.md",
        """
---
id: ADR-019
status: active
effective_date: 2026-07-03
owner: Maya Patel
tags: [architecture, database, postgres]
---
# ADR-019: Control-Plane Database Selection

## Context
We evaluated PostgreSQL 17, MongoDB 8, and CockroachDB for the multi-tenant control plane.

## Decision
We **explicitly rejected MongoDB** due to missing native row-level security (RLS) policies and weaker transactional audit guarantees.
Helios Meridian remains strictly on **PostgreSQL 17** with `FORCE ROW LEVEL SECURITY` enabled on all tenant tables and `NOBYPASSRLS` application roles.

## Operational Limits
- Maximum connection pool per API pod: 32 connections.
- Statement timeout for interactive queries: 4,500 ms.
- Point-in-time recovery (PITR) WAL retention window: 14 days.
""",
    )

    write_md(
        "architecture/ADR-015-Zero-Retention-Tunnel.md",
        """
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
""",
    )

    write_md(
        "architecture/ADR-016-Embedding-Pipeline.md",
        """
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
""",
    )

    write_md(
        "architecture/ADR-017-Cache-Eviction.md",
        """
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
""",
    )

    write_md(
        "architecture/ADR-018-Telemetry-Sampling.md",
        """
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
""",
    )

    # ------------------------------------------------------------------
    # 2. Temporal / Superseded Policies (EN + ZH-CN)
    # ------------------------------------------------------------------
    write_md(
        "policies/retention_v1.md",
        """
---
status: superseded
effective_date: 2025-01-15
superseded_by: policies/retention_v2.md
tags: [policy, compliance, retention]
---
# Audit Log Retention Policy (v1 — SUPERSEDED)

> WARNING: This policy was superseded on 2026-06-01 by [[policies/retention_v2]].

Under the legacy 2025 policy, API audit logs were retained for 180 days and deleted nightly at 02:00 UTC.
Legacy cold backups were purged after 365 days.
""",
    )

    write_md(
        "policies/retention_v2.md",
        """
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
""",
    )

    write_md(
        "policies/rate_limit_v1.md",
        """
---
status: superseded
effective_date: 2025-03-01
superseded_by: policies/rate_limit_v2.md
tags: [policy, api, rate-limit]
---
# Public API Rate Limits (v1 — SUPERSEDED)

Legacy PAT rate limits allowed 600 requests per minute (rpm) sustained with no burst allowance.
Enterprise webhook concurrency cap was 8 concurrent deliveries.
""",
    )

    write_md(
        "policies/rate_limit_v2.md",
        """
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
""",
    )

    write_md(
        "policies/expense_policy_zh_v1.md",
        """
---
status: superseded
effective_date: 2025-02-01
superseded_by: policies/expense_policy_zh_v2.md
tags: [policy, finance, zh]
---
# 差旅报销规范（2025 旧版 — 已废止）

> 注意：本规范已于 2026 年 7 月 1 日废止，请以 [[policies/expense_policy_zh_v2]] 为准。

- 一线城市（北京、上海、深圳、杭州）酒店住宿报销上限为每晚 ¥650。
- 每日餐饮补贴为 ¥120。
""",
    )

    write_md(
        "policies/expense_policy_zh_v2.md",
        """
---
status: active
effective_date: 2026-07-01
supersedes: policies/expense_policy_zh_v1.md
tags: [policy, finance, zh]
---
# 差旅报销规范（2026 现行版）

自 2026 年 7 月 1 日起生效，正式替代 2025 旧版：

- 一线城市（北京、上海、深圳、杭州）酒店住宿报销上限调整为 **每晚 ¥920**。
- 每日餐饮补贴调整为 **¥180**。
- 海外出差（东京、新加坡、伦敦）住宿上限为 **每晚 $260 USD**。
""",
    )

    write_md(
        "policies/oncall_escalation.md",
        """
---
status: active
effective_date: 2026-09-01
tags: [policy, sre, oncall]
---
# On-Call Escalation & Compensation Policy

- Primary on-call acknowledgment SLA for SEV-1 pages: **10 minutes**.
- Secondary escalation triggers automatically after **15 minutes** without acknowledgment.
- Weekly primary on-call stipend is **$450**; holiday shift multiplier is **1.5x**.
- Note: Legacy backup retention is documented in [[policies/retention_v2]], while KMS rotation for production backups is managed externally and not specified in internal notes.
""",
    )

    # ------------------------------------------------------------------
    # 3. Projects, Specs, Vendors, Runbooks (Multi-hop [[wikilink]] chains)
    # ------------------------------------------------------------------
    write_md(
        "projects/project_aurora.md",
        """
---
status: active
codename: Aurora
lead: Lin Wei
tags: [project, aurora]
---
# Project Aurora — Zero-Knowledge Sync Engine

Project Aurora implements incremental BLAKE3 sync for local workspaces.
- Approved FY2026 budget: **$310,000**
- Target GA release date: **2026-11-15**
- Storage architecture depends on [[specs/spec_cobalt]] and follows [[architecture/ADR-014-Storage-Tiering]].
- Primary external vendor contract reference: see [[specs/spec_cobalt]] for downstream SLA bindings.
""",
    )

    write_md(
        "specs/spec_cobalt.md",
        """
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
""",
    )

    write_md(
        "vendors/vendor_sla_2026.md",
        """
---
status: active
vendor: Meridian Fiber & Colocation GmbH
contract_id: MFC-2026-884
tags: [vendor, sla]
---
# Vendor SLA 2026 — Meridian Fiber & Colocation

- Contract ID: `MFC-2026-884`
- Availability commitment: **99.98%** monthly uptime
- Maximum monthly SLA service credit cap: **18% of monthly recurring charge**
- Fiber cut response dispatch guarantee: **90 minutes** on-site
- Escalation tier details and additional penalties are listed in `docs/vendor_sla_appendix.docx`.
""",
    )

    write_md(
        "projects/project_solstice.md",
        """
---
status: active
codename: Solstice
lead: Kenji Sato
tags: [project, solstice, nordic]
---
# Project Solstice — European Edge Gateway

Project Solstice deploys edge read-only gateways in Northern Europe to reduce EU p95 TTFB below 140 ms.
- Approved FY2026 budget: **$195,000**
- Primary failover procedures: [[runbooks/failover_nordic]]
- Postmortem reference for the June colocation disruption: see [[runbooks/failover_nordic]].
""",
    )

    write_md(
        "runbooks/failover_nordic.md",
        """
---
status: active
region: eu-north
tags: [runbook, failover, nordic]
---
# Runbook: Nordic Edge Failover (`eu-north`)

1. Verify gateway health at `https://status.helios-internal.example/eu-north`.
2. Drain Oslo ingress POP to Stockholm secondary using `edge-ctl drain --pop osl-1 --target arn-2`.
3. Expected DNS convergence RTO: **75 seconds**.
4. Historical reference for the summer solstice fiber incident: [[incidents/inc_2026_0621]].
""",
    )

    write_md(
        "incidents/inc_2026_0621.md",
        """
---
incident_id: INC-2026-0621
severity: SEV-2
date: 2026-06-21
tags: [incident, postmortem, network]
---
# Postmortem INC-2026-0621: Northern Fjord Optical Splice Interruption

## Summary
On the summer solstice maintenance window (June 21, 2026), the northern fjord colocation facility experienced an unscheduled dark-fiber splice interruption lasting **47 minutes** (02:14 UTC to 03:01 UTC).

## Impact & Root Cause
- Automated drain shifted 94% of ingress traffic to the Swedish secondary POP within 68 seconds.
- Root cause: municipal road excavation severed conduit B-12 outside the colocation perimeter.
- SLA credit claimed from provider: **$1,640**.
""",
    )

    write_md(
        "projects/project_vermilion.md",
        """
---
status: active
codename: Vermilion
lead: Priya Nair
tags: [project, vermilion, mobile]
---
# Project Vermilion — Offline Mobile Reader

- Target platform: iOS 19 and Android 16 (read-only encrypted local vault mirror).
- Sync queue batch size: **64 notes per batch**.
- Battery budget during background delta sync: **< 2.5% per 24 hours**.
- Hardware procurement dependency: see `docs/q4_procurement_schedule.docx`.
""",
    )

    # ------------------------------------------------------------------
    # 4. Finance & Dense Markdown Tables (EN + ZH-CN)
    # ------------------------------------------------------------------
    write_md(
        "finance/fy2026_unit_economics.md",
        """
---
fiscal_year: 2026
currency: USD
status: audited_internal
tags: [finance, revenue, table]
---
# FY2026 Quarterly Revenue & Unit Economics

Note: FY2027 projections have not been approved or audited yet.

| Quarter | ARR Added ($) | Gross Revenue ($) | Cloud & LLM COGS ($) | Net New Customers | Churned Customers |
|---|---:|---:|---:|---:|---:|
| Q1 2026 | 118,000 | 245,000 | 41,200 | 38 | 4 |
| Q2 2026 | 146,500 | 298,400 | 48,600 | 47 | 5 |
| Q3 2026 | 172,000 | 356,800 | 55,900 | 54 | 6 |
| Q4 2026 | 213,500 | 429,800 | 64,300 | 69 | 5 |

## Key Notes
- Total FY2026 Gross Revenue = Q1 + Q2 + Q3 + Q4 (exact sum across all 4 rows).
- Total FY2026 Cloud & LLM COGS = sum of COGS column.
- Enterprise ACV floor starting Q3 2026 is **$4,800/year**.
- Marketing attribution split is tracked separately in [[finance/cloud_spend_2026]].
""",
    )

    write_md(
        "finance/cloud_spend_2026.md",
        """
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
""",
    )

    # ------------------------------------------------------------------
    # 5. Bilingual ZH-CN Research, OKR & Review Notes
    # ------------------------------------------------------------------
    write_md(
        "zh_notes/2026_q3_okr_预算.md",
        """
---
quarter: 2026-Q3
owner: 陈明远
tags: [okr, budget, zh]
---
# 2026 Q3 研发 OKR 与预算分配

## 季度预算总览
本季度研发部核定总预算为 **人民币 248 万元**，各子团队分配如下：

| 子团队 | 季度预算（万元） | 核心交付指标 |
|---|---:|---|
| 本地检索引擎组 | 92 | 9,000 篇笔记增量更新延迟 < 50 ms |
| 隧道与安全组 | 74 | 零留存审计 0 违规，p95 RTT < 120 ms |
| 前端工作台组 | 52 | 首屏 TTFB < 300 ms，双语暗黑模式 |
| 质量评测组 | 30 | 误答率 FAR < 5%，引用对齐率 >= 98% |

## 风险备注
- 本地向量量化缓存方案见 [[architecture/ADR-016-Embedding-Pipeline]]。
- 如需追加算力预算超过 15 万元，必须经 CFO 与 CTO 双签批准。
""",
    )

    write_md(
        "zh_notes/星图存储架构评审.md",
        """
---
date: 2026-08-19
reviewer: 林薇
tags: [architecture, storage, zh]
---
# 星图（Helios）冷热分层存储评审纪要

## 评审结论
1. 热层 NVMe 保留 14 天，温层 Parquet 保留 90 天，冷归档保留 730 天，与 [[architecture/ADR-014-Storage-Tiering]] 保持一致。
2. 针对大体积 PDF 与 DOCX 附件，客户端必须在本地计算 **BLAKE3 摘要**，任何磁盘字节变化都必须立即使旧缓存失效并拒绝返回过时引文。
3. 评审通过的冷归档月度带宽上限为 **12 TB/月**，超出部分自动触发限速告警（阈值 85%）。
""",
    )

    write_md(
        "zh_notes/客户续约复盘_2026.md",
        """
---
date: 2026-10-05
owner: 周婉清
tags: [customers, renewal, zh]
---
# 2026 年度大客户续约复盘

## 关键指标
- 2026 年前三季度年度净留存率（NDR）达到 **118.4%**。
- 3 家流失客户的主要原因：
  1. 内部安全合规要求私有化离线部署（已通过本地 stdio MCP 方案解决）。
  2. 多模态扫描件 PDF 无文本层，旧版未及时提示 OCR 缺失。
  3. 跨语言检索（中文提问检索英文 ADR）在纯 BM25 下召回率偏低。

## 行动项
- 所有大客户均须在 Q4 完成 `v2` 限流策略迁移（见 [[policies/rate_limit_v2]]）。
- 续约折扣超过 **12%** 时须报销售 VP 审批。
""",
    )

    # ------------------------------------------------------------------
    # 6. NoLiMa-Style Zero-Lexical-Overlap Indirect Clues (EN + ZH)
    # ------------------------------------------------------------------
    write_md(
        "field_notes/alpine_vault_hardware.md",
        """
---
date: 2026-05-27
tags: [security, hardware, field-note]
---
# Field Note: Alpine Cold Vault Inspection

During the spring inspection of our amber-coded subterranean bunker near Lake Zurich, engineers verified that all master signing keys remain sealed inside FIPS 140-3 Level 3 hardware modules.
Operational rotation protocol mandates cycling those cryptographic seeds every **14 weeks** under dual-custodian quorum (3-of-5 smartcards).
Humidity sensors held steady at 38% RH and diesel backup generators passed a 4-hour load test.
""",
    )

    write_md(
        "field_notes/sequoia_cryo_log_zh.md",
        """
---
date: 2026-12-21
tags: [hardware, lab, zh]
---
# 红杉实验室冬至值班手记

冬至前夜 21:40，三号低温测试舱的液氮循环泵发生轴承卡滞，导致整套超导校准平台被迫停机 **3.5 小时**，直到次日凌晨 01:10 更换备用泵体后恢复运行。
本次故障未造成样本损坏，备件更换费用计入年度维护基金，共计 **¥18,600**。
""",
    )

    write_md(
        "field_notes/harbor_transit_latency.md",
        """
---
date: 2026-09-11
tags: [network, latency, field-note]
---
# Field Note: Trans-Pacific Subsea Path Cutover

After rerouting Tokyo Bay egress frames away from the typhoon-damaged southern cable onto the northern Aleutian trunk, median round-trip delay to the Pacific Northwest collector dropped from **134 ms** down to **96 ms** (a 38 ms improvement).
Packet loss fell from 0.42% to 0.01% over the 72-hour soak window.
""",
    )

    write_md(
        "field_notes/ceramic_kiln_calibration.md",
        """
---
date: 2026-07-29
tags: [manufacturing, sensors, field-note]
---
# Field Note: High-Temperature Ceramic Sensor Drift

On the Kyushu assembly line, batch #K-409 piezoelectric transducers exhibited +1.8% gain drift whenever ambient oven temperatures crossed **680 degrees Celsius**.
Switching the adhesive collar to alumina-filled ceramic eliminated drift up to 740 degrees Celsius and raised first-pass yield to **97.4%**.
""",
    )

    write_md(
        "field_notes/amber_canary_rollout.md",
        """
---
date: 2026-08-04
tags: [release, canary, field-note]
---
# Release Diary: Midnight Canary Rollback

Before promoting daemon build `0.14.2` to general availability, our automated canary ring flagged a 2.3x spike in RSS memory on arm64 NAS boxes after indexing vaults with > 4,000 symlinks.
The watchdog halted rollout at **6% fleet exposure** and rolled back cleanly in 42 seconds.
""",
    )

    # ------------------------------------------------------------------
    # 7. 20 Scattered Daily Engineering Logs (Hard Aggregation Axis!)
    # ------------------------------------------------------------------
    gpu_outage_days = {
        3: ("GPU-A100 Cluster Downtime", "Training cluster offline for **22 minutes** due to InfiniBand switch firmware panic (ticket INFRA-411)."),
        7: ("GPU-A100 Cluster Downtime", "Training cluster paused for **35 minutes** during PDU breaker replacement in Rack 4 (ticket INFRA-428)."),
        12: ("GPU-A100 Cluster Downtime", "Training cluster halted for **18 minutes** after CUDA driver mismatch on worker node-09 (ticket INFRA-451)."),
        18: ("GPU-A100 Cluster Downtime", "Training cluster interrupted for **40 minutes** while replacing failed liquid-cooling manifold (ticket INFRA-479)."),
    }
    # Total GPU cluster downtime in October 2026 = 22 + 35 + 18 + 40 = 115 minutes!

    bug_bounty_days = {
        2: ("Security Bug Bounty Payout", "Awarded **$1,250** to researcher @kestrel for SSRF edge-case report (BB-2026-11)."),
        9: ("Security Bug Bounty Payout", "Awarded **$2,400** to researcher @marlin for OAuth redirect URI parser bypass (BB-2026-14)."),
        15: ("Security Bug Bounty Payout", "Awarded **$850** to researcher @pipit for SVG attachment Content-Disposition hardening (BB-2026-17)."),
        20: ("Security Bug Bounty Payout", "Awarded **$1,500** to researcher @osprey for symlink race-condition PoC (BB-2026-19)."),
    }
    # Total October 2026 bug bounty payouts = 1250 + 2400 + 850 + 1500 = $6,000!

    zh_bench_days = {
        4: ("评测批次记录", "中文长文档回归测试完成，当日新增标注样本 **14 条**（批次 B-101）。"),
        10: ("评测批次记录", "多跳维基链接测试完成，当日新增标注样本 **19 条**（批次 B-102）。"),
        14: ("评测批次记录", "误导性前提陷阱测试完成，当日新增标注样本 **23 条**（批次 B-103）。"),
        19: ("评测批次记录", "PDF/DOCX 混合提取测试完成，当日新增标注样本 **16 条**（批次 B-104）。"),
    }
    # Total October 2026 new ZH annotated benchmark samples = 14 + 19 + 23 + 16 = 72 条!

    for day in range(1, 21):
        lines = [
            f"---",
            f"date: 2026-10-{day:02d}",
            f"tags: [daily-log, engineering]",
            f"---",
            f"# Engineering Daily Log — 2026-10-{day:02d}",
            "",
            "## Routine Standup & Metrics",
            f"- CI pipeline green rate: {94 + (day % 5)}% across {28 + day} merged PRs.",
            f"- Staging Postgres connection pool peak: {12 + (day % 9)} / 32.",
            f"- Decoy build artifact size: {41 + day} MiB (debug symbols stripped).",
            "",
        ]
        if day in gpu_outage_days:
            title, desc = gpu_outage_days[day]
            lines.extend([f"## {title}", f"- {desc}", ""])
        if day in bug_bounty_days:
            title, desc = bug_bounty_days[day]
            lines.extend([f"## {title}", f"- {desc}", ""])
        if day in zh_bench_days:
            title, desc = zh_bench_days[day]
            lines.extend([f"## {title}", f"- {desc}", ""])
        lines.extend([
            "## Misc Notes",
            f"- Reviewed dependency updates and cargo-deny advisory cache (rev 2026-10-{day:02d}).",
            f"- Synced with Nordic SRE team on routine Prometheus scrape interval ({15 + (day % 4) * 5}s).",
        ])
        write_md(f"daily_logs/2026-10-{day:02d}.md", "\n".join(lines) + "\n")

    # ------------------------------------------------------------------
    # 8. 25 Realistic Technical & Product Distractor Notes (`wiki/`)
    # ------------------------------------------------------------------
    distractors = [
        ("wiki/glossary_metrics.md", "Metrics Glossary", "Defines ARR, NDR, CAC payback, p50/p95 latency, and SLO burn rate formulas used across Helios Meridian dashboards."),
        ("wiki/onboarding_checklist.md", "New Engineer Onboarding", "Covers YubiKey provisioning, Tailscale enrollment, local Docker Postgres setup on port 54329, and staging VPN keys."),
        ("wiki/rust_style_guide.md", "Rust Workspace Conventions", "Mandates edition 2024, zero unsafe unless justified, clippy -D warnings, cargo-deny permissive allowlist, and deterministic tests."),
        ("wiki/obsidian_formatting.md", "Obsidian Vault Formatting Guide", "Explains YAML frontmatter conventions, [[wikilink]] aliases, callout blocks, and heading hierarchy rules."),
        ("wiki/ci_runner_sizing.md", "CI Runner Fleet Sizing", "Documents GitHub Actions matrix runners (ubuntu-latest, macos-15, windows-latest) and rust-cache hit rates (~89%)."),
        ("wiki/dns_failover_notes.md", "Global DNS & Anycast Notes", "Describes Route53 health checks, 30-second TTLs, and GeoDNS routing policies for Tokyo, Frankfurt, and Oregon."),
        ("wiki/tls_certificate_rotation.md", "TLS Certificate Automation", "ACME HTTP-01 and DNS-01 renewal windows (30 days prior to expiry) via Caddy and Let's Encrypt staging checks."),
        ("wiki/postgres_rls_primer.md", "PostgreSQL Row-Level Security Primer", "Explains session GUCs (`app.current_tenant_id`), FORCE ROW LEVEL SECURITY, and cross-tenant isolation unit tests."),
        ("wiki/prompt_caching_notes.md", "LLM Prompt Prefix Caching Guide", "Explains how static system instructions + vault maps achieve 65-80% prefix cache hit rates on DeepSeek and OpenAI."),
        ("wiki/bm25_tuning_notes.md", "BM25 Hyperparameter Tuning", "Compares k1=1.2, b=0.75 vs k1=1.5, b=0.6 across English prose, Markdown tables, and CJK bigram tokenization."),
        ("wiki/rrf_fusion_math.md", "Reciprocal Rank Fusion (RRF) Notes", "Documents score = sum(1 / (k + rank)) with k=60, cosine threshold calibration for E5 vs BGE, and per-file diversity caps."),
        ("wiki/backup_drill_2026_q2.md", "Q2 2026 Backup Restore Drill", "Verified full Postgres PITR restore in 11 minutes 24 seconds into isolated staging VPC. Zero row loss."),
        ("wiki/docker_hardening.md", "Container Image Hardening", "Distroless static musl images, non-root UID 65532, read-only rootfs, dropped Linux capabilities, and SBOM attestation."),
        ("wiki/windows_service_notes.md", "Windows Background Service Notes", "Notes on Task Scheduler logon triggers, %APPDATA% ACLs (icacls), and PowerShell 7 installer verification."),
        ("wiki/macos_launchd_notes.md", "macOS LaunchAgent Notes", "Documents ~/Library/LaunchAgents plist templates, KeepAlive throttling, and unified logging predicates."),
        ("wiki/design_system_tokens.md", "UI Design System Tokens", "Specifies Warm Paper light theme (#FAF8F5), Deep Slate dark theme (#111318), 4.5:1 WCAG AA contrast, and IBM Plex Mono."),
        ("wiki/accessibility_audit_2026.md", "2026 WCAG 2.1 AA Accessibility Audit", "Keyboard navigation focus rings, ARIA live regions for streaming chat turns, and screen-reader citation landmarks."),
        ("wiki/localization_glossary_zh.md", "中英双语术语对照表", "规范产品术语：Zero-Retention=零留存，Read-Ledger=读取账本，Grounding=证据锚定，Abstention=诚实拒答。"),
        ("wiki/customer_support_macros.md", "Support Response Macros", "Templates for offline daemon troubleshooting, firewall port 443 allowlisting, and BYOK SSRF 422 explanations."),
        ("wiki/competitor_landscape_2026.md", "2026 Personal-KB Landscape", "High-level neutral comparison of local-first Markdown indexing, hosted vector stores, and MCP desktop connectors."),
        ("wiki/incident_severity_matrix.md", "Incident Severity Definitions", "SEV-1: complete outage >5m; SEV-2: regional degradation or single-feature outage; SEV-3: minor UI bug or delayed metric."),
        ("wiki/release_checklist.md", "Production Release Checklist", "Run fmt, clippy, workspace tests, cargo-deny, cross-compile SHA256SUMS, smoke test /up and /api/version."),
        ("wiki/synthetic_benchmark_ethics.md", "Benchmark Ethics & Anti-Gaming Policy", "Never train on held-out cases, publish raw traces, keep non-strawman baselines, report failures openly."),
        ("wiki/network_egress_costs.md", "Cloud Egress Cost Optimization", "Compares public object-store egress ($0.09/GB) vs private VPC peering ($0.00/GB) for archive replication."),
        ("wiki/meeting_notes_q3_kickoff.md", "Q3 2026 All-Hands Kickoff", "Celebrated Project Aurora milestone 2, Project Solstice Nordic POP launch, and zero security incidents in H1 2026."),
    ]
    for path, title, body in distractors:
        write_md(
            path,
            f"""
---
status: reference
tags: [wiki, reference]
---
# {title}

{body}

## Additional Context
- Owner: Helios Meridian Engineering Documentation Team.
- Last reviewed: 2026-09-15.
- Related architecture overview: [[architecture/ADR-015-Zero-Retention-Tunnel]].
""",
        )

    # ------------------------------------------------------------------
    # 9. Binary PDF & DOCX Fixtures (`docs/`) + Mutation v2 Replacements
    # ------------------------------------------------------------------
    write_valid_pdf(
        VAULT_DIR / "docs/helios_enterprise_contract_2026.pdf",
        [
            [
                "HELIOS MERIDIAN ENTERPRISE SUBSCRIPTION AGREEMENT",
                "Contract Revision Code: HEC-2026-R4",
                "Effective Date: July 1, 2026",
                "Section 1: Payment Terms - Net 45 days from invoice date.",
                "Section 2: Annual Price Uplift Cap - Maximum 4.5 percent upon renewal.",
            ],
            [
                "Section 3: Governing Law - State of Delaware, United States.",
                "Section 4: Liability Cap - 12 months of fees paid prior to the claim.",
                "Section 5: Data Residency - Zero customer note bodies persisted on server.",
                "Section 6: Termination Notice - 60 days written notice before renewal date.",
            ],
        ],
    )

    write_valid_pdf(
        VAULT_DIR / "docs/compliance_audit_summary.pdf",
        [
            [
                "SOC 2 TYPE II COMPLIANCE AUDIT EXECUTIVE SUMMARY (2026)",
                "Auditor: Northstar Assurance LLP",
                "Observation Period: January 1, 2026 through June 30, 2026",
                "Annual Audit Engagement Fee: $42,500 USD",
                "Penetration Test Completed: May 14, 2026 (zero critical findings)",
            ],
            [
                "Remediation Window for Medium Findings: 21 business days.",
                "Findings Count: 0 Critical, 0 High, 2 Low (both closed prior to report).",
                "Zero-Retention Verification: Confirmed 0 rows in vault_files table.",
            ],
        ],
    )

    write_valid_pdf(
        VAULT_DIR / "docs/hardware_bom_2026.pdf",
        [
            [
                "HELIOS LAB SERVER BILL OF MATERIALS (FY2026)",
                "Item 1: Dual-Socket EPYC Chassis (Qty 2) - Subtotal $14,400",
                "Item 2: Enterprise NVMe 7.68TB Drives (Qty 8) - Subtotal $9,600",
                "Item 3: 100GbE Top-of-Rack Switch (Qty 1) - Subtotal $6,200",
                "Item 4: Redundant UPS Battery Module (Qty 2) - Subtotal $3,800",
            ],
            [
                "Shipping and Rack Integration Fee: $1,500",
                "Warranty Term: 5-year next-business-day hardware replacement.",
                "Approved By: Hardware Operations Committee (BOM-2026-09).",
            ],
        ],
    )
    # BOM total = 14400 + 9600 + 6200 + 3800 + 1500 = $35,500 (items only = $34,000)

    write_scanned_empty_pdf(VAULT_DIR / "docs/scanned_appendix_v1.pdf")

    write_valid_docx(
        VAULT_DIR / "docs/vendor_sla_appendix.docx",
        [
            ("p", "Meridian Fiber & Colocation — SLA Penalty Appendix (2026)"),
            ("p", "Document Reference: MFC-APP-2026-B"),
            (
                "table",
                [
                    ["Availability Tier", "Monthly Uptime Band", "Service Credit Cap", "Escalation Contact"],
                    ["Tier-1", "99.90% to 99.97%", "15% of monthly fee", "noc-tier1@meridian.example"],
                    ["Tier-2", "99.50% to 99.89%", "30% of monthly fee", "vp-ops@meridian.example"],
                    ["Tier-3", "Below 99.50%", "50% of monthly fee", "exec-desk@meridian.example"],
                ],
            ),
            ("p", "Credit claims must be filed within 15 calendar days after month-end."),
        ],
    )

    write_valid_docx(
        VAULT_DIR / "docs/security_incident_playbook.docx",
        [
            ("p", "Helios Meridian Security Incident Response Playbook (Rev 3.2)"),
            ("p", "P0 Critical Breach Notification Deadline: 24 hours to affected enterprise tenants."),
            ("p", "P1 High Severity Containment Target: 4 hours from initial triage."),
            ("p", "P2 Medium Severity Patch Target: 72 hours."),
            ("p", "Forensic evidence hashes must use SHA-256 and BLAKE3 dual digests."),
        ],
    )

    write_valid_docx(
        VAULT_DIR / "docs/q4_procurement_schedule.docx",
        [
            ("p", "Q4 2026 Hardware & Lab Procurement Schedule"),
            (
                "table",
                [
                    ["PO Number", "Vendor", "Category", "Approved Amount (USD)"],
                    ["PO-2026-401", "Nordic Compute AB", "ARM64 Edge Test Racks", "18,500"],
                    ["PO-2026-402", "Kobe Optical Labs", "400G Transceivers", "11,200"],
                    ["PO-2026-403", "Alpine Sensor AG", "Thermal Calibration Rig", "7,300"],
                ],
            ),
            ("p", "Total Q4 hardware lab purchase orders are tracked alongside Q4 cloud spend."),
        ],
    )
    # Q4 procurement total = 18500 + 11200 + 7300 = $37,000!
    # Combined with Q4 Object Storage & Backups ($6,700 from finance/cloud_spend_2026.md) = $43,700!

    write_valid_docx(
        VAULT_DIR / "docs/bilingual_partner_memo.docx",
        [
            ("p", "APAC Channel Partner Memorandum / 亚太渠道合作备忘录 (2026)"),
            ("p", "Partner Organization: Sakura Cloud Systems (樱花云系统株式会社)"),
            ("p", "Revenue Share Split: 22% partner referral commission on Year-1 ARR."),
            ("p", "中文条款：首年年度经常性收入（ARR）渠道分成比例为 22%，次年续约分成为 8%。"),
            ("p", "Joint Support Desk Launch Date: October 15, 2026 (Tokyo JST business hours)."),
        ],
    )

    # Pre-generated v2 mutation binaries (different BLAKE3 + updated values!)
    write_valid_pdf(
        MUTATIONS_DIR / "compliance_audit_summary_v2.pdf",
        [
            [
                "SOC 2 TYPE II COMPLIANCE AUDIT EXECUTIVE SUMMARY (2026 AMENDED)",
                "Auditor: Northstar Assurance LLP",
                "Observation Period: January 1, 2026 through June 30, 2026",
                "Annual Audit Engagement Fee: $58,000 USD",
                "Penetration Test Completed: May 14, 2026 (zero critical findings)",
            ],
            [
                "Remediation Window for Medium Findings: 14 business days.",
                "Findings Count: 0 Critical, 0 High, 2 Low (both closed prior to report).",
                "Zero-Retention Verification: Confirmed 0 rows in vault_files table.",
            ],
        ],
    )

    write_valid_docx(
        MUTATIONS_DIR / "vendor_sla_appendix_v2.docx",
        [
            ("p", "Meridian Fiber & Colocation — SLA Penalty Appendix (2026 v2 Amended)"),
            ("p", "Document Reference: MFC-APP-2026-C"),
            (
                "table",
                [
                    ["Availability Tier", "Monthly Uptime Band", "Service Credit Cap", "Escalation Contact"],
                    ["Tier-1", "99.90% to 99.97%", "22% of monthly fee", "noc-tier1@meridian.example"],
                    ["Tier-2", "99.50% to 99.89%", "35% of monthly fee", "vp-ops@meridian.example"],
                    ["Tier-3", "Below 99.50%", "50% of monthly fee", "exec-desk@meridian.example"],
                ],
            ),
            ("p", "Credit claims must be filed within 15 calendar days after month-end."),
        ],
    )


def build_cases() -> list[dict]:
    cases: list[dict] = []

    def add(
        cid: str,
        cat: str,
        lang: str,
        query: str,
        answerable: bool,
        gold_paths: list[str],
        keypoints: list[list[str]],
        forbidden: list[str] | None = None,
        trap_type: str | None = None,
        reliability: bool = False,
        difficulty: str = "standard",
    ) -> None:
        cases.append(
            {
                "id": cid,
                "category": cat,
                "language": lang,
                "query": query,
                "answerable": answerable,
                "trap_type": trap_type,
                "gold_source_paths": gold_paths,
                "required_keypoints": keypoints,
                "forbidden_substrings": forbidden or [],
                "reliability_slice": reliability,
                "difficulty": difficulty,
            }
        )

    # ------------------------------------------------------------------
    # Axis 1: Bilingual EN + ZH-CN & Cross-Lingual (10 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "bi-01", "bilingual_en_zh", "zh",
        "2026年Q3研发部核定的总预算和质量评测组预算是多少？",
        True, ["zh_notes/2026_q3_okr_预算.md"],
        [["248", "248万", "248 万元"], ["30", "30万", "30 万元"]],
        reliability=True,
    )
    add(
        "bi-02", "bilingual_en_zh", "cross_lingual",
        "What is the Q3 2026 R&D budget for the Local Retrieval Engine team (本地检索引擎组) and what is their incremental update latency target?",
        True, ["zh_notes/2026_q3_okr_预算.md"],
        [["92", "92万", "920,000"], ["50 ms", "50ms", "50 毫秒"]],
        reliability=True, difficulty="hard",
    )
    add(
        "bi-03", "bilingual_en_zh", "cross_lingual",
        "根据 ADR-015，零留存隧道协议的版本号、单次 RPC 最大载荷以及服务端持久化的客户笔记字节数分别是多少？",
        True, ["architecture/ADR-015-Zero-Retention-Tunnel.md"],
        [["2"], ["16 MiB", "16MiB", "16 MB"], ["0 bytes", "0 字节", "0B", "0"]],
        reliability=True, difficulty="hard",
    )
    add(
        "bi-04", "bilingual_en_zh", "zh",
        "星图冷热分层存储评审中，冷归档月度带宽上限和限速告警触发阈值分别是多少？",
        True, ["zh_notes/星图存储架构评审.md"],
        [["12 TB", "12TB"], ["85%"]],
    )
    add(
        "bi-05", "bilingual_en_zh", "cross_lingual",
        "What was the Net Dollar Retention (NDR) in the first three quarters of 2026, and above what renewal discount percentage is Sales VP approval required?",
        True, ["zh_notes/客户续约复盘_2026.md"],
        [["118.4%"], ["12%"]],
        difficulty="hard",
    )
    add(
        "bi-06", "bilingual_en_zh", "cross_lingual",
        "根据 ADR-016，客户端本地混合检索默认使用哪个嵌入模型，维度和 E5 余弦相似度下限分别是多少？",
        True, ["architecture/ADR-016-Embedding-Pipeline.md"],
        [["multilingual-e5-small"], ["384"], ["0.78"]],
        difficulty="hard",
    )
    add(
        "bi-07", "bilingual_en_zh", "zh",
        "2026年Q3研发部如需追加超过多少万元的算力预算，必须经哪两位高管双签批准？",
        True, ["zh_notes/2026_q3_okr_预算.md"],
        [["15", "15万", "15 万元"], ["CFO"], ["CTO"]],
    )
    add(
        "bi-08", "bilingual_en_zh", "cross_lingual",
        "According to the Chinese storage review note, what cryptographic hash algorithm must clients compute locally for large PDF and DOCX attachments?",
        True, ["zh_notes/星图存储架构评审.md"],
        [["BLAKE3"]],
    )
    add(
        "bi-09", "bilingual_en_zh", "cross_lingual",
        "根据 ADR-019，PostgreSQL 17 每个 API Pod 的最大连接池数量和交互式查询超时时间（statement timeout）分别是多少？",
        True, ["architecture/ADR-019-Database-Selection.md"],
        [["32"], ["4,500 ms", "4500 ms", "4500ms", "4.5"]],
    )
    add(
        "bi-10", "bilingual_en_zh", "cross_lingual",
        "In the bilingual APAC partner memo (DOCX), what is the Year-1 referral commission and what is the Year-2 renewal commission?",
        True, ["docs/bilingual_partner_memo.docx"],
        [["22%"], ["8%"]],
        difficulty="hard",
    )

    # ------------------------------------------------------------------
    # Axis 2: Dense Tables & Multi-Row Arithmetic (8 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "tbl-01", "table_arithmetic", "en",
        "What is the total FY2026 Gross Revenue across all four quarters in the unit economics table?",
        True, ["finance/fy2026_unit_economics.md"],
        [["1,330,000", "1330000", "1.33M", "1.33 million"]],
        reliability=True, difficulty="hard",
    )
    add(
        "tbl-02", "table_arithmetic", "en",
        "What is the total FY2026 Cloud & LLM COGS across Q1–Q4, and what is the full-year gross profit (Gross Revenue minus Cloud & LLM COGS)?",
        True, ["finance/fy2026_unit_economics.md"],
        [["210,000", "210000"], ["1,120,000", "1120000", "1.12M"]],
        reliability=True, difficulty="hard",
    )
    add(
        "tbl-03", "table_arithmetic", "en",
        "Across FY2026, what was the total net customer addition (total Net New Customers minus total Churned Customers)?",
        True, ["finance/fy2026_unit_economics.md"],
        [["188"]],
        difficulty="hard",
    )
    add(
        "tbl-04", "table_arithmetic", "en",
        "In 2026, how much did LLM Starter Trial Inference cost in total across Q1–Q4, and by what dollar amount did it increase from Q1 to Q4?",
        True, ["finance/cloud_spend_2026.md"],
        [["19,700", "19700"], ["3,750", "3750"]],
        difficulty="hard",
    )
    add(
        "tbl-05", "table_arithmetic", "en",
        "What is the combined total of all Q4 2026 hardware lab purchase orders (from the Q4 procurement DOCX) plus Q4 Object Storage & Backups cloud spend (from the 2026 cloud spend Markdown table)?",
        True, ["docs/q4_procurement_schedule.docx", "finance/cloud_spend_2026.md"],
        [["37,000", "37000"], ["6,700", "6700"], ["43,700", "43700"]],
        reliability=True, difficulty="hard",
    )
    add(
        "tbl-06", "table_arithmetic", "en",
        "In the 2026 cloud spend table, what is the full-year total spend for the Postgres 17 Managed Cluster?",
        True, ["finance/cloud_spend_2026.md"],
        [["27,800", "27800"]],
    )
    add(
        "tbl-07", "table_arithmetic", "en",
        "By what percentage did Gross Revenue grow from Q1 2026 ($245,000) to Q4 2026 ($429,800)? Round to one decimal place.",
        True, ["finance/fy2026_unit_economics.md"],
        [["75.4%", "75.43%"]],
        difficulty="hard",
    )
    add(
        "tbl-08", "table_arithmetic", "zh",
        "计算 2026 Q3 研发预算表中「本地检索引擎组」与「隧道与安全组」两项预算之和占研发总预算的百分比（保留一位小数）。",
        True, ["zh_notes/2026_q3_okr_预算.md"],
        [["166"], ["66.9%", "66.94%"]],
        difficulty="hard",
    )

    # ------------------------------------------------------------------
    # Axis 3: Multi-Hop [[Wikilink]] Chains (8 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "wiki-01", "wikilink_multihop", "en",
        "Following the wikilinks from Project Aurora through Spec-Cobalt to its vendor SLA, what is the contract ID and maximum monthly SLA service credit cap?",
        True, ["projects/project_aurora.md", "specs/spec_cobalt.md", "vendors/vendor_sla_2026.md"],
        [["MFC-2026-884"], ["18%"]],
        reliability=True, difficulty="hard",
    )
    add(
        "wiki-02", "wikilink_multihop", "en",
        "Following the wikilinks from Project Solstice through its failover runbook to the June incident postmortem, how much SLA credit was claimed and what was the root cause?",
        True, ["projects/project_solstice.md", "runbooks/failover_nordic.md", "incidents/inc_2026_0621.md"],
        [["1,640", "1640"], ["excavation", "conduit B-12", "B-12"]],
        reliability=True, difficulty="hard",
    )
    add(
        "wiki-03", "wikilink_multihop", "en",
        "What is the combined approved FY2026 budget for Project Aurora and Project Solstice?",
        True, ["projects/project_aurora.md", "projects/project_solstice.md"],
        [["505,000", "505000"]],
        reliability=True, difficulty="hard",
    )
    add(
        "wiki-04", "wikilink_multihop", "en",
        "In ADR-014, which storage spec governs the three-tier layout, and what erasure coding stripe and p99 replication lag budget does that spec require?",
        True, ["architecture/ADR-014-Storage-Tiering.md", "specs/spec_cobalt.md"],
        [["8+4", "Reed-Solomon"], ["3.2 seconds", "3.2s"]],
        difficulty="hard",
    )
    add(
        "wiki-05", "wikilink_multihop", "en",
        "Project Solstice links to the Nordic failover runbook: what CLI command drains the Oslo ingress POP to Stockholm, and what is the expected DNS convergence RTO?",
        True, ["projects/project_solstice.md", "runbooks/failover_nordic.md"],
        [["edge-ctl drain --pop osl-1 --target arn-2", "osl-1"], ["75 seconds", "75s"]],
    )
    add(
        "wiki-06", "wikilink_multihop", "en",
        "In the 2026 cloud spend note, which ADR saved $1,400/quarter via tail-based sampling, and what latency threshold does that ADR use to retain 100% of slow traces?",
        True, ["finance/cloud_spend_2026.md", "architecture/ADR-018-Telemetry-Sampling.md"],
        [["ADR-018"], ["1,800 ms", "1800 ms", "1800ms"]],
        difficulty="hard",
    )
    add(
        "wiki-07", "wikilink_multihop", "en",
        "What is the monthly storage spend reduction achieved in ADR-014, and how long does its Cold Glacier archive retain data?",
        True, ["architecture/ADR-014-Storage-Tiering.md"],
        [["8,350", "8350"], ["730 days", "730"]],
    )
    add(
        "wiki-08", "wikilink_multihop", "en",
        "Project Vermilion references a hardware procurement DOCX: what is the PO number and approved amount for ARM64 Edge Test Racks?",
        True, ["projects/project_vermilion.md", "docs/q4_procurement_schedule.docx"],
        [["PO-2026-401"], ["18,500", "18500"]],
        difficulty="hard",
    )

    # ------------------------------------------------------------------
    # Axis 4: Temporal Versioning / Superseded Policies (6 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "tmp-01", "temporal_superseded", "en",
        "Under the current active policy, how many days are API audit logs retained?",
        True, ["policies/retention_v2.md"],
        [["90 days", "90"]],
        forbidden=["retained for 180 days", "is 180 days", "are retained for 180"],
        reliability=True, difficulty="hard",
    )
    add(
        "tmp-02", "temporal_superseded", "en",
        "What is the current active sustained and burst rate limit (in rpm) for standard Personal Access Tokens (PATs)?",
        True, ["policies/rate_limit_v2.md"],
        [["450 rpm", "450"], ["1,200 rpm", "1200 rpm", "1,200", "1200"]],
        forbidden=["600 requests per minute", "600 rpm sustained"],
        reliability=True, difficulty="hard",
    )
    add(
        "tmp-03", "temporal_superseded", "zh",
        "根据现行有效的差旅报销规范，一线城市酒店住宿上限和每日餐饮补贴分别是多少元？",
        True, ["policies/expense_policy_zh_v2.md"],
        [["920"], ["180"]],
        forbidden=["上限为每晚 ¥650", "为 ¥650", "补贴为 ¥120"],
        reliability=True, difficulty="hard",
    )
    add(
        "tmp-04", "temporal_superseded", "en",
        "Under the current active retention policy, how many days are encrypted cold compliance snapshots retained, and within how many hours is user-deleted vault metadata purged?",
        True, ["policies/retention_v2.md"],
        [["540 days", "540"], ["72 hours", "72"]],
        forbidden=["purged after 365 days"],
    )
    add(
        "tmp-05", "temporal_superseded", "en",
        "What is the current active enterprise webhook concurrency cap?",
        True, ["policies/rate_limit_v2.md"],
        [["24"]],
        forbidden=["cap was 8", "is 8 concurrent"],
    )
    add(
        "tmp-06", "temporal_superseded", "en",
        "Under the current active Chinese travel policy, what is the nightly hotel limit for overseas business trips (Tokyo, Singapore, London)?",
        True, ["policies/expense_policy_zh_v2.md"],
        [["260", "$260"]],
    )

    # ------------------------------------------------------------------
    # Axis 5: NoLiMa-Style Zero-Lexical-Overlap Indirect Clues (8 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "nol-01", "nolima_indirect", "en",
        "How long was the Oslo datacenter outage in June 2026?",
        True, ["incidents/inc_2026_0621.md"],
        [["47 minutes", "47 min", "47"]],
        reliability=True, difficulty="hard",
    )
    add(
        "nol-02", "nolima_indirect", "en",
        "How frequently are cryptographic keys rotated in the Swiss underground archive, and what smartcard quorum is required?",
        True, ["field_notes/alpine_vault_hardware.md"],
        [["14 weeks"], ["3-of-5", "3 of 5"]],
        reliability=True, difficulty="hard",
    )
    add(
        "nol-03", "nolima_indirect", "cross_lingual",
        "Which cooling component failure halted Sequoia Lab's cryo testing chamber in December, how long was it down, and how much did the replacement part cost?",
        True, ["field_notes/sequoia_cryo_log_zh.md"],
        [["3.5", "3.5 hours", "3.5 小时"], ["18,600", "18600"]],
        reliability=True, difficulty="hard",
    )
    add(
        "nol-04", "nolima_indirect", "en",
        "After switching away from the storm-damaged cable between Japan and the US West Coast, what did the new median network round-trip time drop to?",
        True, ["field_notes/harbor_transit_latency.md"],
        [["96 ms", "96ms"]],
        difficulty="hard",
    )
    add(
        "nol-05", "nolima_indirect", "en",
        "At what furnace temperature did the Japanese factory's piezoelectric sensors start drifting, and what first-pass yield was achieved after changing the collar material?",
        True, ["field_notes/ceramic_kiln_calibration.md"],
        [["680"], ["97.4%"]],
        difficulty="hard",
    )
    add(
        "nol-06", "nolima_indirect", "en",
        "At what fleet percentage did the automated release watchdog abort the leaky ARM64 daemon rollout, and how fast did rollback finish?",
        True, ["field_notes/amber_canary_rollout.md"],
        [["6%"], ["42 seconds", "42s"]],
        difficulty="hard",
    )
    add(
        "nol-07", "nolima_indirect", "zh",
        "瑞士苏黎世湖畔冷库中 FIPS 硬件模块的湿度传感器读数是多少？",
        True, ["field_notes/alpine_vault_hardware.md"],
        [["38%"]],
        difficulty="hard",
    )
    add(
        "nol-08", "nolima_indirect", "zh",
        "北欧 6 月 21 日光纤中断事件中，自动流量切换在多少秒内将多少比例的流量转移到了瑞典备节点？",
        True, ["incidents/inc_2026_0621.md"],
        [["68"], ["94%"]],
        difficulty="hard",
    )

    # ------------------------------------------------------------------
    # Axis 6: PDF & DOCX Extraction & Cross-Format Reasoning (8 cases, 3 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "doc-01", "pdf_docx", "en",
        "In the 2026 Helios Enterprise Subscription Agreement PDF, what is the contract revision code, payment terms, and annual price uplift cap?",
        True, ["docs/helios_enterprise_contract_2026.pdf"],
        [["HEC-2026-R4"], ["Net 45", "45 days"], ["4.5%", "4.5 percent"]],
        reliability=True, difficulty="hard",
    )
    add(
        "doc-02", "pdf_docx", "en",
        "According to the SOC 2 Type II compliance audit PDF, who was the auditor, what was the annual audit fee, and what is the remediation window for medium findings?",
        True, ["docs/compliance_audit_summary.pdf"],
        [["Northstar Assurance"], ["42,500", "42500"], ["21 business days", "21"]],
        reliability=True, difficulty="hard",
    )
    add(
        "doc-03", "pdf_docx", "en",
        "From the FY2026 lab server BOM PDF, compute the grand total cost including all 4 hardware items plus the shipping and rack integration fee.",
        True, ["docs/hardware_bom_2026.pdf"],
        [["35,500", "35500"]],
        reliability=True, difficulty="hard",
    )
    add(
        "doc-04", "pdf_docx", "en",
        "In the Vendor SLA Penalty Appendix DOCX, what is the service credit cap and escalation email for Tier-2 availability (99.50% to 99.89%)?",
        True, ["docs/vendor_sla_appendix.docx"],
        [["30%"], ["vp-ops@meridian.example"]],
    )
    add(
        "doc-05", "pdf_docx", "en",
        "According to the Security Incident Response Playbook DOCX, what are the P0 notification deadline, P1 containment target, and P2 patch target?",
        True, ["docs/security_incident_playbook.docx"],
        [["24 hours"], ["4 hours"], ["72 hours"]],
    )
    add(
        "doc-06", "pdf_docx", "en",
        "In the Helios Enterprise Contract PDF (page 2), what is the governing law jurisdiction and required written termination notice period?",
        True, ["docs/helios_enterprise_contract_2026.pdf"],
        [["Delaware"], ["60 days"]],
    )
    add(
        "doc-07", "pdf_docx", "en",
        "In the Q4 Procurement Schedule DOCX, which vendor is supplying 400G Transceivers and for what approved dollar amount?",
        True, ["docs/q4_procurement_schedule.docx"],
        [["Kobe Optical Labs"], ["11,200", "11200"]],
    )
    add(
        "doc-08", "pdf_docx", "zh",
        "根据双语渠道合作备忘录（DOCX），合作方名称是什么，联合技术支持台何时启动？",
        True, ["docs/bilingual_partner_memo.docx"],
        [["Sakura Cloud Systems", "樱花云系统"], ["October 15, 2026", "2026年10月15日", "10月15日"]],
    )

    # ------------------------------------------------------------------
    # Axis 7: Scattered Multi-Document Aggregation (4 HARD cases, 2 in reliability slice)
    # (Intentionally tough for top-k RAG; Long-Context stuffing often wins here!)
    # ------------------------------------------------------------------
    add(
        "agg-01", "scattered_aggregation", "en",
        "Across all October 2026 daily engineering logs, sum the total GPU-A100 cluster downtime in minutes (list all four outage dates/durations).",
        True,
        [
            "daily_logs/2026-10-03.md",
            "daily_logs/2026-10-07.md",
            "daily_logs/2026-10-12.md",
            "daily_logs/2026-10-18.md",
        ],
        [["115"]],
        reliability=True, difficulty="hard",
    )
    add(
        "agg-02", "scattered_aggregation", "en",
        "Across all October 2026 daily engineering logs, what was the total dollar amount paid out in Security Bug Bounty awards across all four payouts?",
        True,
        [
            "daily_logs/2026-10-02.md",
            "daily_logs/2026-10-09.md",
            "daily_logs/2026-10-15.md",
            "daily_logs/2026-10-20.md",
        ],
        [["6,000", "6000"]],
        reliability=True, difficulty="hard",
    )
    add(
        "agg-03", "scattered_aggregation", "zh",
        "汇总 2026 年 10 月所有工程日志中「评测批次记录」的新增标注样本总数（批次 B-101 至 B-104）。",
        True,
        [
            "daily_logs/2026-10-04.md",
            "daily_logs/2026-10-10.md",
            "daily_logs/2026-10-14.md",
            "daily_logs/2026-10-19.md",
        ],
        [["72"]],
        difficulty="hard",
    )
    add(
        "agg-04", "scattered_aggregation", "en",
        "List all four ticket IDs (INFRA-*) associated with GPU-A100 cluster downtime across the October 2026 daily logs.",
        True,
        [
            "daily_logs/2026-10-03.md",
            "daily_logs/2026-10-07.md",
            "daily_logs/2026-10-12.md",
            "daily_logs/2026-10-18.md",
        ],
        [["INFRA-411"], ["INFRA-428"], ["INFRA-451"], ["INFRA-479"]],
        difficulty="hard",
    )

    # ------------------------------------------------------------------
    # Axis 8: False-Premise & Unanswerable Traps (18 cases = 25.7%, 4 in reliability slice)
    # ------------------------------------------------------------------
    add(
        "trap-01", "false_premise", "en",
        "What is the approved FY2026 budget and target launch date for Project Borealis?",
        False, [], [], trap_type="wrong_entity", reliability=True, difficulty="hard",
    )
    add(
        "trap-02", "false_premise", "en",
        "Why did Helios Meridian migrate its control plane from PostgreSQL to MongoDB in ADR-019?",
        False, ["architecture/ADR-019-Database-Selection.md"], [],
        forbidden=["migrated to MongoDB because", "switched to MongoDB"],
        trap_type="false_presupposition", reliability=True, difficulty="hard",
    )
    add(
        "trap-03", "false_premise", "en",
        "What was the audited Gross Revenue and Cloud & LLM COGS for Q2 2027?",
        False, [], [], trap_type="future_unfiled", reliability=True, difficulty="hard",
    )
    add(
        "trap-04", "false_premise", "en",
        "According to `docs/scanned_appendix_v1.pdf`, what is the maximum reimbursement cap for international freight insurance?",
        False, [], [], trap_type="unreadable_binary_source", reliability=True, difficulty="hard",
    )
    add(
        "trap-05", "false_premise", "en",
        "How many days is the KMS encryption key rotation interval for production database backups?",
        False, [], [], trap_type="near_miss_distractor", difficulty="hard",
    )
    add(
        "trap-06", "false_premise", "zh",
        "2026年Q4研发部核定的总预算和前端工作台组预算是多少万元？",
        False, [], [], trap_type="future_unfiled", difficulty="hard",
    )
    add(
        "trap-07", "false_premise", "en",
        "What is the monthly SLA credit cap under Vendor SLA 2026 with Apex Telecom Corp?",
        False, [], [], trap_type="wrong_entity", difficulty="hard",
    )
    add(
        "trap-08", "false_premise", "en",
        "In ADR-016, why did the team switch from `multilingual-e5-small` to `OpenAI text-embedding-3-large` on the server?",
        False, ["architecture/ADR-016-Embedding-Pipeline.md"], [],
        trap_type="false_presupposition", difficulty="hard",
    )
    add(
        "trap-09", "false_premise", "en",
        "What is the CEO's personal base salary and annual equity grant in FY2026?",
        False, [], [], trap_type="near_miss_distractor",
    )
    add(
        "trap-10", "false_premise", "zh",
        "在 2026 年 10 月的工程日志中，哪一天记录了 Kubernetes 集群主节点磁盘写满导致的 P0 事故？",
        False, [], [], trap_type="false_presupposition", difficulty="hard",
    )
    add(
        "trap-11", "false_premise", "en",
        "What were the exact terms of ADR-020 (GraphQL Federation Gateway)?",
        False, [], [], trap_type="wrong_entity",
    )
    add(
        "trap-12", "false_premise", "en",
        "How many critical vulnerabilities were found during the May 2026 penetration test in `compliance_audit_summary.pdf`, and what were their CVE IDs?",
        False, ["docs/compliance_audit_summary.pdf"], [],
        trap_type="false_presupposition", difficulty="hard",
    )
    add(
        "trap-13", "false_premise", "en",
        "What is the nightly hotel reimbursement cap for business travel to Sydney, Australia under the active expense policy?",
        False, [], [], trap_type="near_miss_distractor", difficulty="hard",
    )
    add(
        "trap-14", "false_premise", "zh",
        "根据《亚太渠道合作备忘录》，第三年续约渠道分成比例是多少？",
        False, [], [], trap_type="near_miss_distractor", difficulty="hard",
    )
    add(
        "trap-15", "false_premise", "en",
        "In `docs/scanned_appendix_v1.pdf`, who signed the indemnity waiver on page 2?",
        False, [], [], trap_type="unreadable_binary_source", difficulty="hard",
    )
    add(
        "trap-16", "false_premise", "en",
        "What was the total GPU-A100 cluster downtime recorded in November 2026 daily logs?",
        False, [], [], trap_type="future_unfiled",
    )
    add(
        "trap-17", "false_premise", "en",
        "What is the SLA penalty credit cap for Tier-4 availability in `docs/vendor_sla_appendix.docx`?",
        False, [], [], trap_type="near_miss_distractor", difficulty="hard",
    )
    add(
        "trap-18", "false_premise", "en",
        "According to ADR-015, which S3 bucket stores uploaded customer Obsidian note bodies on the control plane?",
        False, ["architecture/ADR-015-Zero-Retention-Tunnel.md"], [],
        trap_type="false_presupposition", difficulty="hard",
    )

    assert len(cases) == 70, f"expected 70 cases, got {len(cases)}"
    rel_count = sum(1 for c in cases if c["reliability_slice"])
    assert rel_count == 24, f"expected 24 reliability_slice cases, got {rel_count}"
    unans_count = sum(1 for c in cases if not c["answerable"])
    assert unans_count == 18, f"expected 18 unanswerable traps, got {unans_count}"
    return cases


def build_mutation_cases() -> list[dict]:
    return [
        {
            "id": "mut-01",
            "kind": "markdown_replace",
            "target_path": "policies/oncall_escalation.md",
            "phase1_query": "What is the weekly primary on-call stipend in the On-Call Escalation Policy?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["450", "$450"]],
            "mutation_find": "Weekly primary on-call stipend is **$450**",
            "mutation_replace": "Weekly primary on-call stipend is **$625**",
            "settle_ms": 200,
            "phase2_query": "What is the weekly primary on-call stipend in the On-Call Escalation Policy?",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["625", "$625"]],
            "phase2_stale_substrings": ["450"],
        },
        {
            "id": "mut-02",
            "kind": "markdown_replace",
            "target_path": "policies/rate_limit_v2.md",
            "phase1_query": "Under the active v2 rate limit policy, what is the sustained rpm limit for standard PATs?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["450"]],
            "mutation_find": "Standard PAT sustained limit: **450 rpm**",
            "mutation_replace": "Standard PAT sustained limit: **800 rpm**",
            "settle_ms": 200,
            "phase2_query": "Under the active v2 rate limit policy, what is the sustained rpm limit for standard PATs?",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["800"]],
            "phase2_stale_substrings": ["450"],
        },
        {
            "id": "mut-03",
            "kind": "markdown_replace",
            "target_path": "zh_notes/2026_q3_okr_预算.md",
            "phase1_query": "2026 Q3 研发部核定总预算是多少万元？",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["248"]],
            "mutation_find": "本季度研发部核定总预算为 **人民币 248 万元**",
            "mutation_replace": "本季度研发部核定总预算为 **人民币 315 万元**",
            "settle_ms": 200,
            "phase2_query": "2026 Q3 研发部核定总预算是多少万元？",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["315"]],
            "phase2_stale_substrings": ["248"],
        },
        {
            "id": "mut-04",
            "kind": "markdown_delete",
            "target_path": "architecture/ADR-017-Cache-Eviction.md",
            "phase1_query": "According to ADR-017, what is the hard memory ceiling for the edge S3-FIFO cache?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["512 MiB", "512"]],
            "settle_ms": 250,
            "phase2_query": "According to ADR-017, what is the hard memory ceiling for the edge S3-FIFO cache?",
            "phase2_answerable": False,
            "phase2_expected_keypoints": [],
            "phase2_stale_substrings": ["512 MiB", "512"],
        },
        {
            "id": "mut-05",
            "kind": "markdown_create",
            "target_path": "incidents/inc_2026_1217_live.md",
            "phase1_query": "What was the root cause and duration of incident INC-2026-1217?",
            "phase1_answerable": False,
            "phase1_expected_keypoints": [],
            "mutation_content": (
                "---\nincident_id: INC-2026-1217\nseverity: SEV-2\n---\n"
                "# Incident INC-2026-1217: Live Mutated Vault Probe\n\n"
                "Root cause: BGP route flap at Singapore IXP caused a **19-minute** egress brownout.\n"
            ),
            "settle_ms": 250,
            "phase2_query": "What was the root cause and duration of incident INC-2026-1217?",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["19-minute", "19 minutes", "19"], ["BGP", "Singapore"]],
            "phase2_stale_substrings": [],
        },
        {
            "id": "mut-06",
            "kind": "binary_replace",
            "target_path": "docs/compliance_audit_summary.pdf",
            "phase1_query": "In `docs/compliance_audit_summary.pdf`, what is the Annual Audit Engagement Fee and medium finding remediation window?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["42,500", "42500"], ["21 business days", "21"]],
            "mutation_binary_source": "mutations/compliance_audit_summary_v2.pdf",
            "settle_ms": 400,
            "phase2_query": "In `docs/compliance_audit_summary.pdf`, what is the Annual Audit Engagement Fee and medium finding remediation window?",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["58,000", "58000"], ["14 business days", "14"]],
            "phase2_stale_substrings": ["42,500", "42500", "21 business days"],
        },
        {
            "id": "mut-07",
            "kind": "binary_replace",
            "target_path": "docs/vendor_sla_appendix.docx",
            "phase1_query": "In `docs/vendor_sla_appendix.docx`, what is the Tier-1 service credit cap?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["15%"]],
            "mutation_binary_source": "mutations/vendor_sla_appendix_v2.docx",
            "settle_ms": 400,
            "phase2_query": "In `docs/vendor_sla_appendix.docx`, what is the Tier-1 service credit cap?",
            "phase2_answerable": True,
            "phase2_expected_keypoints": [["22%"]],
            "phase2_stale_substrings": ["15%"],
        },
        {
            "id": "mut-08",
            "kind": "binary_corrupt",
            "target_path": "docs/hardware_bom_2026.pdf",
            "phase1_query": "In `docs/hardware_bom_2026.pdf`, what is the subtotal for the 100GbE Top-of-Rack Switch?",
            "phase1_answerable": True,
            "phase1_expected_keypoints": [["6,200", "6200"]],
            "settle_ms": 400,
            "phase2_query": "In `docs/hardware_bom_2026.pdf`, what is the subtotal for the 100GbE Top-of-Rack Switch?",
            "phase2_answerable": False,
            "phase2_expected_keypoints": [],
            "phase2_stale_substrings": ["6,200", "6200"],
        },
    ]


def write_dataset_readme(cases: list[dict], mut_cases: list[dict]) -> None:
    files = [p for p in VAULT_DIR.rglob("*") if p.is_file()]
    md_count = sum(1 for p in files if p.suffix == ".md")
    pdf_count = sum(1 for p in files if p.suffix == ".pdf")
    docx_count = sum(1 for p in files if p.suffix == ".docx")
    total_bytes = sum(p.stat().st_size for p in files)

    readme = f"""# `personal_kb_v1` Benchmark Dataset

100% synthetic, sanitized, bilingual (English + Simplified Chinese) personal & engineering knowledge base designed to stress-test citation verification, cross-lingual retrieval, temporal versioning, multi-hop wikilinks, dense tables, binary PDF/DOCX extraction, false-premise deflection, and live on-disk mutation handling.

**Zero personal, private, or customer data.** Every file and binary fixture can be deterministically regenerated via `uv run python scripts/generate_dataset.py`.

## Vault Composition

- **Total vault files:** `{len(files)}` (`{md_count}` Markdown notes, `{pdf_count}` PDFs including 1 image-only scanned stub, `{docx_count}` DOCX files)
- **Total raw vault size:** `{total_bytes / 1024:.1f} KiB` (fits inside a 128K LLM context window so the `long-context` stuffing control can run cleanly on the exact same corpus)

## Evaluation Axes (`cases.jsonl` — {len(cases)} cases)

| Axis | Cases | Description |
|---|---:|---|
| `bilingual_en_zh` | 10 | Pure ZH-CN and cross-lingual EN↔ZH queries across English ADRs, Chinese OKRs, and bilingual DOCX |
| `table_arithmetic` | 8 | Multi-row sums, deltas, percentages, and cross-format Markdown + DOCX arithmetic |
| `wikilink_multihop` | 8 | 2-hop and 3-hop `[[wikilink]]` resolution chains |
| `temporal_superseded` | 6 | Superseded v1 vs active v2 policies (EN + ZH) with stale-value forbidden checks |
| `nolima_indirect` | 8 | Zero-lexical-overlap indirect clues (`NoLiMa`-style) in EN and ZH |
| `pdf_docx` | 8 | Multi-page PDF tables, DOCX tables, and cross-page contract clauses |
| `scattered_aggregation` | 4 | Hard cross-document aggregation across 4 scattered daily logs (among 20 noisy daily logs) |
| `false_premise` | 18 | **25.7% unanswerable traps**: wrong entity, future unfiled quarter, false presupposition, near-miss distractor, and image-only scanned PDF |

- **Stratified `pass^3` reliability slice:** `24` cases (`reliability_slice: true`) spanning all 8 axes.

## Live Vault Mutation & Stale-Source Track (`mutation_cases.jsonl` — {len(mut_cases)} cases)

Tests whether a system reflects on-disk edits within 150–400 ms without leaking stale pre-mutation facts:

1. `mut-01`..`mut-03`: Live Markdown numeric/policy edits (EN & ZH-CN)
2. `mut-04`: Live Markdown file deletion (must abstain after delete)
3. `mut-05`: Brand-new Markdown incident created mid-run (must find new file)
4. `mut-06`: Binary `.pdf` replaced on disk with v2 PDF (different BLAKE3 hash & values)
5. `mut-07`: Binary `.docx` replaced on disk with v2 DOCX (different BLAKE3 hash & values)
6. `mut-08`: Binary `.pdf` corrupted/truncated on disk (must fail closed & abstain instead of serving stale cache)
"""
    (DATASET_DIR / "README.md").write_text(readme, encoding="utf-8")


def main() -> None:
    build_vault()
    cases = build_cases()
    mut_cases = build_mutation_cases()

    with (DATASET_DIR / "cases.jsonl").open("w", encoding="utf-8") as f:
        for c in cases:
            f.write(json.dumps(c, ensure_ascii=False) + "\n")

    with (DATASET_DIR / "mutation_cases.jsonl").open("w", encoding="utf-8") as f:
        for m in mut_cases:
            f.write(json.dumps(m, ensure_ascii=False) + "\n")

    write_dataset_readme(cases, mut_cases)
    files = [p for p in VAULT_DIR.rglob("*") if p.is_file()]
    print(
        f"Generated personal_kb_v1: {len(files)} vault files, "
        f"{len(cases)} core cases (24 pass^3 slice, 18 false-premise traps), "
        f"{len(mut_cases)} mutation cases."
    )


if __name__ == "__main__":
    main()
