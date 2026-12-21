# `pdf_docx_v1` — Public Digital PDF & DOCX Verification Track

Deterministic, cross-OS reproducible binary-document evaluation suite (`15` synthetic `.pdf` and `.docx` files, `22` hard Q&A cases) testing multi-page PDF `p.N` citation alignment, OOXML `.docx` table & section (`§N`) extraction, financial/BOM arithmetic, superseded addenda/errata resolution, cross-document PDF+DOCX synthesis, and fail-closed scanned-PDF / false-premise abstention.

## Corpus Composition

| Directory | Files | Format | Scope |
|---|---:|---|---|
| `finance/` | 4 | `3` `.pdf` (`2` digital + `1` scanned trap), `1` `.docx` | Meridian FY2025 10-K (3p) + Q1 2026 Errata (2p), Northstar Q4 2025 Treasury Report (OOXML table), scanned image-only tax schedule trap |
| `legal/` | 5 | `3` `.pdf`, `2` `.docx` | Atlas MSA v1 (3p) + Addendum v2 (2p), Vertex DPA 2026 (OOXML SLA table), Bilingual EN/ZH Joint Venture Charter (OOXML equity table), Legacy NDA 2023 (2p) |
| `specs/` | 6 | `3` `.pdf`, `3` `.docx` | Helios Storage Engine v2.4 (3p, benchmark table), Helios 2026 Pen Test (2p, zero-count CVE anchor), EG-400 Hardware BOM Rev3 + ECN Rev4 Addendum, Zero-Trust KMS Architecture, RFC-KBR-001 Tunnel Framing (2p) |
| **Total** | **15** | **`8` digital `.pdf` + `1` scanned `.pdf` trap + `6` `.docx`** | **`22` cases (`17` answerable + `5` traps = `22.7%`; `8`-case `pass^3` slice)** |

> **Honest Scanned-PDF Scope Note:** This track explicitly verifies **digital text PDFs** and **OOXML `.docx`** documents. Image-only / scanned PDFs (such as `finance/meridian_scanned_tax_schedule_2025.pdf`) contain zero extractable text and **must fail closed / abstain** under pure-Rust deterministic extraction rather than hallucinating tax numbers. OCR / VLM vision-model routing for scanned PDFs is tracked separately in `kb-rag-143`.

## Regenerate & Verify BLAKE3 Manifest (`<15 ms`, `$0`)

```bash
cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 \
  --out-dir datasets/pdf_docx_v1 \
  --verify-manifest
```

## Run Local `$0` Open-Weight Ollama Track (Zero Cloud Spend, No API Key Required)

`kb-eval-bench` automatically treats local loopback endpoints (`http://127.0.0.1:11434/v1`, `http://localhost:11434/v1`) as `$0.00` local inference without requiring an API key:

```bash
# Example with any local OpenAI-compatible Ollama chat model (e.g. qwen2.5:7b, llama3.1:8b, gemma3:4b)
# Add `hybrid-open` with `--embed-url http://127.0.0.1:18090/v1` when the local E5 server is running.
ollama pull qwen2.5:7b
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
