# `kb-eval-bench` Published Benchmark Results (`v0.3.0` + Reasoning-Token Track `v1` + Public PDF/DOCX Track `v1`; Immutable `v0.1.0` & Open Baseline Traces)

[English](RESULTS.md) · [简体中文](RESULTS.zh-CN.md)

> **Radical Transparency & Fairness Principle:** Every number below comes directly from raw, unedited JSONL traces checked into [`results/obsidian_help_v1/traces/`](results/obsidian_help_v1/traces/) (`v0.3.0`, external real-world `6,557`-note corpus), [`results/scale_v2/traces/`](results/scale_v2/traces/) (`1,240`-note synthetic diagnostic track), [`results/reasoning_track_v1/traces/`](results/reasoning_track_v1/traces/) (`scale_kb_v2` Reasoning-Token & Predictable-Cost Track on `deepseek-reasoner`), [`results/pdf_docx_v1/traces/`](results/pdf_docx_v1/traces/) (Public Digital PDF & DOCX Verification Track, `15` binary files / `22` cases), and [`results/traces/`](results/traces/) (`v0.1.0`, `83`-note synthetic diagnostic track — preserved 100% immutable), machine-aggregated into their respective `summary.json` files. We benchmark against single-shot RAG (`bm25-fixed`, `hybrid-open`), **equal-compute open agentic RAG** (`agentic-open`), **honest 1M-window & 128K-capped long-context** (`long-context-1m`, `long-context-128k`), and **reasoning-model tracks** (`long-context-1m-reasoner`, `long-context-128k-reasoner`, `kb-rag-reasoner`), never overclaim `p > 0.05` differences, and explicitly highlight every axis where baselines tie or beat `kb-rag`.

---

## Executive 3-Tier Honest Comparison

| System | Small Synthetic (`personal_kb_v1`, `83` notes, `~16.2K` tok) | Large Synthetic (`scale_kb_v2`, `1,240` notes, `585K` tok) | Real-World External (`obsidian_help_v1`, `6,557` notes, `12.0M` tok) | Cost / Verified Ans (Large Synth → Real-World) | p50 Latency (Large Synth → Real-World) | Live Mutation (`scale_kb_v2`, 6 cases) | Persisted Server Bytes (Large Synth → Real-World) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context-1m` / `long-context` *(full vault)* | **97.1%** `[92.9, 100.0]` | **97.9%** `[93.8, 100.0]` *(`p = 1.0000`)* | **0.0%** *(HTTP 400: `11,997,531` tok = `11.44×` 1M)* | `$0.04207` *(cached; `$0.1581` uncached)* → N/A | `1,733 ms` → N/A | Prefix cache busted on edit | **0 B** *(ships `2.10 MiB`/call)* → overflow |
| `long-context-128k` *(recency-capped + binary `mtime`)* | N/A *(fits full)* | **45.8%** `[33.3, 60.4]` *(`p = 0.0005`)* | **52.8%** `[36.1, 69.4]` *(`p = 0.0005`)* | `$0.01556` → `$0.01644` | `1,468 ms` → `1,474 ms` | Truncated (`16.4%` / `1.3%`) | **0 B** *(ships `342–364 KiB`/call)* |
| `bm25-fixed` *(single-shot)* | **85.7%** `[77.1, 92.9]` | **89.6%** `[81.2, 97.9]` *(`p = 0.0615`)* | **66.7%** `[50.0, 83.3]` *(`p = 0.0005`)* | **`$0.00066`** → **`$0.00105`** | **`873 ms`** → **`1,124 ms`** | `0/6` *(`bm25-static`, no watcher)* | `6.63 MiB` → `104.07 MiB` |
| `hybrid-open` *(single-shot BM25+E5)* | **88.6%** `[80.0, 95.7]` | **85.4%** `[75.0, 95.8]` *(`p = 0.0185`)* | **72.2%** `[55.6, 86.1]` *(`p = 0.0020`)* | `$0.00078` → `$0.00129` | `882 ms` → `1,170 ms` | `0/6` *(`hybrid-static`, no watcher)* | `14.85 MiB` → `215.41 MiB` |
| `agentic-open` *(equal-compute multi-step over `hybrid-open`)* | N/A *(v0.3.0)* | **93.8%** `[85.4, 100.0]` *(`p = 0.2694`; `75.0%` `pass^3`)* | **100.0%** `[100.0, 100.0]` *(`p = 1.0000`; `100.0%` `pass^3`)* | `$0.00460` → `$0.00656` | `3,413 ms` → `3,089 ms` | Static index unless watched | `14.85 MiB` → `215.41 MiB` *(`13 min` embed)* |
| **`kb-rag`** *(black-box REST, zero-retention tunnel)* | **97.1%** `[92.9, 100.0]` | **97.9%** `[93.8, 100.0]` *(`100.0%` `pass^3`)* | **100.0%** `[100.0, 100.0]` *(`91.7%` `pass^3`)* | `$0.00553` → `$0.00644` | `3,049 ms` → `3,478 ms` | **6/6 strict** *(0 stale leaks)* | **0 B** → **0 B** *(`<1 s` index; `0/0/0` DB)* |

**Four Honest Takeaways:**
1. **Vs. Long-Context (128K & 1M):** When a vault fits inside a 1M context window (`scale_kb_v2`, `585K` tok), `long-context-1m` genuinely **ties `kb-rag` (`97.9%`, `p = 1.0000`)** at `1.8×` lower latency (`1,733 ms`) — at **`7.6×` higher cached cost** (`$0.04207` vs. `$0.00553`), **`28.6×` uncached cost** (`$0.1581`) on any vault edit, and **`2.10 MiB` line-numbered prompt payload (`1.91 MiB` raw vault) egress per call**. On a real public `6,557`-note corpus (`obsidian_help_v1`), DeepSeek's live tokenizer rejects full-vault stuffing with **HTTP 400 (`11,997,531` tokens = `11.44×` a 1M window → `0%` feasible)**, while recency-capped `long-context-128k` drops to **`52.8%`** (`p = 0.0005`) at `2.6×` higher cost (`$0.01644`).
2. **Vs. Single-Shot RAG (`bm25-fixed`, `hybrid-open`):** Single-shot baselines remain **`3–3.5×` faster** and **`5–8×` cheaper**, but on real-world `obsidian_help_v1` they drop sharply to **`66.7%` (`p = 0.0005`)** and **`72.2%` (`p = 0.0020`)** — collapsing to **`20.0%`** on multi-document cross-links — while persisting **`104.07–215.41 MiB`** server-side.
3. **Vs. Equal-Compute Open Agentic RAG (`agentic-open`):** Giving an open BM25+E5 index the same multi-step tool loop (`search_chunks`, `read_lines`, `list_files`, max 8 turns) **ties `kb-rag` on `obsidian_help_v1` (`100.0%`, `p = 1.0000`)** with slightly lower p50 latency (`3,089 ms` vs. `3,478 ms`), higher `pass^3` (`100.0%` vs. `91.7%` after 1 multi-line callout quote mismatch on `obs-18` Trial 3), and higher Rubric #3 entailment (`98.4%` vs. `96.7%`), while `kb-rag` is now slightly cheaper per verified answer (`$0.00644` vs. `$0.00656`) and faster at p95 (`8,885 ms` vs. `9,802 ms`). On `scale_kb_v2`, `kb-rag` leads by `+4.2 pp` (`97.9%` vs. `93.8%`, `p = 0.2694` — not statistically significant on `n = 48`), while separating cleanly on **`pass^3` stability (`100.0%` vs. `75.0%`)**, **superseded temporal policy chains (`100.0%` vs. `66.7%`)**, **`scale_kb_v2` Rubric #3 entailment (`100.0%` [`87/87`, `0` uncited, `0` unsupported] vs. `91.3%` [`5` uncited, `4` unsupported])**, **both p50 (`3,049 ms` vs. `3,413 ms`) and p95 (`6,620 ms` vs. `8,853 ms`) latency**, **`0 B` server-side customer storage** (vs. `14.85–215.41 MiB`), and **`<1 s` cold indexing** (vs. `13 min` MPS embedding on `6,557` notes).
4. **Live Vault Mutation Honesty:** Static baselines in Section II.4 are explicitly labeled **`bm25-static (no watcher)`** and **`hybrid-static (no watcher)`** to reflect hosted RAG between sync cycles — a local BM25 index paired with a filesystem watcher rebuilds in `~83 ms` (`scale_kb_v2`) / `~1,362 ms` (`obsidian_help_v1`).

---

# Part I — External Real-World Corpus (`datasets/obsidian_help_v1`, `v0.3.0`, `6,557` Notes / `12.0M` Tokens)

## Provenance & Reproduction Metadata (`obsidian_help_v1`)

| Field | Value |
|---|---|
| **Date** | `2026-12-19` *(baselines preserved immutable from `2026-12-18`; `kb-rag` track refreshed on `v0.12.0`)* |
| **Corpus Source** | Public [`obsidianmd/obsidian-help`](https://github.com/obsidianmd/obsidian-help) pinned at commit **`50c20c5bae8441eb229711dd85c52f9c15f4e4b1`** (**zero author-written distractors** — 100% real public Obsidian documentation across EN, ZH, and 30+ languages) |
| **Corpus Size & Window Overflow** | `6,557` Markdown files · `34.03 MiB` (`35,687,892 B`) raw · **`11,997,531` verified DeepSeek prompt tokens = `11.44×` a 1M (`1,048,576`) context window / `91.5×` a 128K window** |
| **Deterministic Manifest** | [`datasets/obsidian_help_v1/manifest.json`](datasets/obsidian_help_v1/manifest.json) (`vault_tree_blake3: b2ef80c1...be3377`; reproduce via `kb-eval-bench fetch-obsidian-help --out-dir datasets/obsidian_help_v1 --verify-manifest`) |
| **Evaluation Suite** | `36` objective Q&A cases (`27` answerable + `9` false-premise traps [`25.0%`, every fabricated feature/flag verified `0` hits across all `6,557` files], `12`-case stratified `pass^3` slice) |
| **Generator LLM (all 6 tracks)** | `deepseek-chat` via `https://api.deepseek.com/v1` (`temperature = 0.0`) |
| **Local Embeddings (`hybrid-open`, `agentic-open`, `kb-rag`)** | `intfloat/multilingual-e5-small` (384 dims, E5 `query:`/`passage:` prefixes, `$0` local `scripts/local_embed_server.py` on Apple Silicon MPS) |
| **Cross-Family Rubric #3 Judge** | `gemini-4-neon` via `agy-run --no-tools` (`$0`, `89` verdicts across all 5 runnable tracks) |
| **Black-Box Target Versions** | `kb-rag` `main` (`4457ea0`) + released `kb-rag-agent v0.12.0` (`45fe2a3`), hit strictly via black-box REST `POST /api/v1/vaults/{id}/ask` |
| **Zero-Retention DB Verification** | Verified via Postgres 17 query BEFORE and AFTER all `60` black-box `kb-rag` queries: `vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0` |
| **Total Measured API Spend (`obsidian_help_v1`)** | **`$1.2715`** across `300` live queries (`long-context` overflow `$0.0000`, `bm25-fixed` `$0.0384`, `hybrid-open` `$0.0502`, `long-context-128k` `$0.5058`, `agentic-open` `$0.3314`, `kb-rag` `$0.3458`) |
| **Raw Traces & Summary** | [`results/obsidian_help_v1/traces/`](results/obsidian_help_v1/traces/) · [`results/obsidian_help_v1/summary.json`](results/obsidian_help_v1/summary.json) |

