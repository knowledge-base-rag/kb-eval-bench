//! Pure-Rust deterministic citation verifier, document loader, statistics, and pricing library
//! for `kb-eval-bench`.

pub mod document;
pub mod pricing;
pub mod schema;
pub mod stats;
pub mod verifier;

pub use document::{DocKind, LoadedDocument, load_vault_document, normalize_rel_path};
pub use pricing::{ModelPricing, estimate_cost_usd, pricing_for_model};
pub use schema::*;
pub use stats::{
    BootstrapCi, ReliabilitySummary, bootstrap_mean_ci, compute_reliability, paired_bootstrap_pvalue, percentile_u64,
};
pub use verifier::{
    detect_abstention, detect_zero_none_correction, extract_pdf_page_text, is_stale_hit_only_consistency_note,
    normalize_cjk_spacing, text_matches_variant, verify_case, verify_citation,
};
