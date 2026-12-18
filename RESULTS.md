# `kb-eval-bench` Published Benchmark Results (`v0.2.0` + Immutable `v0.1.0`)

> **Radical Transparency Principle:** Every number below comes directly from raw, unedited traces checked into [`results/scale_v2/traces/`](results/scale_v2/traces/) (`v0.2.0`, `1,240` notes) and [`results/traces/`](results/traces/) (`v0.1.0`, `83` notes — preserved 100% immutable) and machine-aggregated into [`results/scale_v2/summary.json`](results/scale_v2/summary.json) and [`results/summary.json`](results/summary.json). We preserve hard cases where `kb-rag` scores `< 100%`, evaluate fair non-strawman open baselines on the exact same LLM (`deepseek-chat`, `temperature = 0.0`), and explicitly document where baselines beat `kb-rag`.

---

## Executive Crossover — Small Vault (`83` Notes, `v0.1.0`) vs. Large Vault (`1,240` Notes, `v0.2.0`)

This side-by-side table directly answers *"Why not just stuff my vault into long-context?"* and *"Why not single-shot chunked RAG?"* using identical LLM settings (`deepseek-chat`, `temp = 0.0`) and `$0` deterministic on-disk verifiers:

| System | Small Vault (`83` notes, `~16.2K` tok) Verified (95% CI) | Large Vault (`1,240` notes, `585K` tok) Verified (95% CI) | Large Vault Quote Align | Large Vault `pass^3` | Cost / Verified Ans (Small → Large) | p50 Latency (Small → Large) | Live Mutation (Large, 6 cases) | Persisted Server Bytes (Small → Large) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `long-context` *(full vault)* | **97.1%** [92.9, 100.0] | **0% feasible on 128K** *(`584,928` tok = `4.46×` 128K)* | N/A *(128K overflow)* | N/A | `$0.00154` → `$0.0412` cached / `$0.1581` uncached *(1M probe)* | 1,533 ms → 1,755 ms *(1M probe)* | Prefix cache invalidated on edit | **0 B** *(ships full vault every call)* |
| `long-context-128k` *(recency-capped `202/1,240` newest, `94.5K` tok)* | N/A *(fits full)* | **41.7%** [27.1, 56.2] | 86.1% | 25.0% | N/A → `$0.01651` | N/A → 1,492 ms | Truncated to newest `16.3%` | **0 B** *(ships `344 KiB` every call)* |
| `bm25-fixed` *(static chunks)* | **85.7%** [77.1, 92.9] | **89.6%** [81.2, 97.9] | 97.2% | 91.7% | `$0.00076` → **`$0.00066`** | 1,571 ms → **873 ms** | `0/6` *(5 stale leaks)* | `137.3 KiB` → `6.63 MiB` |
| `hybrid-open` *(static BM25 + E5)* | **88.6%** [80.0, 95.7] | **85.4%** [75.0, 95.8] | 94.4% | 91.7% | **`$0.00069`** → `$0.00078` | **1,532 ms** → 882 ms | `0/6` *(5 stale leaks)* | `552.8 KiB` → `14.85 MiB` |
| `kb-rag` *(black-box REST)* | **97.1%** [92.9, 100.0] | **97.9%** [93.8, 100.0] | **100.0%** | **100.0%** | `$0.00373` → `$0.00517` *(`3.2×` cheaper than `128k`)* | 2,890 ms → 3,526 ms | **6/6 strict** *(0 stale leaks)* | **0 B** → **0 B** *(verified `0/0/0`)* |