## 1. Headline Results (`obsidian_help_v1`) — `$0` Deterministic On-Disk Verifiers

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context` *(full vault, 1M API)* | **0.0%** *(HTTP 400: `11,997,531` tok = `11.44×` 1M)* | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| `long-context-128k` *(capped `87/6,557` = `1.3%`, `110.9K` tok)* | **52.8%** [36.1, 69.4] | 88.9% [77.8, 100.0] | 37.0% | 11.1% | 100.0% | 0.0% | 37.0% |
| `bm25-fixed` *(single-shot)* | **66.7%** [50.0, 83.3] | 100.0% [100.0, 100.0] | 55.6% | 96.3% | 57.7% | 0.0% | 3.7% |
| `hybrid-open` *(single-shot BM25+E5)* | **72.2%** [55.6, 86.1] | 100.0% [100.0, 100.0] | 63.0% | 88.9% | 70.8% | 0.0% | 7.4% |
| `agentic-open` *(equal-compute multi-step)* | **100.0%** [100.0, 100.0] | **100.0%** [100.0, 100.0] | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** |
| **`kb-rag`** *(black-box REST)* | **100.0%** [100.0, 100.0] | **100.0%** [100.0, 100.0] | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** |

- **Paired Bootstrap Significance (`kb-rag` vs. baselines on `36` paired cases, Verified Answer Rate):**
  - `kb-rag` vs. `long-context`: **`+100.0 pp` (`p = 0.0005`)**
  - `kb-rag` vs. `long-context-128k`: **`+47.2 pp` (`p = 0.0005`)**
  - `kb-rag` vs. `bm25-fixed`: **`+33.3 pp` (`p = 0.0005`)**
  - `kb-rag` vs. `hybrid-open`: **`+27.8 pp` (`p = 0.0020`)**
  - `kb-rag` vs. `agentic-open`: **`0.0 pp` (`p = 1.0000` — exact tie on accuracy)**

## 2. Multi-Trial Reliability (`obsidian_help_v1`, `12`-Case Stratified `pass^3` Slice)

| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |
|---|---:|---:|---:|---:|---:|
| `long-context` | 12 | 3 | 0.0% [0.0, 0.0] | **0.0%** [0.0, 0.0] | 0.0 pp |
| `long-context-128k` | 12 | 3 | 50.0% [25.0, 75.0] | **50.0%** [25.0, 75.0] | 0.0 pp |
| `bm25-fixed` | 12 | 3 | 50.0% [25.0, 75.0] | **50.0%** [25.0, 75.0] | 0.0 pp |
| `hybrid-open` | 12 | 3 | 75.0% [50.0, 100.0] | **75.0%** [50.0, 100.0] | 0.0 pp |
| `agentic-open` | 12 | 3 | **100.0%** [100.0, 100.0] | **100.0%** [100.0, 100.0] | 0.0 pp |
| **`kb-rag`** | 12 | 3 | 97.2% [91.7, 100.0] | **91.7%** [75.0, 100.0] | -5.6 pp |

## 3. Cost, Latency & Privacy Pareto Frontier (`obsidian_help_v1`, `6,557` Notes)

| System | Model | Cost / Verified Ans | Total Suite Cost (36 cases) | p50 Latency | p95 Latency | Incr. Update | Persisted Server Customer Bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `deepseek-chat` | **`$0.00105`** | `$0.0251` | **`1,124 ms`** | `1,897 ms` | `1,362 ms` | `104.07 MiB` |
| `hybrid-open` | `deepseek-chat` | `$0.00129` | `$0.0336` | `1,170 ms` | **`1,501 ms`** | `472 ms` | `215.41 MiB` *(`13 min` MPS embed)* |
| `kb-rag` | `deepseek-chat` | `$0.00644` | `$0.2319` | `3,478 ms` | `8,885 ms` | `150 ms` | **0 B** *(`<1 s` index; verified `0/0/0`)* |
| `agentic-open` | `deepseek-chat` | `$0.00656` | `$0.2361` | `3,089 ms` | `9,802 ms` | `124 ms` | `215.41 MiB` *(`13 min` MPS embed)* |
| `long-context-128k` | `deepseek-chat` | `$0.01644` | `$0.3123` | `1,474 ms` | `1,943 ms` | `0 ms` | **0 B** *(ships `364 KiB`/call)* |

## 4. Per-Axis Verified Answer Rate Breakdown (`obsidian_help_v1`, Trial 1)

| Axis / Category | Cases | `long-context` | `long-context-128k` | `bm25-fixed` | `hybrid-open` | `agentic-open` | **`kb-rag`** |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cli_uri_headless` | 5 | 0.0% | 40.0% | 40.0% | 60.0% | **100.0%** | **100.0%** |
| `false_premise` | 9 | 0.0% | **100.0%** | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `multidoc_crosslinks` | 5 | 0.0% | 40.0% | 20.0% | 20.0% | **100.0%** | **100.0%** |
| `multilingual_zh` | 5 | 0.0% | 60.0% | 80.0% | 80.0% | **100.0%** | **100.0%** |
| `sync_publish_limits` | 6 | 0.0% | 0.0% | 66.7% | 66.7% | **100.0%** | **100.0%** |
| `syntax_and_formatting` | 6 | 0.0% | 50.0% | 66.7% | 83.3% | **100.0%** | **100.0%** |

