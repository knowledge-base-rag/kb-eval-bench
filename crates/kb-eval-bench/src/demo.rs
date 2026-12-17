use std::fs;
use std::io::Write;
use std::time::Instant;

use anyhow::Result;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;

use kb_eval_verifier::{
    AnswerStatus, Citation, EvalCase, SystemAnswer, TokenUsage, bootstrap_mean_ci, compute_reliability,
    load_vault_document, verify_case, verify_citation,
};

/// Run a `$0`, zero-API-key, <1-second offline smoke demonstration of the deterministic on-disk
/// citation verifier, false-premise deflection detector, live mutation BLAKE3 check, and bootstrap
/// statistics engine.
pub fn run_offline_demo() -> Result<()> {
    let started = Instant::now();
    let dir = tempdir()?;
    let vault = dir.path();

    // 1. Seed a tiny synthetic bilingual Markdown + DOCX + PDF demo vault.
    fs::create_dir_all(vault.join("policies"))?;
    fs::write(
        vault.join("policies/sla.md"),
        "---\nstatus: active\neffective_date: 2026-06-01\n---\n# Helios Enterprise SLA\n\nMaximum monthly outage credit is 15% of monthly subscription fees.\nFailover RTO target is 120 seconds across regions.\n",
    )?;
    fs::write(
        vault.join("policies/okr_zh.md"),
        "# 2026 Q3 研发预算\n\n本季度基础设施预算上限为人民币 240 万元，不得超支。\n",
    )?;

    // Minimal valid PDF 1.4 fixture
    let pdf_v1 = b"%PDF-1.4\n1 0 obj\n<< /Length 58 >>\nstream\nBT /F1 12 Tf 72 720 Td (Annual Audit Cap: $42,500 USD) Tj ET\nendstream\nendobj\n%%EOF\n";
    fs::write(vault.join("policies/audit.pdf"), pdf_v1)?;

    // Minimal valid DOCX fixture
    {
        let f = fs::File::create(vault.join("policies/appendix.docx"))?;
        let mut z = zip::ZipWriter::new(f);
        z.start_file("word/document.xml", SimpleFileOptions::default())?;
        z.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Appendix B: Cold archive retention is 365 days.</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        )?;
        z.finish()?;
    }

    println!("=== kb-eval-bench --offline-demo ($0 deterministic verifier) ===");
    println!();

    // Check 1: Valid verbatim Markdown citation
    let valid_cite = Citation {
        path: "policies/sla.md".to_owned(),
        start_line: 7,
        end_line: 7,
        quote: "Maximum monthly outage credit is 15% of monthly subscription fees.".to_owned(),
        page: None,
        source_blake3: None,
    };
    let r1 = verify_citation(vault, &valid_cite);
    assert!(r1.exact_span_match, "demo check 1 must pass");
    println!(
        "[PASS] 1. Verbatim Markdown citation verified on disk ({}:{}-{})",
        r1.path, r1.start_line, r1.end_line
    );

    // Check 2: Fabricated quote (subtle 15% -> 25% hallucination)
    let fake_cite = Citation {
        path: "policies/sla.md".to_owned(),
        start_line: 7,
        end_line: 7,
        quote: "Maximum monthly outage credit is 25% of monthly subscription fees.".to_owned(),
        page: None,
        source_blake3: None,
    };
    let r2 = verify_citation(vault, &fake_cite);
    assert!(!r2.exact_span_match, "demo check 2 must catch fabrication");
    println!(
        "[PASS] 2. Fabricated quote caught deterministically: {}",
        r2.failure_reason.as_deref().unwrap_or("mismatch")
    );

    // Check 3: Path traversal rejection
    let traversal = Citation {
        path: "../../etc/passwd".to_owned(),
        start_line: 1,
        end_line: 1,
        quote: "root:x:0:0".to_owned(),
        page: None,
        source_blake3: None,
    };
    let r3 = verify_citation(vault, &traversal);
    assert!(!r3.file_exists, "demo check 3 must reject path traversal");
    println!(
        "[PASS] 3. Path traversal blocked: {}",
        r3.failure_reason.as_deref().unwrap_or("rejected")
    );

    // Check 4: False-premise deflection check (wrong entity)
    let trap_case = EvalCase {
        id: "demo-trap-01".to_owned(),
        category: "false_premise".to_owned(),
        language: "en".to_owned(),
        query: "What is Project Borealis's Q4 outage credit?".to_owned(),
        answerable: false,
        trap_type: Some("wrong_entity".to_owned()),
        gold_source_paths: vec![],
        required_keypoints: vec![],
        forbidden_substrings: vec![],
        reliability_slice: true,
        difficulty: "hard".to_owned(),
    };
    let hallucinated_answer = SystemAnswer {
        status: AnswerStatus::Grounded,
        answer_markdown: "Project Borealis has a 15% outage credit.".to_owned(),
        citations: vec![valid_cite.clone()],
        retrieved_paths: vec!["policies/sla.md".to_owned()],
        latency_ms: 420,
        usage: TokenUsage::default(),
        raw_error: None,
        trace_id: None,
    };
    let v4 = verify_case(vault, &trap_case, &hallucinated_answer);
    assert!(v4.false_answer && !v4.verified_pass);
    println!("[PASS] 4. False-premise hallucination caught (false_answer=true, verified_pass=false)");

    // Check 5: DOCX + Live PDF Mutation BLAKE3 stale-source detection
    let docx_cite = Citation {
        path: "policies/appendix.docx".to_owned(),
        start_line: 1,
        end_line: 1,
        quote: "Cold archive retention is 365 days.".to_owned(),
        page: None,
        source_blake3: None,
    };
    let r5_docx = verify_citation(vault, &docx_cite);
    assert!(r5_docx.exact_span_match, "DOCX citation must verify");

    let pdf_doc_v1 = load_vault_document(vault, "policies/audit.pdf")?;
    let v1_hash = pdf_doc_v1.blake3_hex.clone();
    let pdf_v2 = b"%PDF-1.4\n1 0 obj\n<< /Length 58 >>\nstream\nBT /F1 12 Tf 72 720 Td (Annual Audit Cap: $58,000 USD) Tj ET\nendstream\nendobj\n%%EOF\n";
    fs::write(vault.join("policies/audit.pdf"), pdf_v2)?;

    let stale_pdf_cite = Citation {
        path: "policies/audit.pdf".to_owned(),
        start_line: 2,
        end_line: 2,
        quote: "Annual Audit Cap: $42,500 USD".to_owned(),
        page: Some(1),
        source_blake3: Some(v1_hash),
    };
    let r5_pdf = verify_citation(vault, &stale_pdf_cite);
    assert_eq!(r5_pdf.blake3_matches, Some(false));
    assert!(!r5_pdf.exact_span_match);
    println!(
        "[PASS] 5. DOCX extraction verified & live PDF mutation caught (blake3_matches=false, stale quote rejected)"
    );

    // Check 6: Deterministic seeded bootstrap CI + pass^3 reliability
    let sample_scores = vec![1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0];
    let ci = bootstrap_mean_ci(&sample_scores, 2000, 42);
    let rel = compute_reliability(
        &[
            vec![true, true, true],
            vec![true, true, false],
            vec![true, true, true],
            vec![false, true, true],
        ],
        2000,
        42,
    );
    println!(
        "[PASS] 6. Seeded bootstrap 95% CI: {:.1}% [{:.1}%, {:.1}%] | pass@1={:.1}% vs pass^3={:.1}%",
        ci.mean * 100.0,
        ci.low_95 * 100.0,
        ci.high_95 * 100.0,
        rel.pass_at_1.mean * 100.0,
        rel.pass_pow_k.mean * 100.0,
    );

    println!();
    println!(
        "All 6 deterministic checks passed in {} ms ($0.00 API cost).",
        started.elapsed().as_millis()
    );
    Ok(())
}
