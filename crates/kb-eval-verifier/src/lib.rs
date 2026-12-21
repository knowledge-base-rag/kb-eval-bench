//! Pure-Rust deterministic citation verifier, document loader, statistics, and pricing library
//! for `kb-eval-bench`.

pub mod document;
pub mod pricing;
pub mod schema;
pub mod stats;
pub mod verifier;

pub use document::{DocKind, LoadedDocument, load_vault_document, normalize_rel_path};
pub use pricing::{
    ModelPricing, REASONING_MODEL_MIN_MAX_TOKENS, estimate_cost_usd, estimate_cost_usd_for_endpoint,
    estimate_uncached_cost_usd, is_deepseek_thinking_model, is_loopback_base_url, is_openai_fixed_temperature_model,
    is_reasoning_model, pricing_for_model,
};
pub use schema::*;
pub use stats::{
    BootstrapCi, CostPredictability, ReliabilitySummary, bootstrap_mean_ci, compute_cost_predictability,
    compute_reliability, paired_bootstrap_pvalue, percentile_f64, percentile_u64,
};
pub use verifier::{
    detect_abstention, detect_zero_none_correction, extract_pdf_page_text, is_stale_hit_only_consistency_note,
    normalize_cjk_spacing, text_matches_variant, verify_case, verify_citation,
};