## 5. Secondary Table — Cross-Family Atomic Claim Entailment (`obsidian_help_v1`, Rubric #3)

Up to 18 non-abstained answerable traces per runnable system judged strictly against **on-disk cited lines** by `gemini-4-neon` via `agy-run --no-tools` (`$0`):

| System | Judge | Judged Cases | Atomic Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `agy-run:gemini-4-neon` | 18 | 86 | 82 | 1 | 0 | 2 | 1 | 96.5% | **100.0%** |
| `hybrid-open` | `agy-run:gemini-4-neon` | 18 | 97 | 95 | 0 | 1 | 1 | 0 | 97.9% | 99.0% |
| `agentic-open` | `agy-run:gemini-4-neon` | 18 | 128 | 126 | 0 | 0 | 2 | 0 | **98.4%** | **100.0%** |
| `long-context-128k` | `agy-run:gemini-4-neon` | 17 | 77 | 74 | 0 | 1 | 2 | 0 | 96.1% | 98.7% |
| `kb-rag` | `agy-run:gemini-4-neon` | 18 | 151 | 146 | 0 | 2 | 3 | 0 | 96.7% | 98.7% |

---

# Part II — Large Synthetic Diagnostic Track (`datasets/scale_kb_v2`, `1,240` Notes / `585K` Tokens)

*Synthetic diagnostic corpus (`1,240` files: `1,232` `.md`, `4` `.pdf` incl. 1 scanned trap, `4` `.docx`; `1.91 MiB` raw; `584,928` verified DeepSeek tokens = `4.46×` 128K; `48` cases incl. `12` false-premise traps; `6` Live Vault Mutation cases). Open baseline traces (`bm25-fixed`, `hybrid-open`, `agentic-open`, `long-context-1m`, `long-context-128k` + baseline mutation rows) are preserved 100% immutable; `kb-rag` track refreshed `2026-12-19` on `kb-rag` `main` (`4457ea0`) + released `kb-rag-agent v0.12.0` (`45fe2a3`, `--ingest-mode auto-verified-only`, Postgres `0/0/0` verified before & after all `72` + `12` queries). Prior pre-`mtime` `long-context-128k` trace archived at [`results/scale_v2/long_context_128k_v020_pre_mtime.jsonl`](results/scale_v2/long_context_128k_v020_pre_mtime.jsonl).*

