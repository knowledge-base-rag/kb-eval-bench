# Contributing to `kb-eval-bench`

Thank you for helping build an honest, reproducible, community-trusted benchmark for personal knowledge-base RAG and citation verification! By participating in this repository, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md).

## Benchmark Fairness & Transparency Principles

`kb-eval-bench` is designed to withstand tough technical scrutiny:

1. **No strawman baselines.** Open baselines (`bm25-fixed`, `hybrid-open`, `long-context`) must use clean, idiomatic retrieval, chunking, and well-tuned citation prompts on the exact same LLM and temperature as any black-box system under test.
2. **Deterministic-first scoring.** Headline metrics must be `$0`, reproducible, and verified directly against files on disk (raw Markdown lines and extracted PDF/DOCX text + BLAKE3 digests). LLM-as-a-judge claim entailment is always reported in a separate secondary table using an open cross-family judge prompt.
3. **Radical honesty.** Never cherry-pick away hard cases where a preferred system fails. Document failure modes and cases where baselines win in `RESULTS.md`.
4. **Zero proprietary code or private data.** This repository contains only neutral open-source verifier code, open baselines, generic HTTP/MCP black-box adapters, and sanitized synthetic/public datasets. Never commit private vaults, customer notes, API keys, or proprietary server/orchestrator code.

## Development Setup

### Prerequisites

- **Rust 1.88+** (`rustup` stable toolchain with `rustfmt` and `clippy`)
- Optional (enforced in CI): [`cargo-deny`](https://embarkstudios.github.io/cargo-deny/) (`cargo install --locked cargo-deny` or `brew install cargo-deny`)
- Optional (for local `$0` `intfloat/multilingual-e5-small` embeddings): [`uv`](https://docs.astral.sh/uv/)

### Common Commands

```bash
# 3-second $0 offline smoke test (no API keys required)
cargo run -p kb-eval-bench -- --offline-demo

# Format check
cargo fmt --all -- --check

# Lint (matches CI — warnings are denied)
cargo clippy --workspace --all-targets -- -D warnings

# Run all unit & integration tests
cargo test --workspace

# Verify dependency licenses, RustSec advisories, and crates.io-only sources
cargo deny --all-features check
```

## Contributing New Datasets or Adapters

- **New evaluation cases:** Ensure every answerable case has verifiable `gold_source_paths` and unambiguous deterministic `required_keypoints`; ensure every unanswerable case has a clear `trap_type` (`wrong_entity`, `future_unfiled`, `false_presupposition`, `near_miss_distractor`, `unreadable_binary_source`).
- **New black-box adapters:** Add an example JSON config under `configs/` with placeholder env var references (`${MY_API_TOKEN}`) — never real secrets.

## Pull Request Process

1. Fork the repository and create a branch from `main`.
2. Keep commits focused and include tests for verifier, statistical, or parser changes.
3. Run all five verification commands above before opening a PR.
4. Fill out the pull request template completely. All required CI checks (`Check (ubuntu-latest)`, `Check (macos-15)`, `Check (windows-latest)`, and `Supply Chain (cargo-deny)`) must pass before merge.

## Licensing

This project is dual-licensed under either of:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in `kb-eval-bench` by you, as defined in the Apache-2.0 license, shall be dual-licensed as above, without any additional terms or conditions.