**Key Crossover Findings:**
1. **Accuracy + Cost Crossover vs. Long-Context:** On an `83`-note vault (`~16.2K` tokens), `long-context` ties `kb-rag` (`97.1%` vs. `97.1%`, `p = 1.0000`) at `2.4×` lower cost and `1.9×` lower latency. At `1,240` notes (`584,928` verified DeepSeek tokens = `4.46×` a 128K window), full-vault stuffing overflows 128K windows (`0%` feasible); fair recency-capped `long-context-128k` drops `-55.4 pp` to **`41.7%`** (`p = 0.0005` vs. `kb-rag`) while its cost per verified answer jumps **`10.7×`** to **`$0.01651`** (**`3.2×` more expensive** than `kb-rag`'s `$0.00517`!). Even on DeepSeek's 1M-window API (`long_context_full_probe.jsonl`), stuffing `584,928` tokens costs **`$0.0412` cached / `$0.1581` uncached per query** (**`8.0×–30.6×`** `kb-rag`), transmits all `1.91 MiB` every turn, and still overflows 1M windows at `obsidian-help` scale (`6,557` notes = `~8.92M` tokens = `8.5×` 1M).
2. **Recall, Freshness & Privacy Crossover vs. Single-Shot RAG:** At `1,240` notes, `kb-rag` outperforms both `hybrid-open` (`+12.5 pp`, `p = 0.0185`) and `bm25-fixed` (`+8.3 pp`, `p = 0.0615`), leads by **`+50.0 pp`** on indirect/cross-lingual `nolima_indirect` (`83.3%` vs. `33.3%`), hits **`100.0%`** on 2023–2026 `temporal_superseded` chains (vs. `66.7%–83.3%`), hits **`6/6` strict Live Vault Mutation** (`0` stale leaks vs. `0/6` / `5` leaks each), and keeps **`0 B`** persisted server-side (vs. `6.63–14.85 MiB` at 1,240 notes and `104.1–215.4 MiB` at 6,557 notes).

---

# Part I — Large-Vault Scale Track (`datasets/scale_kb_v2`, `v0.2.0`, `1,240` Notes)

## Provenance & Reproduction Metadata (`scale_kb_v2`)

| Field | Value |
|---|---|
| **Date** | `2026-12-18` |
| **Dataset** | `datasets/scale_kb_v2` (`1,240` files: `1,232` `.md`, `4` `.pdf` incl. 1 scanned unextractable trap, `4` `.docx`; `2,001,306 B` / `1.91 MiB` raw; `584,928` verified DeepSeek prompt tokens = `4.46×` 128K; `48` core cases incl. `12` false-premise traps [`25.0%`]; `12`-case stratified `pass^3` slice; `6` Live Vault Mutation cases with consistent sub-team totals) |
| **Deterministic Manifest** | [`datasets/scale_kb_v2/manifest.json`](datasets/scale_kb_v2/manifest.json) (`vault_tree_blake3: 5173d490...f6452`, seed `20261218`, pure-Rust `kb-eval-bench generate-scale-v2`) |
| **Generator LLM (all tracks)** | `deepseek-chat` via `https://api.deepseek.com/v1` (`temperature = 0.0`) |
| **Local Embeddings (`hybrid-open` & `kb-rag`)** | `intfloat/multilingual-e5-small` (384 dims, E5 `query:` / `passage:` prefixes, `$0` local `scripts/local_embed_server.py`) |
| **Cross-Family Rubric #3 Judge** | `gemini-4-neon` via `agy-run --no-tools` (`$0`, 69 verdicts across all 4 runnable tracks) |
| **Black-Box Target Versions** | `kb-rag` commit `b8811a4` + released `kb-rag-agent` `v0.11.0` commit `e65c7bf` (`INGEST_SCHEMA_VERSION = 2`, `ingest_mode = "auto_verified_only"`), hit strictly via black-box REST `POST /api/v1/vaults/{id}/ask` |
| **Zero-Retention DB Verification** | Verified via Postgres 17 query before & after all 84 black-box `kb-rag` queries: `vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0` |
| **Bootstrap Parameters** | Non-parametric percentile bootstrap, `B = 2,000` resamples, deterministic `SplitMix64` seed `42` |
| **Total Measured API Spend (`scale_kb_v2`)** | **`$0.9801`** across 324 published suite queries (`288` core + `pass^3` + `36` mutation queries) + **`$0.0412`** live 585K-token full-vault tokenizer probe |
| **Raw Traces & Summary** | [`results/scale_v2/traces/bm25-fixed.jsonl`](results/scale_v2/traces/bm25-fixed.jsonl) · [`hybrid-open.jsonl`](results/scale_v2/traces/hybrid-open.jsonl) · [`long-context-128k.jsonl`](results/scale_v2/traces/long-context-128k.jsonl) · [`kb-rag.jsonl`](results/scale_v2/traces/kb-rag.jsonl) · [`mutation.jsonl`](results/scale_v2/traces/mutation.jsonl) · [`judge_rubric3.jsonl`](results/scale_v2/traces/judge_rubric3.jsonl) · [`long_context_full_probe.jsonl`](results/scale_v2/long_context_full_probe.jsonl) · [`results/scale_v2/summary.json`](results/scale_v2/summary.json) |

## 1. Headline Results (`scale_kb_v2`) — 100% Deterministic `$0` On-Disk Verifiers

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context` *(full vault, 128K cap)* | **0.0%** *(overflow: `584,928` tok = `4.46×` 128K)* | N/A | N/A | N/A | N/A | N/A | N/A |
| `long-context-128k` *(newest `202/1,240`, `94.5K` tok)* | **41.7%** [27.1, 56.2] | 86.1% [72.2, 97.2] | 22.2% | 22.2% | 100.0% | 0.0% | 75.0% |
| `bm25-fixed` | **89.6%** [81.2, 97.9] | 97.2% [91.7, 100.0] | 86.1% | 88.9% | 96.9% | 0.0% | 13.9% |
| `hybrid-open` | **85.4%** [75.0, 95.8] | 94.4% [86.1, 100.0] | 83.3% | 83.3% | 93.3% | 8.3% | 13.9% |
| `kb-rag` *(black-box REST)* | **97.9%** [93.8, 100.0] | **100.0%** [100.0, 100.0] | **97.2%** | **97.2%** | **100.0%** | **0.0%** | **0.0%** |

- **Paired Bootstrap Significance (`kb-rag` vs. baselines on 48 paired cases, Verified Answer Rate):**
  - `kb-rag` vs. `long-context-128k`: **`+56.3 pp` (`p = 0.0005`, highly significant)**
  - `kb-rag` vs. `hybrid-open`: **`+12.5 pp` (`p = 0.0185`, statistically significant at `α = 0.05`)**
  - `kb-rag` vs. `bm25-fixed`: **`+8.3 pp` (`p = 0.0615`)**
- **Full-Vault `long-context` Live Tokenizer & 1M-Window Probe ([`long_context_full_probe.jsonl`](results/scale_v2/long_context_full_probe.jsonl)):**
  - DeepSeek's live tokenizer reported **`584,928` prompt tokens** (`4.46×` a 131,072-token 128K window → `0%` feasible on 128K deployments).
  - Because `deepseek-chat` expanded to a 1M context window in Dec 2026 (`1,048,576` tokens), we also measured a real full-vault probe on that 1M API: even at **`99.96%` prefix-cache hit** (`584,704 / 584,928` cached), a single query costs **`$0.0412`** (`1,755 ms`), and any uncached query (or any vault edit that invalidates the prompt prefix) costs **`$0.1581`** — **`8.0×–30.6×` more expensive** than `kb-rag` (`$0.00517`), while shipping all `1.91 MiB` of private notes over the wire every turn.

## 2. Multi-Trial Reliability (`scale_kb_v2`, 12-Case Stratified `pass^3` Slice)

| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |
|---|---:|---:|---:|---:|---:|
| `long-context-128k` | 12 | 3 | 25.0% [0.0, 50.0] | **25.0%** [0.0, 50.0] | 0.0 pp |
| `bm25-fixed` | 12 | 3 | 91.7% [75.0, 100.0] | **91.7%** [75.0, 100.0] | 0.0 pp |
| `hybrid-open` | 12 | 3 | 91.7% [75.0, 100.0] | **91.7%** [75.0, 100.0] | 0.0 pp |
| `kb-rag` | 12 | 3 | **100.0%** [100.0, 100.0] | **100.0%** [100.0, 100.0] | 0.0 pp |

## 3. Cost, Latency & Privacy Pareto Frontier (`scale_kb_v2`, 1,240 Notes)

| System | Model | Cost / Verified Ans | Total Suite Cost (48 cases) | p50 Latency | p95 Latency | Incr. Update | Persisted Server Customer Bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `deepseek-chat` | **`$0.00066`** | `$0.0282` | **873 ms** | **1,294 ms** | 83 ms | 6.63 MiB |
| `hybrid-open` | `deepseek-chat` | `$0.00078` | `$0.0322` | 882 ms | 1,498 ms | 820 ms *(re-embed)* | 14.85 MiB |
| `long-context-128k` | `deepseek-chat` | `$0.01651` | `$0.3303` | 1,492 ms | 2,117 ms | 0 ms | **0 B** *(344 KiB sent every call)* |
| `kb-rag` | `deepseek-chat` | `$0.00517` | `$0.2432` | 3,526 ms | 6,560 ms | 150 ms *(live watcher)* | **0 B** *(zero-retention tunnel)* |

## 4. Live Vault Mutation Track (`scale_kb_v2`, 6 Cases Over 1,240 Notes)

Files are mutated on disk mid-benchmark (`smut-01` EN Markdown replace, `smut-02` ZH Markdown replace with consistent sub-team totals `360 → 420 万元`, `smut-03` delete, `smut-04` live create, `smut-05` DOCX binary replace with new BLAKE3, `smut-06` corrupted PDF fail-closed) and re-queried after `250–400 ms`:

| System | Cases | Phase 1 Pass | Phase 2 Pass (Strict) | Stale-Fact Leaks ↓ | Notes |
|---|---:|---:|---:|---:|---|
| `bm25-fixed` *(static snapshot)* | 6 | 6/6 | **0/6** | 5 | Serves pre-mutation values until full re-index |
| `hybrid-open` *(static snapshot)* | 6 | 6/6 | **0/6** | 5 | Serves pre-mutation values until re-chunk + re-embed |
| `kb-rag` *(live tunnel watcher)* | 6 | 6/6 | **6/6** | **0** | All 6 cases passed strictly (`smut-01`–`smut-06`, incl. consistent ZH totals, live DOCX v2 BLAKE3, and corrupt-PDF fail-closed) |

## 5. Per-Axis Verified Answer Rate Breakdown (`scale_kb_v2`, Trial 1)

| Axis / Category | Cases | `long-context-128k` | `bm25-fixed` | `hybrid-open` | `kb-rag` |
|---|---:|---:|---:|---:|---:|
| `false_premise` | 12 | **100.0%** | **100.0%** | 91.7% | **100.0%** |
| `high_distractor_needle` | 6 | 33.3% | **100.0%** | **100.0%** | **100.0%** |
| `multihop_links` | 6 | 16.7% | **100.0%** | **100.0%** | **100.0%** |
| `nolima_indirect` | 6 | 33.3% | 33.3% | 33.3% | **83.3%** |
| `pdf_docx_scale` | 6 | 0.0% | **100.0%** | **100.0%** | **100.0%** |
| `scattered_aggregation` | 6 | 16.7% | **100.0%** | **100.0%** | **100.0%** |
| `temporal_superseded` | 6 | 33.3% | 83.3% | 66.7% | **100.0%** |

## 6. Secondary Table — Cross-Family Atomic Claim Entailment (`scale_kb_v2`, Rubric #3)

Clearly separated from the `$0` deterministic headline metrics above. Up to 20 non-abstained answerable traces per system (`9` for `long-context-128k` because it abstained on `27/36` answerable cases) are decomposed into atomic claims and verified strictly against **on-disk cited lines** by `gemini-4-neon` via `agy-run` ([`prompts/judge_rubric_v1.md`](prompts/judge_rubric_v1.md)):

| System | Judge | Judged Cases | Atomic Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `agy-run:gemini-4-neon` | 20 | 69 | 61 | 7 | 0 | 1 | 0 | **98.6%** | **100.0%** |
| `hybrid-open` | `agy-run:gemini-4-neon` | 20 | 64 | 56 | 7 | 1 | 0 | 0 | 98.4% | 98.4% |
| `long-context-128k` | `agy-run:gemini-4-neon` | 9 | 23 | 21 | 1 | 0 | 1 | 0 | 95.7% | **100.0%** |
| `kb-rag` | `agy-run:gemini-4-neon` | 20 | 77 | 66 | 8 | 0 | 3 | 0 | 96.1% | **100.0%** |

## 7. Where Baselines Beat Us / Known Failures (`scale_kb_v2` `v0.2.0`)

1. **Single-Shot `bm25-fixed` & `hybrid-open` Beat `kb-rag` on Latency (`4.0×` faster), Raw Cost (`7.8×` cheaper), and Rubric #3 Entailment (`98.6%` vs. `96.1%`):**
   - `kb-rag`'s multi-step agent loop takes `3,526 ms` p50 (`$0.00517`/verified) vs. `873 ms` (`$0.00066`/verified) for single-shot `bm25-fixed` and `882 ms` (`$0.00078`/verified) for `hybrid-open`.
   - On the 20 non-abstained traces judged by Rubric #3, `bm25-fixed` scored `98.6%` entailment (`1` unsupported claim) and `hybrid-open` scored `98.4%` (`1` uncited) vs. `kb-rag`'s `96.1%` (`0` uncited, `0` contradicted, `3` unsupported claims from narrow citation spans omitting adjacent lines).
   - **Trade-off:** Single-shot baselines pay for their simplicity with **`-50.0 pp`** on indirect/cross-lingual `nolima_indirect` (`33.3%` vs. `83.3%`), weaker temporal policy separation (`66.7%–83.3%` vs. `100.0%`), an `8.3%` FAR hallucination on `hybrid-open` (`trp-03`), **`0/6`** Live Vault Mutation (`5` stale leaks each), and **`6.63–14.85 MiB`** of customer data persisted server-side.
2. **Lone `kb-rag` Miss on `scale_kb_v2` (`nol-06` — Cross-Lingual EN→ZH Distractor Short-Circuit):**
   - `nol-06` asked in English about advance written notice (in business days) and the evidence snapshot hash algorithm, whose authoritative answer sits in a Chinese note (`zh_notes/合规审计抽检纪律.md`: `10 个工作日`, `BLAKE3`).
   - Because `docs/vendor_compliance_appendix_2025.docx` contained a lexically similar English line (`Audit Advance Notice Requirement: 14 calendar days`), `kb-rag` returned a `partial` answer citing the English DOCX verbatim (`1.00` quote align, zero hallucinations) without issuing a translated Chinese search query to locate `zh_notes/合规审计抽检纪律.md`. All 3 open baselines also missed `nol-06`.
3. **Why `bm25-fixed` Outscored `hybrid-open` on `scale_kb_v2` (`89.6%` vs. `85.4%`):**
   - On `tmp-02` (historical v2 policy queried `as_of` 2024), `hybrid-open` retrieved `policies/enterprise_sla_v2_2024.md` at rank #1 (`file_retrieval_hit = true`), but the generator over-refused because the frontmatter carried `status: superseded` (the same LLM over-refusal pattern seen on `tmp-06` for both `bm25-fixed` and `hybrid-open`). On `trp-03` (Chinese false-premise quota trap), dense semantic retrieval surfaced a real Q4 quota note and caused an `8.3%` FAR hallucination.
4. **Why `long-context-128k` Scored `0.0%` on `pdf_docx_scale`:**
   - Recency ranking extracts ISO dates from YAML frontmatter and `YYYY-MM-DD` / `YYYY-Q#` filename tokens; binary PDF/DOCX attachments lack YAML frontmatter, so `2026-10..12` Markdown notes filled the `94.5K`-token cap ahead of undated binaries (reflecting real-world recency truncation behavior when binary attachments lack metadata dates).
5. **1M-Window Full-Vault Stuffing Trade-Off:**
   - While 128K-window deployments fail outright on `584,928` tokens (`4.46×` overflow), newer 1M-window APIs *can* ingest `scale_kb_v2` in a single prompt — at **`8.0×` higher cost** even with `99.96%` cache hit (`$0.0412` vs. `$0.00517`), **`30.6×` higher cost** whenever a single note changes and busts the prefix cache (`$0.1581`), full-vault egress on every turn, and hard failure once vaults pass ~`2,200` notes (`obsidian-help` `6,557` notes = `~8.92M` tokens = `8.5×` 1M).

---

# Part II — Immutable Small-Vault Track (`datasets/personal_kb_v1`, `v0.1.0`, `83` Notes)

*Preserved 100% immutable from `v0.1.0` (`results/traces/*.jsonl`, `results/summary.json`, `$0.8297` measured DeepSeek spend across 536 live queries; `kb-rag` `9b2c561` + `kb-rag-agent` `v0.11.0` `e65c7bf`; Postgres `0/0/0` zero-retention verified).*

## 1. Headline Results (`personal_kb_v1`, `83` Files / `~16.2K` Tokens)

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% [86.5, 100.0] | 84.6% | 84.6% | 95.5% | 5.6% | 15.4% |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% [94.2, 100.0] | 86.5% | 94.2% | 91.8% | 5.6% | 11.5% |
| `long-context` *(small vault only)* | **97.1%** [92.9, 100.0] | 100.0% [100.0, 100.0] | 98.1% | 100.0% | 98.1% | 5.6% | 0.0% |
| `kb-rag` *(black-box REST)* | **97.1%** [92.9, 100.0] | 100.0% [100.0, 100.0] | 98.1% | 100.0% | 98.1% | 5.6% | 0.0% |

- **Paired Bootstrap Significance (`personal_kb_v1`, 70 cases):** `kb-rag` vs. `bm25-fixed`: `+11.4 pp` (`p = 0.0035`) · `kb-rag` vs. `hybrid-open`: `+8.6 pp` (`p = 0.0165`) · `kb-rag` vs. `long-context`: `0.0 pp` (`p = 1.0000`).
- **`pass^3` (24-case slice):** `bm25-fixed` `87.5%`, `hybrid-open` `95.8%`, `long-context` `95.8%`, `kb-rag` `95.8%` (`98.6%` `pass@1`).
- **Pareto (`personal_kb_v1`):** `bm25-fixed` `$0.00076` / `1,571 ms` / `137.3 KiB` · `hybrid-open` `$0.00069` / `1,532 ms` / `552.8 KiB` · `long-context` `$0.00154` / `1,533 ms` / `0 B` · `kb-rag` `$0.00373` / `2,890 ms` / `0 B`.
- **Live Vault Mutation (`personal_kb_v1`, 8 cases):** `bm25-fixed` `0/8` (`7` leaks) · `hybrid-open` `0/8` (`7` leaks) · `long-context` `8/8` (`0` leaks) · `kb-rag` `7/8` strict (`8/8` fresh answers; `mut-03` cited fresh `315 万元` verbatim while noting the 4 unchanged sub-team rows summed to `248 万元` — resolved cleanly in `v0.2.0` verifier + consistent `scale_kb_v2` mutations).
- **Rubric #3 (`personal_kb_v1`, 24-case slice, `agy-run:gemini-4-neon`):** `bm25-fixed` `93.9%` entailment / `97.0%` coverage · `hybrid-open` `96.8%` / `96.8%` · `long-context` `95.3%` / `97.7%` · `kb-rag` `93.2%` / `100.0%` (`0` uncited, `0` contradicted).
- **Documented `v0.1.0` Verifier Quirks (preserved unedited in `v0.1.0` traces; fixed in `v0.2.0`):** `doc-08` (CJK date-unit spacing `2026 年 10 月 15 日`), `trap-12` (honest zero-count false-presupposition correction), and `mut-03` (unchanged sub-team total consistency commentary).

## 2. Public `6,557`-Note Indexing & Storage Scale Test (`obsidianmd/obsidian-help`, `34.03 MiB`)

Measured directly with `kb-eval-bench fetch-scale --source obsidian-help`:

| System | Index Build Time | Chunks | Persisted Server Customer Bytes | Context Window Feasibility |
|---|---:|---:|---:|---|
| `bm25-fixed` | 1,023 ms (+415 ms load) | 96,190 | 104.07 MiB | Retrievable |
| `hybrid-open` | 1,078 ms (+E5 embed) | 77,764 | 215.41 MiB *(+384d f32 vectors)* | Retrievable |
| `long-context` | N/A | N/A | 0 B | **Infeasible: ~8.92M tokens (`69.7×` 128K, `8.5×` 1M)** |
| `kb-rag` *(live tunnel)* | Local on user device | Local only | **0 B** | Retrievable on demand |
