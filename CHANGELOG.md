# Changelog

All notable changes to `kb-eval-bench` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-22

### Added

- **Refreshed `kb-rag` `v0.12.0` Track (`#9`):** Updated black-box `kb-rag` results on `obsidian_help_v1` (`6,557` notes) and `scale_kb_v2` (`1,240` notes) while keeping all `v0.1.0` and `v0.3.0` open baseline traces byte-immutable.
- **Reasoning-Token & Predictable-Cost Track (`#11`):** Added `results/reasoning_track_v1/` comparing `kb-rag-reasoner`, `long-context-1m-reasoner`, and `long-context-128k-reasoner` on `deepseek-reasoner` alongside non-thinking `kb-rag`, with exact reasoning tokens, dual rate cards, tail cost ceilings, and paired bootstrap `p`-values.
- **Public Digital PDF & DOCX Verification Track (`pdf_docx_v1`) + Keyless Loopback Ollama Support (`#12`):** Added deterministic pure-Rust `generate-pdf-docx-v1` (`15` binary files, `22` cases + `8`-case `pass^3` slice) and native zero-cloud loopback Ollama/LM Studio/vLLM support (`--max-budget-usd 0`, `$0.00` endpoint-aware cost accounting).
- **Dedicated Simplified Chinese Documentation (`#13`):** Added `README.zh-CN.md` and `RESULTS.zh-CN.md` with language switcher links.

### Changed

- **Dependencies (`#10`):** Bumped `zip` `9.9.0` → `9.10.0`.
- **Workspace Version Parity:** Aligned workspace crate versions (`kb-eval-bench`, `kb-eval-verifier`) and lockfile to `0.4.0`.

## [0.3.0] - 2026-12-18

### Added

