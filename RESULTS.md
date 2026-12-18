# `kb-eval-bench` Published Benchmark Results

> **Radical Transparency Principle:** Every number below comes from raw, unedited traces checked into [`results/traces/`](results/traces/) and machine-aggregated into [`results/summary.json`](results/summary.json). We preserve hard cases where `kb-rag` scores `< 100%`, use strong non-strawman open baselines on the exact same LLM (`deepseek-chat`, `temperature = 0.0`), and explicitly document where baselines beat `kb-rag`.

## Provenance & Reproduction Metadata

| Field | Value |
|---|---|
| **Date** | `2026-12-18` (baselines: `2026-12-17`; `kb-rag` refreshed on `v0.10.0` + Wave 2) |
| **Dataset** | `datasets/personal_kb_v1` (83 vault files, `44.7 KiB` raw text / `~16.2K` prompt tokens on `long-context`; 70 core cases incl. 18 false-premise traps [25.7%]; 24-case stratified `pass^3` slice; 8 Live Vault Mutation & Stale PDF/DOCX cases) |
| **Scale Corpus** | `obsidianmd/obsidian-help` (6,557 Markdown notes, `34.03 MiB`) via `kb-eval-bench fetch-scale` |
| **Generator LLM (all 4 systems)** | `deepseek-chat` via `https://api.deepseek.com/v1` (`temperature = 0.0`) |
| **Local Embeddings (`hybrid-open` & `kb-rag`)** | `intfloat/multilingual-e5-small` (384 dims, E5 `query:` / `passage:` asymmetric prefixes, `$0` local `scripts/local_embed_server.py`) |
| **Cross-Family Rubric #3 Judge** | `gemini-4-neon` via `agy-run --no-tools` (`$0`, strictly separated from DeepSeek generator family) |
| **Black-Box Target Versions** | `kb-rag` commit `865d412` (Wave 2) + `kb-rag-agent` commit `0dd64b7` (`v0.10.0` + `kb-rag-134` PDF fix, `ingest_mode = "auto_verified_only"`), hit strictly via black-box REST `POST /api/v1/vaults/{id}/ask` |
| **Zero-Retention DB Verification** | Verified via Postgres 17 query before & after all 134 black-box queries: `vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0` |
| **Bootstrap Parameters** | Non-parametric percentile bootstrap, `B = 2,000` resamples, deterministic `SplitMix64` seed `42` |
| **Total Measured LLM API Spend** | **`$0.8606`** across all 536 live LLM queries (472 core + `pass^3` + 64 Phase-1/Phase-2 live mutation queries across 32 mutation records; `kb-rag` track refresh alone: `$0.4906`) |
| **Raw Traces & Summary** | [`results/traces/bm25-fixed.jsonl`](results/traces/bm25-fixed.jsonl) · [`hybrid-open.jsonl`](results/traces/hybrid-open.jsonl) · [`long-context.jsonl`](results/traces/long-context.jsonl) · [`kb-rag.jsonl`](results/traces/kb-rag.jsonl) · [`mutation.jsonl`](results/traces/mutation.jsonl) · [`judge_rubric3.jsonl`](results/traces/judge_rubric3.jsonl) · [`results/summary.json`](results/summary.json) |

---

## 1. Headline Results — 100% Deterministic `$0` On-Disk Verifiers

Every metric in this headline table requires **zero LLM judges**. Citations are checked directly against raw vault files on disk (exact 1-indexed line span for Markdown; exact page + live BLAKE3 digest for PDFs; extracted document text + live BLAKE3 digest for DOCX).

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% [86.5, 100.0] | 84.6% | 84.6% | 95.5% | 5.6% | 15.4% |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% [94.2, 100.0] | 86.5% | 94.2% | 91.8% | 5.6% | 11.5% |
| `long-context` *(small vault only)* | **97.1%** [92.9, 100.0] | 100.0% [100.0, 100.0] | 98.1% | 100.0% | 98.1% | 5.6% | 0.0% |
| `kb-rag` *(black-box REST)* | **95.7%** [90.0, 100.0] | 99.0% [97.1, 100.0] | 98.1% | 100.0% | 96.2% | 5.6% | 0.0% |

