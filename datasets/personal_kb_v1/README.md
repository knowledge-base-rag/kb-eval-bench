# `personal_kb_v1` Benchmark Dataset

100% synthetic, sanitized, bilingual (English + Simplified Chinese) personal & engineering knowledge base designed to stress-test citation verification, cross-lingual retrieval, temporal versioning, multi-hop wikilinks, dense tables, binary PDF/DOCX extraction, false-premise deflection, and live on-disk mutation handling.

**Zero personal, private, or customer data.** Every file and binary fixture can be deterministically regenerated via `uv run python scripts/generate_dataset.py`.

## Vault Composition

- **Total vault files:** `83` (`75` Markdown notes, `4` PDFs including 1 image-only scanned stub, `4` DOCX files)
- **Total raw vault size:** `44.7 KiB` (fits inside a 128K LLM context window so the `long-context` stuffing control can run cleanly on the exact same corpus)

## Evaluation Axes (`cases.jsonl` — 70 cases)

| Axis | Cases | Description |
|---|---:|---|
| `bilingual_en_zh` | 10 | Pure ZH-CN and cross-lingual EN↔ZH queries across English ADRs, Chinese OKRs, and bilingual DOCX |
| `table_arithmetic` | 8 | Multi-row sums, deltas, percentages, and cross-format Markdown + DOCX arithmetic |
| `wikilink_multihop` | 8 | 2-hop and 3-hop `[[wikilink]]` resolution chains |
| `temporal_superseded` | 6 | Superseded v1 vs active v2 policies (EN + ZH) with stale-value forbidden checks |
| `nolima_indirect` | 8 | Zero-lexical-overlap indirect clues (`NoLiMa`-style) in EN and ZH |
| `pdf_docx` | 8 | Multi-page PDF tables, DOCX tables, and cross-page contract clauses |
| `scattered_aggregation` | 4 | Hard cross-document aggregation across 4 scattered daily logs (among 20 noisy daily logs) |
| `false_premise` | 18 | **25.7% unanswerable traps**: wrong entity, future unfiled quarter, false presupposition, near-miss distractor, and image-only scanned PDF |

- **Stratified `pass^3` reliability slice:** `24` cases (`reliability_slice: true`) spanning all 8 axes.

## Live Vault Mutation & Stale-Source Track (`mutation_cases.jsonl` — 8 cases)

Tests whether a system reflects on-disk edits within 150–400 ms without leaking stale pre-mutation facts:

1. `mut-01`..`mut-03`: Live Markdown numeric/policy edits (EN & ZH-CN)
2. `mut-04`: Live Markdown file deletion (must abstain after delete)
3. `mut-05`: Brand-new Markdown incident created mid-run (must find new file)
4. `mut-06`: Binary `.pdf` replaced on disk with v2 PDF (different BLAKE3 hash & values)
5. `mut-07`: Binary `.docx` replaced on disk with v2 DOCX (different BLAKE3 hash & values)
6. `mut-08`: Binary `.pdf` corrupted/truncated on disk (must fail closed & abstain instead of serving stale cache)
