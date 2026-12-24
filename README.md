# `kb-eval-bench`

[English](README.md) · [简体中文](README.zh-CN.md)

[![CI](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml/badge.svg)](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-APACHE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)

**Test whether an AI assistant actually read your notes—or just made up a plausible-sounding citation.**

When you ask an AI questions about your own notes, PDFs, or Word docs, it is surprisingly easy for it to quote text that doesn't exist, repeat outdated numbers after you edit a file, or invent an answer when your notes say nothing on the topic. Most RAG benchmarks miss these failures because they rely on fuzzy LLM-graded scores or tiny toy folders.

`kb-eval-bench` evaluates any personal-KB assistant, RAG pipeline, or MCP server directly against the real files on disk:
- **Catches fake quotes for `$0`:** Checks every cited file path, line number, page number, and quoted phrase verbatim against the actual file on disk—no LLM judge required.
- **Catches stale answers after edits:** Modifies real Markdown, PDF, and Word files mid-test to see whether a system serves fresh facts or keeps repeating outdated ones.
- **Tests trick questions and real vault scale:** Includes unanswerable false-premise traps (`~25%` of every suite) and scales across three tracks—from `83` notes and `1,240` synthetic notes (`585K` tokens) up to the real `6,557`-note Obsidian documentation vault (`12.0M` tokens, `11.44×` a 1M context window).
- **Fair, apples-to-apples baselines:** Runs open baselines on the exact same LLM (`deepseek-chat`, `temp = 0.0`)—including full-vault 1M long context, recency-capped 128K long context, single-shot chunked RAG (`bm25-fixed`, `hybrid-open`), and an equal-compute multi-step agent (`agentic-open`)—with all raw traces published and every trade-off documented honestly.

> **Strict Open-Source & Zero-Proprietary Split (`MIT OR Apache-2.0`, `v0.4.0`):** This repository contains **only** neutral open-source verifier code (`crates/kb-eval-verifier`), fair open baselines, a generic black-box HTTP/MCP adapter (`configs/*.example.json`), synthetic diagnostic suites (`datasets/personal_kb_v1` [immutable `v0.1.0`], `datasets/scale_kb_v2`, and `datasets/pdf_docx_v1`), and the pinned public `datasets/obsidian_help_v1` real-world track. Zero proprietary server/orchestrator code and zero private user data exist in this repository.

---

## 3-Second `$0` Quickstart (No API Keys Required)

```bash
git clone https://github.com/knowledge-base-rag/kb-eval-bench.git
cd kb-eval-bench
cargo run -p kb-eval-bench -- --offline-demo
```

Materialize the deterministic `1,240`-file synthetic vault (`< 250 ms`), the `15`-file digital PDF/DOCX verification corpus (`< 15 ms`), or fetch the pinned `6,557`-file real-world `obsidianmd/obsidian-help` corpus (`commit 50c20c5bae84`):

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 --out-dir datasets/scale_kb_v2 --verify-manifest
cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 --out-dir datasets/pdf_docx_v1 --verify-manifest
cargo run --release -p kb-eval-bench -- fetch-obsidian-help --out-dir datasets/obsidian_help_v1 --verify-manifest
```

---

## 3-Tier Honest Benchmark Summary (`v0.3.0`)

All tracks run on the exact same LLM (`deepseek-chat`, `temp = 0.0`) with `$0` local `intfloat/multilingual-e5-small` embeddings and `$0` deterministic on-disk verifiers. Full tables, exact `p`-values, `pass^3`, per-axis breakdowns, cross-family Gemini 4 Neon Rubric #3 claim entailment, raw traces, and **"Where Baselines Tie or Beat `kb-rag`"** live in [**`RESULTS.md`**](RESULTS.md).

| System | Small Synthetic (`83` notes, `~16K` tok) | Large Synthetic (`1,240` notes, `585K` tok) | Real-World `obsidian-help` (`6,557` notes, `12.0M` tok) | Cost / Verified (Large Synth → Real-World) | p50 Latency (Large Synth → Real-World) | Live Mutation (`scale_kb_v2`, 6 cases) | Persisted Server Bytes (Large Synth → Real-World) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context-1m` / `long-context` | **97.1%** | **97.9%** *(`p = 1.0000`)* | **0.0%** *(HTTP 400: `11.44×` 1M)* | `$0.04207` *(cached; `$0.1581` uncached)* → N/A | `1,733 ms` → N/A | Cache busted on edit | **0 B** *(ships `2.10 MiB`/call)* → overflow |
| `long-context-128k` *(+ binary `mtime`)* | N/A | **45.8%** *(`p = 0.0005`)* | **52.8%** *(`p = 0.0005`)* | `$0.01556` → `$0.01644` | `1,468 ms` → `1,474 ms` | Truncated (`16.4%` / `1.3%`) | **0 B** *(ships `342–364 KiB`/call)* |
| `bm25-fixed` *(single-shot)* | **85.7%** | **89.6%** *(`p = 0.0615`)* | **66.7%** *(`p = 0.0005`)* | **`$0.00066`** → **`$0.00105`** | **`873 ms`** → **`1,124 ms`** | `0/6` *(`bm25-static`, no watcher)* | `6.63 MiB` → `104.07 MiB` |
| `hybrid-open` *(single-shot BM25+E5)* | **88.6%** | **85.4%** *(`p = 0.0185`)* | **72.2%** *(`p = 0.0020`)* | `$0.00078` → `$0.00129` | `882 ms` → `1,170 ms` | `0/6` *(`hybrid-static`, no watcher)* | `14.85 MiB` → `215.41 MiB` |
| `agentic-open` *(equal-compute multi-step)* | N/A | **93.8%** *(`p = 0.2694`; `75%` `pass^3`)* | **100.0%** *(`p = 1.0000`; `100%` `pass^3`)* | `$0.00460` → `$0.00656` | `3,413 ms` → `3,089 ms` | Static index unless watched | `14.85 MiB` → `215.41 MiB` *(`13 min` embed)* |
| **`kb-rag`** *(black-box REST)* | **97.1%** | **97.9%** *(`100%` `pass^3`)* | **100.0%** *(`91.7%` `pass^3`)* | `$0.00553` → `$0.00644` | `3,049 ms` → `3,478 ms` | **6/6 strict** *(0 leaks)* | **0 B** → **0 B** *(`<1 s` index; `0/0/0` DB)* |