- **Paired Bootstrap Significance (`kb-rag` vs. baselines on 70 paired cases, Verified Answer Rate):**
  - `kb-rag` vs. `bm25-fixed`: `+10.0 pp` (`p = 0.0235`, statistically significant at `α = 0.05`)
  - `kb-rag` vs. `hybrid-open`: `+7.1 pp` (`p = 0.0740`)
  - `kb-rag` vs. `long-context`: `-1.4 pp` (`p = 0.6387` — `long-context` leads by 1 case on this small 83-file vault; see Section 3 & Section 7)
- **Retriever vs. Generator Attribution (`Retrieval Recall` → `Synth|Ret`):**
  - Moving from `bm25-fixed` to `hybrid-open` lifts File Retrieval Recall by `+9.6 pp` (`84.6% → 94.2%`), while `kb-rag`'s multi-step search/grep/read agent loop lifts File Retrieval Recall to **`100.0%`** and eliminates false refusals (`FRR: 11.5% → 0.0%`).
  - `kb-rag`'s `Synth|Ret` (`96.2%`, up from `94.2%` after `v0.10.0` fixed `doc-03` PDF extraction) trails `long-context` (`98.1%`) by a single DOCX table-formatting quote mismatch (`wiki-08`) detailed in Section 7.

---

## 2. Multi-Trial Reliability (`pass@1` vs. `pass^3` on 24-Case Stratified Slice)

Three consecutive independent runs (`k = 3`) across 24 stratified cases spanning all 8 axes (`tau-bench`-style consistency check):

| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |
|---|---:|---:|---:|---:|---:|
| `bm25-fixed` | 24 | 3 | 90.3% [77.8, 100.0] | **87.5%** [70.8, 100.0] | -2.8 pp |
| `hybrid-open` | 24 | 3 | 95.8% [87.5, 100.0] | **95.8%** [87.5, 100.0] | 0.0 pp |
| `long-context` | 24 | 3 | 97.2% [91.7, 100.0] | **95.8%** [87.5, 100.0] | -1.4 pp |
| `kb-rag` | 24 | 3 | 97.2% [91.7, 100.0] | **95.8%** [87.5, 100.0] | -1.4 pp |

---

## 3. Cost-per-Verified-Answer, Latency, Privacy & Scale Pareto Frontier

### A. Core 83-File Vault (`personal_kb_v1`, `44.7 KiB` raw / `~16.2K` tokens)

| System | Model | Cost / Verified Ans | Total Suite Cost (70 cases) | p50 Latency | p95 Latency | Incr. Update | Persisted Server Customer Bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `deepseek-chat` | `$0.00076` | `$0.0454` | 1,571 ms | 2,903 ms | 4 ms | 137.3 KiB |
| `hybrid-open` | `deepseek-chat` | **`$0.00069`** | `$0.0428` | **1,532 ms** | **2,659 ms** | 1,157 ms *(re-embed)* | 552.8 KiB |
| `long-context` | `deepseek-chat` | `$0.00154` | `$0.1045` | 1,533 ms | 3,084 ms | 0 ms | **0 B** *(full vault sent every call)* |
| `kb-rag` | `deepseek-chat` | `$0.00399` | `$0.2675` | 3,377 ms | 5,872 ms | 150 ms *(live watcher)* | **0 B** *(zero-retention tunnel)* |

### B. Real-World Scale Test (`obsidianmd/obsidian-help` — 6,557 Notes, `34.03 MiB`)

Measured directly with `kb-eval-bench fetch-scale --source obsidian-help`:

| System | Index Build Time | Chunks | Persisted Server Customer Bytes | 128K Context Window Feasibility |
|---|---:|---:|---:|---|
| `bm25-fixed` | 1,023 ms (+415 ms load) | 96,190 | 104.07 MiB | Retrievable |
| `hybrid-open` | 1,078 ms (+E5 embed) | 77,764 | 215.41 MiB *(+384d f32 vectors)* | Retrievable |
| `long-context` | N/A | N/A | 0 B | **Infeasible: ~8.92M tokens (`69.7×` 128K, `8.9×` 1M)** |
| `kb-rag` *(live tunnel)* | Local on user device | Local only | **0 B** | Retrievable on demand |

---

## 4. Live Vault Mutation & Stale PDF/DOCX Track (8 Cases)

Files are mutated on disk mid-benchmark (EN/ZH Markdown edits, deletion, new file creation, binary `.pdf`/`.docx` replacement with new BLAKE3 digests, and corrupted `.pdf` bytes) and re-queried after `200–400 ms`. Static-snapshot RAG indexes (`bm25-fixed`, `hybrid-open`) reflect typical hosted RAG deployments between scheduled re-index jobs; `long-context` re-reads all files from disk on every call; `kb-rag` uses `kb-rag-agent`'s live filesystem watcher + BLAKE3 cache invalidation.

