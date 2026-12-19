# `kb-eval-bench` Published Benchmark Results (`v0.3.0` + `kb-rag v0.12.0` Refresh; Immutable `v0.1.0` & Open Baseline Traces)

> **Radical Transparency & Fairness Principle:** Every number below comes directly from raw, unedited JSONL traces checked into [`results/obsidian_help_v1/traces/`](results/obsidian_help_v1/traces/) (`v0.3.0`, external real-world `6,557`-note corpus), [`results/scale_v2/traces/`](results/scale_v2/traces/) (`1,240`-note synthetic diagnostic track), and [`results/traces/`](results/traces/) (`v0.1.0`, `83`-note synthetic diagnostic track — preserved 100% immutable), machine-aggregated into their respective `summary.json` files. We benchmark against **both** single-shot RAG (`bm25-fixed`, `hybrid-open`), **equal-compute open agentic RAG** (`agentic-open`), and **honest 1M-window & 128K-capped long-context** (`long-context-1m`, `long-context-128k`) on the exact same LLM (`deepseek-chat`, `temperature = 0.0`), never overclaim `p > 0.05` differences, and explicitly highlight every axis where baselines tie or beat `kb-rag`.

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

# Part III — Immutable Small Synthetic Track (`datasets/personal_kb_v1`, `v0.1.0`, `83` Notes)

*Preserved 100% immutable from `v0.1.0` ([`results/traces/`](results/traces/), [`results/summary.json`](results/summary.json), `$0.8297` measured DeepSeek spend across `536` live queries; `kb-rag` `9b2c561` + `kb-rag-agent v0.11.0` `e65c7bf`; Postgres `0/0/0` zero-retention verified).*

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align | `pass^3` (24 cases) | Cost / Verified | p50 Latency | Live Mutation (8 cases) | Persisted Server Bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% | 87.5% | `$0.00076` | `1,571 ms` | `0/8` (`bm25-static`, no watcher) | `137.3 KiB` |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% | 95.8% | **`$0.00069`** | **`1,532 ms`** | `0/8` (`hybrid-static`, no watcher) | `552.8 KiB` |
| `long-context` *(small vault)* | **97.1%** [92.9, 100.0] | **100.0%** | 95.8% | `$0.00154` | `1,533 ms` | **8/8** | **0 B** |
| **`kb-rag`** *(black-box REST)* | **97.1%** [92.9, 100.0] | **100.0%** | 95.8% | `$0.00373` | `2,890 ms` | **7/8** strict *(`8/8` fresh)* | **0 B** |

- Paired bootstrap (`personal_kb_v1`, `70` cases): `kb-rag` vs. `bm25-fixed` `+11.4 pp` (`p = 0.0035`) · vs. `hybrid-open` `+8.6 pp` (`p = 0.0165`) · vs. `long-context` `0.0 pp` (`p = 1.0000`).
- Rubric #3 (`24`-case slice, `agy-run:gemini-4-neon`): `bm25-fixed` `93.9%`, `hybrid-open` `96.8%`, `long-context` `95.3%`, `kb-rag` `93.2%` (`100.0%` coverage, `0` uncited, `0` contradicted).
