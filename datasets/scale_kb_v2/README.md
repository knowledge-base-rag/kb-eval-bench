# `datasets/scale_kb_v2` (`kb-eval-bench v0.2.0`)

Deterministic, 100% synthetic large-vault benchmark corpus designed to test citation-verified personal-KB RAG at realistic scale where naive full-vault `long-context` stuffing overflows a 128K context window and single-shot RAG faces heavy lexical overlap.

## Corpus Profile

- **Files:** `1,240` vault files (`1,232` Markdown notes, `4` multi-page PDFs incl. 1 scanned unextractable trap, `4` OOXML DOCXs)
- **Raw Size:** `2,001,306` bytes (`1.91 MiB`)
- **Full-Vault Prompt Size:** `~574K` estimated prompt tokens (`~4.5×` a 128K context window)
- **Evaluation Cases:** `48` deterministic cases (`cases.jsonl`) spanning 7 categories (`high_distractor_needle`, `multihop_links`, `nolima_indirect`, `temporal_superseded`, `scattered_aggregation`, `pdf_docx_scale`, and `12` `false_premise` traps = `25.0%`), with a `12`-case stratified `reliability_slice` (`pass^3`)
- **Live Vault Mutation Slice:** `6` cases (`mutation_cases.jsonl`) covering EN Markdown edit, ZH Markdown edit with consistent sub-team totals, deletion, live note creation, DOCX binary replacement (new BLAKE3 digest), and PDF corruption (fail-closed)
- **Privacy & Provenance:** 100% synthetic & sanitized; zero real user notes or proprietary code.

## Deterministic Regeneration (< 250 ms, Zero Python)

To keep the repository lean while guaranteeing byte-for-byte reproducibility across Linux, macOS, and Windows, `vault/` and `mutations/` are regenerated deterministically via the pure-Rust CLI and verified against `manifest.json`'s BLAKE3 tree hashes:

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 \
  --out-dir datasets/scale_kb_v2 \
  --verify-manifest
```