- **Where baselines tie or beat `kb-rag`:**
  - `long-context-1m` ties `kb-rag` on `scale_kb_v2` (`97.9%`, `p = 1.0000`) at lower latency (`1,733 ms`) — at `7.6×` higher cached cost (`$0.04207`), `28.6×` uncached cost on edits (`$0.1581`), `2.10 MiB`/call line-numbered prompt egress (`1.91 MiB` raw vault), lower Rubric #3 entailment (`98.6%` vs. `kb-rag`'s `100.0%`), and `0%` feasibility at `6,557` notes (`11,997,531` verified tokens = `11.44×` 1M).
  - `agentic-open` ties `kb-rag` on `obsidian_help_v1` (`100.0%`, `p = 1.0000`) with slightly lower p50 (`3,089 ms` vs. `3,478 ms`), higher `pass^3` (`100.0%` vs. `91.7%`), and higher Rubric #3 entailment (`98.4%` vs. `96.7%`), while costing slightly more per verified answer (`$0.00656` vs. `$0.00644`), requiring `215.41 MiB` server-side index storage and `13 min` of MPS embedding (vs. `kb-rag`'s `0 B` server storage and `<1 s` cold indexing), and trailing on `scale_kb_v2` `pass^3` (`75.0%` vs. `100.0%`), `temporal_superseded` (`66.7%` vs. `100.0%`), p50/p95 latency (`3,413 / 8,853 ms` vs. `3,049 / 6,620 ms`), and `scale_kb_v2` Rubric #3 (`91.3%` vs. `100.0%`).
  - Single-shot `bm25-fixed`/`hybrid-open` are `3–3.5×` faster and `5–8×` cheaper, but drop to `66.7%`/`72.2%` (`p <= 0.002`) on real-world `obsidian_help_v1` (`20.0%` on multi-doc cross-links).

