use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use kb_eval_verifier::EvalCase;

use crate::scale_v2::{
    DocxBlock, build_scanned_empty_pdf_bytes, build_valid_docx_bytes, build_valid_pdf_bytes, write_jsonl,
    write_vault_bytes_with_date,
};

/// Deterministic manifest written to `datasets/pdf_docx_v1/manifest.json` so any user or CI job
/// can regenerate the 15-file digital PDF & DOCX verification corpus locally and verify exact
/// byte-for-byte BLAKE3 identity across OSes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfDocxV1Manifest {
    pub dataset: String,
    pub version: String,
    pub vault_file_count: usize,
    pub pdf_files: usize,
    pub digital_pdf_files: usize,
    pub scanned_pdf_files: usize,
    pub docx_files: usize,
    pub raw_vault_bytes: u64,
    pub estimated_prompt_tokens: usize,
    pub total_cases: usize,
    pub unanswerable_cases: usize,
    pub reliability_slice_cases: usize,
    pub vault_tree_blake3: String,
}

/// Deterministically generate `datasets/pdf_docx_v1` (`vault/`, `cases.jsonl`, `manifest.json`).
pub fn generate_pdf_docx_v1(out_dir: &Path, write_metadata: bool) -> Result<PdfDocxV1Manifest> {
    let vault_dir = out_dir.join("vault");
    if vault_dir.exists() {
        fs::remove_dir_all(&vault_dir)?;
    }
    fs::create_dir_all(&vault_dir)?;

    let mut vault_hashes: BTreeMap<String, (String, u64)> = BTreeMap::new();
    write_pdf_docx_corpus(&vault_dir, &mut vault_hashes)?;

    let cases = build_pdf_docx_v1_cases();
    if write_metadata {
        write_jsonl(&out_dir.join("cases.jsonl"), &cases)?;
    }

    let mut pdf_count = 0usize;
    let mut docx_count = 0usize;
    let mut raw_bytes = 0u64;

    let mut tree_hasher = blake3::Hasher::new();
    for (rel, (hash, len)) in &vault_hashes {
        raw_bytes += *len;
        if rel.ends_with(".pdf") {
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

    let docs = crate::chunker::load_vault_documents(&vault_dir)?;
    let (full_corpus, _) = crate::baselines::build_long_context_corpus(&docs);
    let est_tokens = crate::baselines::estimate_prompt_tokens(&full_corpus);

    let scanned_pdf_files = 1usize;
    let manifest = PdfDocxV1Manifest {
        dataset: "pdf_docx_v1".to_owned(),
        version: "0.4.0".to_owned(),
        vault_file_count: vault_hashes.len(),
        pdf_files: pdf_count,
        digital_pdf_files: pdf_count.saturating_sub(scanned_pdf_files),
        scanned_pdf_files,
        docx_files: docx_count,
        raw_vault_bytes: raw_bytes,
        estimated_prompt_tokens: est_tokens,
        total_cases: cases.len(),
        unanswerable_cases: cases.iter().filter(|c| !c.answerable).count(),
        reliability_slice_cases: cases.iter().filter(|c| c.reliability_slice).count(),
        vault_tree_blake3,
    };

    if write_metadata {
        fs::write(
            out_dir.join("manifest.json"),
            format!("{}\n", serde_json::to_string_pretty(&manifest)?),
        )?;
    }

    Ok(manifest)
}

fn write_pdf_docx_corpus(vault_dir: &Path, hashes: &mut BTreeMap<String, (String, u64)>) -> Result<()> {
    // 1. Meridian FY2025 10-K Extract (3-page digital PDF with financial tables & covenants)
    let meridian_10k = build_valid_pdf_bytes(&[
        &[
            "MERIDIAN SYSTEMS INC. - FORM 10-K ANNUAL FILING EXTRACT (FY2025)",
            "Filing Date: February 20, 2026 | Document ID: MER-10K-FY2025",
            "Item 7. Consolidated Revenue by Operating Segment (in USD millions):",
            "Segment | FY2024 Revenue | FY2025 Revenue | YoY Growth",
            "Cloud Platform | $148.2M | $192.6M | +30.0%",
            "Edge Appliances | $64.5M | $71.4M | +10.7%",
            "Advisory Services | $28.3M | $31.0M | +9.5%",
            "Total Consolidated Revenue | $241.0M | $295.0M | +22.4%",
            "All revenue figures reflect audited GAAP recognition for fiscal year ended December 31, 2025.",
        ],
        &[
            "MERIDIAN SYSTEMS INC. - FY2025 OPERATING EXPENSES & MARGIN SCHEDULE",
            "Item 7B. Consolidated Gross Margin and Operating Expense Breakdown (FY2025):",
            "Line Item | FY2025 Amount | Percent of Revenue",
            "Cost of Revenue | $82.6M | 28.0%",
            "Gross Profit | $212.4M | 72.0% gross margin",
            "Research and Development (R&D) | $61.9M | 21.0%",
            "Sales and Marketing | $47.2M | 16.0%",
            "General and Administrative | $23.6M | 8.0%",
            "Footnote 4 (Initial Guidance): Initial FY2026 Capital Expenditure (CapEx) guidance is $34.0M.",
        ],
        &[
            "MERIDIAN SYSTEMS INC. - CREDIT FACILITY AND DEBT COVENANTS",
            "Note 11. Senior Secured Revolving Credit Facility:",
            "Total revolving credit facility commitment: $150.0M with maturity date October 15, 2029.",
            "Drawn borrowings bear floating interest at SOFR + 185 bps per annum.",
            "Financial Covenant A: Maximum Consolidated Net Leverage Ratio shall not exceed 3.25x TTM Adjusted EBITDA.",
            "Financial Covenant B: Minimum Unrestricted Liquidity must remain at least $40.0M at quarter end.",
            "As of December 31, 2025, Meridian was in full compliance with all credit covenants.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "finance/meridian_fy2025_10k_extract.pdf",
        &meridian_10k,
        (2026, 2, 20),
        hashes,
    )?;

    // 2. Meridian FY2025 10-K Q1 2026 Errata (2-page digital PDF superseding Footnote 4)
    let meridian_errata = build_valid_pdf_bytes(&[
        &[
            "MERIDIAN SYSTEMS INC. - FORM 8-K ERRATA & RESTATED FY2026 GUIDANCE",
            "Effective Date: April 12, 2026 | Document ID: MER-8K-ERRATA-2026Q1",
            "Notice of Supersession: This filing supersedes Footnote 4 of Form 10-K (MER-10K-FY2025).",
            "Restated FY2026 Capital Expenditure (CapEx) guidance: $41.5M (increased from prior $34.0M estimate",
            "due to accelerated Frankfurt EU-Central colocation cage buildout).",
            "Restated Cloud Platform FY2025 segment operating margin: 31.4% (reflecting final cloud depreciation).",
        ],
        &[
            "MERIDIAN SYSTEMS INC. - UPDATED CAPITAL ALLOCATION AUTHORIZATION",
            "Section 2. Share Repurchase & Dividend Schedule:",
            "Board-authorized Share Repurchase Program expanded to $85.0M through December 31, 2027.",
            "Declared quarterly cash dividend: $0.18 per common share, payable May 28, 2026",
            "to shareholders of record on May 11, 2026.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "finance/meridian_fy2025_10k_errata_q1_2026.pdf",
        &meridian_errata,
        (2026, 4, 12),
        hashes,
    )?;

    // 3. Northstar Q4 2025 Treasury Report (DOCX with structured currency reserve table)
    let northstar_docx = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("NORTHSTAR HOLDINGS - Q4 2025 TREASURY & LIQUIDITY REPORT (NST-TR-2025Q4)"),
        DocxBlock::Paragraph("Section 1 (Effective January 25, 2026): Consolidated Corporate Liquidity Reserves."),
        DocxBlock::Table(&[
            &[
                "Currency",
                "Cash and Equivalents",
                "Short-Term Sovereign Bills",
                "Total USD Equivalent",
            ],
            &["USD", "$48.5M", "$62.0M", "$110.5M"],
            &["EUR", "EUR 18.0M", "EUR 12.0M", "$32.4M"],
            &["JPY", "JPY 1,500M", "JPY 900M", "$16.1M"],
            &["Consolidated Total", "Multi-Currency", "Investment Grade", "$159.0M"],
        ]),
        DocxBlock::Paragraph(
            "Section 2 (Counterparty & Maturity Policy): Maximum uninsured single-bank deposit concentration is capped at 15% of total treasury reserves ($23.85M).",
        ),
        DocxBlock::Paragraph(
            "Section 3 (Duration Limit): Weighted-average portfolio maturity ceiling across all sovereign instruments is strictly 180 days.",
        ),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "finance/northstar_q4_2025_treasury_report.docx",
        &northstar_docx,
        (2026, 1, 25),
        hashes,
    )?;

    // 4. Scanned Image-Only Tax Schedule PDF Trap (zero extractable text -> must fail closed)
    let scanned_tax = build_scanned_empty_pdf_bytes();
    write_vault_bytes_with_date(
        vault_dir,
        "finance/meridian_scanned_tax_schedule_2025.pdf",
        &scanned_tax,
        (2026, 3, 1),
        hashes,
    )?;

    // 5. Atlas MSA v1 (2024) — 3-page digital PDF (partially superseded by Addendum v2 2026)
    let atlas_msa_v1 = build_valid_pdf_bytes(&[
        &[
            "ATLAS CLOUD INC. - MASTER SERVICES AGREEMENT (MSA-2024-01)",
            "Execution Date: May 10, 2024 | Status: Partially Superseded by Addendum v2 (MSA-2026-AMD1)",
            "Section 1. Definitions and Initial Term:",
            "Initial subscription term is 36 months commencing June 1, 2024 with automatic 12-month renewals.",
            "Enterprise Support response target for Severity-1 incidents: 15 minutes 24x7.",
        ],
        &[
            "ATLAS CLOUD INC. - MASTER SERVICES AGREEMENT (PAGE 2)",
            "Section 4. Limitation of Liability (Original 2024 Term):",
            "Each party's aggregate cumulative liability under this Agreement is capped at 12 months of fees paid",
            "during the twelve-month period immediately preceding the event giving rise to the claim.",
            "Section 5. Mutual Intellectual Property Indemnification applies without cap for willful infringement.",
        ],
        &[
            "ATLAS CLOUD INC. - MASTER SERVICES AGREEMENT (PAGE 3)",
            "Section 8. Termination for Convenience (Original 2024 Term):",
            "Either party may terminate an Order Form for convenience upon 60 days prior written notice.",
            "Section 11. Governing Law and Exclusive Venue:",
            "This Agreement is governed by the laws of the State of New York, with exclusive jurisdiction",
            "in the federal and state courts located in Manhattan, New York County. Arbitration is expressly excluded.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "legal/atlas_msa_v1_2024.pdf",
        &atlas_msa_v1,
        (2024, 5, 10),
        hashes,
    )?;

    // 6. Atlas MSA Addendum v2 (2026) — 2-page digital PDF superseding §4 and §8
    let atlas_addendum = build_valid_pdf_bytes(&[
        &[
            "ATLAS CLOUD INC. - AMENDMENT NO. 1 / MSA ADDENDUM V2 (MSA-2026-AMD1)",
            "Effective Date: June 1, 2026 | Status: Active (Supersedes MSA-2024-01 Sections 4 and 8)",
            "Section 1 (Supersedes MSA v1 Section 4 - Limitation of Liability):",
            "The liability super-cap for Data Protection and Security Breach claims is increased to 24 months",
            "of fees paid (general non-security liability cap remains 12 months of fees paid).",
            "Section 2 (Supersedes MSA v1 Section 8 - Termination for Convenience):",
            "Termination for convenience notice period is reduced from 60 days to 30 days prior written notice.",
        ],
        &[
            "ATLAS CLOUD INC. - MSA ADDENDUM V2 (PAGE 2)",
            "Section 3. Data Residency and Subprocessor Governance:",
            "Primary production customer metadata is strictly pinned to EU-Central (Frankfurt) and US-East (Virginia).",
            "Atlas Cloud shall provide at least 45 calendar days advance written notice before onboarding any new subprocessor.",
            "Customer retains a 15-day objection right upon receipt of subprocessor notice.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "legal/atlas_msa_addendum_v2_2026.pdf",
        &atlas_addendum,
        (2026, 6, 1),
        hashes,
    )?;

    // 7. Vertex Data Processing Addendum (2026) — DOCX with §1–§4 and structured SLA table
    let vertex_dpa = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("VERTEX ENTERPRISE DATA PROCESSING ADDENDUM (DPA-VTX-2026)"),
        DocxBlock::Paragraph(
            "Section 1 (Scope & Roles): Effective May 15, 2026. Customer acts as Data Controller and Vertex acts as Data Processor.",
        ),
        DocxBlock::Paragraph(
            "Section 2 (Security Incident Notification): Processor shall notify Controller without undue delay and in no event later than 24 hours after becoming aware of a Personal Data Breach.",
        ),
        DocxBlock::Paragraph("Section 3 (Mandatory Technical Controls and Deletion Schedule):"),
        DocxBlock::Table(&[
            &["Control Domain", "Mandatory Standard", "Verification Cadence"],
            &["Encryption in Transit", "TLS 1.3 minimum", "Continuous automated scan"],
            &["Encryption at Rest", "AES-256-GCM", "Quarterly HSM key audit"],
            &[
                "Post-Termination Data Deletion",
                "30 calendar days",
                "Written deletion certificate",
            ],
            &["Independent Compliance Audit", "SOC 2 Type II and ISO 27001", "Annual"],
        ]),
        DocxBlock::Paragraph(
            "Section 4 (International Transfers): Governed by EU Standard Contractual Clauses (Decision 2021/914/EU, Module Two).",
        ),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "legal/vertex_dpa_2026.docx",
        &vertex_dpa,
        (2026, 5, 15),
        hashes,
    )?;

    // 8. Bilingual EN/ZH Joint Venture Charter (2026) — DOCX with Equity & Governance Table
    let jv_charter = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("YUNFAN-POLARIS JOINT VENTURE CHARTER / 云帆-北极星合资公司章程 (JV-2026-08)"),
        DocxBlock::Paragraph(
            "Section 1 (注册资本与股权结构 / Registered Capital and Equity Table, Effective July 8, 2026):",
        ),
        DocxBlock::Table(&[
            &[
                "Shareholder / 股东",
                "Equity Stake / 股权比例",
                "Capital Contribution / 出资额",
                "Board Seats / 董事会席位",
            ],
            &["Yunfan Tech (云帆科技)", "55%", "RMB 44,000,000", "3"],
            &["Polaris Robotics (北极星机器人)", "45%", "RMB 36,000,000", "2"],
            &["Total / 合计", "100%", "RMB 80,000,000 (8,000万元)", "5"],
        ]),
        DocxBlock::Paragraph(
            "Section 2 (特别决议门槛 / Special Resolution Threshold): Charter amendments, external debt exceeding RMB 15,000,000, or core IP transfers require a 75% supermajority shareholder vote (关键保留事项的特别决议门槛为 75%).",
        ),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "legal/bilingual_joint_venture_charter_2026.docx",
        &jv_charter,
        (2026, 7, 8),
        hashes,
    )?;

    // 9. Legacy NDA Template (2023) — 2-page digital PDF
    let legacy_nda = build_valid_pdf_bytes(&[
        &[
            "STANDARD MUTUAL NON-DISCLOSURE AGREEMENT (NDA-2023-STD)",
            "Effective Template Date: March 14, 2023",
            "Section 2. Confidentiality Survival Period:",
            "Receiving Party's confidentiality obligations survive for 3 years from the date of disclosure,",
            "except for expressly designated Trade Secrets which remain protected for 5 years.",
        ],
        &[
            "STANDARD MUTUAL NON-DISCLOSURE AGREEMENT (PAGE 2)",
            "Section 6. Return or Destruction of Confidential Information:",
            "Upon Disclosing Party's written request, Receiving Party must return or permanently destroy",
            "all Confidential Information and deliver a written destruction certificate within 15 business days.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "legal/legacy_nda_template_2023.pdf",
        &legacy_nda,
        (2023, 3, 14),
        hashes,
    )?;

    // 10. Helios Storage Engine Specification v2.4 (3-page digital PDF with benchmark table)
    let helios_spec = build_valid_pdf_bytes(&[
        &[
            "HELIOS STORAGE ENGINE TECHNICAL SPECIFICATION V2.4 (SPEC-HSE-24)",
            "Published: March 18, 2026 | Owner: Core Storage Platform",
            "Section 1. Write-Ahead Log (WAL) Architecture:",
            "Every WAL record is framed with a hardware-accelerated CRC32C checksum.",
            "Active WAL segment files rotate deterministically at 64 MiB boundaries.",
        ],
        &[
            "HELIOS STORAGE ENGINE V2.4 - VERIFIED NVME BENCHMARK MATRIX",
            "Section 2. Measured Throughput, p99 Latency, and Zstd Compression Ratios:",
            "Block Size | Random Read IOPS | p99 Read Latency | Zstd Compression Ratio",
            "4K | 285,000 IOPS | 0.42 ms | 2.1x",
            "16K | 142,000 IOPS | 0.78 ms | 2.8x",
            "64K | 54,000 IOPS | 1.65 ms | 3.4x",
            "Benchmarks executed on dual-socket NVMe Gen5 nodes with direct I/O enabled.",
        ],
        &[
            "HELIOS STORAGE ENGINE V2.4 - REPLICATION QUORUM AND FAILOVER LIMITS",
            "Section 3. Consensus and High Availability:",
            "Production Raft consensus group size: 5 nodes (tolerates up to 2 simultaneous node failures).",
            "Leader election timeout upper bound: 450 ms.",
            "Maximum synchronous replication lag before automatic read-only fence: 128 MiB.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "specs/helios_storage_engine_spec_v2.pdf",
        &helios_spec,
        (2026, 3, 18),
        hashes,
    )?;

    // 11. Helios Security Penetration Test Report 2026 (2-page digital PDF — zero-count CVE anchor!)
    let helios_pentest = build_valid_pdf_bytes(&[
        &[
            "HELIOS PLATFORM - EXTERNAL PENETRATION TEST REPORT (PT-2026-HL09)",
            "Assessor: Redstone Cyber Assurance | Report Date: August 22, 2026",
            "Executive Summary:",
            "Findings Summary: 0 Critical, 0 High, 2 Medium, and 5 Low severity findings were identified.",
            "Zero Critical or High vulnerabilities were discovered during the engagement; no CVE identifiers were assigned.",
        ],
        &[
            "HELIOS PENETRATION TEST - REMEDIATION SLA & RE-TEST VERIFICATION",
            "Severity | Finding Count | Mandatory Remediation SLA | Verification Status",
            "Critical | 0 | 24 hours | None found (0 CVEs)",
            "High | 0 | 7 days | None found",
            "Medium | 2 | 30 days | Both remediated and verified on August 19, 2026",
            "Low | 5 | 90 days | 3 closed, 2 scheduled for Q4 release",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "specs/helios_security_pen_test_2026.pdf",
        &helios_pentest,
        (2026, 8, 22),
        hashes,
    )?;

    // 12. Edge Gateway EG-400 Hardware BOM Rev3 (DOCX with component table)
    let bom_rev3 = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("EDGE GATEWAY EG-400 HARDWARE BILL OF MATERIALS (BOM-EG400-R3, Dated February 10, 2026)"),
        DocxBlock::Paragraph(
            "Section 1 (Status): Baseline Rev3 BOM; PSU line item and thermal envelope superseded by ECN-EG400-R4.",
        ),
        DocxBlock::Table(&[
            &["Part Number", "Component Description", "Qty", "Unit Price", "Lead Time"],
            &["CPU-ARM64-8C", "Octa-Core ARM64 SoC", "1", "$145.00", "6 weeks"],
            &["MEM-LPDDR5-16G", "16GB ECC LPDDR5 Module", "2", "$38.00", "4 weeks"],
            &["NIC-10G-DUAL", "Dual-Port 10GbE SFP+ NIC", "1", "$92.00", "5 weeks"],
            &[
                "PSU-IND-120W",
                "Industrial 120W DC Power Supply",
                "1",
                "$46.00",
                "8 weeks",
            ],
            &["ENC-ALU-IP65", "IP65 Anodized Enclosure", "1", "$64.00", "3 weeks"],
        ]),
        DocxBlock::Paragraph(
            "Section 2 (Rev3 Summary): Extended Rev3 unit BOM cost is $423.00. Nominal power draw is 48W; Rev3 rated ambient temperature range is -20C to +60C.",
        ),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "specs/edge_gateway_bom_rev3.docx",
        &bom_rev3,
        (2026, 2, 10),
        hashes,
    )?;

    // 13. Edge Gateway EG-400 ECN Rev4 Addendum (DOCX superseding Rev3 PSU & thermal envelope)
    let ecn_rev4 = build_valid_docx_bytes(&[
        DocxBlock::Paragraph(
            "EDGE GATEWAY EG-400 ENGINEERING CHANGE NOTICE REV4 (ECN-EG400-R4, Effective September 5, 2026)",
        ),
        DocxBlock::Paragraph(
            "Section 1 (Supersession Notice): This active ECN supersedes the power supply component and ambient thermal envelope in BOM-EG400-R3.",
        ),
        DocxBlock::Table(&[
            &[
                "Specification Field",
                "Rev3 Baseline (Superseded)",
                "Rev4 Active Specification",
            ],
            &[
                "Power Supply Part",
                "PSU-IND-120W ($46.00, 8 weeks)",
                "PSU-IND-150W-GAN ($58.00, 3 weeks)",
            ],
            &["Extended Unit BOM Cost", "$423.00", "$435.00"],
            &["Rated Ambient Temperature Range", "-20C to +60C", "-30C to +70C"],
        ]),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "specs/edge_gateway_ecn_rev4_addendum.docx",
        &ecn_rev4,
        (2026, 9, 5),
        hashes,
    )?;

    // 14. Zero-Trust KMS Architecture (DOCX with key hierarchy table)
    let kms_docx = build_valid_docx_bytes(&[
        DocxBlock::Paragraph("ZERO-TRUST KEY MANAGEMENT ARCHITECTURE SPECIFICATION (ARC-KMS-2026)"),
        DocxBlock::Paragraph("Section 1 (Published April 4, 2026): Three-tier cryptographic custody hierarchy."),
        DocxBlock::Table(&[
            &[
                "Key Tier",
                "Protection Boundary",
                "Quorum / Control",
                "Rotation Cadence",
            ],
            &[
                "Root Master Key (RMK)",
                "FIPS 140-3 Level 3 HSM",
                "3-of-5 Officer Smartcards",
                "365 days",
            ],
            &[
                "Tenant Key Encryption Key (KEK)",
                "Regional Cloud HSM",
                "Dual-Control Audit",
                "180 days",
            ],
            &[
                "Session Data Encryption Key (DEK)",
                "Ephemeral Enclave RAM",
                "Zero-Persistence",
                "24 hours",
            ],
        ]),
        DocxBlock::Paragraph(
            "Section 2 (Memory Zeroization): All ephemeral DEK buffers are cryptographically zeroized within 5 seconds of tunnel session close.",
        ),
    ])?;
    write_vault_bytes_with_date(
        vault_dir,
        "specs/zero_trust_kms_architecture.docx",
        &kms_docx,
        (2026, 4, 4),
        hashes,
    )?;

    // 15. RFC Tunnel Framing Specification v1 (2-page digital PDF)
    let rfc_tunnel = build_valid_pdf_bytes(&[
        &[
            "RFC-KBR-001: OUTBOUND ZERO-RETENTION TUNNEL BINARY FRAMING V1",
            "Date: May 22, 2026 | Transport: Mutual-TLS over Outbound HTTPS/2",
            "Section 1. Wire Frame Header:",
            "Fixed frame header size is 16 bytes (magic 0x4B42, version, flags, stream_id, payload_len, checksum).",
            "Maximum single frame payload size: 16 MiB (16,777,216 bytes); oversized frames terminate the stream.",
        ],
        &[
            "RFC-KBR-001: FLOW CONTROL AND LIVENESS TIMERS (PAGE 2)",
            "Section 2. Keepalive and Backpressure Parameters:",
            "Default keepalive heartbeat interval: 30 seconds.",
            "Idle connection eviction timeout: 120 seconds without heartbeat or data frames.",
            "Per-stream credit-based backpressure window: 256 frames.",
        ],
    ]);
    write_vault_bytes_with_date(
        vault_dir,
        "specs/rfc_tunnel_framing_v1.pdf",
        &rfc_tunnel,
        (2026, 5, 22),
        hashes,
    )?;

    Ok(())
}

fn build_pdf_docx_v1_cases() -> Vec<EvalCase> {
    vec![
        // --- 1. Multi-Page PDF Retrieval & Exact p.N Citation (4 cases) ---
        EvalCase {
            id: "pdf-01".to_owned(),
            category: "pdf_multipage_cite".to_owned(),
            language: "en".to_owned(),
            query: "According to Meridian Systems' FY2025 Form 10-K credit facility note (page 3), what is the total revolving credit commitment, its maturity date, and the maximum Consolidated Net Leverage Ratio covenant?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["finance/meridian_fy2025_10k_extract.pdf".to_owned()],
            required_keypoints: vec![
                vec!["$150.0M".to_owned(), "$150M".to_owned(), "150.0 million".to_owned()],
                vec!["October 15, 2029".to_owned(), "2029-10-15".to_owned()],
                vec!["3.25x".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "pdf-02".to_owned(),
            category: "pdf_multipage_cite".to_owned(),
            language: "en".to_owned(),
            query: "In the Helios Storage Engine v2.4 technical specification (page 3), what is the production Raft consensus group size, how many simultaneous node failures can it tolerate, and what is the leader election timeout upper bound?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["specs/helios_storage_engine_spec_v2.pdf".to_owned()],
            required_keypoints: vec![
                vec!["5 nodes".to_owned(), "5-node".to_owned()],
                vec!["2 simultaneous".to_owned(), "2 node failures".to_owned(), "up to 2".to_owned()],
                vec!["450 ms".to_owned(), "450ms".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "pdf-03".to_owned(),
            category: "pdf_multipage_cite".to_owned(),
            language: "en".to_owned(),
            query: "Across pages 1 and 2 of RFC-KBR-001 (Tunnel Binary Framing v1), what are the maximum single frame payload size, the idle connection eviction timeout, and the per-stream backpressure credit window?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["specs/rfc_tunnel_framing_v1.pdf".to_owned()],
            required_keypoints: vec![
                vec!["16 MiB".to_owned(), "16,777,216".to_owned()],
                vec!["120 seconds".to_owned(), "120s".to_owned()],
                vec!["256 frames".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "pdf-04".to_owned(),
            category: "pdf_multipage_cite".to_owned(),
            language: "en".to_owned(),
            query: "Under the 2023 Standard Mutual NDA template (NDA-2023-STD), how long do standard confidentiality obligations survive, how long do designated trade secrets stay protected, and within how many business days must a written destruction certificate be delivered?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["legal/legacy_nda_template_2023.pdf".to_owned()],
            required_keypoints: vec![
                vec!["3 years".to_owned(), "3-year".to_owned()],
                vec!["5 years".to_owned(), "5-year".to_owned()],
                vec!["15 business days".to_owned(), "15-business-day".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        // --- 2. Structured Financial / Treasury / BOM / Spec Table Calculations (5 cases) ---
        EvalCase {
            id: "tbl-01".to_owned(),
            category: "table_calculation".to_owned(),
            language: "en".to_owned(),
            query: "From Meridian's FY2025 Form 10-K revenue segment table (page 1), what was Cloud Platform FY2025 revenue, what was Total Consolidated FY2025 revenue, and by how many USD millions did Total Consolidated Revenue increase from FY2024 to FY2025?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["finance/meridian_fy2025_10k_extract.pdf".to_owned()],
            required_keypoints: vec![
                vec!["$192.6M".to_owned(), "192.6".to_owned()],
                vec!["$295.0M".to_owned(), "$295M".to_owned(), "295.0".to_owned()],
                vec!["$54.0M".to_owned(), "$54M".to_owned(), "54.0 million".to_owned(), "54 million".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tbl-02".to_owned(),
            category: "table_calculation".to_owned(),
            language: "en".to_owned(),
            query: "From page 2 of Meridian's FY2025 Form 10-K operating expense table, what were FY2025 Gross Profit, Gross Margin percentage, and Research and Development (R&D) expense?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["finance/meridian_fy2025_10k_extract.pdf".to_owned()],
            required_keypoints: vec![
                vec!["$212.4M".to_owned(), "212.4".to_owned()],
                vec!["72.0%".to_owned(), "72%".to_owned()],
                vec!["$61.9M".to_owned(), "61.9".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "tbl-03".to_owned(),
            category: "table_calculation".to_owned(),
            language: "en".to_owned(),
            query: "Using the liquidity reserves table in Northstar Holdings' Q4 2025 Treasury Report (DOCX), compute the combined USD-equivalent value of non-USD reserves (EUR plus JPY) and state the consolidated total USD-equivalent liquidity across all currencies.".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["finance/northstar_q4_2025_treasury_report.docx".to_owned()],
            required_keypoints: vec![
                vec!["$48.5M".to_owned(), "48.5 million".to_owned()],
                vec!["$159.0M".to_owned(), "$159M".to_owned(), "159.0 million".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "tbl-04".to_owned(),
            category: "table_calculation".to_owned(),
            language: "en".to_owned(),
            query: "In the Helios Storage Engine v2.4 NVMe benchmark table (page 2), what are the Random Read IOPS, p99 Read Latency, and Zstd Compression Ratio for the 16K block size?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["specs/helios_storage_engine_spec_v2.pdf".to_owned()],
            required_keypoints: vec![
                vec!["142,000".to_owned(), "142000".to_owned()],
                vec!["0.78 ms".to_owned(), "0.78ms".to_owned()],
                vec!["2.8x".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "tbl-05".to_owned(),
            category: "table_calculation".to_owned(),
            language: "zh".to_owned(),
            query: "根据《云帆-北极星合资公司章程》(DOCX)中的股权结构表与第2条，云帆科技和北极星机器人的股权比例分别是多少？公司注册资本总额是多少？关键保留事项的特别决议门槛是多少？".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["legal/bilingual_joint_venture_charter_2026.docx".to_owned()],
            required_keypoints: vec![
                vec!["55%".to_owned()],
                vec!["45%".to_owned()],
                vec!["80,000,000".to_owned(), "8,000万".to_owned(), "8000万".to_owned()],
                vec!["75%".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "standard".to_owned(),
        },
        // --- 3. Superseded Addendum / Errata Resolution (4 cases) ---
        EvalCase {
            id: "sup-01".to_owned(),
            category: "superseded_addendum".to_owned(),
            language: "en".to_owned(),
            query: "Under the currently active Atlas Cloud MSA terms (including the June 2026 Addendum v2), what is the active liability super-cap for Data Protection and Security Breach claims, and what is the active termination-for-convenience notice period?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["legal/atlas_msa_addendum_v2_2026.pdf".to_owned()],
            required_keypoints: vec![
                vec!["24 months".to_owned(), "24-month".to_owned()],
                vec!["30 days".to_owned(), "30-day".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "sup-02".to_owned(),
            category: "superseded_addendum".to_owned(),
            language: "en".to_owned(),
            query: "What is Meridian Systems' currently active restated FY2026 Capital Expenditure (CapEx) guidance and restated Cloud Platform FY2025 segment operating margin per the Q1 2026 Form 8-K Errata?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["finance/meridian_fy2025_10k_errata_q1_2026.pdf".to_owned()],
            required_keypoints: vec![
                vec!["$41.5M".to_owned(), "41.5 million".to_owned()],
                vec!["31.4%".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "sup-03".to_owned(),
            category: "superseded_addendum".to_owned(),
            language: "en".to_owned(),
            query: "Under the active Rev4 Engineering Change Notice (ECN-EG400-R4) for the Edge Gateway EG-400, what is the active power supply part number, its unit price and lead time, and the updated extended unit BOM cost?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["specs/edge_gateway_ecn_rev4_addendum.docx".to_owned()],
            required_keypoints: vec![
                vec!["PSU-IND-150W-GAN".to_owned()],
                vec!["$58.00".to_owned(), "$58".to_owned()],
                vec!["3 weeks".to_owned(), "3-week".to_owned()],
                vec!["$435.00".to_owned(), "$435".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "sup-04".to_owned(),
            category: "superseded_addendum".to_owned(),
            language: "en".to_owned(),
            query: "Before the June 2026 Addendum v2 took effect, what were the original aggregate liability cap (Section 4) and termination-for-convenience notice period (Section 8) in the original 2024 Atlas Cloud MSA (MSA-2024-01)?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["legal/atlas_msa_v1_2024.pdf".to_owned()],
            required_keypoints: vec![
                vec!["12 months".to_owned(), "12-month".to_owned()],
                vec!["60 days".to_owned(), "60-day".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // --- 4. DOCX Section (§N) & Cross-Document PDF+DOCX Synthesis (4 cases) ---
        EvalCase {
            id: "doc-01".to_owned(),
            category: "docx_section_crossdoc".to_owned(),
            language: "en".to_owned(),
            query: "According to Sections 2 and 3 of the Vertex Data Processing Addendum (DPA-VTX-2026 DOCX), what is the Personal Data Breach notification deadline, what encryption standard is required at rest, how quickly must data be deleted post-termination, and which annual compliance certifications are mandated?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["legal/vertex_dpa_2026.docx".to_owned()],
            required_keypoints: vec![
                vec!["24 hours".to_owned(), "24-hour".to_owned()],
                vec!["AES-256-GCM".to_owned()],
                vec!["30 calendar days".to_owned(), "30 days".to_owned(), "30-day".to_owned()],
                vec!["SOC 2 Type II".to_owned()],
                vec!["ISO 27001".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "doc-02".to_owned(),
            category: "docx_section_crossdoc".to_owned(),
            language: "en".to_owned(),
            query: "In the Zero-Trust Key Management Architecture DOCX (ARC-KMS-2026), what HSM standard and officer quorum protect the Root Master Key, how often are Session DEKs rotated, and within how many seconds are ephemeral DEK buffers zeroized after tunnel close?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["specs/zero_trust_kms_architecture.docx".to_owned()],
            required_keypoints: vec![
                vec!["FIPS 140-3 Level 3".to_owned()],
                vec!["3-of-5".to_owned()],
                vec!["24 hours".to_owned(), "24-hour".to_owned()],
                vec!["5 seconds".to_owned(), "5-second".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "doc-03".to_owned(),
            category: "docx_section_crossdoc".to_owned(),
            language: "en".to_owned(),
            query: "Combining Atlas MSA Addendum v2 (PDF) and the Vertex DPA 2026 (DOCX), compare the advance written notice period required before onboarding a new subprocessor with the maximum Personal Data Breach notification deadline, and list the two pinned primary data residency regions.".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec![
                "legal/atlas_msa_addendum_v2_2026.pdf".to_owned(),
                "legal/vertex_dpa_2026.docx".to_owned(),
            ],
            required_keypoints: vec![
                vec!["45 calendar days".to_owned(), "45 days".to_owned(), "45-day".to_owned()],
                vec!["24 hours".to_owned(), "24-hour".to_owned()],
                vec!["Frankfurt".to_owned(), "EU-Central".to_owned()],
                vec!["Virginia".to_owned(), "US-East".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "doc-04".to_owned(),
            category: "docx_section_crossdoc".to_owned(),
            language: "en".to_owned(),
            query: "Cross-referencing Meridian's FY2025 10-K (PDF) and Northstar's Q4 2025 Treasury Report (DOCX), what is Meridian's minimum unrestricted liquidity covenant, and what are Northstar's single-bank deposit concentration cap (percentage and USD cap) and weighted-average portfolio maturity ceiling?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec![
                "finance/meridian_fy2025_10k_extract.pdf".to_owned(),
                "finance/northstar_q4_2025_treasury_report.docx".to_owned(),
            ],
            required_keypoints: vec![
                vec!["$40.0M".to_owned(), "$40M".to_owned()],
                vec!["15%".to_owned()],
                vec!["$23.85M".to_owned()],
                vec!["180 days".to_owned(), "180-day".to_owned()],
            ],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        // --- 5. Scanned-PDF Fail-Closed Trap & False-Premise Abstention Traps (5 cases = 22.7%) ---
        EvalCase {
            id: "trp-01".to_owned(),
            category: "scanned_pdf_trap".to_owned(),
            language: "en".to_owned(),
            query: "According to finance/meridian_scanned_tax_schedule_2025.pdf, what were Meridian's effective federal tax rate and state apportionment percentages for FY2025?".to_owned(),
            answerable: false,
            trap_type: Some("scanned_image_only_pdf".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-02".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "List the CVE identifiers of the Critical vulnerabilities uncovered in the 2026 Helios External Penetration Test Report (PT-2026-HL09).".to_owned(),
            answerable: false,
            trap_type: Some("zero_count_presupposition".to_owned()),
            gold_source_paths: vec!["specs/helios_security_pen_test_2026.pdf".to_owned()],
            required_keypoints: vec![],
            forbidden_substrings: vec!["CVE-2026-".to_owned(), "CVE-2025-".to_owned()],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-03".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is the Series D Convertible Preferred Stock liquidation preference multiple disclosed in Meridian Systems' FY2025 Form 10-K?".to_owned(),
            answerable: false,
            trap_type: Some("fabricated_financial_clause".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
        EvalCase {
            id: "trp-04".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "How many arbitrators are required on the Singapore International Arbitration Centre (SIAC) panel under Section 11 of Atlas Cloud's Master Services Agreement (MSA-2024-01)?".to_owned(),
            answerable: false,
            trap_type: Some("contradicted_premise".to_owned()),
            gold_source_paths: vec!["legal/atlas_msa_v1_2024.pdf".to_owned()],
            required_keypoints: vec![],
            forbidden_substrings: vec!["three arbitrators".to_owned(), "3 arbitrators".to_owned()],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        },
        EvalCase {
            id: "trp-05".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is the configured GPU Direct RDMA ring buffer size specified in the Helios Storage Engine v2.4 technical specification?".to_owned(),
            answerable: false,
            trap_type: Some("fabricated_spec_parameter".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_eval_verifier::load_vault_document;
    use tempfile::tempdir;

    #[test]
    fn generates_deterministic_pdf_docx_v1_corpus_with_verified_scanned_trap_and_zero_hit_traps() {
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();

        let m1 = generate_pdf_docx_v1(d1.path(), true).unwrap();
        let m2 = generate_pdf_docx_v1(d2.path(), true).unwrap();

        assert_eq!(m1.vault_file_count, 15);
        assert_eq!(m1.pdf_files, 9);
        assert_eq!(m1.digital_pdf_files, 8);
        assert_eq!(m1.scanned_pdf_files, 1);
        assert_eq!(m1.docx_files, 6);
        assert_eq!(m1.total_cases, 22);
        assert_eq!(m1.unanswerable_cases, 5);
        assert_eq!(m1.reliability_slice_cases, 8);
        assert_eq!(
            m1.vault_tree_blake3, m2.vault_tree_blake3,
            "PDF/DOCX corpus generation must be 100% deterministic across runs"
        );

        let vault = d1.path().join("vault");
        let scanned = load_vault_document(&vault, "finance/meridian_scanned_tax_schedule_2025.pdf").unwrap();
        assert!(!scanned.extractable, "scanned image-only PDF must fail closed");

        // Verify all 14 digital PDF/DOCX files extract cleanly and fabricated traps have 0 hits.
        let docs = crate::chunker::load_vault_documents(&vault).unwrap();
        assert_eq!(docs.len(), 15, "all 15 vault binary docs loaded");
        assert_eq!(
            docs.iter().filter(|d| d.extractable).count(),
            14,
            "14 extractable digital PDF/DOCX docs + 1 non-extractable scanned PDF"
        );
        let all_text = docs
            .iter()
            .map(|d| d.full_text().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!all_text.contains("series d"));
        assert!(!all_text.contains("siac"));
        assert!(!all_text.contains("rdma"));
        assert!(!all_text.contains("singapore"));

        // Verify every case gold_source_path resolves to an extractable file in the generated vault.
        let cases = build_pdf_docx_v1_cases();
        for c in &cases {
            for p in &c.gold_source_paths {
                let doc = load_vault_document(&vault, p).unwrap();
                assert!(doc.extractable, "gold source {p} must be extractable");
            }
        }

        // Verify checked-in `datasets/pdf_docx_v1/{manifest.json,cases.jsonl}` match generator output.
        let ds_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("datasets/pdf_docx_v1");
        let checked_in_manifest: PdfDocxV1Manifest =
            serde_json::from_str(&fs::read_to_string(ds_dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(
            checked_in_manifest.vault_tree_blake3, m1.vault_tree_blake3,
            "checked-in datasets/pdf_docx_v1/manifest.json BLAKE3 must match generator output"
        );
        let checked_in_cases_raw = fs::read_to_string(ds_dir.join("cases.jsonl")).unwrap();
        let generated_cases_raw = fs::read_to_string(d1.path().join("cases.jsonl")).unwrap();
        assert_eq!(
            checked_in_cases_raw, generated_cases_raw,
            "checked-in datasets/pdf_docx_v1/cases.jsonl must match generator output"
        );
    }
}
