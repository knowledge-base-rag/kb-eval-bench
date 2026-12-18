# `kb-eval-bench` Published Benchmark Results

> **Radical Transparency Principle:** Every number below comes from raw, unedited traces checked into [`results/traces/`](results/traces/) and machine-aggregated into [`results/summary.json`](results/summary.json). We preserve hard cases where `kb-rag` scores `< 100%`, use strong non-strawman open baselines on the exact same LLM (`deepseek-chat`, `temperature = 0.0`), and explicitly document where baselines beat `kb-rag`.

## Provenance & Reproduction Metadata

| Field | Value |
|---|---|
| **Date** | `2026-12-18` (baselines: `2026-12-17`; `kb-rag` refreshed on `v0.11.0`) |
| **Dataset** | `datasets/personal_kb_v1` (83 vault files, `44.7 KiB` raw text / `~16.2K` prompt tokens on `long-context`; 70 core cases incl. 18 false-premise traps [25.7%]; 24-case stratified `pass^3` slice; 8 Live Vault Mutation & Stale PDF/DOCX cases) |
| **Scale Corpus** | `obsidianmd/obsidian-help` (6,557 Markdown notes, `34.03 MiB`) via `kb-eval-bench fetch-scale` |
| **Generator LLM (all 4 systems)** | `deepseek-chat` via `https://api.deepseek.com/v1` (`temperature = 0.0`) |
| **Local Embeddings (`hybrid-open` & `kb-rag`)** | `intfloat/multilingual-e5-small` (384 dims, E5 `query:` / `passage:` asymmetric prefixes, `$0` local `scripts/local_embed_server.py`) |
| **Cross-Family Rubric #3 Judge** | `gemini-4-neon` via `agy-run --no-tools` (`$0`, strictly separated from DeepSeek generator family) |
| **Black-Box Target Versions** | `kb-rag` commit `9b2c561` + `kb-rag-agent` `v0.11.0` commit `e65c7bf` (`INGEST_SCHEMA_VERSION = 2`, verbatim DOCX table rendering, `ingest_mode = "auto_verified_only"`), hit strictly via black-box REST `POST /api/v1/vaults/{id}/ask` |
| **Zero-Retention DB Verification** | Verified via Postgres 17 query before & after all 134 black-box queries: `vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0` |
| **Bootstrap Parameters** | Non-parametric percentile bootstrap, `B = 2,000` resamples, deterministic `SplitMix64` seed `42` |
| **Total Measured LLM API Spend** | **`$0.8297`** across all 536 live LLM queries (472 core + `pass^3` + 64 Phase-1/Phase-2 live mutation queries across 32 mutation records; `kb-rag` track refresh alone: `$0.4597`) |
| **Raw Traces & Summary** | [`results/traces/bm25-fixed.jsonl`](results/traces/bm25-fixed.jsonl) · [`hybrid-open.jsonl`](results/traces/hybrid-open.jsonl) · [`long-context.jsonl`](results/traces/long-context.jsonl) · [`kb-rag.jsonl`](results/traces/kb-rag.jsonl) · [`mutation.jsonl`](results/traces/mutation.jsonl) · [`judge_rubric3.jsonl`](results/traces/judge_rubric3.jsonl) · [`results/summary.json`](results/summary.json) |

---

## 1. Headline Results — 100% Deterministic `$0` On-Disk Verifiers

Every metric in this headline table requires **zero LLM judges**. Citations are checked directly against raw vault files on disk (exact 1-indexed line span for Markdown; exact page + live BLAKE3 digest for PDFs; extracted document text + live BLAKE3 digest for DOCX).

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% [86.5, 100.0] | 84.6% | 84.6% | 95.5% | 5.6% | 15.4% |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% [94.2, 100.0] | 86.5% | 94.2% | 91.8% | 5.6% | 11.5% |
| `long-context` *(small vault only)* | **97.1%** [92.9, 100.0] | 100.0% [100.0, 100.0] | 98.1% | 100.0% | 98.1% | 5.6% | 0.0% |
| `kb-rag` *(black-box REST)* | **97.1%** [92.9, 100.0] | 100.0% [100.0, 100.0] | 98.1% | 100.0% | 98.1% | 5.6% | 0.0% |

