# `kb-eval-bench`

[![CI](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml/badge.svg)](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-APACHE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)

**An open-source, deterministic-first, black-box citation-verification & personal knowledge-base RAG benchmark (pure Rust, `MIT OR Apache-2.0`).**

`kb-eval-bench` evaluates any personal-KB RAG pipeline or MCP server against **fair, non-strawman open baselines** on the exact same LLM, leading with **`$0` deterministic on-disk verifiers** (exact line/quote alignment against raw files on disk, boundary-aware numeric/keypoint checks, False Answer Rate vs. False Refusal Rate, and Live Vault Mutation stale-fact detection) and reporting cross-family atomic claim entailment (RAGChecker / GaRAGe Rubric #3) in a clearly separated secondary table.

> **Strict Open-Source & Zero-Proprietary Split:** This repository contains **only** neutral open-source verifier code (`crates/kb-eval-verifier`), fair open baselines (`bm25-fixed`, `hybrid-open`, `long-context`), a generic black-box HTTP/MCP adapter (`configs/*.example.json`), and sanitized 100% synthetic datasets (`datasets/personal_kb_v1`). Zero proprietary server/orchestrator code and zero private user data exist in this repository.

---

## 3-Second `$0` Quickstart (No API Keys Required)

Verify the deterministic on-disk citation verifier, false-premise deflection detector, PDF/DOCX extractor, live BLAKE3 stale-source detector, and seeded bootstrap statistics engine in under 1 second:

```bash
git clone https://github.com/knowledge-base-rag/kb-eval-bench.git
cd kb-eval-bench
cargo run -p kb-eval-bench -- --offline-demo
```

Example output:

```text
=== kb-eval-bench --offline-demo ($0 deterministic verifier) ===

[PASS] 1. Verbatim Markdown citation verified on disk (policies/sla.md:7-7)
[PASS] 2. Fabricated quote caught deterministically: cited quote does not occur verbatim in file on disk
[PASS] 3. Path traversal blocked: invalid path: path traversal rejected: ../../etc/passwd
[PASS] 4. False-premise hallucination caught (false_answer=true, verified_pass=false)
[PASS] 5. DOCX extraction verified & live PDF mutation caught (blake3_matches=false, stale quote rejected)
[PASS] 6. Seeded bootstrap 95% CI: 80.0% [50.0%, 100.0%] | pass@1=83.3% vs pass^3=50.0%

All 6 deterministic checks passed in 6 ms ($0.00 API cost).
```

---

## Headline Results Snapshot (`personal_kb_v1`, `deepseek-chat`, `temp = 0.0`)

Full tables, `pass@1` vs. `pass^3` reliability, Cost/Latency/Privacy Pareto frontier, Live Vault Mutation track, 6,557-note scale test, secondary cross-family Rubric #3 claim entailment, raw traces (`results/traces/*.jsonl`), and an explicit **"Where Baselines Beat Us / Known Failures"** analysis live in [**`RESULTS.md`**](RESULTS.md).

| System | Verified Answer Rate (95% CI) | On-Disk Quote Align | Retrieval Recall | Synth\|Ret | `pass^3` (24-case slice) | Cost / Verified Ans | p50 Latency | Persisted Server Customer Bytes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `bm25-fixed` | **85.7%** [77.1, 92.9] | 94.2% | 84.6% | 95.5% | 87.5% | `$0.00076` | 1,571 ms | 137.3 KiB |
| `hybrid-open` | **88.6%** [80.0, 95.7] | 98.1% | 94.2% | 91.8% | 95.8% | `$0.00069` | 1,532 ms | 552.8 KiB |
| `long-context` *(small vault only)* | **97.1%** [92.9, 100.0] | 100.0% | 100.0% | 98.1% | 95.8% | `$0.00154` | 1,533 ms | **0 B** *(fails at 6.5k notes: 69.7× 128K)* |
| `kb-rag` *(black-box REST)* | **97.1%** [92.9, 100.0] | 100.0% | 100.0% | 98.1% | 95.8% | `$0.00373` | 2,890 ms | **0 B** *(zero-retention tunnel)* |

- **Total measured DeepSeek API spend for all 536 live queries (472 core + `pass^3` + 64 Phase-1/Phase-2 live mutation queries across all 4 systems):** **`$0.8297`** (well under the `$5` reproduction target; Gemini 4 Neon cross-family Rubric #3 judge and local `intfloat/multilingual-e5-small` embeddings are `$0`).
- **Live Vault Mutation & Stale PDF/DOCX Track (8 cases, 200–400 ms after disk mutation):** `kb-rag` achieved **7/8 strict pass (8/8 fresh answers, including strict `mut-07` DOCX table & `mut-08` corrupt-PDF fail-closed)** — vs. static-snapshot `bm25-fixed` (`0/8`, 7 stale leaks) and `hybrid-open` (`0/8`, 7 stale leaks). The lone strict miss (`mut-03`) cited fresh `315 万元` verbatim (`1.00` quote align) while noting that the 4 unmutated sub-team rows (`92+74+52+30`) still sum to `248 万元`, triggering the deterministic `"248"` substring check (see [`RESULTS.md`](RESULTS.md)).
- **Honest takeaway:** On an 83-file (`44.7 KiB` / `~16.2K` prompt tokens) vault that fits inside a 128K prompt, `long-context` stuffing ties `kb-rag` on Verified Answer Rate (`97.1%` vs. `97.1%`, `p = 1.0000`) and On-Disk Quote Align (`100.0%` vs. `100.0%`) while beating it on latency (`1.53 s` vs. `2.89 s`) and cost (`$0.00154` vs. `$0.00373`). On a real 6,557-note vault (`obsidian-help`, `34.03 MiB`), `long-context` requires `~8.92M` tokens (`69.7×` a 128K window, `8.9×` a 1M window), `hybrid-open` persists `215.4 MiB` server-side, and `kb-rag` keeps `0 B` persisted server-side while beating **both** open RAG baselines with statistical significance (`+11.4 pp` vs. `bm25-fixed`, `p = 0.0035`; `+8.6 pp` vs. `hybrid-open`, `p = 0.0165`; `+20.0 pp` bilingual EN↔ZH, `+37.5 pp` NoLiMa zero-lexical-overlap). See [`RESULTS.md`](RESULTS.md) for all failure cases!

---

## Full Reproduction Guide (~`$0.85` on DeepSeek)

### 1. Start the `$0` Local `intfloat/multilingual-e5-small` Embedding Server (for `hybrid-open`)

```bash
uv run --with sentence-transformers --with fastapi --with uvicorn \
  python scripts/local_embed_server.py --port 18090
```

### 2. Run the 3 Open Baselines + `pass^3` Reliability Slice

```bash
export KB_BENCH_LLM_BASE_URL="https://api.deepseek.com/v1"
export KB_BENCH_LLM_MODEL="deepseek-chat"
export KB_BENCH_LLM_API_KEY="sk-..."

cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/personal_kb_v1 \
  --out-dir results \
  --systems bm25-fixed,hybrid-open,long-context \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-model intfloat/multilingual-e5-small \
  --pass-k 3 \
  --max-budget-usd 5.0 \
  --concurrency 4
```

### 3. Plug In Any Black-Box HTTP REST or Streamable HTTP MCP System

Copy [`configs/custom-http.example.json`](configs/custom-http.example.json), [`configs/mcp.example.json`](configs/mcp.example.json), or [`configs/kb-rag.example.json`](configs/kb-rag.example.json) and pass `--adapter`:

```bash
export KB_RAG_BENCH_ENDPOINT="http://127.0.0.1:18080/api/v1/vaults/1/ask"
export KB_RAG_BENCH_TOKEN="kbr_pat_..."

cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/personal_kb_v1 \
  --out-dir results \
  --systems "" \
  --adapter configs/kb-rag.example.json \
  --pass-k 3 \
  --max-budget-usd 5.0 \
  --concurrency 4
```

Any HTTP endpoint returning JSON `{ "status": "grounded"|"partial"|"abstained", "answer_markdown": "...", "citations": [{ "path": "...", "start_line": 12, "end_line": 14, "quote": "..." }] }` (or typed `SourceLocator` variants `MarkdownLines` / `DocumentPage` / `DocumentSection`) works out of the box with zero Rust changes.

### 4. Run the Live Vault Mutation & Stale PDF/DOCX Track

```bash
cargo run --release -p kb-eval-bench -- mutate \
  --dataset-dir datasets/personal_kb_v1 \
  --out-dir results \
  --systems bm25-fixed,hybrid-open,long-context \
  --embed-url http://127.0.0.1:18090/v1 \
  --max-budget-usd 2.0
```

### 5. Run the Secondary Cross-Family Rubric #3 Judge & Generate Reports

```bash
# Cross-family claim entailment (supports local $0 `agy-run` or `--provider openai`)
cargo run --release -p kb-eval-bench -- judge \
  --dataset-dir datasets/personal_kb_v1 \
  --results-dir results \
  --provider agy-run \
  --judge-model gemini-4-neon \
  --reliability-only

# Aggregate results/summary.json and Markdown tables
cargo run --release -p kb-eval-bench -- report \
  --results-dir results \
  --dataset-name personal_kb_v1
```

### 6. Optional 6,500+ Note Public Scale Benchmark

```bash
cargo run --release -p kb-eval-bench -- fetch-scale \
  --source obsidian-help \
  --out-dir .hillclimb/scale
```

---

## Workspace Layout

- [`crates/kb-eval-verifier`](crates/kb-eval-verifier/) — Reusable pure-Rust deterministic verifier library: safe path containment, Markdown/PDF/DOCX on-disk extractors, verbatim quote alignment, BLAKE3 digest verification, abstention detection, seeded bootstrap 95% CIs (`SplitMix64`), paired bootstrap p-values, `pass@1` vs. `pass^k`, and token pricing.
- [`crates/kb-eval-bench`](crates/kb-eval-bench/) — Pure-Rust CLI (`--offline-demo`, `run`, `mutate`, `judge`, `report`, `fetch-scale`), CJK-aware Okapi BM25, heading-aware chunker, E5-prefixed RRF hybrid baseline, long-context control, generic HTTP/MCP adapter, and Live Vault Mutation runner.
- [`datasets/personal_kb_v1`](datasets/personal_kb_v1/) — Sanitized 83-file bilingual vault + 70 multi-axis cases + 8 Live Vault Mutation & Stale PDF/DOCX cases (reproducible via [`scripts/generate_dataset.py`](scripts/generate_dataset.py)).
- [`prompts/`](prompts/) — Open transparent baseline citation prompt (`baseline_citation_v1.md`) and cross-family Rubric #3 judge prompt (`judge_rubric_v1.md`).
- [`configs/`](configs/) — Generic black-box HTTP REST and Streamable HTTP MCP adapter templates.
- [`results/`](results/) — Published machine-readable `summary.json` and full raw JSONL traces (`results/traces/*.jsonl`).

## Contributing & Security

- Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
- Report security issues privately per [`SECURITY.md`](SECURITY.md).
- Dual-licensed under [`MIT`](LICENSE-MIT) OR [`Apache-2.0`](LICENSE-APACHE).