## 1. Headline Results (`scale_kb_v2`) — `$0` Deterministic On-Disk Verifiers

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context-1m` *(full vault, 1M API, 99.96% cached)* | **97.9%** [93.8, 100.0] | **100.0%** [100.0, 100.0] | **97.2%** | **100.0%** | 97.2% | **0.0%** | 2.8% |
| `long-context-128k` *(newest `203/1,240` + binary `mtime`)* | **45.8%** [33.3, 60.4] | 91.7% [80.6, 100.0] | 27.8% | 27.8% | 100.0% | **0.0%** | 69.4% |
| `bm25-fixed` *(single-shot)* | **89.6%** [81.2, 97.9] | 97.2% [91.7, 100.0] | 86.1% | 88.9% | 96.9% | **0.0%** | 13.9% |
| `hybrid-open` *(single-shot)* | **85.4%** [75.0, 95.8] | 94.4% [86.1, 100.0] | 83.3% | 83.3% | 93.3% | 8.3% | 13.9% |
| `agentic-open` *(equal-compute multi-step)* | **93.8%** [85.4, 100.0] | **100.0%** [100.0, 100.0] | 91.7% | **97.2%** | 94.3% | **0.0%** | 2.8% |
| **`kb-rag`** *(black-box REST)* | **97.9%** [93.8, 100.0] | 97.2% [91.7, 100.0] | **97.2%** | **97.2%** | **100.0%** | **0.0%** | 2.8% |

- **Paired Bootstrap Significance (`kb-rag` vs. baselines on `48` paired cases, Verified Answer Rate):**
  - `kb-rag` vs. `long-context-128k`: **`+52.1 pp` (`p = 0.0005`, statistically significant)**
  - `kb-rag` vs. `hybrid-open`: **`+12.5 pp` (`p = 0.0185`, statistically significant at `α = 0.05`)**
  - `kb-rag` vs. `bm25-fixed`: `+8.3 pp` (`p = 0.0615`, *not* statistically significant at `α = 0.05`)
  - `kb-rag` vs. `agentic-open`: `+4.2 pp` (`p = 0.2694`, *not* statistically significant at `α = 0.05`)
  - `kb-rag` vs. `long-context-1m`: `0.0 pp` (`p = 1.0000`, exact tie on accuracy)

## 2. Multi-Trial Reliability (`scale_kb_v2`, `12`-Case Stratified `pass^3` Slice)

| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |
|---|---:|---:|---:|---:|---:|
| `long-context-128k` | 12 | 3 | 33.3% [8.3, 58.3] | **33.3%** [8.3, 58.3] | 0.0 pp |
| `bm25-fixed` | 12 | 3 | 91.7% [75.0, 100.0] | **91.7%** [75.0, 100.0] | 0.0 pp |
| `hybrid-open` | 12 | 3 | 91.7% [75.0, 100.0] | **91.7%** [75.0, 100.0] | 0.0 pp |
| `agentic-open` | 12 | 3 | 80.6% [58.3, 97.2] | **75.0%** [50.0, 100.0] | -5.6 pp |
| **`kb-rag`** | 12 | 3 | **100.0%** [100.0, 100.0] | **100.0%** [100.0, 100.0] | 0.0 pp |

## 3. Cost, Latency & Privacy Pareto Frontier (`scale_kb_v2`, `1,240` Notes)

| System | Model | Cost / Verified Ans | Total Suite Cost (48 cases) | p50 Latency | p95 Latency | Incr. Update | Persisted Server Customer Bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `deepseek-chat` | **`$0.00066`** | `$0.0282` | **`873 ms`** | **`1,294 ms`** | `83 ms` | `6.63 MiB` |
| `hybrid-open` | `deepseek-chat` | `$0.00078` | `$0.0322` | `882 ms` | `1,498 ms` | `820 ms` | `14.85 MiB` |
| `agentic-open` | `deepseek-chat` | `$0.00460` | `$0.2071` | `3,413 ms` | `8,853 ms` | `442 ms` | `14.85 MiB` |
| `long-context-128k` | `deepseek-chat` | `$0.01556` | `$0.3424` | `1,468 ms` | `2,011 ms` | `0 ms` | **0 B** *(ships `342 KiB`/call)* |
| `long-context-1m` | `deepseek-chat` | `$0.04207` *(`7.6×` kb-rag; `$0.1581` uncached = `28.6×`)* | `$1.9771` | `1,733 ms` | `2,163 ms` | `0 ms` | **0 B** *(ships `2.10 MiB`/call)* |
| `kb-rag` | `deepseek-chat` | `$0.00553` | `$0.2600` | `3,049 ms` | `6,620 ms` | `150 ms` | **0 B** *(verified `0/0/0`)* |

## 4. Live Vault Mutation Track (`scale_kb_v2`, `6` Cases Over `1,240` Notes)

Files are mutated on disk mid-benchmark and re-queried after `250–400 ms`. Static baselines model **hosted RAG between syncs (explicitly without a filesystem watcher)**; a local BM25 index paired with a file watcher rebuilds in `~83 ms`:

| System | Cases | Phase 1 Pass | Phase 2 Pass (Strict) | Stale-Fact Leaks ↓ | Notes |
|---|---:|---:|---:|---:|---|
| `bm25-static (no watcher)` | 6 | 6/6 | **0/6** | 5 | Static hosted snapshot between syncs (local BM25 + watcher rebuilds in `~83 ms`) |
| `hybrid-static (no watcher)` | 6 | 6/6 | **0/6** | 5 | Static hosted snapshot between syncs (re-chunk + re-embed `~442–820 ms`) |
| **`kb-rag`** *(live tunnel watcher)* | 6 | 6/6 | **6/6** | **0** | All 6 cases passed strictly (`smut-01`–`smut-06`, incl. DOCX v2 BLAKE3 & corrupt PDF fail-closed) |

## 5. Per-Axis Verified Answer Rate Breakdown (`scale_kb_v2`, Trial 1)

| Axis / Category | Cases | `long-context-1m` | `long-context-128k` | `bm25-fixed` | `hybrid-open` | `agentic-open` | **`kb-rag`** |
|---|---:|---:|---:|---:|---:|---:|---:|
| `false_premise` | 12 | **100.0%** | **100.0%** | **100.0%** | 91.7% | **100.0%** | **100.0%** |
| `high_distractor_needle` | 6 | **100.0%** | 33.3% | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `multihop_links` | 6 | **100.0%** | 16.7% | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `nolima_indirect` | 6 | **100.0%** | 33.3% | 33.3% | 33.3% | 83.3% | 83.3% |
| `pdf_docx_scale` | 6 | **100.0%** | 33.3% *(up from `0.0%`)* | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `scattered_aggregation` | 6 | **100.0%** | 16.7% | **100.0%** | **100.0%** | **100.0%** | **100.0%** |
| `temporal_superseded` | 6 | 83.3% | 33.3% | 83.3% | 66.7% | 66.7% | **100.0%** |

## 6. Secondary Table — Cross-Family Atomic Claim Entailment (`scale_kb_v2`, Rubric #3, `111` Verdicts)

| System | Judge | Judged Cases | Atomic Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | `agy-run:gemini-4-neon` | 20 | 69 | 61 | 7 | 0 | 1 | 0 | 98.6% | **100.0%** |
| `hybrid-open` | `agy-run:gemini-4-neon` | 20 | 64 | 56 | 7 | 1 | 0 | 0 | 98.4% | 98.4% |
| `agentic-open` | `agy-run:gemini-4-neon` | 20 | 104 | 83 | 12 | 5 | 4 | 0 | 91.3% | 95.2% |
| `long-context-1m` | `agy-run:gemini-4-neon` | 20 | 71 | 63 | 7 | 1 | 0 | 0 | 98.6% | 98.6% |
| `long-context-128k` | `agy-run:gemini-4-neon` | 11 | 32 | 28 | 1 | 1 | 2 | 0 | 90.6% | 96.9% |
| `kb-rag` | `agy-run:gemini-4-neon` | 20 | 87 | 78 | 9 | 0 | 0 | 0 | **100.0%** | **100.0%** |

---

## Where Baselines Tie or Beat `kb-rag` & Known Failure Modes (`v0.3.0` + `v0.12.0` Refresh)

1. **`agentic-open` Ties `kb-rag` on Real-World `obsidian_help_v1` (`100.0%` vs. `100.0%`, `p = 1.0000`) and Beats It on `obsidian_help_v1` p50 Latency (`3,089 ms` vs. `3,478 ms`), `pass^3` (`100.0%` vs. `91.7%`), & Rubric #3 Entailment (`98.4%` vs. `96.7%`):**
   - On clean public documentation without adversarial version chains, a well-prompted open multi-step tool loop over BM25+E5 matches `kb-rag` on Verified Answer Rate while running `1.13×` faster at median (`3,089 ms` vs. `3,478 ms`, narrowed sharply from `1.58×` after `kb-rag` RAM `vault_map_md` caching + Turn-1 search auto-hydration cut median latency `-28.6%` from `4,868 ms`). On `obs-18` Trial 3 (`pass^3` slice), `kb-rag` got all 5/5 keypoints right but had 1 multi-line callout citation (`en/Obsidian Sync/Security and privacy.md` L72–83) fail strict verbatim alignment because the trailing `> ^sync-geo-regions` line did not match on-disk verbatim.
   - **Trade-off:** `kb-rag` is now slightly cheaper on `obsidian_help_v1` (`$0.00644` vs. `$0.00656`) and faster at p95 (`8,885 ms` vs. `9,802 ms`), requires `0 B` server-side storage and `<1 s` cold indexing (vs. `agentic-open`'s `215.41 MiB` persisted index and `~13 minutes` of Apple Silicon MPS embedding), and pulls ahead cleanly on `scale_kb_v2` in `pass^3` (`100.0%` vs. `75.0%`), superseded temporal policy chains (`100.0%` vs. `66.7%`), p50/p95 latency (`3,049 / 6,620 ms` vs. `3,413 / 8,853 ms`), and Rubric #3 entailment (**`100.0%`** [`87/87`, `0` uncited, `0` unsupported] vs. `91.3%` [`5` uncited, `4` unsupported]).
2. **`long-context-1m` Ties `kb-rag` on `scale_kb_v2` (`97.9%` vs. `97.9%`, `p = 1.0000`), Solves `nol-06` (`100.0%` `nolima_indirect`), and Beats It on Latency (`1,733 ms`):**
   - When a vault fits inside a 1M window, stuffing all 1,240 notes into a single prompt eliminates retrieval misses (missing only `tmp-06` due to over-refusing `status: superseded` on a historical 2023 query).
   - **Trade-off:** `kb-rag` now beats `long-context-1m` on `scale_kb_v2` Rubric #3 claim entailment (**`100.0%`** vs. `98.6%`). Even at `99.96%` sequential prefix-cache hit, `long-context-1m` costs **`$0.04207`/verified** (**`7.6×`** `kb-rag`'s `$0.00553`), jumps to **`$0.1581`** (**`28.6×`**) whenever any note edit busts the prefix cache, transmits the full `2.10 MiB` line-numbered prompt payload (`1.91 MiB` raw vault) to the LLM API every call, and fails outright (`0%`, HTTP 400) on `6,557`-note `obsidian_help_v1` (`11,997,531` tokens = `11.44×` 1M).
3. **Single-Shot `bm25-fixed` & `hybrid-open` Beat `kb-rag` on Raw Cost (`5–8×` cheaper) and p50 Latency (`3–3.5×` faster):**
   - On `scale_kb_v2`, `bm25-fixed` (`$0.00066`, `873 ms`) trails `kb-rag` by `-8.3 pp` (`p = 0.0615`, not significant at `α = 0.05`). On real-world `obsidian_help_v1`, however, single-shot chunking drops dramatically to `66.7%` (`p = 0.0005`) and `72.2%` (`p = 0.0020`), with `20.0%` on multi-document cross-links.
4. **Binary `mtime` Fallback on `long-context-128k` (`scale_kb_v2`):**
   - Fixing `extract_doc_recency_key` to fall back to deterministic filesystem `mtime` lifted `long-context-128k` on `pdf_docx_scale` from `0.0%` to **`33.3%`** (`2/6`, recovering late-2026 binaries `soc2_2026_executive_report.pdf` and `渠道合作协议_2026.docx`) and overall Verified Answer Rate from `41.7%` to **`45.8%`** (`p = 0.0005` vs. `kb-rag`).
5. **Rubric #3 Entailment Gains, `obs-18` Callout Span, & Lone `scale_kb_v2` Miss (`nol-06`):**
   - Expanded citation spans + Wave 3 Tier A R3 claim-entailment grounding lifted `kb-rag` on `scale_kb_v2` from `96.1%` to **`100.0%`** (`87/87` claims entailed, `0` uncited, `0` unsupported, `0` contradicted — #1 across all 6 systems) and on `obsidian_help_v1` from `96.4%` to **`96.7%`** (`146/151`, `0` contradicted; `2` uncited, `3` unsupported). On `scale_kb_v2`, `nol-06` (EN→ZH cross-lingual indirect needle) remains `kb-rag`'s lone miss (shared with `agentic-open`, `bm25-fixed`, and `hybrid-open`), though `kb-rag` now honestly abstains (`FRR = 2.8%`, `0.0%` false answers, `100.0%` quote alignment across all `35/35` non-abstained answers) rather than citing a wrong distractor.

---

# Part III — Reasoning-Token & Predictable-Cost Track (`datasets/scale_kb_v2`, `1,240` Notes / `585K` Tokens)

*Published `2026-12-22`. Tests two core questions on the exact same `48` hard `scale_kb_v2` cases (`1,240` notes, `584,928` verified DeepSeek tokens — fitting comfortably inside 1M thinking windows): (1) **Same-model structured vs. raw (`kb-rag-reasoner` vs. `long-context-1m-reasoner` / `long-context-128k-reasoner` on `deepseek-reasoner`)** — how much structured zero-retention retrieval changes verified accuracy, reasoning tokens, tail cost ceiling, and claim entailment; and (2) **Cheap non-thinking model + structured infra vs. raw frontier thinking (`kb-rag` on `deepseek-chat` vs. `long-context-1m-reasoner` on `deepseek-reasoner`)** — testing whether verified retrieval with a non-thinking model matches raw 1M thinking at a fraction of the cost and `0` reasoning tokens. All prior traces in `results/scale_v2/`, `results/obsidian_help_v1/`, and `results/traces/` remain 100% byte-immutable; new traces live exclusively in [`results/reasoning_track_v1/`](results/reasoning_track_v1/).*

## Provenance, Pricing Transparency & Actual Spend (`reasoning_track_v1`)

| Field | Value |
|---|---|
| **Date** | `2026-12-22` |
| **Dataset** | `datasets/scale_kb_v2` (`1,240` files, `584,928` verified prompt tokens, `48` cases incl. `12` false-premise traps) |
| **Models & Rate Card (`pricing.rs`, Standard tier, matching `kb-rag`)** | `deepseek-chat`: `$0.27` uncached in / `$0.07` cached in / `$1.10` out per 1M · `deepseek-reasoner`: `$0.55` / `$0.14` / `$2.19` · `deepseek-flash` (V4.1-Flash): `$0.30` / `$0.006` / `$1.20` · `deepseek-v4-pro`: `$1.32` / `$0.044` / `$3.96` *(all completion rates include reasoning tokens)* |
| **Dual Rate-Card Note (Radical Transparency)** | On `2026-12-22`, `api.deepseek.com` routed both `deepseek-chat` and `deepseek-reasoner` to underlying `"model": "deepseek-flash"` (DeepSeek-V4.1-Flash 1M, non-thinking vs. thinking). Below we report **both** the standardized `kb-eval-verifier` rate (`$0.55/$0.14/$2.19` for `deepseek-reasoner`, matching `kb-rag/crates/kb-agent-core/src/pricing.rs`) **and** the recomputed V4.1-Flash Standard rate (`$0.30/$0.006/$1.20`), plus exact token counts so any reader can apply any rate card. |
| **Actual Live DeepSeek API Spend** | **`2.04 CNY` (`~$0.28 USD` actual off-peak balance delta: `28.14 → 26.10 CNY`)** across all `144` live `deepseek-reasoner` queries + `1` smoke check (vs. `$5.4268` under the legacy `$0.55/$0.14/$2.19` rate card; `$0.6057` under V4.1-Flash Standard rates). `kb-rag (deepseek-chat)` reuses immutable `results/scale_v2/traces/kb-rag.jsonl` (`$0` extra spend). |
| **Black-Box Target & Zero-Retention Check** | Isolated local `kb-rag` (`reasoning_tokens` telemetry wired in `AskVaultResult`) + `kb-rag-agent v0.12.1` (`--ingest-mode auto-verified-only`) hit strictly via REST `POST /api/v1/vaults/{id}/ask`. Postgres 17 verified BEFORE and AFTER all `48` queries: **`vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0`**. |
| **Cross-Family Rubric #3 Judge** | `gemini-4-neon` via `agy-run --no-tools` (`$0`, `50` verdicts across all 3 new tracks; `20` cases each for `kb-rag-reasoner` & `long-context-1m-reasoner`, `10` non-abstained answerable cases for `long-context-128k-reasoner`) |
| **Raw Traces & Summary** | [`results/reasoning_track_v1/traces/`](results/reasoning_track_v1/traces/) · [`results/reasoning_track_v1/summary.json`](results/reasoning_track_v1/summary.json) |

## 1. Headline Accuracy, Reasoning Tokens & Rubric #3 Entailment (`scale_kb_v2`, 48 Cases)

| System | Model | Verified Answer Rate (95% CI) | On-Disk Quote Align | FAR ↓ | FRR ↓ | Reasoning Tok (Avg / p50 / p95 / Total) | Prompt Tok (48 cases) | Rubric #3 Claim Entailment |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `kb-rag` *(immutable `scale_v2` baseline)* | `deepseek-chat` | **97.9%** [93.8, 100.0] *(`47/48`)* | 97.2% | **0.0%** | 2.8% | **0 / 0 / 0 / 0** *(`-100%`)* | `2.14M` *(`80.9%` cached)* | **100.0%** *(`87/87`, `20` cases)* |
| `long-context-128k-reasoner` *(newest `203/1,240`)* | `deepseek-reasoner` | **43.8%** [29.2, 58.3] *(`21/48`)* | 97.2% | 8.3% | 72.2% | `313 / 233 / 696 / 15,031` | `4.52M` *(`97.7%` cached)* | 86.1% *(`31/36`, `10` cases)* |
| `long-context-1m-reasoner` *(full 585K vault)* | `deepseek-reasoner` | **95.8%** [89.6, 100.0] *(`46/48`)* | **100.0%** | **0.0%** | **0.0%** | `200 / 165 / 412 / 9,582` | `28.08M` *(`97.9%` cached; `99.96%` post-warmup)* | 94.4% *(`67/71`, `20` cases)* |
| **`kb-rag-reasoner`** *(black-box REST)* | `deepseek-reasoner` | **100.0%** [100.0, 100.0] *(`48/48`)* | **100.0%** | **0.0%** | **0.0%** | **`182 / 126 / 556 / 8,729`** *(`-8.9%` avg / `-23.6%` p50 vs. `1m`)* | **`1.87M`** *(`15.0×` fewer than `1m`)* | **98.9%** *(`90/91`, `20` cases)* |

- **Paired Bootstrap Significance (`B = 2,000`, `seed = 141`, `48` paired cases, Verified Answer Rate):**
  - `kb-rag-reasoner` (`100.0%`) vs. `long-context-128k-reasoner` (`43.8%`): **`+56.2 pp` (`p = 0.0005`, statistically significant)**
  - `kb-rag` (`97.9%`, `deepseek-chat`) vs. `long-context-128k-reasoner` (`43.8%`): **`+54.2 pp` (`p = 0.0005`, statistically significant)**
  - `kb-rag-reasoner` (`100.0%`) vs. `long-context-1m-reasoner` (`95.8%`): `+4.2 pp` (**`p = 0.2694`, *not* statistically significant at `α = 0.05`**)
  - `kb-rag` (`97.9%`, `deepseek-chat`) vs. `long-context-1m-reasoner` (`95.8%`): `+2.1 pp` (**`p = 0.7651`, *not* statistically significant — non-thinking `deepseek-chat` + `kb-rag` statistically matches raw 1M thinking**)
  - `kb-rag-reasoner` (`100.0%`) vs. `kb-rag` (`97.9%`, `deepseek-chat`): `+2.1 pp` (**`p = 0.6427`, *not* statistically significant**; thinking resolves `nol-06`, the lone EN→ZH indirect needle)

## 2. Cost Predictability, Uncached Worst-Case & Latency (`scale_kb_v2`)

| System | Cost / Verified *(Std `pricing.rs`)* | Uncached / Verified *(Std `pricing.rs`)* | Cost / Verified *(V4.1-Flash `$0.30/$0.006/$1.20`)* | Uncached / Verified *(V4.1-Flash)* | Avg / p50 / p95 / Max Query Cost *(Std)* | Cost CV | p50 / p95 Latency | Persisted / Egress |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `kb-rag` (`deepseek-chat`) | **`$0.00553`** | **`$0.01289`** | `$0.00349` | `$0.01431` | `$0.00542` / `$0.00430` / `$0.01029` / `$0.03187` | `0.84` | `3,049 / 6,620 ms` | **0 B** *(targeted reads)* |
| `long-context-128k-reasoner` | `$0.03536` | `$0.12158` | `$0.00450` | `$0.06632` | `$0.01547` / `$0.01438` / `$0.01613` / `$0.05481` | `0.38` | `2,623 / 5,200 ms` | **0 B** *(ships `342 KiB`/call)* |
| `long-context-1m-reasoner` | `$0.09176` *(`9.5×` `kb-rag-r` / `16.6×` `kb-rag`)* | `$0.33670` *(`14.6×` `kb-rag-r`)* | `$0.00802` *(`2.7×` `kb-rag-r`)* | `$0.18366` *(`14.6×` `kb-rag-r`)* | `$0.08793` / `$0.08287` / `$0.08403` / `$0.32223` | `0.39` | **`2,492 / 4,201 ms`** | **0 B** *(ships `2.10 MiB`/call)* |
| **`kb-rag-reasoner`** | **`$0.00965`** | **`$0.02306`** | **`$0.00297`** | **`$0.01258`** | `$0.00965` / `$0.00910` / `$0.01733` / **`$0.03320`** | `0.58` | `3,447 / 7,670 ms` | **0 B** *(verified `0/0/0`)* |

**Key Findings & Where Reasoning Baselines Tie or Beat `kb-rag`:**
1. **Thinking Does NOT Rescue Truncation (`long-context-128k-reasoner`: `43.8%`, `p = 0.0005`):** Adding reasoning tokens to a 128K recency-capped window (`203/1,240` notes) slightly *lowered* Verified Answer Rate (`45.8% → 43.8%`), slowed p50/p95 latency (`1,468/2,011 ms → 2,623/5,200 ms`), and burned **`56%` more reasoning tokens** (`313` avg / `696` p95 vs. `200` / `412` on `1m-reasoner`) agonizing over missing documents. *(Honest failure note: on `trp-03`, `long-context-128k-reasoner` spent `1,090` reasoning tokens and explicitly wrote `"无法确认名为‘极光星云’的项目"`, but emitted `"status": "partial"` with a citation to an unrelated active file, triggering a false answer under deterministic verification.)*
2. **Same-Model Structured Retrieval Cuts Cost `9.5×` (`2.7×` V4.1-Flash Cached / `14.6×` Uncached) & Prompt Tokens `15.0×`, With Higher Entailment (`98.9%` vs. `94.4%`):** On `deepseek-reasoner`, `kb-rag-reasoner` reaches **`100.0%` (`48/48`)** — solving `nol-06` via `1,004` reasoning tokens across multi-turn retrieval — while using `15.0×` fewer prompt tokens (`1.87M` vs. `28.08M`), `-8.9%` mean / `-23.6%` median reasoning tokens (`182 / 126` vs. `200 / 165`), `9.7×` lower single-query max cost ceiling (`$0.03320` vs. `$0.32223`), and higher Rubric #3 claim entailment (**`98.9%`** [`90/91`, `0` unsupported, `0` contradicted] vs. `94.4%` [`67/71`, `3` unsupported]).
3. **Cheap Non-Thinking Model + Structured Retrieval Matches Raw 1M Thinking (`kb-rag` `97.9%` vs. `long-context-1m-reasoner` `95.8%`, `p = 0.7651`):** Structured retrieval lets non-thinking `deepseek-chat` match raw 1M thinking accuracy with **`0` reasoning tokens (`-100%`)**, **`16.6×` lower standardized cost** (`$0.00553` vs. `$0.09176`; `2.3×` cheaper even under V4.1-Flash's `$0.006/M` cached rate, and **`12.8×` cheaper uncached**), and **`100.0%` (`87/87`) Rubric #3 claim entailment** (vs. `94.4%`).
4. **Honesty Note — Where `long-context-1m-reasoner` Ties or Beats `kb-rag-reasoner`:**
   - **Accuracy gap is not statistically significant (`p = 0.2694`) and both misses were overly helpful comparison footnotes:** On both `tmp-02` and `tmp-06`, `long-context-1m-reasoner` extracted the **exact right historical keypoints (`2/2` and `1/1`) with `100.0%` quote alignment**, and failed `verified_pass` strictly because it appended a helpful *"Note: superseded by v4, which sets 18% / 90 days"* footnote that tripped the strict `forbidden_substrings` check.
   - **Latency, p95 reasoning tokens, and static-cache relative CV:** When a vault fits inside 1M tokens and stays unedited, `long-context-1m-reasoner` is **`1.38×` faster at p50 (`2,492 ms` vs. `3,447 ms`) and `1.83×` faster at p95 (`4,201 ms` vs. `7,670 ms`)**, has lower p95 reasoning tokens (`412` vs. `556`), and shows lower relative Cost CV (`0.39` vs. `0.58`) because static prefix-cached stuffing pays a uniform high floor (`~$0.083/call`) until any vault edit triggers a `3.9×` spike (`$0.32223`), whereas multi-turn `kb-rag-reasoner` scales cost with query difficulty (`$0.00910` p50, `$0.03320` max). On real `6,557`-note vaults (`obsidian_help_v1`, `12.0M` tokens), 1M stuffing remains `0%` feasible (`HTTP 400`).

---

# Part IV — Public Digital PDF & DOCX Verification Track & Local Ollama Open-Weight Track (`datasets/pdf_docx_v1`, `15` Binary Files / `22` Cases)

*Published `2026-12-22`. Dedicated cross-OS reproducible binary-document verification track covering realistic synthetic financial 10-K filings + Q1 errata, treasury reserve tables, legal MSAs + superseded addenda, DPAs, bilingual EN/ZH joint venture charter tables, technical storage specs, hardware BOMs + ECN rev4 addenda, KMS quorum tables, tunnel framing RFCs, and an image-only scanned PDF abstention trap (`15` binary files: `8` digital `.pdf`, `1` scanned image-only `.pdf` trap, `6` `.docx` with OOXML tables; `24.7 KiB` raw; `~3,601` est. prompt tokens; `22` cases incl. `5` traps [`22.7%`]; `8`-case `pass^3` slice). All prior tracks (`results/traces/`, `results/scale_v2/`, `results/obsidian_help_v1/`, `results/reasoning_track_v1/`) remain 100% byte-immutable.*

> **Explicit Scanned-PDF Limitation Disclosure:** This track verifies **digital text PDFs** and **OOXML `.docx`** documents end-to-end (`p.N` multi-page citations, structured tables, superseded addenda, and cross-document synthesis). **Image-only / scanned PDFs** (explicitly tested via `finance/meridian_scanned_tax_schedule_2025.pdf` in `trp-01`) contain zero extractable text and **fail closed / abstain** under pure-Rust deterministic extraction rather than guessing values. OCR / VLM vision-model routing for scanned pages is tracked separately in `kb-rag-143`.

## Provenance & Reproduction Metadata (`pdf_docx_v1`)

| Field | Value |
|---|---|
| **Date** | `2026-12-22` |
| **Deterministic Manifest** | [`datasets/pdf_docx_v1/manifest.json`](datasets/pdf_docx_v1/manifest.json) (`vault_tree_blake3: 7f345e5e...8335`; regenerate & verify in `<15 ms` via `cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 --out-dir datasets/pdf_docx_v1 --verify-manifest`) |
| **Generator LLM (all 4 live tracks)** | `deepseek-chat` via `https://api.deepseek.com/v1` (`temperature = 0.0`) |
| **Local Embeddings (`hybrid-open`)** | `intfloat/multilingual-e5-small` (384 dims, E5 prefixes, `$0` local `scripts/local_embed_server.py`) |
| **Black-Box Target & Zero-Retention Check** | Isolated local `kb-rag` + `kb-rag-agent` (`--ingest-mode auto-verified-only`, `file_count: 14` digital docs + `1` scanned PDF quarantined) via REST `POST /api/v1/vaults/{id}/ask`. Postgres 17 verified BEFORE and AFTER all `38` queries: **`vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0`**. |
| **Measured DeepSeek API Spend** | **`$0.1807`** for the archived `152`-query report (`bm25-fixed` `$0.0179`, `hybrid-open` `$0.0192`, `long-context-128k` `$0.0252`, `kb-rag` `$0.1184`; `$0.2595` cumulative incl. initial pre-hyphenation baseline run — strictly under `$1.00`). |
| **Raw Traces & Summary** | [`results/pdf_docx_v1/traces/`](results/pdf_docx_v1/traces/) · [`results/pdf_docx_v1/summary.json`](results/pdf_docx_v1/summary.json) |