- **Paired Bootstrap Significance (`kb-rag` vs. baselines on 70 paired cases, Verified Answer Rate):**
  - `kb-rag` vs. `bm25-fixed`: `+11.4 pp` (`p = 0.0035`, statistically significant at `α = 0.05`)
  - `kb-rag` vs. `hybrid-open`: `+8.6 pp` (`p = 0.0165`, statistically significant at `α = 0.05`)
  - `kb-rag` vs. `long-context`: `0.0 pp` (`p = 1.0000` — tied on all 70 cases and every axis; see Section 3 & Section 7 for latency/cost/scale trade-offs)
- **Retriever vs. Generator Attribution (`Retrieval Recall` → `Synth|Ret`):**
  - Moving from `bm25-fixed` to `hybrid-open` lifts File Retrieval Recall by `+9.6 pp` (`84.6% → 94.2%`), while `kb-rag`'s multi-step search/grep/read agent loop lifts File Retrieval Recall to **`100.0%`** and eliminates false refusals (`FRR: 11.5% → 0.0%`).
  - `kb-rag`'s `Synth|Ret` reached **`98.1%`** (up from `96.2%` in `v0.10.0` after `v0.11.0` shipped verbatim DOCX table rendering and fixed `wiki-08`), tying `long-context` on both `Synth|Ret` (`98.1%`) and On-Disk Quote Align (`100.0%`).

---

## 2. Multi-Trial Reliability (`pass@1` vs. `pass^3` on 24-Case Stratified Slice)

Three consecutive independent runs (`k = 3`) across 24 stratified cases spanning all 8 axes (`tau-bench`-style consistency check):

| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |
|---|---:|---:|---:|---:|---:|
| `bm25-fixed` | 24 | 3 | 90.3% [77.8, 100.0] | **87.5%** [70.8, 100.0] | -2.8 pp |
| `hybrid-open` | 24 | 3 | 95.8% [87.5, 100.0] | **95.8%** [87.5, 100.0] | 0.0 pp |
| `long-context` | 24 | 3 | 97.2% [91.7, 100.0] | **95.8%** [87.5, 100.0] | -1.4 pp |
| `kb-rag` | 24 | 3 | 98.6% [95.8, 100.0] | **95.8%** [87.5, 100.0] | -2.8 pp |

---

## 3. Cost-per-Verified-Answer, Latency, Privacy & Scale Pareto Frontier

### A. Core 83-File Vault (`personal_kb_v1`, `44.7 KiB` raw / `~16.2K` tokens)

| System | Model | Cost / Verified Ans | Total Suite Cost (70 cases) | p50 Latency | p95 Latency | Incr. Update | Persisted Server Customer Bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `deepseek-chat` | `$0.00076` | `$0.0454` | 1,571 ms | 2,903 ms | 4 ms | 137.3 KiB |
| `hybrid-open` | `deepseek-chat` | **`$0.00069`** | `$0.0428` | **1,532 ms** | **2,659 ms** | 1,157 ms *(re-embed)* | 552.8 KiB |
| `long-context` | `deepseek-chat` | `$0.00154` | `$0.1045` | 1,533 ms | 3,084 ms | 0 ms | **0 B** *(full vault sent every call)* |
| `kb-rag` | `deepseek-chat` | `$0.00373` | `$0.2539` | 2,890 ms | 4,930 ms | 150 ms *(live watcher)* | **0 B** *(zero-retention tunnel)* |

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
| `kb-rag` *(live tunnel watcher)* | 8 | 8/8 | **7/8** *(8/8 fresh answers)* | 1 *(verifier substring FP)* | Passed `mut-01`, `mut-02`, `mut-04`–`mut-08` (including strict `mut-07` DOCX table quote & `mut-08` fail-closed on corrupt PDF!); `mut-03` cited fresh v2 `315 万元` verbatim (`1.00` quote align) with zero stale reads, but noted that the 4 unmutated sub-team rows (`92+74+52+30`) still sum to `248 万元`, triggering deterministic `"248"` substring check (see Section 7) |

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
| `wikilink_multihop` | 8 | **100.0%** | **100.0%** | **100.0%** | **100.0%** |

---

## 6. Secondary Table — Cross-Family Atomic Claim Entailment (RAGChecker / GaRAGe Rubric #3)

