## Summary

<!-- Briefly describe what this PR changes and why. -->

Closes #

## Type of Change

- [ ] New benchmark case(s) or dataset improvement
- [ ] Baseline or verifier bug fix
- [ ] New black-box adapter example or protocol enhancement
- [ ] Statistical / reporting improvement
- [ ] Documentation or CI/supply-chain update

## Benchmark Integrity Checklist

- [ ] No proprietary code, private notes, customer data, or API keys are included.
- [ ] Changes to baselines treat all compared systems fairly (no strawman handicapping or benchmark-specific overfitting).
- [ ] Verifier changes are covered by deterministic unit tests.
- [ ] If results are updated, exact provenance (model, date, git SHA, spend, raw traces) is included.

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cargo deny --all-features check`
- [ ] `cargo run -p kb-eval-bench -- --offline-demo`

## Licensing

- [ ] I confirm that my contribution is submitted under the project's dual license (**MIT OR Apache-2.0**), per [CONTRIBUTING.md](https://github.com/knowledge-base-rag/kb-eval-bench/blob/main/CONTRIBUTING.md).
