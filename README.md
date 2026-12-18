# `kb-eval-bench`

[![CI](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml/badge.svg)](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-APACHE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)

**An open-source, deterministic-first, black-box citation-verification & personal knowledge-base RAG benchmark (pure Rust, `MIT OR Apache-2.0`, `v0.2.0`).**

`kb-eval-bench` evaluates any personal-KB RAG pipeline or MCP server against **fair, non-strawman open baselines** on the exact same LLM (`deepseek-chat`, `temperature = 0.0`), leading with **`$0` deterministic on-disk verifiers** (exact line/quote alignment against raw files on disk, boundary-aware numeric/keypoint checks with CJK spacing normalization, False Answer Rate vs. False Refusal Rate, and Live Vault Mutation stale-fact detection) and reporting cross-family atomic claim entailment (RAGChecker / GaRAGe Rubric #3) in a clearly separated secondary table.

> **Strict Open-Source & Zero-Proprietary Split:** This repository contains **only** neutral open-source verifier code (`crates/kb-eval-verifier`), fair open baselines (`bm25-fixed`, `hybrid-open`, `long-context`, `long-context-128k`), a generic black-box HTTP/MCP adapter (`configs/*.example.json`), and sanitized 100% synthetic datasets (`datasets/personal_kb_v1` [immutable `v0.1.0`] and `datasets/scale_kb_v2` [`v0.2.0`, deterministic pure-Rust generator]). Zero proprietary server/orchestrator code and zero private user data exist in this repository.

---

## 3-Second `$0` Quickstart (No API Keys Required)

Verify the deterministic on-disk citation verifier, false-premise deflection detector, PDF/DOCX extractor, live BLAKE3 stale-source detector, and seeded bootstrap statistics engine in under 1 second:

```bash
git clone https://github.com/knowledge-base-rag/kb-eval-bench.git
cd kb-eval-bench
cargo run -p kb-eval-bench -- --offline-demo
```

Regenerate the `1,240`-file `scale_kb_v2` corpus locally in `< 250 ms` (zero Python) and verify its exact BLAKE3 manifest hashes:

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 \
  --out-dir datasets/scale_kb_v2 \
  --verify-manifest
```

---

## Small Vault (`83` Notes, `v0.1.0`) vs. Large Vault (`1,240` Notes, `v0.2.0`) Crossover

All tracks run on the exact same LLM (`deepseek-chat`, `temp = 0.0`) with `$0` local `intfloat/multilingual-e5-small` embeddings and `$0` deterministic on-disk verifiers. Full tables, paired bootstrap `p`-values, `pass^3` reliability, per-axis breakdowns, secondary cross-family Rubric #3 claim entailment, raw traces (`results/traces/*.jsonl` and `results/scale_v2/traces/*.jsonl`), and an explicit **"Where Baselines Beat Us / Known Failures"** analysis live in [**`RESULTS.md`**](RESULTS.md).

| System | Small Vault (`83` notes, `~16.2K` tok) Verified (95% CI) | Large Vault (`1,240` notes, `585K` tok) Verified (95% CI) | Large Vault On-Disk Quote Align | Large Vault `pass^3` | Cost / Verified Ans (Small → Large) | p50 Latency (Large) | Live Vault Mutation (Large, 6 cases) | Persisted Server Customer Bytes (Large) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `long-context` *(full vault)* | **97.1%** [92.9, 100.0] | **0% feasible on 128K** *(`4.46×` 128K; `584,928` tok)* | N/A *(128K overflow)* | N/A | `$0.00154` → `$0.0412` cached / `$0.1581` uncached *(1M API probe)* | 1,755 ms *(1M probe)* | Cache busted on any edit | **0 B** *(ships full `1.91 MiB` every call)* |
| `long-context-128k` *(recency-capped `202/1,240` newest, `94.5K` tok)* | N/A *(fits full)* | **41.7%** [27.1, 56.2] | 86.1% | 25.0% | N/A → `$0.01651` | 1,492 ms | Truncated to newest `16.3%` | **0 B** *(ships `344 KiB` every call)* |
| `bm25-fixed` *(static chunks)* | **85.7%** [77.1, 92.9] | **89.6%** [81.2, 97.9] | 97.2% | 91.7% | `$0.00076` → **`$0.00066`** | **873 ms** | `0/6` *(5 stale leaks)* | `6.63 MiB` *(`104.1 MiB` at 6.5k notes)* |
| `hybrid-open` *(static BM25 + E5)* | **88.6%** [80.0, 95.7] | **85.4%** [75.0, 95.8] | 94.4% | 91.7% | **`$0.00069`** → `$0.00078` | 882 ms | `0/6` *(5 stale leaks)* | `14.85 MiB` *(`215.4 MiB` at 6.5k notes)* |
| `kb-rag` *(black-box REST)* | **97.1%** [92.9, 100.0] | **97.9%** [93.8, 100.0] | **100.0%** | **100.0%** | `$0.00373` → `$0.00517` *(`3.2×` cheaper than `128k`)* | 3,526 ms | **6/6 strict** *(0 stale leaks)* | **0 B** *(zero-retention tunnel)* |

- **Empirical crossover answer to *"Why not just stuff my vault into long-context?"*:**
  - **At `83` notes (`~16.2K` tokens):** Prefix-cached `long-context` ties `kb-rag` (`97.1%` vs. `97.1%`, `p = 1.0000`) while beating it on latency (`1.53 s` vs. `2.89 s`) and cost (`$0.00154` vs. `$0.00373`).
  - **At `1,240` notes (`1.91 MiB`, `584,928` verified DeepSeek tokens = `4.46×` a 128K window):**
    1. Full-vault `long-context` overflows any 128K window (`0%` feasible). Even on a 1M-window API (`deepseek-chat` 1M live probe), stuffing `584,928` tokens costs **`$0.0412` cached / `$0.1581` uncached per query** (**`8.0×–30.6×`** `kb-rag`'s cost), ships all `1.91 MiB` over the wire on every turn, and still overflows 1M windows at real vault sizes (`obsidian-help` `6,557` notes = `~8.92M` tokens = `8.5×` 1M).
    2. Fair recency-capped `long-context-128k` (`202/1,240` newest files, `94.5K` tokens, `99.8%` prefix-cached) collapses to **`41.7%`** Verified Answer Rate (`p = 0.0005` vs. `kb-rag`), **`25.0%`** `pass^3`, and **`$0.01651`/verified answer** — **`3.2×` more expensive** than `kb-rag` (`$0.00517`)!
    3. Single-shot RAG baselines stay fast and cheap (`~0.88 s`, `~$0.0007`/verified), but collapse on cross-lingual / indirect queries (`nolima_indirect`: **`33.3%`** vs. `kb-rag`'s **`83.3%`**, `+50.0 pp`), lag on superseded 2023–2026 policy chains (`66.7%–83.3%` vs. **`100.0%`**), leak stale facts on **`0/6`** Live Vault Mutation (`5` leaks each vs. `kb-rag` **`6/6`** strict / `0` leaks), and persist **`6.63–14.85 MiB`** of customer notes server-side (`215.4 MiB` at `6,557` notes) vs. `kb-rag`'s verified **`0 B`** (`vault_files = 0`, `vault_links = 0`, `vault_sync_staged_files = 0`).
- **Measured DeepSeek API Reproduction Cost:** **`$0.8297`** for `v0.1.0` (`personal_kb_v1`, 536 queries) and **`$0.9801`** for `v0.2.0` (`scale_kb_v2`, 324 queries + `$0.0412` live 585K-token full-vault probe; local `multilingual-e5-small` embeddings and cross-family Gemini 4 Neon Rubric #3 judge are `$0`).

---

## Full Reproduction Guide

### 1. Start the `$0` Local `intfloat/multilingual-e5-small` Embedding Server (for `hybrid-open`)

```bash
uv run --with sentence-transformers --with fastapi --with uvicorn \
  python scripts/local_embed_server.py --port 18090
```

### 2. Run `scale_kb_v2` (`1,240` Notes, `~$0.98` Total on DeepSeek)

```bash
export KB_BENCH_LLM_BASE_URL="https://api.deepseek.com/v1"
export KB_BENCH_LLM_MODEL="deepseek-chat"
export KB_BENCH_LLM_API_KEY="sk-..."

# 1. Materialize deterministic 1,240-file vault (<250 ms) & verify BLAKE3 manifest
cargo run --release -p kb-eval-bench -- generate-scale-v2 \
  --out-dir datasets/scale_kb_v2 \
  --verify-manifest

# 2. Run fair recency-capped 128K long-context + BM25 + hybrid-open baselines
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems long-context-128k,bm25-fixed,hybrid-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-model intfloat/multilingual-e5-small \
  --pass-k 3 \
  --max-budget-usd 2.0 \
  --concurrency 4

# 3. Plug in any black-box HTTP REST or Streamable HTTP MCP system
export KB_RAG_BENCH_ENDPOINT="http://127.0.0.1:18080/api/v1/vaults/1/ask"
export KB_RAG_BENCH_TOKEN="kbr_pat_..."

cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems "" \
  --adapter configs/kb-rag.example.json \
  --pass-k 3 \
  --max-budget-usd 2.0 \
  --concurrency 4

# 4. Run Live Vault Mutation track (6 cases, consistent sub-team totals + DOCX/PDF)
cargo run --release -p kb-eval-bench -- mutate \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems bm25-fixed,hybrid-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --max-budget-usd 1.0

# 5. Cross-family Rubric #3 judge ($0 via agy-run) & report aggregation
cargo run --release -p kb-eval-bench -- judge \
  --dataset-dir datasets/scale_kb_v2 \
  --results-dir results/scale_v2 \
  --provider agy-run \
  --judge-model gemini-4-neon \
  --max-per-system 20

cargo run --release -p kb-eval-bench -- report \
  --results-dir results/scale_v2 \
  --dataset-name scale_kb_v2 \
  --date 2026-12-18
```

To reproduce the immutable `v0.1.0` `personal_kb_v1` track (`~$0.83`), pass `--dataset-dir datasets/personal_kb_v1 --out-dir results --systems bm25-fixed,hybrid-open,long-context`. Any HTTP endpoint returning JSON `{ "status": "grounded"|"partial"|"abstained", "answer_markdown": "...", "citations": [{ "path": "...", "start_line": 12, "end_line": 14, "quote": "..." }] }` (or typed `SourceLocator` variants `MarkdownLines` / `DocumentPage` / `DocumentSection`) works out of the box with zero Rust changes.

### 3. Optional `6,557`-Note Public Scale Indexing Benchmark

```bash
cargo run --release -p kb-eval-bench -- fetch-scale \
  --source obsidian-help \
  --out-dir .hillclimb/scale
```

---

## Workspace Layout

- [`crates/kb-eval-verifier`](crates/kb-eval-verifier/) — Reusable pure-Rust deterministic verifier library: safe path containment, Markdown/PDF/DOCX on-disk extractors, verbatim quote alignment, CJK date/unit spacing normalization, verified zero-count false-presupposition handling, structured fresh-vs-stale mutation commentary checks, BLAKE3 digest verification, seeded bootstrap 95% CIs (`SplitMix64`), paired bootstrap p-values, `pass@1` vs. `pass^k`, and token pricing.
- [`crates/kb-eval-bench`](crates/kb-eval-bench/) — Pure-Rust CLI (`--offline-demo`, `generate-scale-v2`, `run`, `mutate`, `judge`, `report`, `fetch-scale`), CJK-aware Okapi BM25, heading-aware chunker, E5-prefixed RRF hybrid baseline, `long-context` and fair recency-capped `long-context-128k` controls, generic HTTP/MCP adapter, and Live Vault Mutation runner.
- [`datasets/personal_kb_v1`](datasets/personal_kb_v1/) — Immutable `v0.1.0` 83-file bilingual vault + 70 cases + 8 live mutation cases.
- [`datasets/scale_kb_v2`](datasets/scale_kb_v2/) — `v0.2.0` `1,240`-file scale corpus (`manifest.json` with verified BLAKE3 tree hashes, 48 hard cases incl. 25% false-premise traps, 6 live mutation cases; materialized deterministically via `generate-scale-v2`).
- [`prompts/`](prompts/) — Open transparent baseline citation prompt (`baseline_citation_v1.md`) and cross-family Rubric #3 judge prompt (`judge_rubric_v1.md`).
- [`configs/`](configs/) — Generic black-box HTTP REST and Streamable HTTP MCP adapter templates.
- [`results/`](results/) — Immutable `v0.1.0` results (`results/summary.json`, `results/traces/*.jsonl`) and `v0.2.0` scale results (`results/scale_v2/summary.json`, `results/scale_v2/traces/*.jsonl`, `results/scale_v2/long_context_full_probe.jsonl`).

## Contributing & Security

- Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
- Report security issues privately per [`SECURITY.md`](SECURITY.md).
- Dual-licensed under [`MIT`](LICENSE-MIT) OR [`Apache-2.0`](LICENSE-APACHE).
