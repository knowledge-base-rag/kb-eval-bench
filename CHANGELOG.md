# Changelog

All notable changes to `kb-eval-bench` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