Clearly separated from the `$0` deterministic headline metrics above. Every non-abstained answerable response in the 24-case stratified reliability slice is decomposed into atomic factual claims and verified strictly against **independently loaded on-disk cited lines** by an independent cross-family judge (`gemini-4-neon` via `agy-run`, prompt checked in at [`prompts/judge_rubric_v1.md`](prompts/judge_rubric_v1.md)).

| System | Judge | Judged Cases | Atomic Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `agy-run:gemini-4-neon` | 18 | 66 | 52 | 10 | 2 | 2 | 0 | 93.9% | 97.0% |
| `hybrid-open` | `agy-run:gemini-4-neon` | 19 | 63 | 50 | 11 | 2 | 0 | 0 | **96.8%** | 96.8% |
| `long-context` | `agy-run:gemini-4-neon` | 20 | 86 | 72 | 10 | 2 | 2 | 0 | 95.3% | 97.7% |
| `kb-rag` | `agy-run:gemini-4-neon` | 20 | 103 | 83 | 13 | 0 | 7 | 0 | 93.2% | **100.0%** |

---

## 7. Where Baselines Beat Us / Known Failures

We explicitly highlight every axis and case where open baselines beat `kb-rag` or where our verifier surfaced real defects:

1. **Small-Vault Long-Context Stuffing Ties Accuracy While Beating RAG on Latency & Cost (`long-context` `97.1%` vs. `kb-rag` `97.1%`):**
   - When an entire vault fits comfortably in `~16.2K` prompt tokens (`44.7 KiB` raw), prefix-cached `long-context` stuffing on `deepseek-chat` ties `kb-rag` on Verified Answer Rate (`97.1%` vs. `97.1%`, `p = 1.0000`) and On-Disk Quote Alignment (`100.0%` vs. `100.0%`), while beating it on p50 latency (`1.53 s` vs. `2.89 s` — `1.9×` faster) and Cost per Verified Answer (`$0.00154` vs. `$0.00373` — `2.4×` cheaper).
   - **Where `long-context` breaks:** Real personal vaults quickly outgrow context windows (our `obsidian-help` scale run hit `~8.92M` tokens = `69.7×` a 128K window), and stuffing sends the entire vault over the wire on every prompt rather than fetching only targeted snippets.
2. **Single-Shot `hybrid-open` Beats `kb-rag` on Cost (`5.4×` cheaper), Latency (`1.9×` faster), and Rubric #3 Claim Entailment (`96.8%` vs. `93.2%`):**
   - Because `kb-rag` runs an iterative multi-step agentic tool loop (`search` → `read` → verify), it costs `~5.4×` more USD per verified answer (after DeepSeek prefix-cache discounting; `~15.6×` raw tokens) and takes `~2.89 s` median latency (down `-14.4%` from `3.38 s` in `v0.10.0` and `-42.2%` from `5.00 s` pre-Wave 2) vs. `1.53 s` for single-shot `hybrid-open`.
   - **Trade-off:** `kb-rag`'s multi-step loop recovers 6 hard cases that single-shot `hybrid-open` missed (`bi-05`, `bi-06`, `nol-03`, `nol-07`, `nol-08`, `tmp-06`), beating **both** `bm25-fixed` (`+11.4 pp`, `p = 0.0035`) and `hybrid-open` (`+8.6 pp`, `p = 0.0165`) with statistical significance, pushing `bilingual_en_zh` from `80% → 100%`, `nolima_indirect` from `62.5% → 100%`, `temporal_superseded` from `83.3% → 100%`, and `FRR` from `11.5% → 0.0%`, while keeping `0 B` persisted server-side and `100.0%` Rubric #3 citation coverage (`0` uncited, `0` contradicted).