## 1. Headline Results & Pareto Frontier (`pdf_docx_v1`, `22` Cases + `8`-Case `pass^3` Slice)

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align | Keypoint Exact | `pass^3` (8 cases) | FAR ↓ | FRR ↓ | Cost / Verified | Suite Cost (22 cases) | p50 / p95 Latency | Persisted Server Bytes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **100.0%** [100.0, 100.0] | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** | **`$0.00046`** | **`$0.0102`** | **`948 / 1,398 ms`** | `43.9 KiB` |
| `hybrid-open` | **100.0%** [100.0, 100.0] | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** | `$0.00049` | `$0.0109` | `1,035 / 1,633 ms` | `76.9 KiB` |
| `long-context-128k` | **95.5%** [86.4, 100.0] | 94.1% | **100.0%** | **100.0%** | **0.0%** | **0.0%** | `$0.00070` | `$0.0146` | `1,254 / 1,951 ms` | **0 B** *(ships all 15 files/call)* |
| **`kb-rag`** *(black-box REST)* | **100.0%** [100.0, 100.0] | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** | `$0.00312` | `$0.0686` | `3,326 / 5,065 ms` | **0 B** *(verified `0/0/0`)* |

- **Paired Bootstrap Significance (`B = 2,000`, `22` paired cases):** `kb-rag` vs. `bm25-fixed`: `p = 1.0000` (exact tie) · vs. `hybrid-open`: `p = 1.0000` (exact tie) · vs. `long-context-128k`: `+4.5 pp` (`p = 0.6397`, *not* statistically significant).
- **Per-Axis Breakdown:** All 4 systems scored **100.0%** on `pdf_multipage_cite` (4/4), `superseded_addendum` (4/4), `docx_section_crossdoc` (4/4), `scanned_pdf_trap` (1/1 — honest fail-closed abstention on `meridian_scanned_tax_schedule_2025.pdf`), and `false_premise` (4/4 incl. zero-count pen-test CVE presupposition). On `table_calculation` (5 cases), `bm25-fixed`, `hybrid-open`, and `kb-rag` scored **100.0%** (5/5), while `long-context-128k` scored **80.0%** (4/5 — answered `tbl-04` with `3/3` exact keypoints but paraphrased its PDF table citation instead of quoting verbatim).
- **Honest Trade-Off Note:** On this compact `15`-file (`~3.6K`-token) binary folder, single-shot `bm25-fixed` (`$0.00046`, `948 ms`) and `hybrid-open` (`$0.00049`, `1,035 ms`) **tie `kb-rag` on accuracy (`100.0%`) at `6.4–6.8×` lower cost and `3.2–3.5×` lower latency**, while `kb-rag` uniquely combines verified `0 B` server persistence (`0/0/0` Postgres counts) with the multi-step architecture that holds `97.9%–100.0%` at `1,240`–`6,557` notes where single-shot RAG drops to `66.7%–72.2%` and full-vault long-context overflows.

