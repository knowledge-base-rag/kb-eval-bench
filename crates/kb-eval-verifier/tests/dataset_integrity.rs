use std::fs;
use std::path::PathBuf;

use kb_eval_verifier::{EvalCase, MutationCase, MutationKind, load_vault_document};

#[test]
fn personal_kb_v1_dataset_and_binaries_verify_cleanly() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let ds_dir = repo_root.join("datasets/personal_kb_v1");
    let vault_dir = ds_dir.join("vault");

    // 1. Verify PDF & DOCX fixtures parse cleanly (and scanned_appendix_v1.pdf fails closed).
    let contract = load_vault_document(&vault_dir, "docs/helios_enterprise_contract_2026.pdf").unwrap();
    assert!(contract.extractable);
    assert!(contract.full_text().contains("HEC-2026-R4"));
    assert!(contract.full_text().contains("Delaware"));

    let audit = load_vault_document(&vault_dir, "docs/compliance_audit_summary.pdf").unwrap();
    assert!(audit.extractable);
    assert!(audit.full_text().contains("$42,500 USD"));

    let bom = load_vault_document(&vault_dir, "docs/hardware_bom_2026.pdf").unwrap();
    assert!(bom.extractable);
    assert!(bom.full_text().contains("$14,400"));

    let scanned = load_vault_document(&vault_dir, "docs/scanned_appendix_v1.pdf").unwrap();
    assert!(!scanned.extractable, "scanned image-only PDF must fail closed");

    let sla_docx = load_vault_document(&vault_dir, "docs/vendor_sla_appendix.docx").unwrap();
    assert!(sla_docx.extractable);
    assert!(sla_docx.full_text().contains("30% of monthly fee"));

    let partner_docx = load_vault_document(&vault_dir, "docs/bilingual_partner_memo.docx").unwrap();
    assert!(partner_docx.extractable);
    assert!(partner_docx.full_text().contains("樱花云系统"));

    // 2. Verify all 70 cases deserialize and all gold_source_paths exist.
    let cases_raw = fs::read_to_string(ds_dir.join("cases.jsonl")).unwrap();
    let cases: Vec<EvalCase> = cases_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(cases.len(), 70);
    assert_eq!(cases.iter().filter(|c| !c.answerable).count(), 18);
    assert_eq!(cases.iter().filter(|c| c.reliability_slice).count(), 24);
    for c in &cases {
        for p in &c.gold_source_paths {
            let doc = load_vault_document(&vault_dir, p).unwrap();
            assert!(doc.extractable, "gold source {p} must be extractable");
        }
    }

    // 3. Verify all 8 mutation cases deserialize and reference valid targets/replacements.
    let mut_raw = fs::read_to_string(ds_dir.join("mutation_cases.jsonl")).unwrap();
    let muts: Vec<MutationCase> = mut_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(muts.len(), 8);
    for m in &muts {
        if m.kind != MutationKind::MarkdownCreate {
            assert!(
                vault_dir.join(&m.target_path).exists(),
                "mutation target missing: {}",
                m.target_path
            );
        }
        if let Some(bin_src) = &m.mutation_binary_source {
            assert!(ds_dir.join(bin_src).exists(), "mutation binary missing: {bin_src}");
        }
    }
}

#[test]
fn obsidian_help_v1_cases_and_manifest_validate_cleanly() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let ds_dir = repo_root.join("datasets/obsidian_help_v1");

    let manifest_raw = fs::read_to_string(ds_dir.join("manifest.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["dataset"].as_str(), Some("obsidian_help_v1"));
    assert_eq!(manifest["vault_file_count"].as_u64(), Some(6557));
    assert_eq!(manifest["total_cases"].as_u64(), Some(36));
    assert_eq!(manifest["unanswerable_cases"].as_u64(), Some(9));

    let cases_raw = fs::read_to_string(ds_dir.join("cases.jsonl")).unwrap();
    let cases: Vec<EvalCase> = cases_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(cases.len(), 36);
    assert_eq!(cases.iter().filter(|c| !c.answerable).count(), 9);
    assert_eq!(cases.iter().filter(|c| c.reliability_slice).count(), 12);
}

#[test]
fn pdf_docx_v1_cases_and_manifest_validate_cleanly() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let ds_dir = repo_root.join("datasets/pdf_docx_v1");

    let manifest_raw = fs::read_to_string(ds_dir.join("manifest.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["dataset"].as_str(), Some("pdf_docx_v1"));
    assert_eq!(manifest["vault_file_count"].as_u64(), Some(15));
    assert_eq!(manifest["digital_pdf_files"].as_u64(), Some(8));
    assert_eq!(manifest["scanned_pdf_files"].as_u64(), Some(1));
    assert_eq!(manifest["docx_files"].as_u64(), Some(6));
    assert_eq!(manifest["total_cases"].as_u64(), Some(22));
    assert_eq!(manifest["unanswerable_cases"].as_u64(), Some(5));
    assert_eq!(manifest["reliability_slice_cases"].as_u64(), Some(8));

    let cases_raw = fs::read_to_string(ds_dir.join("cases.jsonl")).unwrap();
    let cases: Vec<EvalCase> = cases_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(cases.len(), 22);
    assert_eq!(cases.iter().filter(|c| !c.answerable).count(), 5);
    assert_eq!(cases.iter().filter(|c| c.reliability_slice).count(), 8);
}