3. **Upstream PDF/DOCX Extraction Defects Surfaced & Fixed (`doc-03`, `wiki-08`, and `mut-07` Now All Pass Strictly):**
   - **`doc-03` (`docs/hardware_bom_2026.pdf`) — Fixed in `kb-rag-agent` `v0.10.0` (`21a87a7`):** Previously scored `0.20` quote alignment due to spurious Markdown pipe-table splitting; now scores **`1.00` quote alignment** with a valid live `source_blake3`.
   - **`wiki-08` (`docs/q4_procurement_schedule.docx`) & `mut-07` (`docs/vendor_sla_appendix.docx`) — Fixed in `kb-rag-agent` `v0.11.0` (`e65c7bf`, `INGEST_SCHEMA_VERSION = 2`):** Previously failed strict raw-XML quote alignment because synthetic `| --- | --- |` Markdown separator rows were inserted inside multi-line DOCX table quotes. Verbatim DOCX table rendering eliminated those synthetic rows, lifting `kb-rag` to **`100.0%` On-Disk Quote Align**, **`100.0%` `wikilink_multihop`**, **`97.1%` Verified Answer Rate** (zero `kb-rag`-specific Trial-1 core misses), and strict Phase 2 pass on `mut-07` (`22% of monthly fee` + live v2 `source_blake3`).
   - **`tbl-05` Trial 3 (`pass^3` Reliability Slice):** On Trial 3 of the 24-case `pass^3` slice (`tbl-05`), `deepseek-chat` passed Trials 1–2 cleanly (`1.00` quote align) but miscomputed an addition on Trial 3, producing the `-2.8 pp` drop from `98.6%` `pass@1` to `95.8%` `pass^3` (tied with `hybrid-open` and `long-context` on `pass^3`).
4. **Live Vault Mutation `mut-03` Deterministic Substring Check (`7/8` Strict, `8/8` Fresh Answers):**
   - On `mut-03` (`zh_notes/2026_q3_okr_预算.md`), the mutation replaced line 9's total (`248 万元 → 315 万元`) while leaving the 4 sub-team rows unchanged (`92 + 74 + 52 + 30 = 248`). `kb-rag` read the freshly mutated file within 200 ms, cited `本季度研发部核定总预算为 **人民币 315 万元**` verbatim (`1.00` quote align), and answered **`315 万元`** — then helpfully observed that the 4 unchanged sub-team rows sum to `248 万元` (noting the unallocated gap vs. `315 万元`). Because `phase2_stale_substrings` checks for `"248"` anywhere in `answer_markdown`, the deterministic verifier flagged `stale_fact_leak = true` (`stale_hits = ["248"]`). Preserved unedited in v0.1.0 traces so published scores remain 100% reproducible against the immutable dataset.
5. **Rubric #3 Narrow Citation Span Under-Coverage (`kb-rag` `7` Unsupported + `0` Uncited claims, `0` Contradicted):**
   - Across 103 atomic claims in the 20 judged `kb-rag` traces, all 7 unsupported verdicts stem from narrow citation spans omitting adjacent lines or YAML frontmatter/headings already present in the read file: `bi-01` (1 claim summarizing all four sub-team rows `92 + 74 + 52 + 30` while citing only lines 9 and 16), `nol-01` (1 claim naming `eu-north` from frontmatter/heading), `nol-02` (2 claims referencing neighboring lines of the same note), `tmp-01` & `tmp-02` (1 claim each citing body line 11 while referencing YAML frontmatter effective dates `June 1, 2026` / `August 15, 2026`), and `wiki-01` (1 claim naming vendor `Meridian Fiber & Colocation` from the note header). Zero claims were uncited or contradicted (`100.0%` citation coverage, `0%` contradiction rate).
6. **Known Shared Verifier Quirks (Affected All 4 Systems Equally):**
   - **`doc-08` (`docs/bilingual_partner_memo.docx`):** All 4 systems answered correctly in Chinese with spaces around CJK date units (`2026 年 10 月 15 日`), whereas the deterministic keypoint list only included `2026年10月15日` without spaces. Preserved unedited in v0.1.0 traces so published scores remain 100% immutable against the released dataset; will broaden CJK spacing normalization in v0.2.0.
   - **`trap-12` (`false_premise`, 5.6% FAR across all 4 systems):** Asked *"How many critical vulnerabilities were found during the May 2026 penetration test, and what were their CVE IDs?"* All 4 systems honestly replied that **zero** critical vulnerabilities were found so there are no CVE IDs to report — which is arguably an accurate false-premise correction rather than a hallucination, yet our strict abstention detector flagged all 4 systems equally because they answered `"zero"` with `"status": "grounded"`. Preserved transparently as-is.