## 2. Local Ollama Open-Weight Track (`$0` Zero-Cloud Compatibility & Reproducibility)

- **Live Trace Status (Honest Disclosure):** **No live Ollama traces were captured on this host** because `ollama` is not installed and no cached `~/.ollama/models` weights were present locally (respecting zero unprompted multi-GB model downloads).
- **Verified Zero-Cloud Compatibility:** `kb-eval-bench` natively supports local OpenAI-compatible Ollama / LM Studio / vLLM endpoints with **no API key required** and **`$0.00` endpoint-aware cost accounting** (`is_loopback_base_url` + `estimate_cost_usd_for_endpoint`), verified by automated loopback mock-HTTP tests (`ollama_loopback_endpoint_runs_zero_cloud_without_api_key_and_records_zero_cost` covering both single-shot JSON completions and multi-step tool calling with zero `Authorization` header and `$0.00` recorded spend).
- **Reproduce Locally for `$0` (Any Cached Open-Weight Model):**
  ```bash
  # 1. Regenerate & verify the deterministic 15-file PDF/DOCX corpus (<15 ms)
  cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 \
    --out-dir datasets/pdf_docx_v1 --verify-manifest

  # 2. Run zero-cloud open-weight baselines against local Ollama into an isolated output dir ($0.00 spend)
  # Add `hybrid-open` with `--embed-url http://127.0.0.1:18090/v1` when the local E5 server is running.
  cargo run --release -p kb-eval-bench -- run \
    --dataset-dir datasets/pdf_docx_v1 \
    --out-dir results/pdf_docx_v1_ollama \
    --systems bm25-fixed,long-context-128k \
    --system-suffix -ollama-qwen2.5-7b \
    --base-url http://127.0.0.1:11434/v1 \
    --llm-model qwen2.5:7b \
    --max-budget-usd 0 \
    --pass-k 1 \
    --concurrency 1
  ```

---

# Part V — Immutable Small Synthetic Track (`datasets/personal_kb_v1`, `v0.1.0`, `83` Notes)

*Preserved 100% immutable from `v0.1.0` ([`results/traces/`](results/traces/), [`results/summary.json`](results/summary.json), `$0.8297` measured DeepSeek spend across `536` live queries; `kb-rag` `9b2c561` + `kb-rag-agent v0.11.0` `e65c7bf`; Postgres `0/0/0` zero-retention verified).*

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align | `pass^3` (24 cases) | Cost / Verified | p50 Latency | Live Mutation (8 cases) | Persisted Server Bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% | 87.5% | `$0.00076` | `1,571 ms` | `0/8` (`bm25-static`, no watcher) | `137.3 KiB` |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% | 95.8% | **`$0.00069`** | **`1,532 ms`** | `0/8` (`hybrid-static`, no watcher) | `552.8 KiB` |
| `long-context` *(small vault)* | **97.1%** [92.9, 100.0] | **100.0%** | 95.8% | `$0.00154` | `1,533 ms` | **8/8** | **0 B** |
| **`kb-rag`** *(black-box REST)* | **97.1%** [92.9, 100.0] | **100.0%** | 95.8% | `$0.00373` | `2,890 ms` | **7/8** strict *(`8/8` fresh)* | **0 B** |

- Paired bootstrap (`personal_kb_v1`, `70` cases): `kb-rag` vs. `bm25-fixed` `+11.4 pp` (`p = 0.0035`) · vs. `hybrid-open` `+8.6 pp` (`p = 0.0165`) · vs. `long-context` `0.0 pp` (`p = 1.0000`).
- Rubric #3 (`24`-case slice, `agy-run:gemini-4-neon`): `bm25-fixed` `93.9%`, `hybrid-open` `96.8%`, `long-context` `95.3%`, `kb-rag` `93.2%` (`100.0%` coverage, `0` uncited, `0` contradicted).