- **Equal-compute open agentic RAG baseline (`agentic-open`):** Clean, idiomatic multi-step OpenAI-compatible function-calling baseline (`search_chunks` over `hybrid-open` BM25+E5 RRF, direct on-disk `read_lines`, and `list_files`; max 8 turns on `deepseek-chat`, `temp = 0.0`, sharing `BASELINE_CITATION_SYSTEM_PROMPT` rules without KB-RAG's Read-Ledger verifier, HippoRAG PPR, or strict `as_of` engine).
- **External real-world `>1M`-token corpus track (`datasets/obsidian_help_v1`):** Pinned `obsidianmd/obsidian-help` commit `50c20c5bae8441eb229711dd85c52f9c15f4e4b1` (`6,557` real public Markdown files, `34.03 MiB`, `11,997,531` verified DeepSeek tokens = `11.44×` a 1M context window, zero author-written distractors) with reproducible `kb-eval-bench fetch-obsidian-help --verify-manifest`, `36` objective Q&A cases (EN/ZH, multi-doc cross-links, and `25.0%` false-premise traps), full 6-system raw traces, `0/0/0` zero-retention proof, and `$0` cross-family Gemini 4 Neon Rubric #3 verdicts (`results/obsidian_help_v1/`).
- **Honest full-suite `long-context-1m` runner:** Evaluates all `48` cases of `scale_kb_v2` sequentially with 2-query prefix-cache warmup verification (`99.96%` cache hit, `$1.9771` total, `97.9%` Verified tying `kb-rag` at `8.1×` cached / `30.6×` uncached cost and `2.10 MiB`/call line-numbered prompt egress).
- **Embedding acceleration & caching:** `scripts/local_embed_server.py` now auto-selects Apple Silicon `mps` / `cuda` / `cpu` with configurable `--batch-size 128`, and `HybridIndex::build_with_cache` supports optional `--embed-cache-dir` disk caching with 256-chunk batches.
- **`--only-systems` selective Rubric #3 judging:** Allows judging new systems and merging cleanly into `judge_rubric3.jsonl` without overwriting existing verdicts.

### Fixed

- **Fair binary `mtime` fallback on `long-context-128k`:** `LoadedDocument` now captures filesystem `modified_unix_secs`, `scale_v2` assigns deterministic realistic `mtime`s to its 8 binary PDF/DOCX attachments (preserving exact `vault_tree_blake3`), and `extract_doc_recency_key` falls back to OS `mtime` when YAML frontmatter/filename ISO dates are absent — lifting `long-context-128k` on `pdf_docx_scale` from `0.0%` to `33.3%` and overall Verified Answer Rate from `41.7%` to `45.8%`.
- **Error-status verification & judge hygiene:** `AnswerStatus::Error` (e.g., HTTP 400 context-window overflow) no longer increments `false_answer` / `false_refusal` or enters Rubric #3 claim judging.
- **Honest labeling & statistical discipline:** Explicitly labeled Live Vault Mutation static baselines as `bm25-static (no watcher)` / `hybrid-static (no watcher)`, distinguished synthetic diagnostic tracks (`personal_kb_v1`, `scale_kb_v2`) from real-world `obsidian_help_v1`, and reported all `p > 0.05` ties/deltas honestly.

## [0.2.0] - 2026-12-18

### Added

- Deterministic pure-Rust large-vault benchmark generator (`kb-eval-bench generate-scale-v2`) producing `datasets/scale_kb_v2` (`1,240` synthetic files: `1,232` Markdown notes, `4` multi-page PDFs incl. 1 scanned unextractable trap, `4` OOXML DOCXs; `1.91 MiB` raw; `584,928` verified DeepSeek prompt tokens = `4.46×` a 128K context window) with verified BLAKE3 tree hashes in `datasets/scale_kb_v2/manifest.json`.
- `48` hard deterministic Q&A cases (`datasets/scale_kb_v2/cases.jsonl`) spanning `high_distractor_needle`, `multihop_links` (wikilinks + standard Markdown links), `nolima_indirect` (EN↔ZH cross-lingual & indirect clues), `temporal_superseded` (2023–2026 chains + point-in-time `as_of`), `scattered_aggregation`, `pdf_docx_scale`, and `12` `false_premise` traps (`25.0%`), plus `12`-case stratified `pass^3` slice and `6` Live Vault Mutation cases (`datasets/scale_kb_v2/mutation_cases.jsonl`) with internally consistent sub-team totals.
- Fair recency-capped `long-context-128k` baseline (`~94.5K` tokens, prefix-cache warmed, packing newest whole files within a 128K window) plus graceful context-length overflow capture for full-vault `long-context`.
- Published `results/scale_v2/` raw traces, `summary.json`, exact full-vault tokenizer probe (`long_context_full_probe.jsonl`), and the Small Vault (`83` notes, `v0.1.0`) vs. Large Vault (`1,240` notes, `v0.2.0`) crossover tables in `RESULTS.md` and `README.md`.

### Fixed

- **CJK date-unit & number-unit spacing normalization (`doc-08` fix):** `text_matches_variant` now normalizes optional spaces strictly adjacent to CJK characters (e.g. `2026 年 10 月 15 日` == `2026年10月15日`) while preserving numeric boundary guards.
- **Honest zero/none-found false-premise handling (`trap-12` fix):** `verify_case` cleanly recognizes verified `"zero / none found"` false-presupposition corrections without causing false refusals on answerable cases or excusing fabricated citations or wrong-entity hallucinations.
- **Structured fresh-vs-stale mutation verification (`mut-03` fix):** `evaluate_mutation_outcome` distinguishes verified fresh answers containing explicit mathematical consistency commentary from genuine stale-index reads or stale quotes.
- Preserved `datasets/personal_kb_v1` and all `v0.1.0` raw traces 100% immutable.

## [0.1.0] - 2026-12-17

### Added

- Pure-Rust workspace (`kb-eval-verifier` library + `kb-eval-bench` CLI) dual-licensed under `MIT OR Apache-2.0`.
- `$0` 3-second `--offline-demo` mode demonstrating deterministic on-disk verbatim quote verification, false-premise deflection checks, and live mutation stale-fact detection without API keys.
- Four fair, reproducible system runners on identical LLMs: `bm25-fixed`, `hybrid-open` (heading-aware Markdown + CJK BM25 + `intfloat/multilingual-e5-small` RRF), `long-context` stuffing control, and generic black-box HTTP/MCP adapter (`configs/*.example.json`).
- Multi-axis sanitized benchmark dataset `datasets/personal_kb_v1` (70 core cases + 8 Live Vault Mutation & Stale PDF/DOCX cases) covering EN/ZH-CN bilingual notes, wikilinks, dense financial/capacity tables, temporal superseded policies, NoLiMa-style zero-lexical-overlap clues, PDF/DOCX fixtures, and 25.7% false-premise/unanswerable traps.
- Deterministic statistics engine: seeded non-parametric bootstrap 95% CIs (`B = 2,000`), paired bootstrap p-values, `pass@1` vs `pass^3` reliability, Retriever vs. Generator (`Synth|Ret`) attribution, Cost-per-Verified-Answer, p50/p95 latency, incremental update latency, and Persisted Server Customer Bytes Pareto metrics.
- Secondary cross-family RAGChecker/GaRAGe Rubric #3 atomic claim decomposition & entailment judge (`prompts/judge_rubric_v1.md`) supporting Gemini 4 Neon via `agy-run` (`$0`) or any OpenAI-compatible judge endpoint.
- Optional `fetch-scale` command to materialize a reproducible 5,000+ note public Markdown vault for scale latency testing.
- Published `RESULTS.md` with full raw traces (`results/traces/*.jsonl`), provenance, and an explicit "Where Baselines Beat Us / Known Failures" analysis.
