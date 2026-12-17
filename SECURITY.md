# Security Policy

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** on this repository:

- <https://github.com/knowledge-base-rag/kb-eval-bench/security/advisories/new>

When reporting, please include:

- Affected crate or script (`kb-eval-verifier`, `kb-eval-bench`, `scripts/`, or `datasets/`).
- Clear reproduction steps or a minimal proof of concept.
- Potential impact (e.g., path traversal when resolving citations against disk, credential leakage into trace JSONL files, unsafe archive extraction, SSRF in black-box adapter configs).
- **Never** attach real API keys, bearer tokens, or private user vaults.

We aim to acknowledge reports within 72 hours and coordinate a fix and advisory once verified.

## Scope

In scope for `knowledge-base-rag/kb-eval-bench`:

- Path-traversal containment in the deterministic on-disk citation verifier (`kb-eval-verifier`).
- Secret hygiene: API keys and bearer tokens must never be written to `results/traces/*.jsonl`, `results/summary.json`, or `RESULTS.md`.
- Safe isolated temporary vault handling during the Live Vault Mutation track (never mutating the checked-in `datasets/` directory in place).
- Pure-Rust supply-chain integrity (crates.io-only dependencies verified by `cargo-deny` and SHA-pinned GitHub Actions).

## Supported Versions

Security fixes are shipped on `main` (`v0.x`). Older prerelease builds are not backported.
