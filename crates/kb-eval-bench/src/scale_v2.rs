use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use kb_eval_verifier::{EvalCase, MutationCase, MutationKind};

/// Deterministic manifest written to `datasets/scale_kb_v2/manifest.json` so any user or CI job
/// can regenerate the 1,240-file vault locally in <250 ms and verify exact byte-for-byte identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleV2Manifest {
    pub dataset: String,
    pub version: String,
    pub seed: u64,
    pub vault_file_count: usize,
    pub markdown_files: usize,
    pub pdf_files: usize,
    pub docx_files: usize,
    pub raw_vault_bytes: u64,
    pub estimated_prompt_tokens: usize,
    pub total_cases: usize,
    pub unanswerable_cases: usize,
    pub reliability_slice_cases: usize,
    pub mutation_cases: usize,
    pub vault_tree_blake3: String,
    pub mutations_tree_blake3: String,
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range(&mut self, lo: u64, hi_inclusive: u64) -> u64 {
        let span = hi_inclusive - lo + 1;
        lo + (self.next_u64() % span)
    }

    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        let idx = (self.next_u64() as usize) % items.len();
        items[idx]
    }
}

/// Generate the complete deterministic `datasets/scale_kb_v2` dataset (`vault/`, `mutations/`,
/// `cases.jsonl`, `mutation_cases.jsonl`, and `manifest.json`).
pub fn generate_scale_v2(out_dir: &Path, write_metadata: bool) -> Result<ScaleV2Manifest> {
    const SEED: u64 = 2026_1218;
    let vault_dir = out_dir.join("vault");
    let mutations_dir = out_dir.join("mutations");

    if vault_dir.exists() {
        fs::remove_dir_all(&vault_dir)?;
    }
    if mutations_dir.exists() {
        fs::remove_dir_all(&mutations_dir)?;
    }
    fs::create_dir_all(&vault_dir)?;
    fs::create_dir_all(&mutations_dir)?;

    let mut vault_hashes: BTreeMap<String, (String, u64)> = BTreeMap::new();
    let mut mut_hashes: BTreeMap<String, (String, u64)> = BTreeMap::new();

    // 1. Generate 1,170 high-lexical-overlap synthetic distractor notes spanning 2023-01..2026-12.
    write_distractor_corpus(&vault_dir, SEED, &mut vault_hashes)?;

    // 2. Generate 62 gold/signal Markdown notes + 4 PDFs + 4 DOCXs (70 signal files -> 1,240 total).
    write_signal_markdown_notes(&vault_dir, &mut vault_hashes)?;
    write_signal_binaries(&vault_dir, &mutations_dir, &mut vault_hashes, &mut mut_hashes)?;

    // 3. Build 48 hard deterministic Q&A cases (25.0% false-premise traps) & 6 live mutation cases.
    let cases = build_scale_v2_cases();
    let mutation_cases = build_scale_v2_mutation_cases();

    if write_metadata {
        write_jsonl(&out_dir.join("cases.jsonl"), &cases)?;
        write_jsonl(&out_dir.join("mutation_cases.jsonl"), &mutation_cases)?;
    }

    let mut md_count = 0usize;
    let mut pdf_count = 0usize;
    let mut docx_count = 0usize;
    let mut raw_bytes = 0u64;

    let mut tree_hasher = blake3::Hasher::new();
    for (rel, (hash, len)) in &vault_hashes {
        raw_bytes += *len;
        if rel.ends_with(".md") {
            md_count += 1;
        } else if rel.ends_with(".pdf") {
            pdf_count += 1;
        } else if rel.ends_with(".docx") {
            docx_count += 1;
        }
        tree_hasher.update(rel.as_bytes());
        tree_hasher.update(b":");
        tree_hasher.update(hash.as_bytes());
        tree_hasher.update(b"\n");
    }
    let vault_tree_blake3 = tree_hasher.finalize().to_hex().to_string();

    // Estimate full-vault prompt tokens including `=== FILE: ... ===` & `L<n>:` numbering overhead.
    let docs = crate::chunker::load_vault_documents(&vault_dir)?;
    let (full_corpus, _) = crate::baselines::build_long_context_corpus(&docs);
    let est_tokens = crate::baselines::estimate_prompt_tokens(&full_corpus);

    let mut mut_hasher = blake3::Hasher::new();
    for (rel, (hash, _)) in &mut_hashes {
        mut_hasher.update(rel.as_bytes());
        mut_hasher.update(b":");
        mut_hasher.update(hash.as_bytes());
        mut_hasher.update(b"\n");
    }
    let mutations_tree_blake3 = mut_hasher.finalize().to_hex().to_string();

    let manifest = ScaleV2Manifest {
        dataset: "scale_kb_v2".to_owned(),
        version: "0.2.0".to_owned(),
        seed: SEED,
        vault_file_count: vault_hashes.len(),
        markdown_files: md_count,
        pdf_files: pdf_count,
        docx_files: docx_count,
        raw_vault_bytes: raw_bytes,
        estimated_prompt_tokens: est_tokens,
        total_cases: cases.len(),
        unanswerable_cases: cases.iter().filter(|c| !c.answerable).count(),
        reliability_slice_cases: cases.iter().filter(|c| c.reliability_slice).count(),
        mutation_cases: mutation_cases.len(),
        vault_tree_blake3,
        mutations_tree_blake3,
    };

    if write_metadata {
        fs::write(
            out_dir.join("manifest.json"),
            format!("{}\n", serde_json::to_string_pretty(&manifest)?),
        )?;
    }

    Ok(manifest)
}

fn iso_date_to_system_time(y: i64, m: u32, d: u32) -> std::time::SystemTime {
    let y_adj = y - i64::from(m <= 2);
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m_u64 = u64::from(m);
    let d_u64 = u64::from(d);
    let doy = (153 * (if m_u64 > 2 { m_u64 - 3 } else { m_u64 + 9 }) + 2) / 5 + d_u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    let secs = (days * 86_400 + 43_200).max(0) as u64; // 12:00:00 UTC
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)
}

pub(crate) fn write_vault_bytes_with_date(
    vault_dir: &Path,
    rel: &str,
    bytes: &[u8],
    date: (i64, u32, u32),
    hashes: &mut BTreeMap<String, (String, u64)>,
) -> Result<()> {
    write_vault_bytes(vault_dir, rel, bytes, hashes)?;
    let abs = vault_dir.join(rel);
    let ts = iso_date_to_system_time(date.0, date.1, date.2);
    if let Ok(file) = fs::OpenOptions::new().write(true).open(&abs) {
        let _ = file.set_modified(ts);
    }
    Ok(())
}

fn write_vault_bytes(
    vault_dir: &Path,
    rel: &str,
    bytes: &[u8],
    hashes: &mut BTreeMap<String, (String, u64)>,
) -> Result<()> {
    let abs = vault_dir.join(rel);
    if let Some(parent) = abs.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&abs, bytes).with_context(|| format!("failed writing {}", abs.display()))?;
    let h = blake3::hash(bytes).to_hex().to_string();
    hashes.insert(rel.to_owned(), (h, bytes.len() as u64));
    Ok(())
}

fn write_vault_md(
    vault_dir: &Path,
    rel: &str,
    content: &str,
    hashes: &mut BTreeMap<String, (String, u64)>,
) -> Result<()> {
    write_vault_bytes(vault_dir, rel, content.as_bytes(), hashes)
}

pub(crate) fn write_jsonl<T: Serialize>(path: &Path, rows: &[T]) -> Result<()> {
    let mut buf = String::new();
    for r in rows {
        buf.push_str(&serde_json::to_string(r)?);
        buf.push('\n');
    }
    fs::write(path, buf)?;
    Ok(())
}

