# Changelog

All notable changes to `kb-eval-bench` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