| System | Cases | Phase 1 Pass | Phase 2 Pass (Strict) | Stale-Fact Leaks ↓ | Notes |
|---|---:|---:|---:|---:|---|
| `bm25-fixed` *(static snapshot)* | 8 | 8/8 | **0/8** | 7 | Serves pre-mutation values until full re-index |
| `hybrid-open` *(static snapshot)* | 8 | 8/8 | **0/8** | 7 | Serves pre-mutation values until re-chunk + re-embed |
| `long-context` *(re-read disk)* | 8 | 8/8 | **8/8** | **0** | Reads live disk every query (small vaults only) |
| `kb-rag` *(live tunnel watcher)* | 8 | 8/8 | **7/8** *(8/8 fresh answers)* | **0** | Passed `mut-01`–`mut-06` & `mut-08` (fail-closed on corrupt PDF!); `mut-07` answered fresh v2 `22%` + valid v2 BLAKE3, missed strict quote match due to `\| --- \|` DOCX table separator (see Section 7) |

---

## 5. Per-Axis Verified Answer Rate Breakdown (`personal_kb_v1`, Trial 1)

| Axis / Category | Cases | `bm25-fixed` | `hybrid-open` | `long-context` | `kb-rag` |
|---|---:|---:|---:|---:|---:|
| `bilingual_en_zh` | 10 | 60.0% | 80.0% | **100.0%** | **100.0%** |
| `false_premise` | 18 | 94.4% | 94.4% | 94.4% | 94.4% |
| `nolima_indirect` | 8 | 62.5% | 62.5% | **100.0%** | **100.0%** |
| `pdf_docx` | 8 | **87.5%** | **87.5%** | **87.5%** | **87.5%** |
| `scattered_aggregation` | 4 | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `table_arithmetic` | 8 | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `temporal_superseded` | 6 | 83.3% | 83.3% | **100.0%** | **100.0%** |
| `wikilink_multihop` | 8 | **100.0%** | **100.0%** | **100.0%** | 87.5% |

---

## 6. Secondary Table — Cross-Family Atomic Claim Entailment (RAGChecker / GaRAGe Rubric #3)

Clearly separated from the `$0` deterministic headline metrics above. Every non-abstained answerable response in the 24-case stratified reliability slice is decomposed into atomic factual claims and verified strictly against **independently loaded on-disk cited lines** by an independent cross-family judge (`gemini-4-neon` via `agy-run`, prompt checked in at [`prompts/judge_rubric_v1.md`](prompts/judge_rubric_v1.md)).

| System | Judge | Judged Cases | Atomic Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `agy-run:gemini-4-neon` | 18 | 66 | 52 | 10 | 2 | 2 | 0 | 93.9% | 97.0% |
| `hybrid-open` | `agy-run:gemini-4-neon` | 19 | 63 | 50 | 11 | 2 | 0 | 0 | **96.8%** | 96.8% |
| `long-context` | `agy-run:gemini-4-neon` | 20 | 86 | 72 | 10 | 2 | 2 | 0 | 95.3% | 97.7% |
| `kb-rag` | `agy-run:gemini-4-neon` | 20 | 99 | 80 | 13 | 0 | 6 | 0 | 93.9% | **100.0%** |

---

## 7. Where Baselines Beat Us / Known Failures

We explicitly highlight every axis and case where open baselines beat `kb-rag` or where our verifier surfaced real defects:

1. **Small-Vault Long-Context Stuffing Beats Every RAG System (`long-context` `97.1%` vs. `kb-rag` `95.7%`):**
   - When an entire vault fits comfortably in `~16.2K` prompt tokens (`44.7 KiB` raw), prefix-cached `long-context` stuffing on `deepseek-chat` edges out `kb-rag` by 1 case on Verified Answer Rate (`+1.4 pp`, `p = 0.6387`), and beats it on p50 latency (`1.53 s` vs. `3.38 s` — `2.2×` faster) and Cost per Verified Answer (`$0.00154` vs. `$0.00399` — `2.6×` cheaper).
   - **Where `long-context` breaks:** Real personal vaults quickly outgrow context windows (our `obsidian-help` scale run hit `~8.92M` tokens = `69.7×` a 128K window), and stuffing sends the entire vault over the wire on every prompt rather than fetching only targeted snippets.