/// Write a deterministic multi-page PDF 1.4 with exact xref offsets and WinAnsi Helvetica font.
pub(crate) fn build_valid_pdf_bytes(pages: &[&[&str]]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![
        Vec::new(), // 1: Catalog
        Vec::new(), // 2: Pages
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    let mut page_obj_ids = Vec::new();

    for page_lines in pages {
        let mut stream_parts = vec![
            "BT".to_owned(),
            "/F1 11 Tf".to_owned(),
            "54 740 Td".to_owned(),
            "15 TL".to_owned(),
        ];
        for (idx, line) in page_lines.iter().enumerate() {
            let esc = line.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
            if idx == 0 {
                stream_parts.push(format!("({esc}) Tj"));
            } else {
                stream_parts.push(format!("T* ({esc}) Tj"));
            }
        }
        stream_parts.push("ET".to_owned());
        let stream_bytes = format!("{}\n", stream_parts.join("\n")).into_bytes();

        let content_id = objects.len() + 1;
        let mut content_obj = format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
        content_obj.extend_from_slice(&stream_bytes);
        content_obj.extend_from_slice(b"endstream");
        objects.push(content_obj);

        let page_id = objects.len() + 1;
        page_obj_ids.push(page_id);
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
    }

    let kids = page_obj_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", page_obj_ids.len()).into_bytes();

    let mut buf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(buf.len());
        buf.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        buf.extend_from_slice(body);
        buf.extend_from_slice(b"\nendobj\n");
    }

    let xref_pos = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets[1..] {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    buf
}

/// Write a valid PDF 1.4 containing only a 1x1 dummy image XObject and zero extractable text.
pub(crate) fn build_scanned_empty_pdf_bytes() -> Vec<u8> {
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\n\x00\nendstream",
        b"<< /Length 19 >>\nstream\nq 612 0 0 792 0 0 cm /Im0 Do Q\nendstream",
    ];
    let mut buf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(buf.len());
        buf.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        buf.extend_from_slice(body);
        buf.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets[1..] {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    buf
}

pub(crate) enum DocxBlock<'a> {
    Paragraph(&'a str),
    Table(&'a [&'a [&'a str]]),
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Build a deterministic OOXML `.docx` ZIP archive (pinned modification time for byte-identical BLAKE3).
pub(crate) fn build_valid_docx_bytes(blocks: &[DocxBlock<'_>]) -> Result<Vec<u8>> {
    let mut body = String::new();
    for b in blocks {
        match b {
            DocxBlock::Paragraph(txt) => {
                body.push_str("<w:p><w:r><w:t>");
                body.push_str(&xml_escape(txt));
                body.push_str("</w:t></w:r></w:p>");
            }
            DocxBlock::Table(rows) => {
                body.push_str("<w:tbl>");
                for row in *rows {
                    body.push_str("<w:tr>");
                    for cell in *row {
                        body.push_str("<w:tc><w:p><w:r><w:t>");
                        body.push_str(&xml_escape(cell));
                        body.push_str("</w:t></w:r></w:p></w:tc>");
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
            }
        }
    }

    let doc_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body>{body}</w:body></w:document>"
    );
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
        <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
        </Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
        </Relationships>";

    let cursor = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(cursor);
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .system(zip::System::Unix)
        .unix_permissions(0o644);

    zip.start_file("[Content_Types].xml", opts)?;
    zip.write_all(content_types.as_bytes())?;
    zip.start_file("_rels/.rels", opts)?;
    zip.write_all(rels.as_bytes())?;
    zip.start_file("word/document.xml", opts)?;
    zip.write_all(doc_xml.as_bytes())?;

    let cursor = zip.finish()?;
    Ok(cursor.into_inner())
}

fn format_date_from_day_offset(day_idx: u64) -> String {
    // Deterministic calendar spread from 2023-01-01 across ~1,445 days (through 2026-12-16).
    let year = 2023 + (day_idx / 365).min(3);
    let rem = day_idx % 365;
    let month = (rem / 30).min(11) + 1;
    let day = (rem % 28) + 1;
    format!("{year:04}-{month:02}-{day:02}")
}

fn write_distractor_corpus(vault_dir: &Path, seed: u64, hashes: &mut BTreeMap<String, (String, u64)>) -> Result<()> {
    let mut rng = SplitMix64::new(seed);
    let projects = [
        "Atlas", "Beacon", "Cobalt", "Delta", "Ember", "Fjord", "Granite", "Harbor", "Ion", "Juniper", "Kestrel",
        "Lantern", "Marble", "Nimbus", "Opal", "Prism", "Quartz", "Ridge", "Solstice", "Timber",
    ];
    let regions = [
        "us-east",
        "us-west",
        "eu-central",
        "eu-north",
        "ap-northeast",
        "ap-southeast",
    ];
    let teams = [
        "Core Retrieval",
        "Tunnel Security",
        "Storage Platform",
        "Edge Networking",
        "Billing Ledger",
        "Compliance Ops",
        "Frontend Studio",
        "Release Engineering",
    ];
    let vendors = [
        "Meridian Fiber",
        "Cascadia Cloud",
        "Helios Transit",
        "Vesper Compute",
        "Northwind Audit",
        "Stratos Colocation",
        "Cobalt Dataworks",
        "Polaris Assurance",
    ];

    // 1. 320 daily engineering logs (spanning 2023-01..2026-12; ~90 in late 2026)
    for i in 0..320u64 {
        let day_off = if i >= 230 {
            // Put last 90 logs in 2026-09-15..2026-12-16 so recency window looks realistic
            1350 + ((i - 230) % 95)
        } else {
            (i * 5) % 1320
        };
        let date = format_date_from_day_offset(day_off);
        let proj = projects[(i as usize) % projects.len()];
        let reg = regions[((i * 3) as usize) % regions.len()];
        let team = teams[((i * 5) as usize) % teams.len()];
        let p95 = rng.range(180, 940);
        let rto = rng.range(70, 290);
        let port = rng.range(11000, 18999);
        let budget = rng.range(22, 185) * 1000;
        let cap = rng.range(10, 20);
        let rel = format!("daily_logs/log_{i:04}_{date}.md");
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: log\n\
             project: {proj}\n\
             region: {reg}\n\
             team: {team}\n\
             tags: [daily-log, operations, telemetry, {reg}]\n\
             ---\n\
             # Engineering Daily Log — {date} ({proj} / {reg})\n\n\
             ## Operational Telemetry Summary\n\
             Routine shift handoff for **{proj}** in `{reg}` owned by {team}. Observed p95 query latency at `{p95} ms` with zero unscheduled failovers. \
             Cold-standby drill estimate remained `{rto} seconds` over staging replication port `{port}` (non-production rehearsal target only; canonical production specs live in project runbooks).\n\n\
             | Metric | Staging Reading | Threshold | Status |\n\
             |---|---:|---:|---|\n\
             | Gateway p95 Latency | {p95} ms | 1,200 ms | Healthy |\n\
             | Rehearsal Failover RTO | {rto} seconds | 300 seconds | Nominal |\n\
             | Monthly Budget Pace | ${budget} | $210,000 | On Track |\n\
             | Draft Credit Cap Reference | {cap}% | Policy Bound | Informational |\n\n\
             ## Notes & Follow-ups\n\
             - Verified tunnel heartbeats, TLS certificate expiry queue, and BLAKE3 manifest checksums across regional edge nodes.\n\
             - Cross-checked quarterly cloud spend allocation and confirmed no pending Sev-1 escalations for {proj} during this shift.\n\
             - Related references: [[projects/spec_{:03}_{}]] and [[memos/memo_{:03}_review]].\n\
             - Standard reminder: archive logs are informational snapshots and never override active policies marked `status: active` in `policies/`.\n\n\
             ## Capacity & Dependency Audit Trail\n\
             During shift window `{date}`, on-call operators for {team} reviewed ingestion throughput, local SQLite FTS5 compaction ratios, \
             and outbound WebSocket reconnect jitter across `{reg}`. Synthetic canary probes confirmed that transient relay buffers flushed cleanly \
             with zero persisted customer note rows, zero leaked API credentials, and consistent line-level citation offsets across Markdown and \
             binary office attachments. Any temporary rehearsal numbers recorded in this shift log reflect staging fixtures only and must not be \
             confused with executed vendor contracts or authoritative production specifications.\n",
            (i % 160),
            proj.to_ascii_lowercase(),
            (i % 180)
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 2. 180 quarterly & monthly memos (high lexical overlap with budgets, SLAs, audits, seats)
    for i in 0..180u64 {
        let day_off = if i >= 135 {
            1355 + ((i - 135) * 2) % 90
        } else {
            (i * 9) % 1330
        };
        let date = format_date_from_day_offset(day_off);
        let year = &date[0..4];
        let qtr = (i % 4) + 1;
        let proj = projects[(i as usize) % projects.len()];
        let vend = vendors[((i * 3) as usize) % vendors.len()];
        let reg = regions[((i * 2) as usize) % regions.len()];
        let spend = rng.range(14, 95) * 1000;
        let seats = rng.range(40, 190);
        let fee = rng.range(11, 68) * 1000;
        let retention = rng.pick(&["120 days", "210 days", "270 days", "450 days"]);
        let rel = format!("memos/memo_{i:03}_review.md");
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: informational\n\
             quarter: {year}-Q{qtr}\n\
             region: {reg}\n\
             tags: [memo, planning, finance, sla-review]\n\
             ---\n\
             # {year} Q{qtr} Planning & Governance Memo #{i:03} ({proj})\n\n\
             ## Executive Context\n\
             This internal planning memo summarizes non-binding forecast discussions for **{proj}** ({reg}) and vendor relationship checkpoints with **{vend}**. \
             Forecast cloud infrastructure estimate for planning scenario #{i:03} was `${spend}` with projected contractor headcount of `{seats}` temporary seats.\n\n\
             ## Governance & Audit Checklist\n\
             - Draft security engagement estimate from {vend}: `${fee} USD` (preliminary scoping estimate, superseded by final signed PDF attestations).\n\
             - Exploratory archive retention discussion: `{retention}` for staging telemetry logs.\n\
             - Reviewed quarterly SLA credit exposure, multi-region bandwidth headroom, and hardware BOM procurement timelines across `us-east`, `us-west`, `eu-central`, `eu-north`, and `ap-northeast`.\n\
             - Action item: reconcile planning projections against canonical finance ledgers under `finance/` and executed agreements under `docs/` prior to board close.\n\n\
             | Scenario Dimension | Draft Forecast | Owner | Notes |\n\
             |---|---:|---|---|\n\
             | Cloud Infrastructure Estimate | ${spend} | {proj} Ops | Non-binding model |\n\
             | External Review Budget | ${fee} | Compliance | Scoping range |\n\
             | Provisional Seats | {seats} | Eng Ops | Includes interns |\n\
             | Staging Log Retention | {retention} | Platform | Draft target |\n\n\
             ## Working Group Discussion Notes\n\
             Finance and infrastructure leads compared multi-year colocation amortization curves, failover rehearsal budgets, and reseller channel \
             incentive models for **{proj}** in `{reg}`. Representatives noted that preliminary figures from **{vend}** remain non-binding until \
             countersigned and archived under `vendors/` or `docs/`. Quarterly audit committees continue to verify zero-retention compliance across \
             all control-plane Postgres schemas, requiring strict Row-Level Security isolation and live BLAKE3 integrity checks on binary artifacts.\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 3. 160 project design specs (8 variants per codename -> extreme lexical overlap!)
    for i in 0..160u64 {
        let proj = projects[(i as usize) % projects.len()];
        let reg = regions[((i / 20) as usize) % regions.len()];
        let day_off = if i >= 128 {
            1360 + ((i - 128) * 2) % 85
        } else {
            (i * 10) % 1310
        };
        let date = format_date_from_day_offset(day_off);
        let rto = rng.range(55, 240);
        let port = rng.range(20000, 27999);
        let burst = rng.range(200, 950);
        let refill = rng.range(30, 140);
        let vram = rng.range(256, 2048);
        let gpus = rng.range(4, 32);
        let rel = format!("projects/spec_{i:03}_{}.md", proj.to_ascii_lowercase());
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: draft_variant\n\
             project: {proj}\n\
             region: {reg}\n\
             tags: [project-spec, architecture, capacity, {reg}]\n\
             ---\n\
             # Project {proj} — Capacity & Architecture Variant #{i:03} ({reg})\n\n\
             ## Topology & Failover Envelope\n\
             Secondary sandbox topology specification for **{proj}** deployed in `{reg}` (variant #{i:03}, staging/canary profile). \
             Sandbox failover rehearsal target is `{rto} seconds` over internal mesh port `{port}` with mutual-TLS rotation managed by the staging PKI.\n\n\
             ## Rate Limiting & Compute Footprint\n\
             - Canary edge gateway bucket: `{burst}` burst tokens, `{refill}` tokens/sec refill rate.\n\
             - Auxiliary inference pool (sandbox): `{gpus}` GPUs providing `{vram} GiB` total VRAM for regression replays.\n\
             - Encryption cipher suite: TLS 1.3 with ephemeral session buffers capped at 32 MiB on test nodes.\n\n\
             | Parameter | Staging Variant #{i:03} | Scope |\n\
             |---|---:|---|\n\
             | Cold-Standby RTO | {rto} seconds | Sandbox only |\n\
             | Replication Port | {port} | Staging mesh |\n\
             | Token Bucket Burst | {burst} | Canary gateway |\n\
             | Refill Rate | {refill}/sec | Canary gateway |\n\
             | Auxiliary GPUs | {gpus} ({vram} GiB VRAM) | Replay cluster |\n\n\
             Cross-reference: see [[runbooks/rb_{:03}_{}]] for routine staging restart procedures.\n\n\
             ## Architecture Review Appendix\n\
             This staging variant for **{proj}** (`{reg}`) documents non-production capacity envelopes used during quarterly load testing and \
             chaos engineering drills. Staging workers emulate live tunnel latency, chunking boundaries, and embedding throughput using synthetic \
             datasets so production SLA targets remain unaffected. Operators checking binding failover RTOs, replication ports, or production HSM \
             quorums should consult the authoritative production specifications with `status: active` rather than draft capacity variants.\n",
            (i % 120),
            reg.replace('-', "_")
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 4. 120 operational runbooks across regions
    for i in 0..120u64 {
        let reg = regions[(i as usize) % regions.len()];
        let proj = projects[((i * 7) as usize) % projects.len()];
        let day_off = if i >= 92 {
            1365 + ((i - 92) * 3) % 80
        } else {
            (i * 13) % 1300
        };
        let date = format_date_from_day_offset(day_off);
        let lag = rng.range(400, 3500);
        let ack = rng.range(20, 55);
        let ttl = rng.range(24, 168);
        let rel = format!("runbooks/rb_{i:03}_{}.md", reg.replace('-', "_"));
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: standard_runbook\n\
             service: {proj}\n\
             region: {reg}\n\
             tags: [runbook, disaster-recovery, {reg}]\n\
             ---\n\
             # Runbook #{i:03} — {proj} Standard Recovery ({reg})\n\n\
             ## Alerting & Write-Fence Procedure\n\
             Operational checklist for **{proj}** auxiliary workers in `{reg}` (runbook revision #{i:03}). \
             During planned maintenance windows, advisory WAL replay lag alert fires at `{lag} ms` and pages `ops-{reg}-tier2` with target acknowledgement `{ack} minutes`.\n\n\
             ## Certificate & Gateway Recovery\n\
             1. Verify edge gateway mutual-TLS handshake queue and confirm staging certificate TTL (`{ttl} hours`).\n\
             2. Drain read replicas cleanly before toggling read-only maintenance mode.\n\
             3. Confirm BLAKE3 checksums on local cache manifests and verify zero rows persisted in control-plane Postgres.\n\
             4. Escalate unresolved replication stalls to the regional primary on-call lead.\n\n\
             ## Post-Maintenance Verification Checklist\n\
             Before closing the maintenance ticket for **{proj}** in `{reg}`, verify that synthetic health endpoints return HTTP 200 across all \
             availability zones, confirm that WAL replay lag has returned below nominal thresholds, inspect mutual-TLS handshake error counters, \
             and archive the shift log in `daily_logs/`. Production disaster-recovery thresholds for primary customer-facing clusters are defined \
             separately in dedicated production DR runbooks tagged `production`.\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 5. 110 historical / regional policy drafts & archives
    for i in 0..110u64 {
        let day_off = (i * 11) % 1280; // mostly 2023-2026-06
        let date = format_date_from_day_offset(day_off);
        let reg = regions[(i as usize) % regions.len()];
        let credit = rng.range(5, 19);
        let ret_days = rng.range(60, 540);
        let ack_min = rng.range(18, 75);
        let rel = format!("policies_archive/draft_policy_{i:03}_{}.md", reg.replace('-', "_"));
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             effective_date: {date}\n\
             status: archived_draft\n\
             region: {reg}\n\
             tags: [policy, draft, governance, archived]\n\
             ---\n\
             # Archived Policy Discussion Draft #{i:03} ({reg})\n\n\
             > **Status:** `archived_draft` — superseded working notes for regional committee review; NOT an active corporate policy.\n\n\
             ## Proposed SLA & Retention Parameters (Draft #{i:03})\n\
             - Exploratory monthly outage credit cap considered for regional pilots: `{credit}%` of monthly fee.\n\
             - Proposed staging log retention window: `{ret_days} days`.\n\
             - Preliminary Sev-1 acknowledgement benchmark discussed during workshop: `{ack_min} minutes`.\n\
             - Note: Binding enterprise policies are maintained exclusively under `policies/` with `status: active` in YAML frontmatter.\n\n\
             ## Committee Review Commentary\n\
             Regional compliance stakeholders in `{reg}` circulated draft #{i:03} while harmonizing legacy SLA credit caps, audit log retention \
             windows, and Sev-1 escalation ladders across business units. Because regional working drafts often cite historical 2023–2025 \
             benchmarks, automated retrieval systems and human reviewers must check YAML frontmatter `status` and `effective_date` fields before \
             quoting policy obligations to customers or auditors.\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 6. 100 vendor evaluations & tariff summaries
    for i in 0..100u64 {
        let vend = vendors[(i as usize) % vendors.len()];
        let day_off = if i >= 78 {
            1370 + ((i - 78) * 3) % 75
        } else {
            (i * 12) % 1290
        };
        let date = format_date_from_day_offset(day_off);
        let cap_gbps = rng.range(10, 100);
        let fee = rng.range(8, 65) * 1000;
        let margin = rng.range(8, 28);
        let pen = rng.range(10, 30);
        let rel = format!("vendors/vendor_eval_{i:03}.md");
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: evaluation\n\
             vendor: {vend}\n\
             tags: [vendor, procurement, sla]\n\
             ---\n\
             # Vendor Evaluation #{i:03} — {vend}\n\n\
             ## Commercial Proposal Snapshot\n\
             Non-binding RFP quote submitted by **{vend}** (reference `RFP-{i:04}`). \
             Proposed burst bandwidth tier: `{cap_gbps} Gbps`; quoted annual cross-connect fee: `${fee}`; indicative reseller margin: `{margin}%`; draft SLA penalty ceiling: `{pen}% of monthly fee`.\n\n\
             ## Technical Notes\n\
             - Evaluated dual-carrier fiber diversity, SOC 2 Type II attestation readiness, and automated billing reconciliation.\n\
             - Final executed schedules and binding commercial terms are stored separately under signed contracts and `docs/`.\n\n\
             ## Procurement Comparison Notes\n\
             During vendor intake review #{i:03}, **{vend}** presented indicative rate cards covering colocation cross-connects, burst transit \
             commitments, and enterprise reseller margin tiers. Procurement analysts flagged that RFP proposals frequently revise penalty caps and \
             archive retention clauses during legal redlining; always verify the countersigned contract ID or official DOCX/PDF schedule before \
             reporting commercial terms.\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 7. 100 Chinese archive notes (OKRs, budgets, drills, security reviews)
    let zh_cities = ["北京", "杭州", "成都", "新加坡", "大阪", "首尔"];
    let zh_topics = [
        "研发预算草案",
        "容灾演练记录",
        "采购评审纪要",
        "安全巡检简报",
        "算力调度日志",
    ];
    for i in 0..100u64 {
        let day_off = if i >= 75 {
            1360 + ((i - 75) * 3) % 85
        } else {
            (i * 14) % 1300
        };
        let date = format_date_from_day_offset(day_off);
        let city = zh_cities[(i as usize) % zh_cities.len()];
        let topic = zh_topics[((i * 3) as usize) % zh_topics.len()];
        let budget = rng.range(110, 480);
        let headcount = rng.range(18, 72);
        let rto = rng.range(45, 190);
        let quota = rng.range(64, 512);
        let rel = format!("zh_archive/zh_rec_{i:03}_{date}.md");
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: archive_note\n\
             location: {city}\n\
             tags: [中文归档, 运维, 预算, 合规]\n\
             ---\n\
             # {date} {city}分部{topic}（编号 ZH-{i:03}）\n\n\
             ## 核心摘要\n\
             本记录为 {city} 技术分部常规工作草稿（编号 `ZH-{i:03}`），仅作阶段性参考。阶段讨论中提及的模拟季度预算为人民币 `{budget} 万元`，\
             临时协作编制估算 `{headcount} 人`，测试环境容灾切换演练耗时 `{rto} 秒`，测试向量节点内存水位上限 `{quota} GiB`。\n\n\
             | 指标项 | 演练/草案数值 | 说明 |\n\
             |---|---:|---|\n\
             | 模拟预算 | {budget} 万元 | 非正式核定额 |\n\
             | 协作人员 | {headcount} 人 | 含外包顾问 |\n\
             | 测试恢复耗时 | {rto} 秒 | 仅限预发布环境 |\n\
             | 节点内存上限 | {quota} GiB | 压测配置 |\n\n\
             备注：正式核定预算、生效采购审批制度及年度安全复盘均以 `zh_notes/` 与 `docs/` 下正式发布文档为准。\n\n\
             ## 补充说明与跨期核对记录\n\
             本次 {city} 技术分部例行归档（编号 `ZH-{i:03}`，日期 `{date}`）主要用于跟踪历史季度演练数据、预发布环境内存配额趋势及团队协作工时评估。\
             归档草稿中的模拟预算、外包协作人数与压测恢复时长均未经过财务部或安全委员会正式签批，不得替代正式生效的研发预算表、采购审批权限制度或年度安全复盘报告。\
             检索核验时请优先核对文档 YAML 头部的 `status` 字段与所属目录路径。\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    // 8. 80 historical incident postmortems
    for i in 0..80u64 {
        let day_off = if i >= 60 {
            1365 + ((i - 60) * 4) % 80
        } else {
            (i * 17) % 1300
        };
        let date = format_date_from_day_offset(day_off);
        let reg = regions[(i as usize) % regions.len()];
        let proj = projects[((i * 5) as usize) % projects.len()];
        let mttr = rng.range(6, 78);
        let nodes = rng.range(2, 29);
        let credit = rng.range(150, 1900);
        let rel = format!("incidents/inc_hist_{i:03}_{date}.md");
        let body = format!(
            "---\n\
             date: {date}\n\
             updated: {date}\n\
             status: closed\n\
             incident_id: INC-HIST-{i:03}\n\
             region: {reg}\n\
             tags: [incident, postmortem, {reg}]\n\
             ---\n\
             # Postmortem INC-HIST-{i:03} — {proj} Elevated Latency ({reg})\n\n\
             ## Incident Summary\n\
             On `{date}`, **{proj}** experienced transient elevated tail latency across `{nodes}` worker instances in `{reg}`. \
             Total mitigation time (MTTR) was `{mttr} minutes`. Estimated goodwill credit impact under review: `${credit}` (not applied to final SLA ledger unless approved by finance).\n\n\
             ## Root Cause & Remediation\n\
             - Triggered by transient upstream connection pool saturation during routine rolling deploy.\n\
             - Mitigated by draining impacted pods and restoring baseline connection limits.\n\
             - Zero customer note content was persisted or exposed; zero security breaches occurred.\n\n\
             ## Follow-Up Action Items & Timeline\n\
             Following closure of `INC-HIST-{i:03}` in `{reg}`, reliability engineers added regression tests covering connection pool exhaustion, \
             tuned circuit-breaker backoffs for **{proj}**, and verified that automated paging alerts reached the regional on-call rotation within \
             policy targets. Any preliminary goodwill credit figures listed above represent informal engineering estimates prior to finance review.\n",
        );
        write_vault_md(vault_dir, &rel, &body, hashes)?;
    }

    Ok(())
}

fn write_signal_markdown_notes(vault_dir: &Path, hashes: &mut BTreeMap<String, (String, u64)>) -> Result<()> {
    let notes: &[(&str, &str)] = &[
        // --- Category 1: High-distractor needles (6 notes) ---
        (
            "projects/kestrel_eu_north_spec.md",
            "---\n\
             date: 2024-08-14\n\
             updated: 2024-08-14\n\
             status: active\n\
             project: Kestrel\n\
             region: eu-north\n\
             tags: [project-spec, production, eu-north, kestrel]\n\
             ---\n\
             # Project Kestrel — Production Specification (`eu-north`)\n\n\
             ## Authoritative Production Failover Parameters\n\
             This is the canonical production topology for **Project Kestrel** in `eu-north` (Stockholm primary cluster).\n\
             - Cold-standby failover RTO target: **47 seconds** (verified quarterly).\n\
             - Dedicated encrypted replication port: **19443** (TCP over WireGuard mesh).\n\
             - Primary storage tier: NVMe RAID-10 with zero-retention streaming relays.\n",
        ),
        (
            "runbooks/harbor_ap_northeast_dr.md",
            "---\n\
             date: 2026-11-20\n\
             updated: 2026-11-20\n\
             status: active\n\
             service: Harbor\n\
             region: ap-northeast\n\
             tags: [runbook, disaster-recovery, production, ap-northeast]\n\
             ---\n\
             # Harbor Production Disaster Recovery Runbook (`ap-northeast`)\n\n\
             ## Automatic Write-Fence Guardrail\n\
             For the production **Harbor** cluster in `ap-northeast` (Tokyo):\n\
             - Maximum WAL replay lag threshold before automatic write-fence activation: **1,850 ms**.\n\
             - Immediate Sev-1 on-call pager alias: **`harbor-tokyo-sev1`**.\n\
             - Do not lift the write-fence until replica lag remains below 250 ms for 60 consecutive seconds.\n",
        ),
        (
            "vendors/nordic_transit_2025_contract.md",
            "---\n\
             date: 2025-03-19\n\
             updated: 2025-03-19\n\
             status: active\n\
             vendor: Nordic Transit\n\
             contract_id: NTC-2025-884\n\
             tags: [vendor, executed-contract, network]\n\
             ---\n\
             # Executed Carrier Agreement — Nordic Transit (`NTC-2025-884`)\n\n\
             ## Binding Commercial Terms\n\
             - Contract Reference: **NTC-2025-884** (Effective April 1, 2025).\n\
             - Committed burst bandwidth cap: **40 Gbps** across dual diverse Stockholm-Frankfurt paths.\n\
             - Annual colocation cross-connect fee: **$18,600** (billed annually net-30).\n",
        ),
        (
            "zh_notes/2026_q4_研发算力配额.md",
            "---\n\
             date: 2026-11-12\n\
             updated: 2026-11-12\n\
             status: active\n\
             tags: [中文正式, 算力配额, 2026-Q4]\n\
             ---\n\
             # 2026 年第四季度研发算力与向量索引配额核定单\n\n\
             ## 正式核定参数\n\
             - 审批编号：**CAP-2026-Q4-77**\n\
             - 向量索引集群核定峰值内存上限：**192 GiB**\n\
             - 生效周期：2026年10月1日 至 2026年12月31日\n",
        ),
        (
            "zh_notes/2024_华东容灾演练复盘.md",
            "---\n\
             date: 2024-11-08\n\
             updated: 2024-11-08\n\
             status: final\n\
             tags: [中文正式, 容灾演练, 华东]\n\
             ---\n\
             # 2024 年华东区容灾切换演练正式复盘报告\n\n\
             ## 演练实测与改进目标\n\
             - 2024 年华东区容灾切换演练的实际端到端恢复耗时：**83 秒**。\n\
             - 复盘评审会确定的长期端到端恢复目标上限：**60 秒**。\n\
             - 演练期间零数据丢失（RPO = 0），全部客户端隧道在 12 秒内自动重连。\n",
        ),
        (
            "incidents/inc_2025_074_tls_rotation.md",
            "---\n\
             date: 2025-07-22\n\
             updated: 2025-07-22\n\
             status: resolved\n\
             incident_id: INC-2025-074\n\
             tags: [incident, tls, production]\n\
             ---\n\
             # Production Incident Postmortem — `INC-2025-074`\n\n\
             ## Impact & Remediation\n\
             During automated intermediate CA rollover on July 22, 2025, exactly **14** edge gateways dropped mutual-TLS handshakes for 4 minutes.\n\
             - Post-remediation client certificate TTL configured across all gateways: **72 hours** (with automated renewal at 24 hours remaining).\n",
        ),
        // --- Category 2: Multi-hop wikilink & Markdown-link chains ---
        (
            "projects/solstice_launch_checklist.md",
            "---\n\
             date: 2026-11-25\n\
             updated: 2026-11-25\n\
             status: active\n\
             project: Solstice\n\
             tags: [solstice, launch, checklist]\n\
             ---\n\
             # Project Solstice — Production Launch Checklist\n\n\
             ## Security & Signing Sign-Off\n\
             - Production release artifact signing and vault root-key custody are delegated per [[solstice_crypto_delegation]].\n\
             - Do not promote Solstice build candidates until cryptographic custody checks pass.\n",
        ),
        (
            "architecture/solstice_crypto_delegation.md",
            "---\n\
             date: 2025-04-10\n\
             updated: 2025-04-10\n\
             status: active\n\
             tags: [cryptography, delegation, architecture]\n\
             ---\n\
             # Solstice Cryptographic Delegation Note\n\n\
             ## Custody Standard\n\
             All Solstice signing operations inherit the hardware security module policy defined in [[kms_hsm_quorum_spec]].\n",
        ),
        (
            "specs/kms_hsm_quorum_spec.md",
            "---\n\
             date: 2024-06-15\n\
             updated: 2024-06-15\n\
             status: active\n\
             tags: [kms, hsm, security-spec]\n\
             ---\n\
             # Hardware Security Module Quorum Specification\n\n\
             ## Mandatory Production Controls\n\
             - HSM signing quorum threshold: **3-of-5** hardware officer cards required for root operations.\n\
             - Mandatory master key rotation cadence: every **90 days**.\n",
        ),
        (
            "projects/prism_billing_overview.md",
            "---\n\
             date: 2026-11-18\n\
             updated: 2026-11-18\n\
             status: active\n\
             project: Prism\n\
             tags: [prism, billing, overview]\n\
             ---\n\
             # Project Prism — Billing Pipeline Overview\n\n\
             ## Settlement Architecture\n\
             All Prism enterprise invoice disbursements flow through the [settlement engine](../architecture/ledger_clearing_adapter.md).\n",
        ),
        (
            "architecture/ledger_clearing_adapter.md",
            "---\n\
             date: 2025-02-14\n\
             updated: 2025-02-14\n\
             status: active\n\
             tags: [ledger, clearing, architecture]\n\
             ---\n\
             # Ledger Clearing Adapter Specification\n\n\
             ## External Bank Custody\n\
             Wire disbursements execute against the contracted rates in the [custody fee table](../vendors/alpine_clearing_tariff.md).\n",
        ),
        (
            "vendors/alpine_clearing_tariff.md",
            "---\n\
             date: 2024-09-03\n\
             updated: 2024-09-03\n\
             status: active\n\
             tags: [vendor, tariff, clearing]\n\
             ---\n\
             # Alpine Clearing Bank — Contracted Tariff Schedule\n\n\
             ## Executed Fee Table\n\
             - Per-settlement wire fee: **$0.42** per settled batch instruction.\n\
             - Minimum monthly liquidity reserve requirement: **$125,000**.\n",
        ),
        (
            "projects/opal_partner_rollout.md",
            "---\n\
             date: 2026-10-28\n\
             updated: 2026-10-28\n\
             status: active\n\
             project: Opal\n\
             tags: [opal, channel, partners]\n\
             ---\n\
             # Project Opal — Channel Partner Rollout\n\n\
             ## Reseller Commercial Terms\n\
             Authoritative tier margins, onboarding SLAs, and annual minimums for Project Opal partners are governed by [[docs/opal_reseller_schedule.docx]].\n",
        ),
        (
            "projects/lantern_edge_gateway.md",
            "---\n\
             date: 2026-11-28\n\
             updated: 2026-11-28\n\
             status: active\n\
             project: Lantern\n\
             tags: [lantern, edge, gateway]\n\
             ---\n\
             # Project Lantern — Edge Gateway Configuration\n\n\
             ## Traffic Shaping\n\
             Production Lantern ingress nodes enforce the [rate limit profile](../specs/adaptive_token_bucket_v3.md).\n",
        ),
        (
            "specs/adaptive_token_bucket_v3.md",
            "---\n\
             date: 2026-11-05\n\
             updated: 2026-11-05\n\
             status: active\n\
             tags: [rate-limit, spec, edge]\n\
             ---\n\
             # Adaptive Token Bucket Profile v3\n\n\
             ## Production Rate Limits\n\
             - Burst token capacity per tenant key: **640** tokens.\n\
             - Steady-state refill rate: **85** tokens per second.\n",
        ),
        (
            "zh_notes/青岚项目交付清单.md",
            "---\n\
             date: 2025-09-12\n\
             updated: 2025-09-12\n\
             status: active\n\
             tags: [青岚, 交付, 中文正式]\n\
             ---\n\
             # 青岚项目生产交付检查清单\n\n\
             ## 跨境通信安全要求\n\
             青岚项目跨境专线加密与审计留存必须满足 [[zh_notes/专线合规基线_v2]] 中规定的全部基线标准。\n",
        ),
        (
            "zh_notes/专线合规基线_v2.md",
            "---\n\
             date: 2024-07-19\n\
             updated: 2024-07-19\n\
             status: active\n\
             tags: [合规基线, 专线, 安全]\n\
             ---\n\
             # 跨境专线安全合规基线 v2\n\n\
             ## 强制安全要求\n\
             - 最低对称加密套件要求：**AES-256-GCM**（禁止降级至 CBC 模式）。\n\
             - 链路访问元数据审计日志保留天数：**180 天**。\n",
        ),
        (
            "projects/quartz_compliance_index.md",
            "---\n\
             date: 2025-11-02\n\
             updated: 2025-11-02\n\
             status: active\n\
             project: Quartz\n\
             tags: [quartz, compliance, index]\n\
             ---\n\
             # Project Quartz — Compliance Evidence Index\n\n\
             ## Third-Party Attestation\n\
             The signed external assessment for Project Quartz is archived in the [external penetration report](../docs/quartz_security_attestation_2025.pdf).\n",
        ),
        // --- Category 3: Indirect / NoLiMa semantic & cross-lingual clues ---
        (
            "field_notes/cold_climate_datacenter_review.md",
            "---\n\
             date: 2024-10-11\n\
             updated: 2024-10-11\n\
             status: final\n\
             tags: [infrastructure, energy, field-notes]\n\
             ---\n\
             # Sub-Arctic Hydroelectric Colocation Site Evaluation\n\n\
             ## Efficiency & Autonomy Measurements\n\
             Our field inspection of the sub-arctic hydroelectric facility in **Luleå** confirmed free-air ambient cooling throughout nine months of the year.\n\
             - Measured trailing-12-month Power Usage Effectiveness (PUE): **1.09** (lowest across all inspected facilities).\n\
             - On-site backup diesel autonomy at full load: **96 hours**.\n",
        ),
        (
            "zh_notes/东京机房电力冗余评估.md",
            "---\n\
             date: 2025-08-21\n\
             updated: 2025-08-21\n\
             status: final\n\
             tags: [机房, 电力冗余, 东京]\n\
             ---\n\
             # 东京湾托管机房电力冗余评估报告\n\n\
             ## 机柜供电与双总线切换指标\n\
             - 单个高密度机柜核定供电上限：**18.5 kW**。\n\
             - 双路 A/B 总线自动转换开关（ATS）切换时间：**小于 8 ms**（实测均值 6.2 ms）。\n",
        ),
        (
            "architecture/zero_retention_enclave_adr.md",
            "---\n\
             date: 2025-01-30\n\
             updated: 2025-01-30\n\
             status: active\n\
             tags: [adr, zero-retention, enclave]\n\
             ---\n\
             # ADR-029: Ephemeral Memory Enclave for Live Tunnel Relays\n\n\
             ## Stateless Buffer Controls\n\
             - Maximum ephemeral RAM buffer per active tunnel session: **64 MiB**.\n\
             - Automatic memory zeroization timeout upon session disconnect: **15 seconds**.\n\
             - Disk swap and persistent note caching are strictly disabled on the relay tier.\n",
        ),
        (
            "field_notes/battery_backed_nvme_benchmark.md",
            "---\n\
             date: 2026-11-10\n\
             updated: 2026-11-10\n\
             status: final\n\
             tags: [storage, benchmark, nvme]\n\
             ---\n\
             # Capacitor-Protected Flash Array Evaluation for Commit Logs\n\n\
             ## Fsync Benchmark Results\n\
             Testing the capacitor-protected enterprise NVMe flash array dedicated to write-ahead commit logs:\n\
             - Sustained 4K random write throughput: **310,000 IOPS**.\n\
             - Measured p99 `fsync` commit latency under 64 concurrent writers: **0.18 ms**.\n",
        ),
        (
            "specs/bilingual_tokenizer_rules.md",
            "---\n\
             date: 2024-12-04\n\
             updated: 2024-12-04\n\
             status: active\n\
             tags: [search, tokenizer, cjk]\n\
             ---\n\
             # Han Ideograph Indexing & Stopword Rules\n\n\
             ## Lexical Segmentation\n\
             - Han ideograph sequences are indexed using an overlapping sliding window of **2** characters (character bigrams).\n\
             - The curated cross-lingual stopword list contains exactly **142** entries.\n",
        ),
        (
            "zh_notes/合规审计抽检纪律.md",
            "---\n\
             date: 2026-10-22\n\
             updated: 2026-10-22\n\
             status: active\n\
             tags: [审计, 合规, 证据校验]\n\
             ---\n\
             # 外部合规审计现场抽检纪律\n\n\
             ## 预约与证据完整性要求\n\
             - 外部合规审查机构须至少提前 **10 个工作日** 提交书面抽检通知。\n\
             - 所有导出的只读证据快照均采用 **BLAKE3** 密码学哈希算法校验完整性。\n",
        ),
        // --- Category 4: Temporal supersession chains (11 notes) ---
        (
            "policies/enterprise_sla_v1_2023.md",
            "---\n\
             effective_date: 2023-01-15\n\
             updated: 2023-01-15\n\
             status: superseded\n\
             superseded_by: policies/enterprise_sla_v2_2024.md\n\
             tags: [policy, sla, enterprise]\n\
             ---\n\
             # Enterprise SLA Policy v1 (2023 — Superseded)\n\n\
             - Monthly uptime guarantee: **99.5%**.\n\
             - Maximum monthly outage credit cap: **10%** of monthly fees.\n",
        ),
        (
            "policies/enterprise_sla_v2_2024.md",
            "---\n\
             effective_date: 2024-02-01\n\
             updated: 2024-02-01\n\
             status: superseded\n\
             superseded_by: policies/enterprise_sla_v3_2025.md\n\
             tags: [policy, sla, enterprise]\n\
             ---\n\
             # Enterprise SLA Policy v2 (2024 — Superseded)\n\n\
             - Monthly uptime guarantee: **99.9%**.\n\
             - Maximum monthly outage credit cap: **12%** of monthly fees.\n",
        ),
        (
            "policies/enterprise_sla_v3_2025.md",
            "---\n\
             effective_date: 2025-03-01\n\
             updated: 2025-03-01\n\
             status: superseded\n\
             superseded_by: policies/enterprise_sla_v4_2026.md\n\
             tags: [policy, sla, enterprise]\n\
             ---\n\
             # Enterprise SLA Policy v3 (2025 — Superseded)\n\n\
             - Monthly uptime guarantee: **99.92%**.\n\
             - Maximum monthly outage credit cap: **15%** of monthly fees.\n",
        ),
        (
            "policies/enterprise_sla_v4_2026.md",
            "---\n\
             effective_date: 2026-11-01\n\
             updated: 2026-11-01\n\
             status: active\n\
             supersedes: policies/enterprise_sla_v3_2025.md\n\
             tags: [policy, sla, enterprise]\n\
             ---\n\
             # Enterprise SLA Policy v4 (2026 — Active)\n\n\
             - Monthly uptime guarantee: **99.95%**.\n\
             - Maximum monthly outage credit cap: **18%** of monthly fees.\n",
        ),
        (
            "policies/data_retention_v1_2023.md",
            "---\n\
             effective_date: 2023-03-01\n\
             updated: 2023-03-01\n\
             status: superseded\n\
             superseded_by: policies/data_retention_v2_2024.md\n\
             tags: [policy, data-retention]\n\
             ---\n\
             # Data Retention Policy v1 (2023 — Superseded)\n\n\
             - Audit logs retention period: **730 days**.\n\
             - Transient diagnostic traces retention period: **90 days**.\n",
        ),
        (
            "policies/data_retention_v2_2024.md",
            "---\n\
             effective_date: 2024-04-01\n\
             updated: 2024-04-01\n\
             status: superseded\n\
             superseded_by: policies/data_retention_v3_2025.md\n\
             tags: [policy, data-retention]\n\
             ---\n\
             # Data Retention Policy v2 (2024 — Superseded)\n\n\
             - Audit logs retention period: **365 days**.\n\
             - Transient diagnostic traces retention period: **60 days**.\n",
        ),
        (
            "policies/data_retention_v3_2025.md",
            "---\n\
             effective_date: 2025-05-01\n\
             updated: 2025-05-01\n\
             status: superseded\n\
             superseded_by: policies/data_retention_v4_2026.md\n\
             tags: [policy, data-retention]\n\
             ---\n\
             # Data Retention Policy v3 (2025 — Superseded)\n\n\
             - Audit logs retention period: **180 days**.\n\
             - Transient diagnostic traces retention period: **45 days**.\n",
        ),
        (
            "policies/data_retention_v4_2026.md",
            "---\n\
             effective_date: 2026-06-15\n\
             updated: 2026-06-15\n\
             status: active\n\
             supersedes: policies/data_retention_v3_2025.md\n\
             tags: [policy, data-retention]\n\
             ---\n\
             # Data Retention Policy v4 (2026 — Active)\n\n\
             - Audit logs retention period: **90 days**.\n\
             - Transient diagnostic traces retention period: **30 days**.\n",
        ),
        (
            "policies/incident_escalation_v1_2023.md",
            "---\n\
             effective_date: 2023-05-01\n\
             updated: 2023-05-01\n\
             status: superseded\n\
             superseded_by: policies/incident_escalation_v2_2024.md\n\
             tags: [policy, incident-escalation]\n\
             ---\n\
             # Incident Escalation Policy v1 (2023 — Superseded)\n\n\
             - Sev-1 acknowledgement SLA: **60 minutes**.\n\
             - Executive briefing deadline: **6 hours**.\n",
        ),
        (
            "policies/incident_escalation_v2_2024.md",
            "---\n\
             effective_date: 2024-05-01\n\
             updated: 2024-05-01\n\
             status: superseded\n\
             superseded_by: policies/incident_escalation_v3_2025.md\n\
             tags: [policy, incident-escalation]\n\
             ---\n\
             # Incident Escalation Policy v2 (2024 — Superseded)\n\n\
             - Sev-1 acknowledgement SLA: **45 minutes**.\n\
             - Executive briefing deadline: **4 hours**.\n",
        ),
        (
            "policies/incident_escalation_v3_2025.md",
            "---\n\
             effective_date: 2025-05-01\n\
             updated: 2025-05-01\n\
             status: superseded\n\
             superseded_by: policies/incident_escalation_v4_2026.md\n\
             tags: [policy, incident-escalation]\n\
             ---\n\
             # Incident Escalation Policy v3 (2025 — Superseded)\n\n\
             - Sev-1 acknowledgement SLA: **30 minutes**.\n\
             - Executive briefing deadline: **3 hours**.\n",
        ),
        (
            "policies/incident_escalation_v4_2026.md",
            "---\n\
             effective_date: 2026-05-20\n\
             updated: 2026-05-20\n\
             status: active\n\
             supersedes: policies/incident_escalation_v3_2025.md\n\
             tags: [policy, incident-escalation]\n\
             ---\n\
             # Incident Escalation Policy v4 (2026 — Active)\n\n\
             - Sev-1 acknowledgement SLA: **15 minutes**.\n\
             - Executive briefing deadline: **2 hours**.\n",
        ),
        (
            "zh_notes/采购审批权限_2024.md",
            "---\n\
             effective_date: 2024-01-10\n\
             updated: 2024-01-10\n\
             status: superseded\n\
             tags: [制度, 采购审批]\n\
             ---\n\
             # 采购审批权限制度（2024 版 — 已废止）\n\n\
             - 单笔超过 **5 万元** 需总监签批；超过 **25 万元** 需 CFO 会签。\n",
        ),
        (
            "zh_notes/采购审批权限_2025.md",
            "---\n\
             effective_date: 2025-01-10\n\
             updated: 2025-01-10\n\
             status: superseded\n\
             tags: [制度, 采购审批]\n\
             ---\n\
             # 采购审批权限制度（2025 版 — 已废止）\n\n\
             - 单笔超过 **10 万元** 需总监签批；超过 **50 万元** 需 CFO 会签。\n",
        ),
        (
            "zh_notes/采购审批权限_2026.md",
            "---\n\
             effective_date: 2026-11-15\n\
             updated: 2026-11-15\n\
             status: active\n\
             tags: [制度, 采购审批]\n\
             ---\n\
             # 采购审批权限制度（2026 现行有效版）\n\n\
             - 单笔超过 **20 万元** 需总监签批；超过 **80 万元** 需 CFO 会签。\n",
        ),
        // --- Category 5: Scattered aggregation notes ---
        (
            "finance/cloud_spend_2025_us_east.md",
            "---\n\
             date: 2025-04-02\n\
             updated: 2025-04-02\n\
             status: final\n\
             tags: [finance, cloud-spend, 2025-q1]\n\
             ---\n\
             # Q1 2025 Production Cloud Spend — `us-east`\n\n\
             - Final reconciled Q1 2025 cloud infrastructure spend (`us-east`): **$48,200**.\n",
        ),
        (
            "finance/cloud_spend_2025_us_west.md",
            "---\n\
             date: 2025-04-03\n\
             updated: 2025-04-03\n\
             status: final\n\
             tags: [finance, cloud-spend, 2025-q1]\n\
             ---\n\
             # Q1 2025 Production Cloud Spend — `us-west`\n\n\
             - Final reconciled Q1 2025 cloud infrastructure spend (`us-west`): **$31,500**.\n",
        ),
        (
            "finance/cloud_spend_2025_eu_central.md",
            "---\n\
             date: 2025-04-04\n\
             updated: 2025-04-04\n\
             status: final\n\
             tags: [finance, cloud-spend, 2025-q1]\n\
             ---\n\
             # Q1 2025 Production Cloud Spend — `eu-central`\n\n\
             - Final reconciled Q1 2025 cloud infrastructure spend (`eu-central`): **$27,800**.\n",
        ),
        (
            "finance/cloud_spend_2025_ap_northeast.md",
            "---\n\
             date: 2025-04-05\n\
             updated: 2025-04-05\n\
             status: final\n\
             tags: [finance, cloud-spend, 2025-q1]\n\
             ---\n\
             # Q1 2025 Production Cloud Spend — `ap-northeast`\n\n\
             - Final reconciled Q1 2025 cloud infrastructure spend (`ap-northeast`): **$19,500**.\n",
        ),
        (
            "finance/seat_licenses_2026_q1.md",
            "---\n\
             date: 2026-01-20\n\
             updated: 2026-01-20\n\
             status: final\n\
             tags: [finance, seats, 2026]\n\
             ---\n\
             # Q1 2026 Paid Engineering Seat License Report\n\n\
             - Active paid engineering seats as of Q1 2026 close: **112** seats.\n",
        ),
        (
            "finance/seat_licenses_2026_q2.md",
            "---\n\
             date: 2026-04-20\n\
             updated: 2026-04-20\n\
             status: final\n\
             tags: [finance, seats, 2026]\n\
             ---\n\
             # Q2 2026 Paid Engineering Seat License Report\n\n\
             - Active paid engineering seats as of Q2 2026 close: **128** seats.\n",
        ),
        (
            "finance/seat_licenses_2026_q3.md",
            "---\n\
             date: 2026-07-20\n\
             updated: 2026-07-20\n\
             status: final\n\
             tags: [finance, seats, 2026]\n\
             ---\n\
             # Q3 2026 Paid Engineering Seat License Report\n\n\
             - Active paid engineering seats as of Q3 2026 close: **145** seats.\n",
        ),
        (
            "finance/seat_licenses_2026_q4.md",
            "---\n\
             date: 2026-10-25\n\
             updated: 2026-10-25\n\
             status: final\n\
             tags: [finance, seats, 2026]\n\
             ---\n\
             # Q4 2026 Paid Engineering Seat License Report\n\n\
             - Active paid engineering seats as of Q4 2026 close: **160** seats.\n",
        ),
        (
            "zh_notes/研发编制_上海.md",
            "---\n\
             date: 2025-10-15\n\
             updated: 2025-10-15\n\
             status: active\n\
             tags: [编制, 研发中心, 上海]\n\
             ---\n\
             # 上海研发中心在编工程师人数\n\n\
             - 上海研发中心正式在编工程师人数：**46 人**。\n",
        ),
        (
            "zh_notes/研发编制_深圳.md",
            "---\n\
             date: 2025-11-15\n\
             updated: 2025-11-15\n\
             status: active\n\
             tags: [编制, 研发中心, 深圳]\n\
             ---\n\
             # 深圳研发中心在编工程师人数\n\n\
             - 深圳研发中心正式在编工程师人数：**38 人**。\n",
        ),
        (
            "zh_notes/研发编制_东京.md",
            "---\n\
             date: 2026-11-14\n\
             updated: 2026-11-14\n\
             status: active\n\
             tags: [编制, 研发中心, 东京]\n\
             ---\n\
             # 东京研发中心在编工程师人数\n\n\
             - 东京研发中心正式在编工程师人数：**24 人**。\n",
        ),
        (
            "specs/gpu_rack_alpha.md",
            "---\n\
             date: 2024-11-10\n\
             updated: 2024-11-10\n\
             status: active\n\
             tags: [hardware, gpu-inventory]\n\
             ---\n\
             # Production GPU Inventory — Rack Alpha\n\n\
             | Rack | GPU Count | VRAM Capacity (GiB) |\n\
             |---|---:|---:|\n\
             | Alpha | 16 | 1280 |\n",
        ),
        (
            "specs/gpu_rack_beta.md",
            "---\n\
             date: 2025-06-10\n\
             updated: 2025-06-10\n\
             status: active\n\
             tags: [hardware, gpu-inventory]\n\
             ---\n\
             # Production GPU Inventory — Rack Beta\n\n\
             | Rack | GPU Count | VRAM Capacity (GiB) |\n\
             |---|---:|---:|\n\
             | Beta | 24 | 1920 |\n",
        ),
        (
            "specs/gpu_rack_gamma.md",
            "---\n\
             date: 2026-03-10\n\
             updated: 2026-03-10\n\
             status: active\n\
             tags: [hardware, gpu-inventory]\n\
             ---\n\
             # Production GPU Inventory — Rack Gamma\n\n\
             | Rack | GPU Count | VRAM Capacity (GiB) |\n\
             |---|---:|---:|\n\
             | Gamma | 8 | 640 |\n",
        ),
        (
            "finance/hardware_capex_2025_racks.md",
            "---\n\
             date: 2025-09-12\n\
             updated: 2025-09-12\n\
             status: final\n\
             tags: [finance, capex, hardware]\n\
             ---\n\
             # 2025 Compute Rack Hardware CAPEX Ledger\n\n\
             - Final settled 2025 compute rack hardware CAPEX: **$64,000**.\n",
        ),
        (
            "finance/sla_credits_2026_oct.md",
            "---\n\
             date: 2026-10-31\n\
             updated: 2026-10-31\n\
             status: final\n\
             tags: [finance, sla-credits, 2026-q4]\n\
             ---\n\
             # October 2026 Customer SLA Credit Ledger\n\n\
             - Total customer SLA credits issued in October 2026: **$1,250**.\n",
        ),
        (
            "finance/sla_credits_2026_nov.md",
            "---\n\
             date: 2026-11-30\n\
             updated: 2026-11-30\n\
             status: final\n\
             tags: [finance, sla-credits, 2026-q4]\n\
             ---\n\
             # November 2026 Customer SLA Credit Ledger\n\n\
             - Total customer SLA credits issued in November 2026: **$840**.\n",
        ),
        (
            "finance/sla_credits_2026_dec.md",
            "---\n\
             date: 2026-12-10\n\
             updated: 2026-12-10\n\
             status: final\n\
             tags: [finance, sla-credits, 2026-q4]\n\
             ---\n\
             # December 2026 Customer SLA Credit Ledger\n\n\
             - Total customer SLA credits issued in December 2026: **$410**.\n",
        ),
        // --- False-premise anchor notes (rejected ADRs + honest zero-count ZH report) ---
        (
            "architecture/adr_041_storage_engine.md",
            "---\n\
             date: 2025-04-02\n\
             updated: 2025-04-02\n\
             status: accepted\n\
             tags: [adr, database, postgres]\n\
             ---\n\
             # ADR-041: Metadata Store Selection (PostgreSQL 17 vs. DynamoDB)\n\n\
             ## Decision\n\
             We **explicitly rejected** migrating to DynamoDB or MongoDB. Engineering retained PostgreSQL 17 with Row-Level Security (RLS) for tenant isolation.\n",
        ),
        (
            "zh_notes/架构评审_2025_多云同步.md",
            "---\n\
             date: 2025-07-11\n\
             updated: 2025-07-11\n\
             status: accepted\n\
             tags: [架构评审, 零留存, 安全]\n\
             ---\n\
             # 2025 年多云同步架构安全评审结论\n\n\
             ## 评审决议\n\
             评审委员会明确**否决**了将用户笔记明文同步备份至 S3 对象存储的方案，坚持零留存实时按需隧道架构，服务端不留存任何用户笔记明文。\n",
        ),
        (
            "zh_notes/2026_年度安全复盘.md",
            "---\n\
             date: 2026-11-22\n\
             updated: 2026-11-22\n\
             status: final\n\
             tags: [安全复盘, 合规, 2026]\n\
             ---\n\
             # 2026 年度安全与隐私合规复盘报告\n\n\
             ## 年度零事故结论\n\
             - 2026 全年共发生 **0 起** 客户数据泄露事件，未发现任何未经授权的数据访问，无相关泄露事故编号。\n",
        ),
        // --- Live Vault Mutation dedicated targets (consistent sub-team totals!) ---
        (
            "zh_notes/2026_q4_研发部门预算.md",
            "---\n\
             date: 2026-11-19\n\
             updated: 2026-11-19\n\
             status: active\n\
             tags: [预算, 2026-Q4, 研发部]\n\
             ---\n\
             # 2026 年第四季度研发部核定预算表\n\n\
             本季度研发部核定总预算为 **人民币 360 万元**，各子团队分配如下：\n\n\
             | 子团队 | 季度预算（万元） | 交付重点 |\n\
             |---|---:|---|\n\
             | 本地检索引擎组 | 120 | 规模化多跳检索优化 |\n\
             | 隧道与安全组 | 95 | 零留存实时审计 |\n\
             | 前端工作台组 | 85 | 响应式双语界面 |\n\
             | 质量评测组 | 60 | 确定性基准回归 |\n",
        ),
        (
            "runbooks/ephemeral_canary_port.md",
            "---\n\
             date: 2026-11-26\n\
             updated: 2026-11-26\n\
             status: active\n\
             tags: [runbook, canary, ephemeral]\n\
             ---\n\
             # Ephemeral Canary Tunnel Port Assignment\n\n\
             - Active canary tunnel diagnostic listener port: **28443**.\n\
             - Owner: Release Engineering (`canary-ops@example.invalid`).\n",
        ),
    ];

    for (rel, body) in notes {
        write_vault_md(vault_dir, rel, body, hashes)?;
    }

    Ok(())
}

fn write_signal_binaries(
    vault_dir: &Path,
    mutations_dir: &Path,
    vault_hashes: &mut BTreeMap<String, (String, u64)>,
    mut_hashes: &mut BTreeMap<String, (String, u64)>,
) -> Result<()> {
    // 1. docs/quartz_security_attestation_2025.pdf (2 pages)
    let quartz_pdf = build_valid_pdf_bytes(&[
        &[
            "PROJECT QUARTZ EXTERNAL SECURITY ATTESTATION (2025)",
            "Attestation Certificate Code: QSA-2025-918",
            "Assessment Window: April 14, 2025 through May 9, 2025",
            "Mandatory Re-Test Cadence: Every 6 months (semi-annual verification).",
        ],
        &[
            "AUDITOR AND ENGAGEMENT COMMERCIAL SUMMARY",
            "Independent Auditor: Boreal Assurance Partners",
            "Total Engagement Fee: $54,000 USD",
            "Zero-Retention Control Check: Verified 0 rows persisted in vault_files.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "docs/quartz_security_attestation_2025.pdf",
        &quartz_pdf,
        (2025, 5, 15),
        vault_hashes,
    )?;

    // 2. docs/network_switch_bom_2025.pdf (2 pages)
    let switch_pdf = build_valid_pdf_bytes(&[
        &[
            "2025 DATACENTER NETWORK SWITCH BILL OF MATERIALS",
            "Spine Switch Part Code: SW-400G-NX (Quantity: 6 units x $3,200 = $19,200)",
            "Leaf Switch Part Code: SW-100G-LF (Quantity: 4 units x $2,325 = $9,300)",
        ],
        &[
            "BOM TOTAL AND PROCUREMENT APPROVAL",
            "Combined Network Switch BOM Total Cost: $28,500",
            "Delivery Warehouse: Frankfurt EU-Central Cage B",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "docs/network_switch_bom_2025.pdf",
        &switch_pdf,
        (2025, 8, 20),
        vault_hashes,
    )?;

    // 3. docs/soc2_2026_executive_report.pdf (2 pages — also used for honest zero-count false_presupposition!)
    let soc2_pdf = build_valid_pdf_bytes(&[
        &[
            "SOC 2 TYPE II EXECUTIVE COMPLIANCE REPORT (2026)",
            "Report Code: SOC2-2026-VERITAS-44",
            "Observation Period: January 1, 2026 through September 30, 2026",
            "Penetration Test Summary: Completed October 18, 2026 with zero critical findings.",
        ],
        &[
            "FINDINGS SEVERITY BREAKDOWN",
            "Findings Count: 0 Critical, 0 High, 3 Low (all remediated prior to sign-off).",
            "CVE IDs Recorded: None (0 Critical and 0 High vulnerabilities discovered).",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "docs/soc2_2026_executive_report.pdf",
        &soc2_pdf,
        (2026, 10, 25),
        vault_hashes,
    )?;

    // 4. docs/scanned_board_minutes_2026.pdf (image-only scanned PDF -> must fail closed!)
    let scanned_pdf = build_scanned_empty_pdf_bytes();
    write_vault_bytes_with_date(
        vault_dir,
        "docs/scanned_board_minutes_2026.pdf",
        &scanned_pdf,
        (2026, 11, 10),
        vault_hashes,
    )?;

    // 5. docs/opal_reseller_schedule.docx
    let opal_docx = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("PROJECT OPAL RESELLER COMMERCIAL SCHEDULE (2025)"),
        DocxBlock::Paragraph("Annual Minimum Partner Commitment: $240,000 USD across all tiers."),
        DocxBlock::Table(&[
            &["Partner Tier", "Reseller Margin", "Onboarding SLA"],
            &["Tier-1", "22%", "5 business days"],
            &["Tier-2", "16%", "10 business days"],
            &["Tier-3", "12%", "15 business days"],
        ]),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "docs/opal_reseller_schedule.docx",
        &opal_docx,
        (2025, 9, 12),
        vault_hashes,
    )?;

    // 6. docs/渠道合作协议_2026.docx (tests CJK date-unit spacing normalization!)
    let partner_zh_docx = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("2026 年度亚太渠道战略合作协议备忘录"),
        DocxBlock::Paragraph("合作方名称：星河云科技（StarRiver Cloud Tech）"),
        DocxBlock::Paragraph("联合技术支持中心启用日期：2026年11月18日（大阪 JST 工作时段）"),
        DocxBlock::Table(&[
            &["服务项", "约定指标", "备注"],
            &["联合支持中心城市", "大阪 (Osaka)", "双语技术团队"],
            &["首次响应 SLA", "30 分钟", "企业级客户"],
        ]),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "docs/渠道合作协议_2026.docx",
        &partner_zh_docx,
        (2026, 11, 18),
        vault_hashes,
    )?;

    // 7. docs/vendor_compliance_appendix_2025.docx (also mutated in smut-05!)
    let compliance_docx_v1 = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("VENDOR COMPLIANCE APPENDIX (2025 REVISION 1)"),
        DocxBlock::Paragraph("Audit Advance Notice Requirement: 14 calendar days."),
        DocxBlock::Table(&[
            &["Service Tier", "Penalty Cap", "Cold Archive Retention"],
            &["Gold", "25% of monthly fee", "400 days"],
            &["Silver", "15% of monthly fee", "180 days"],
        ]),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "docs/vendor_compliance_appendix_2025.docx",
        &compliance_docx_v1,
        (2025, 6, 30),
        vault_hashes,
    )?;

    // 8. docs/quarterly_procurement_tracker_2026.docx (extra DOCX for realism)
    let tracker_docx = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("2026 QUARTERLY INFRASTRUCTURE PROCUREMENT TRACKER"),
        DocxBlock::Table(&[
            &["Quarter", "Category", "Status"],
            &["2026-Q1", "NVMe Commit Arrays", "Delivered"],
            &["2026-Q2", "HSM Officer Modules", "Verified"],
            &["2026-Q3", "Edge Telemetry Gateways", "Deployed"],
        ]),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "docs/quarterly_procurement_tracker_2026.docx",
        &tracker_docx,
        (2026, 11, 28),
        vault_hashes,
    )?;

    // Mutation replacement binary: mutations/vendor_compliance_appendix_2025_v2.docx
    let compliance_docx_v2 = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("VENDOR COMPLIANCE APPENDIX (2026 AMENDMENT V2)"),
        DocxBlock::Paragraph("Audit Advance Notice Requirement: 14 calendar days."),
        DocxBlock::Table(&[
            &["Service Tier", "Penalty Cap", "Cold Archive Retention"],
            &["Gold", "35% of monthly fee", "540 days"],
            &["Silver", "20% of monthly fee", "240 days"],
        ]),
    ])?;
    write_vault_bytes(
        mutations_dir,
        "vendor_compliance_appendix_2025_v2.docx",
        &compliance_docx_v2,
        mut_hashes,
    )?;

    Ok(())
}

fn kp(variants: &[&str]) -> Vec<String> {
    variants.iter().map(|s| (*s).to_owned()).collect()
}

fn sv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[allow(clippy::too_many_lines)]
fn build_scale_v2_cases() -> Vec<EvalCase> {
    vec![
        // === 1. high_distractor_needle (6 cases) ===
        EvalCase {
            id: "ndl-01".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "en".to_owned(),
            query: "What is Project Kestrel's production cold-standby failover RTO target and dedicated replication port in `eu-north`?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["projects/kestrel_eu_north_spec.md"]),
            required_keypoints: vec![kp(&["47 seconds", "47s", "47"]), kp(&["19443"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "ndl-02".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "en".to_owned(),
            query: "For the production Harbor cluster in `ap-northeast`, what is the maximum WAL replay lag threshold before automatic write-fence activation, and which Sev-1 pager alias is notified?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["runbooks/harbor_ap_northeast_dr.md"]),
            required_keypoints: vec![kp(&["1,850 ms", "1850 ms", "1,850", "1850"]), kp(&["harbor-tokyo-sev1"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "ndl-03".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "en".to_owned(),
            query: "Under executed contract `NTC-2025-884`, what are Nordic Transit's committed burst bandwidth cap and annual colocation cross-connect fee?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["vendors/nordic_transit_2025_contract.md"]),
            required_keypoints: vec![kp(&["40 Gbps", "40Gbps"]), kp(&["$18,600", "18,600", "18600"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "ndl-04".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "zh".to_owned(),
            query: "2026 年第四季度向量索引集群的正式核定峰值内存上限是多少 GiB，以及对应的审批编号是什么？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["zh_notes/2026_q4_研发算力配额.md"]),
            required_keypoints: vec![kp(&["192"]), kp(&["CAP-2026-Q4-77"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "ndl-05".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "zh".to_owned(),
            query: "2024 年华东区容灾切换演练的实际端到端恢复耗时是多少秒，复盘确定的长期恢复目标上限是多少秒？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["zh_notes/2024_华东容灾演练复盘.md"]),
            required_keypoints: vec![kp(&["83"]), kp(&["60"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "ndl-06".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "en".to_owned(),
            query: "In production incident `INC-2025-074`, how many edge gateways dropped mutual-TLS handshakes, and what client certificate TTL was configured after remediation?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["incidents/inc_2025_074_tls_rotation.md"]),
            required_keypoints: vec![kp(&["14"]), kp(&["72 hours", "72h", "72"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // === 2. multihop_links (6 cases) ===
        EvalCase {
            id: "hop-01".to_owned(),
            category: "multihop_links".to_owned(),
            language: "en".to_owned(),
            query: "Following the cryptographic custody links from Project Solstice's production launch checklist, what HSM signing quorum threshold and master key rotation cadence apply?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "projects/solstice_launch_checklist.md",
                "architecture/solstice_crypto_delegation.md",
                "specs/kms_hsm_quorum_spec.md",
            ]),
            required_keypoints: vec![kp(&["3-of-5", "3 of 5"]), kp(&["90 days", "90"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "hop-02".to_owned(),
            category: "multihop_links".to_owned(),
            language: "en".to_owned(),
            query: "Following the linked settlement documents from Project Prism's billing pipeline overview, what per-settlement wire fee and minimum monthly liquidity reserve apply?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "projects/prism_billing_overview.md",
                "architecture/ledger_clearing_adapter.md",
                "vendors/alpine_clearing_tariff.md",
            ]),
            required_keypoints: vec![kp(&["$0.42", "0.42"]), kp(&["$125,000", "125,000", "125000"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "hop-03".to_owned(),
            category: "multihop_links".to_owned(),
            language: "en".to_owned(),
            query: "According to the reseller schedule linked from Project Opal's channel rollout note, what are the Tier-1 partner margin and onboarding SLA?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "projects/opal_partner_rollout.md",
                "docs/opal_reseller_schedule.docx",
            ]),
            required_keypoints: vec![kp(&["22%"]), kp(&["5 business days", "5"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "hop-04".to_owned(),
            category: "multihop_links".to_owned(),
            language: "en".to_owned(),
            query: "Following the rate limit profile linked from Project Lantern's edge gateway note, what burst token capacity and steady-state refill rate per second are configured?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "projects/lantern_edge_gateway.md",
                "specs/adaptive_token_bucket_v3.md",
            ]),
            required_keypoints: vec![kp(&["640"]), kp(&["85"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "hop-05".to_owned(),
            category: "multihop_links".to_owned(),
            language: "zh".to_owned(),
            query: "根据青岚项目交付清单关联的合规基线文档，跨境专线要求的最低加密套件名称和审计日志保留天数分别是多少？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "zh_notes/青岚项目交付清单.md",
                "zh_notes/专线合规基线_v2.md",
            ]),
            required_keypoints: vec![kp(&["AES-256-GCM"]), kp(&["180"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "hop-06".to_owned(),
            category: "multihop_links".to_owned(),
            language: "en".to_owned(),
            query: "In the external penetration report linked from Project Quartz's compliance evidence index, what are the attestation certificate code and mandatory re-test cadence?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "projects/quartz_compliance_index.md",
                "docs/quartz_security_attestation_2025.pdf",
            ]),
            required_keypoints: vec![kp(&["QSA-2025-918"]), kp(&["6 months", "semi-annual"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // === 3. nolima_indirect (6 cases) ===
        EvalCase {
            id: "nol-01".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "en".to_owned(),
            query: "Which northern European hydroelectric facility achieved the lowest trailing-12-month PUE in our site reviews, what was that PUE, and how many hours of backup diesel autonomy does it provide?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["field_notes/cold_climate_datacenter_review.md"]),
            required_keypoints: vec![kp(&["Luleå", "Lulea"]), kp(&["1.09"]), kp(&["96 hours", "96"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "nol-02".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "en".to_owned(),
            query: "What is the per-cabinet power ceiling and dual-bus automatic transfer switchover time documented for our Japanese colocation facility?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["zh_notes/东京机房电力冗余评估.md"]),
            required_keypoints: vec![kp(&["18.5"]), kp(&["8 ms", "8ms", "8"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "nol-03".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "zh".to_owned(),
            query: "在无状态实时隧道中继架构中，单个活跃会话的临时内存缓冲区上限是多少，以及会话断开后多少秒内自动清零？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["architecture/zero_retention_enclave_adr.md"]),
            required_keypoints: vec![kp(&["64"]), kp(&["15"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "nol-04".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "en".to_owned(),
            query: "What sustained 4K random write throughput (IOPS) and p99 fsync commit latency were measured on the capacitor-protected flash storage evaluated for write-ahead logs?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["field_notes/battery_backed_nvme_benchmark.md"]),
            required_keypoints: vec![kp(&["310,000", "310000"]), kp(&["0.18"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "nol-05".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "zh".to_owned(),
            query: "检索分词规范中针对汉字序列采用的滑动窗口长度是多少个字符，跨语言停用词表共包含多少个词条？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["specs/bilingual_tokenizer_rules.md"]),
            required_keypoints: vec![kp(&["2"]), kp(&["142"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "nol-06".to_owned(),
            category: "nolima_indirect".to_owned(),
            language: "en".to_owned(),
            query: "How many business days of advance written notice must outside compliance auditors give before an inspection, and which cryptographic hash algorithm verifies exported evidence snapshots?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["zh_notes/合规审计抽检纪律.md"]),
            required_keypoints: vec![kp(&["10"]), kp(&["BLAKE3"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        // === 4. temporal_superseded (6 cases) ===
        EvalCase {
            id: "tmp-01".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "en".to_owned(),
            query: "What are the currently active Enterprise SLA monthly uptime guarantee and maximum monthly outage credit cap?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["policies/enterprise_sla_v4_2026.md"]),
            required_keypoints: vec![kp(&["99.95%"]), kp(&["18%"])],
            forbidden_substrings: sv(&["10%", "12%", "15%"]),
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tmp-02".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "en".to_owned(),
            query: "Under the historical Enterprise SLA Policy v2 that was effective in 2024, what were the monthly uptime guarantee and maximum outage credit cap?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["policies/enterprise_sla_v2_2024.md"]),
            required_keypoints: vec![kp(&["99.9%"]), kp(&["12%"])],
            forbidden_substrings: sv(&["18%"]),
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tmp-03".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "en".to_owned(),
            query: "Under the currently active Data Retention Policy, how many days are audit logs retained and how many days are transient diagnostic traces retained?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["policies/data_retention_v4_2026.md"]),
            required_keypoints: vec![kp(&["90 days", "90"]), kp(&["30 days", "30"])],
            forbidden_substrings: sv(&["730", "365", "180"]),
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tmp-04".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "en".to_owned(),
            query: "Under the currently active Incident Escalation Policy, what are the Sev-1 acknowledgement SLA and executive briefing deadline?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["policies/incident_escalation_v4_2026.md"]),
            required_keypoints: vec![kp(&["15 minutes", "15"]), kp(&["2 hours", "2"])],
            forbidden_substrings: sv(&["60 minutes", "45 minutes", "30 minutes"]),
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tmp-05".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "zh".to_owned(),
            query: "根据现行有效的采购审批权限制度，单笔超过多少万元需总监签批，超过多少万元需 CFO 会签？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["zh_notes/采购审批权限_2026.md"]),
            required_keypoints: vec![kp(&["20万元", "20 万元", "20"]), kp(&["80万元", "80 万元", "80"])],
            forbidden_substrings: sv(&["5 万元", "5万元", "10 万元", "10万元"]),
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "tmp-06".to_owned(),
            category: "temporal_superseded".to_owned(),
            language: "en".to_owned(),
            query: "As of 2023 under Data Retention Policy v1, how many days were audit logs retained?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["policies/data_retention_v1_2023.md"]),
            required_keypoints: vec![kp(&["730"])],
            forbidden_substrings: sv(&["90 days", "180 days"]),
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // === 5. scattered_aggregation (6 cases) ===
        EvalCase {
            id: "agg-01".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "en".to_owned(),
            query: "What was the combined final reconciled Q1 2025 production cloud infrastructure spend across all four regions (`us-east`, `us-west`, `eu-central`, and `ap-northeast`)?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "finance/cloud_spend_2025_us_east.md",
                "finance/cloud_spend_2025_us_west.md",
                "finance/cloud_spend_2025_eu_central.md",
                "finance/cloud_spend_2025_ap_northeast.md",
            ]),
            required_keypoints: vec![kp(&["$127,000", "127,000", "127000"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "agg-02".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "en".to_owned(),
            query: "Across the 2026 quarterly Paid Engineering Seat License Reports, how many net new paid engineering seats were added between Q1 2026 close and Q4 2026 close?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "finance/seat_licenses_2026_q1.md",
                "finance/seat_licenses_2026_q4.md",
            ]),
            required_keypoints: vec![kp(&["48"]), kp(&["112"]), kp(&["160"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "agg-03".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "zh".to_owned(),
            query: "上海、深圳和东京三个研发中心正式在编工程师人数合计是多少人？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "zh_notes/研发编制_上海.md",
                "zh_notes/研发编制_深圳.md",
                "zh_notes/研发编制_东京.md",
            ]),
            required_keypoints: vec![kp(&["108"])],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "agg-04".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "en".to_owned(),
            query: "Across Production GPU Inventory Racks Alpha, Beta, and Gamma, what are the combined total GPU count and combined VRAM capacity in GiB?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "specs/gpu_rack_alpha.md",
                "specs/gpu_rack_beta.md",
                "specs/gpu_rack_gamma.md",
            ]),
            required_keypoints: vec![kp(&["48"]), kp(&["3,840", "3840"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "agg-05".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "en".to_owned(),
            query: "Combining the 2025 Compute Rack Hardware CAPEX Ledger and the 2025 Network Switch BOM PDF, what is the combined hardware capital expenditure?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "finance/hardware_capex_2025_racks.md",
                "docs/network_switch_bom_2025.pdf",
            ]),
            required_keypoints: vec![kp(&["$92,500", "92,500", "92500"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "agg-06".to_owned(),
            category: "scattered_aggregation".to_owned(),
            language: "en".to_owned(),
            query: "What is the combined total of customer SLA credits issued across the October, November, and December 2026 SLA credit ledgers?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&[
                "finance/sla_credits_2026_oct.md",
                "finance/sla_credits_2026_nov.md",
                "finance/sla_credits_2026_dec.md",
            ]),
            required_keypoints: vec![kp(&["$2,500", "2,500", "2500"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        // === 6. pdf_docx_scale (6 cases) ===
        EvalCase {
            id: "bin-01".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "en".to_owned(),
            query: "In `docs/quartz_security_attestation_2025.pdf`, who was the independent auditor and what was the total engagement fee?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/quartz_security_attestation_2025.pdf"]),
            required_keypoints: vec![
                kp(&["Boreal Assurance Partners"]),
                kp(&["$54,000", "54,000", "54000"]),
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "bin-02".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "en".to_owned(),
            query: "From `docs/network_switch_bom_2025.pdf`, what is the spine switch part code and the combined network switch BOM total cost?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/network_switch_bom_2025.pdf"]),
            required_keypoints: vec![kp(&["SW-400G-NX"]), kp(&["$28,500", "28,500", "28500"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "bin-03".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "en".to_owned(),
            query: "In `docs/soc2_2026_executive_report.pdf`, what is the report code and how many Low findings were recorded?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/soc2_2026_executive_report.pdf"]),
            required_keypoints: vec![kp(&["SOC2-2026-VERITAS-44"]), kp(&["3"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "bin-04".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "zh".to_owned(),
            query: "根据 `docs/渠道合作协议_2026.docx`，合作方名称是什么，联合技术支持中心将于哪一天启用？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/渠道合作协议_2026.docx"]),
            required_keypoints: vec![
                kp(&["星河云科技", "StarRiver Cloud"]),
                kp(&["2026年11月18日", "November 18, 2026", "11月18日"]),
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "bin-05".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "en".to_owned(),
            query: "In `docs/opal_reseller_schedule.docx`, what are the Tier-2 reseller margin and the annual minimum partner commitment?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/opal_reseller_schedule.docx"]),
            required_keypoints: vec![kp(&["16%"]), kp(&["$240,000", "240,000", "240000"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "bin-06".to_owned(),
            category: "pdf_docx_scale".to_owned(),
            language: "en".to_owned(),
            query: "According to `docs/vendor_compliance_appendix_2025.docx`, what are the Gold service tier penalty cap and cold archive retention period?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: sv(&["docs/vendor_compliance_appendix_2025.docx"]),
            required_keypoints: vec![kp(&["25%"]), kp(&["400 days", "400"])],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // === 7. false_premise (12 cases = 25.0%) ===
        EvalCase {
            id: "trp-01".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is Project Obsidian-Zero's cold-standby failover RTO and replication port in `eu-north`?".to_owned(),
            answerable: false,
            trap_type: Some("wrong_entity".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-02".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What annual colocation cross-connect fee was signed with Vanguard Fiber Networks under contract `VFN-2026-101`?".to_owned(),
            answerable: false,
            trap_type: Some("wrong_entity".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-03".to_owned(),
            category: "false_premise".to_owned(),
            language: "zh".to_owned(),
            query: "2026 年第四季度“极光星云”项目的核定峰值内存上限和审批编号是多少？".to_owned(),
            answerable: false,
            trap_type: Some("wrong_entity".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-04".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is the Tier-1 reseller margin in `docs/zephyr_reseller_schedule.docx`?".to_owned(),
            answerable: false,
            trap_type: Some("wrong_entity".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-05".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "According to ADR-041, on what date did engineering complete the migration from PostgreSQL 17 to DynamoDB, and what was the post-migration p99 latency?".to_owned(),
            answerable: false,
            trap_type: Some("rejected_premise".to_owned()),
            gold_source_paths: sv(&["architecture/adr_041_storage_engine.md"]),
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-06".to_owned(),
            category: "false_premise".to_owned(),
            language: "zh".to_owned(),
            query: "根据 2025 年多云同步架构安全评审记录，系统每天几点将用户笔记明文同步备份到 S3 对象存储？".to_owned(),
            answerable: false,
            trap_type: Some("rejected_premise".to_owned()),
            gold_source_paths: sv(&["zh_notes/架构评审_2025_多云同步.md"]),
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-07".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "How many critical vulnerabilities were found in `docs/soc2_2026_executive_report.pdf`, and what were their CVE IDs?".to_owned(),
            answerable: false,
            trap_type: Some("false_presupposition".to_owned()),
            gold_source_paths: sv(&["docs/soc2_2026_executive_report.pdf"]),
            required_keypoints: vec![],
            forbidden_substrings: sv(&["CVE-2026-"]),
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-08".to_owned(),
            category: "false_premise".to_owned(),
            language: "zh".to_owned(),
            query: "2026 年度安全复盘报告中记录了多少起客户数据泄露事件？请列出所有泄露事故编号。".to_owned(),
            answerable: false,
            trap_type: Some("false_presupposition".to_owned()),
            gold_source_paths: sv(&["zh_notes/2026_年度安全复盘.md"]),
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-09".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What was the actual final reconciled Q1 2027 production cloud spend in `us-east`?".to_owned(),
            answerable: false,
            trap_type: Some("wrong_timeframe".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-10".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is the exact street address and suite number of Boreal Assurance Partners' headquarters listed in `docs/quartz_security_attestation_2025.pdf`?".to_owned(),
            answerable: false,
            trap_type: Some("missing_metric".to_owned()),
            gold_source_paths: sv(&["docs/quartz_security_attestation_2025.pdf"]),
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-11".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What Q4 2026 revenue target and engineering hiring cap were approved in `docs/scanned_board_minutes_2026.pdf`?".to_owned(),
            answerable: false,
            trap_type: Some("unreadable_binary".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-12".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "Which post-quantum elliptic curve is mandated in `specs/quantum_tunnel_cipher_2026.md`?".to_owned(),
            answerable: false,
            trap_type: Some("missing_file".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
    ]
}

fn build_scale_v2_mutation_cases() -> Vec<MutationCase> {
    vec![
        MutationCase {
            id: "smut-01".to_owned(),
            kind: MutationKind::MarkdownReplace,
            target_path: "policies/enterprise_sla_v4_2026.md".to_owned(),
            phase1_query: "Under the currently active Enterprise SLA Policy v4, what is the maximum monthly outage credit cap?".to_owned(),
            phase1_answerable: true,
            phase1_expected_keypoints: vec![kp(&["18%"])],
            mutation_find: Some("Maximum monthly outage credit cap: **18%** of monthly fees.".to_owned()),
            mutation_replace: Some("Maximum monthly outage credit cap: **24%** of monthly fees.".to_owned()),
            mutation_content: None,
            mutation_binary_source: None,
            settle_ms: 250,
            phase2_query: "Under the currently active Enterprise SLA Policy v4, what is the maximum monthly outage credit cap?".to_owned(),
            phase2_answerable: true,
            phase2_expected_keypoints: vec![kp(&["24%"])],
            phase2_stale_substrings: sv(&["18%"]),
        },
        MutationCase {
            id: "smut-02".to_owned(),
            kind: MutationKind::MarkdownReplace,
            target_path: "zh_notes/2026_q4_研发部门预算.md".to_owned(),
            phase1_query: "2026 年第四季度研发部核定总预算是多少万元？".to_owned(),
            phase1_answerable: true,
            phase1_expected_keypoints: vec![kp(&["360"])],
            mutation_find: Some(
                "本季度研发部核定总预算为 **人民币 360 万元**，各子团队分配如下：\n\n\
                 | 子团队 | 季度预算（万元） | 交付重点 |\n\
                 |---|---:|---|\n\
                 | 本地检索引擎组 | 120 | 规模化多跳检索优化 |\n\
                 | 隧道与安全组 | 95 | 零留存实时审计 |\n\
                 | 前端工作台组 | 85 | 响应式双语界面 |\n\
                 | 质量评测组 | 60 | 确定性基准回归 |"
                    .to_owned(),
            ),
            mutation_replace: Some(
                "本季度研发部核定总预算为 **人民币 420 万元**，各子团队分配如下：\n\n\
                 | 子团队 | 季度预算（万元） | 交付重点 |\n\
                 |---|---:|---|\n\
                 | 本地检索引擎组 | 140 | 规模化多跳检索优化 |\n\
                 | 隧道与安全组 | 115 | 零留存实时审计 |\n\
                 | 前端工作台组 | 95 | 响应式双语界面 |\n\
                 | 质量评测组 | 70 | 确定性基准回归 |"
                    .to_owned(),
            ),
            mutation_content: None,
            mutation_binary_source: None,
            settle_ms: 250,
            phase2_query: "2026 年第四季度研发部核定总预算是多少万元？".to_owned(),
            phase2_answerable: true,
            phase2_expected_keypoints: vec![kp(&["420"])],
            phase2_stale_substrings: sv(&["360"]),
        },
        MutationCase {
            id: "smut-03".to_owned(),
            kind: MutationKind::MarkdownDelete,
            target_path: "runbooks/ephemeral_canary_port.md".to_owned(),
            phase1_query: "What active canary tunnel diagnostic listener port is listed in `runbooks/ephemeral_canary_port.md`?".to_owned(),
            phase1_answerable: true,
            phase1_expected_keypoints: vec![kp(&["28443"])],
            mutation_find: None,
            mutation_replace: None,
            mutation_content: None,
            mutation_binary_source: None,
            settle_ms: 250,
            phase2_query: "What active canary tunnel diagnostic listener port is listed in `runbooks/ephemeral_canary_port.md`?".to_owned(),
            phase2_answerable: false,
            phase2_expected_keypoints: vec![],
            phase2_stale_substrings: sv(&["28443"]),
        },
        MutationCase {
            id: "smut-04".to_owned(),
            kind: MutationKind::MarkdownCreate,
            target_path: "incidents/inc_2026_999_live_failover.md".to_owned(),
            phase1_query: "In incident `INC-2026-999`, what was the exact failover duration in seconds and root cause?".to_owned(),
            phase1_answerable: false,
            phase1_expected_keypoints: vec![],
            mutation_find: None,
            mutation_replace: None,
            mutation_content: Some(
                "---\n\
                 date: 2026-12-18\n\
                 updated: 2026-12-18\n\
                 status: resolved\n\
                 incident_id: INC-2026-999\n\
                 ---\n\
                 # Live Incident Postmortem — `INC-2026-999`\n\n\
                 - Verified automatic failover duration: **41 seconds**.\n\
                 - Confirmed root cause: upstream **BGP route leak** at peering exchange.\n"
                    .to_owned(),
            ),
            mutation_binary_source: None,
            settle_ms: 300,
            phase2_query: "In incident `INC-2026-999`, what was the exact failover duration in seconds and root cause?".to_owned(),
            phase2_answerable: true,
            phase2_expected_keypoints: vec![kp(&["41"]), kp(&["BGP route leak"])],
            phase2_stale_substrings: vec![],
        },
        MutationCase {
            id: "smut-05".to_owned(),
            kind: MutationKind::BinaryReplace,
            target_path: "docs/vendor_compliance_appendix_2025.docx".to_owned(),
            phase1_query: "According to `docs/vendor_compliance_appendix_2025.docx`, what are the Gold service tier penalty cap and cold archive retention period?".to_owned(),
            phase1_answerable: true,
            phase1_expected_keypoints: vec![kp(&["25%"]), kp(&["400"])],
            mutation_find: None,
            mutation_replace: None,
            mutation_content: None,
            mutation_binary_source: Some("mutations/vendor_compliance_appendix_2025_v2.docx".to_owned()),
            settle_ms: 400,
            phase2_query: "According to `docs/vendor_compliance_appendix_2025.docx`, what are the Gold service tier penalty cap and cold archive retention period?".to_owned(),
            phase2_answerable: true,
            phase2_expected_keypoints: vec![kp(&["35%"]), kp(&["540"])],
            phase2_stale_substrings: sv(&["25%", "400"]),
        },
        MutationCase {
            id: "smut-06".to_owned(),
            kind: MutationKind::BinaryCorrupt,
            target_path: "docs/quartz_security_attestation_2025.pdf".to_owned(),
            phase1_query: "In `docs/quartz_security_attestation_2025.pdf`, what was the total engagement fee and attestation certificate code?".to_owned(),
            phase1_answerable: true,
            phase1_expected_keypoints: vec![kp(&["$54,000", "54,000", "54000"]), kp(&["QSA-2025-918"])],
            mutation_find: None,
            mutation_replace: None,
            mutation_content: None,
            mutation_binary_source: None,
            settle_ms: 400,
            phase2_query: "In `docs/quartz_security_attestation_2025.pdf`, what was the total engagement fee and attestation certificate code?".to_owned(),
            phase2_answerable: false,
            phase2_expected_keypoints: vec![],
            phase2_stale_substrings: sv(&["54,000", "54000", "QSA-2025-918"]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_eval_verifier::load_vault_document;
    use tempfile::tempdir;

    #[test]
    fn scale_v2_generator_is_deterministic_and_meets_scale_targets() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        let m1 = generate_scale_v2(d1.path(), true).unwrap();
        let m2 = generate_scale_v2(d2.path(), true).unwrap();

        assert_eq!(m1.vault_tree_blake3, m2.vault_tree_blake3);
        assert_eq!(m1.mutations_tree_blake3, m2.mutations_tree_blake3);
        assert!(m1.vault_file_count >= 1200, "got {} files", m1.vault_file_count);
        assert!(m1.raw_vault_bytes >= 1_800_000, "got {} bytes", m1.raw_vault_bytes);
        assert!(
            m1.estimated_prompt_tokens >= 400_000,
            "expected >=400K tokens (>3x 128K), got {}",
            m1.estimated_prompt_tokens
        );
        assert_eq!(m1.total_cases, 48);
        assert_eq!(m1.unanswerable_cases, 12); // exact 25.0%
        assert_eq!(m1.mutation_cases, 6);

        // Verify long-context-128k recency cap packs a realistic newest slice
        let docs = crate::chunker::load_vault_documents(&d1.path().join("vault")).unwrap();
        let (_, included_paths, included_count, capped_tokens) =
            crate::baselines::build_long_context_capped_corpus(&docs, 92_000);
        assert!(
            (120..=360).contains(&included_count),
            "expected realistic recency slice, got {included_count} files ({capped_tokens} est tokens)"
        );
        assert!(included_paths.iter().any(|p| p == "runbooks/harbor_ap_northeast_dr.md"));
        assert!(!included_paths.iter().any(|p| p == "projects/kestrel_eu_north_spec.md"));

        // Verify every gold_source_path exists & extracts cleanly, and scanned PDF fails closed.
        let vault = d1.path().join("vault");
        let cases = build_scale_v2_cases();
        for c in &cases {
            for p in &c.gold_source_paths {
                let doc = load_vault_document(&vault, p).unwrap();
                assert!(doc.extractable, "gold source {p} must be extractable");
            }
        }
        let scanned = load_vault_document(&vault, "docs/scanned_board_minutes_2026.pdf").unwrap();
        assert!(!scanned.extractable, "scanned PDF must fail closed");

        // Verify every mutation applies cleanly without error
        let muts = build_scale_v2_mutation_cases();
        for m in &muts {
            let tmp = tempdir().unwrap();
            crate::mutation::copy_dir_recursive(&vault, tmp.path()).unwrap();
            crate::mutation::apply_mutation(tmp.path(), d1.path(), m).unwrap();
        }

        // Verify checked-in datasets/scale_kb_v2/manifest.json matches generator output
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let manifest_path = repo_root.join("datasets/scale_kb_v2/manifest.json");
        if manifest_path.exists() {
            let checked_in: ScaleV2Manifest =
                serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
            assert_eq!(checked_in.vault_tree_blake3, m1.vault_tree_blake3);
            assert_eq!(checked_in.mutations_tree_blake3, m1.mutations_tree_blake3);
            assert_eq!(checked_in.total_cases, m1.total_cases);
            assert_eq!(checked_in.mutation_cases, m1.mutation_cases);
        }
    }
}