- **Reasoning-Token & Predictable-Cost Track (`scale_kb_v2`, `1,240` notes / `585K` tokens, `deepseek-reasoner`):** On the exact same `48` hard cases (see [**`RESULTS.md` Part III**](RESULTS.md#part-iii--reasoning-token--predictable-cost-track-datasetsscale_kb_v2-1240-notes--585k-tokens)), adding reasoning tokens does **not** rescue 128K truncation (`long-context-128k-reasoner`: `43.8%`, `p = 0.0005`, burning `56%` more reasoning tokens). Full-vault `long-context-1m-reasoner` scores `95.8%` (`p = 0.2694` vs. `kb-rag-reasoner`'s `100.0%`, `p = 0.7651` vs. non-thinking `kb-rag` `deepseek-chat`'s `97.9%` — both misses were comparison footnotes on `tmp-02`/`tmp-06` with exact historical keypoints) at lower latency (`2,492 / 4,201 ms` vs. `3,447 / 7,670 ms`) — while `kb-rag-reasoner` uses `15.0×` fewer prompt tokens (`1.87M` vs. `28.08M`), `-8.9%` mean / `-23.6%` median reasoning tokens (`182 / 126` vs. `200 / 165`), `9.5×` lower standardized cost (`$0.00965` vs. `$0.09176`; `2.7×` lower even under V4.1-Flash's `$0.006/M` cached rate, and `14.6×` lower uncached after edits), `9.7×` lower max single-query cost (`$0.03320` vs. `$0.32223`), and higher Rubric #3 entailment (`98.9%` vs. `94.4%`).

- **Public Digital PDF & DOCX Verification Track (`datasets/pdf_docx_v1`, `15` binary files / `22` cases) & `$0` Local Ollama Open-Weight Support:** See [**`RESULTS.md` Part IV**](RESULTS.md#part-iv--public-digital-pdf--docx-verification-track--local-ollama-open-weight-track-datasetspdf_docx_v1-15-binary-files--22-cases). On `8` digital multi-page PDFs (10-K filings + errata, MSAs + addenda, specs, pen-test report, RFC), `6` OOXML `.docx` files with structured tables, and `1` scanned image-only PDF trap, `kb-rag` (`--ingest-mode auto-verified-only`, Postgres `0/0/0` verified before & after), `bm25-fixed`, and `hybrid-open` all achieve **`100.0%` (`22/22`, `100.0%` `pass^3`, `0.0%` FAR/FRR)** (`long-context-128k`: `95.5%`, `p = 0.6397` due to 1 paraphrased quote on `tbl-04`). **Scanned-PDF limitation:** digital text PDFs & OOXML `.docx` are verified end-to-end, while image-only/scanned PDFs fail closed/abstain (`trp-01`) pending OCR/VLM routing (`kb-rag-143`). Local Ollama loopback endpoints (`--base-url http://127.0.0.1:11434/v1`) run keyless at `$0.00` (verified by mock-HTTP tests; live Ollama traces were not captured on this host because Ollama is not installed).

---

## Full Reproduction Guide

### 1. Start the `$0` Local `intfloat/multilingual-e5-small` Embedding Server (Auto-MPS/CUDA/CPU)

```bash
uv run --with sentence-transformers --with fastapi --with uvicorn \
  python scripts/local_embed_server.py --port 18090 --device auto --batch-size 128
```

### 2. Run Real-World `obsidian_help_v1` (`6,557` Notes, `~$1.27` Total Across All 6 Tracks)

```bash
export KB_BENCH_LLM_BASE_URL="https://api.deepseek.com/v1"
export KB_BENCH_LLM_MODEL="deepseek-chat"
export KB_BENCH_LLM_API_KEY="sk-..."

# 1. Fetch pinned obsidianmd/obsidian-help commit & verify BLAKE3 manifest
cargo run --release -p kb-eval-bench -- fetch-obsidian-help \
  --out-dir datasets/obsidian_help_v1 \
  --verify-manifest

# 2. Run full-vault overflow proof + single-shot + equal-compute agentic baselines (with embedding cache)
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/obsidian_help_v1 \
  --out-dir results/obsidian_help_v1 \
  --systems long-context,long-context-128k,bm25-fixed,hybrid-open,agentic-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-cache-dir .hillclimb/embed-cache \
  --pass-k 3 \
  --max-budget-usd 2.0 \
  --concurrency 4

# 3. Plug in any black-box HTTP REST or Streamable HTTP MCP endpoint
export KB_RAG_BENCH_ENDPOINT="http://127.0.0.1:18080/api/v1/vaults/1/ask"
export KB_RAG_BENCH_TOKEN="kbr_pat_..."
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/obsidian_help_v1 \
  --out-dir results/obsidian_help_v1 \
  --systems "" \
  --adapter configs/kb-rag.example.json \
  --pass-k 3 \
  --max-budget-usd 1.0 \
  --concurrency 4

# 4. Cross-family Rubric #3 judge ($0 via agy-run) & summary aggregation
cargo run --release -p kb-eval-bench -- judge \
  --dataset-dir datasets/obsidian_help_v1 \
  --results-dir results/obsidian_help_v1 \
  --provider agy-run \
  --judge-model gemini-4-neon \
  --max-per-system 18

cargo run --release -p kb-eval-bench -- report \
  --results-dir results/obsidian_help_v1 \
  --dataset-name obsidian_help_v1 \
  --date 2026-12-19
```

### 3. Run `scale_kb_v2` (`1,240` Synthetic Notes, incl. `agentic-open` & Sequential `long-context-1m`)

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 --out-dir datasets/scale_kb_v2 --verify-manifest

# Run long-context-1m sequentially (--concurrency 1) after 2-query prefix-cache warmup verification (~$1.98 cached)
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems long-context-1m \
  --pass-k 1 \
  --concurrency 1 \
  --max-budget-usd 2.50

# Run equal-compute agentic-open + single-shot + 128K recency-capped baselines
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems long-context-128k,bm25-fixed,hybrid-open,agentic-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-cache-dir .hillclimb/embed-cache \
  --pass-k 3 \
  --concurrency 4 \
  --max-budget-usd 2.00

# Run Reasoning-Token & Predictable-Cost Track (`deepseek-reasoner`) into isolated `results/reasoning_track_v1`
KB_BENCH_LLM_MODEL="deepseek-reasoner" cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/reasoning_track_v1 \
  --systems long-context-128k \
  --system-suffix -reasoner \
  --pass-k 1 \
  --concurrency 2 \
  --max-budget-usd 1.50

KB_BENCH_LLM_MODEL="deepseek-reasoner" cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/reasoning_track_v1 \
  --systems long-context-1m \
  --system-suffix -reasoner \
  --pass-k 1 \
  --concurrency 1 \
  --max-budget-usd 5.00
```

### 4. Run Public Digital PDF/DOCX Track (`datasets/pdf_docx_v1`) or Zero-Cloud Local Ollama (`$0`)

```bash
# Regenerate & verify the deterministic 15-file PDF/DOCX corpus (8 digital PDF + 1 scanned PDF trap + 6 DOCX)
cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 \
  --out-dir datasets/pdf_docx_v1 --verify-manifest

# Zero-cloud Local Ollama run (no API key required on 127.0.0.1/localhost, $0.00 spend, isolated out-dir)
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

## Workspace Layout

- [`crates/kb-eval-verifier`](crates/kb-eval-verifier/) — Pure-Rust deterministic verifier library: safe path containment, Markdown/PDF/DOCX on-disk extractors with filesystem `mtime`, verbatim quote alignment, CJK spacing normalization, verified zero-count false-presupposition handling, structured fresh-vs-stale mutation commentary checks, BLAKE3 digest verification, seeded bootstrap 95% CIs (`SplitMix64`), paired bootstrap p-values, `pass@1` vs. `pass^k`, cost predictability (`p50`/`p95`/`max`/CV), and token pricing.
- [`crates/kb-eval-bench`](crates/kb-eval-bench/) — Pure-Rust CLI (`--offline-demo`, `generate-scale-v2`, `fetch-obsidian-help`, `run`, `mutate`, `judge`, `report`, `fetch-scale`), CJK-aware Okapi BM25, heading-aware chunker, E5-prefixed RRF hybrid baseline (with disk vector caching), equal-compute `agentic-open` multi-step tool loop, `long-context` / `long-context-1m` (warmup-verified sequential prefix caching) / `long-context-128k` (with binary `mtime` fallback), generic HTTP/MCP adapter, and Live Vault Mutation runner.
- [`datasets/obsidian_help_v1`](datasets/obsidian_help_v1/) — `v0.3.0` external real-world `6,557`-note (`12.0M`-token) corpus (`manifest.json` pinning `obsidianmd/obsidian-help@50c20c5bae84`, 36 objective EN/ZH/multi-doc/false-premise cases).
- [`datasets/scale_kb_v2`](datasets/scale_kb_v2/) — Synthetic `1,240`-file diagnostic corpus (`manifest.json` with verified BLAKE3 tree hashes, deterministic binary `mtime`s, 48 cases, 6 live mutation cases).
- [`datasets/pdf_docx_v1`](datasets/pdf_docx_v1/) — Public digital PDF & DOCX verification corpus (`manifest.json` with deterministic BLAKE3 hash `7f345e5e...8335`, 15 binary files incl. 1 scanned-PDF abstention trap, 22 cases covering `p.N`/`§N` citations, table calculations, superseded addenda, and false-premise traps).
- [`datasets/personal_kb_v1`](datasets/personal_kb_v1/) — Immutable `v0.1.0` 83-file synthetic vault + 70 cases + 8 live mutation cases.
- [`results/`](results/) — Immutable `v0.1.0` results (`results/traces/`), `scale_kb_v2` results (`results/scale_v2/`), `v0.3.0` real-world `obsidian_help_v1` results (`results/obsidian_help_v1/`), Reasoning-Token & Predictable-Cost Track results (`results/reasoning_track_v1/`), and Public PDF/DOCX Track results (`results/pdf_docx_v1/`).

## Contributing & Security

- Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
- Report security issues privately per [`SECURITY.md`](SECURITY.md).
- Dual-licensed under [`MIT`](LICENSE-MIT) OR [`Apache-2.0`](LICENSE-APACHE).