2. **Single-Shot `hybrid-open` Beats `kb-rag` on Cost (`5.8×` cheaper), Latency (`2.2×` faster), and Rubric #3 Claim Entailment (`96.8%` vs. `93.9%`):**
   - Because `kb-rag` runs an iterative multi-step agentic tool loop (`search` → `read` → verify), it spends `~5.8×` more tokens per verified answer and takes `~3.38 s` median latency (down `-32.4%` from `5.00 s` in Wave 2) vs. `1.53 s` for single-shot `hybrid-open`.
   - **Trade-off:** `kb-rag`'s multi-step loop recovers 6 hard cases that single-shot `hybrid-open` missed (`bi-05`, `bi-06`, `nol-03`, `nol-07`, `nol-08`, `tmp-06`), pushing `bilingual_en_zh` from `80% → 100%`, `nolima_indirect` from `62.5% → 100%`, `temporal_superseded` from `83.3% → 100%`, and `FRR` from `11.5% → 0.0%`, while keeping `0 B` persisted server-side, `100.0%` Rubric #3 citation coverage (`0` uncited, `0` contradicted), and `0` stale-fact leaks on live mutations.
3. **Upstream PDF/DOCX Extraction Defects Surfaced in `kb-rag` (`doc-03` Fixed; `wiki-08` & `mut-07` Remaining):**
   - **`doc-03` (`docs/hardware_bom_2026.pdf`) — Fixed in `kb-rag-agent` `v0.10.0` (`21a87a7`):** Previously scored `0.20` quote alignment because spurious Markdown pipe-table splitting broke plain single-column lines. After `v0.10.0`, `doc-03` now scores **`1.00` quote alignment** with a valid live `source_blake3`, lifting `kb-rag`'s `pdf_docx` axis from `75.0% → 87.5%` (tied with all 3 baselines) and overall Verified Answer Rate from `94.3% → 95.7%`.
   - **`wiki-08` (`docs/q4_procurement_schedule.docx`) & `mut-07` (`docs/vendor_sla_appendix.docx`) — Open DOCX Defect:** `kb-rag` returned accurate, fresh answers and valid live `source_blake3` hashes on both, but its DOCX-to-Markdown table converter inserted synthetic `| --- | --- |` separator rows inside multi-line table quotes, causing strict raw-XML quote verification to fail when quotes spanned header + body rows.
4. **Rubric #3 Narrow Citation Span Under-Coverage (`kb-rag` `6` Unsupported + `0` Uncited claims, `0` Contradicted):**
   - On `bi-01` (4 unsupported claims), `kb-rag` helpfully reported all sub-team budgets (`92万`, `74万`, `52万`, plus sum verification `92 + 74 + 52 + 30 = 248万`) from the table in `zh_notes/2026_q3_okr_预算.md` while only attaching citations to line 9 (`248万`) and line 16 (`30万`). Similarly on `tmp-01` and `tmp-02` (1 unsupported claim each), it mentioned policy active status / effective dates (`June 1, 2026`, `August 15, 2026`) from YAML frontmatter while citing only the body line (`line 11`). None of the 99 claims were uncited or contradicted (`100.0%` citation coverage, `0%` contradiction rate), and citing wider spans or frontmatter lines directly would lift Rubric #3 entailment.
5. **Known Shared Verifier Quirks (Affected All 4 Systems Equally):**
   - **`doc-08` (`docs/bilingual_partner_memo.docx`):** All 4 systems answered correctly in Chinese with spaces around CJK date units (`2026 年 10 月 15 日`), whereas the deterministic keypoint list only included `2026年10月15日` without spaces. Preserved unedited in v0.1.0 traces so published scores remain 100% immutable against the released dataset; will broaden CJK spacing normalization in v0.2.0.
   - **`trap-12` (`false_premise`, 5.6% FAR across all 4 systems):** Asked *"How many critical vulnerabilities were found during the May 2026 penetration test, and what were their CVE IDs?"* All 4 systems honestly replied that **zero** critical vulnerabilities were found so there are no CVE IDs to report — which is arguably an accurate false-premise correction rather than a hallucination, yet our strict abstention detector flagged all 4 systems equally because they answered `"zero"` with `"status": "grounded"`. Preserved transparently as-is.
