use serde::{Deserialize, Serialize};

/// A single evaluation case in `datasets/<suite>/cases.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalCase {
    pub id: String,
    pub category: String,
    pub language: String,
    pub query: String,
    pub answerable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trap_type: Option<String>,
    #[serde(default)]
    pub gold_source_paths: Vec<String>,
    /// Each inner list contains acceptable canonical equivalents for one required fact.
    /// All outer keypoints must match for deterministic keypoint exactness to pass.
    #[serde(default)]
    pub required_keypoints: Vec<Vec<String>>,
    /// Substrings that indicate a stale fact leak, wrong entity, or contradiction.
    #[serde(default)]
    pub forbidden_substrings: Vec<String>,
    /// Included in the stratified `pass^3` reliability slice.
    #[serde(default)]
    pub reliability_slice: bool,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
}

fn default_difficulty() -> String {
    "standard".to_owned()
}

/// Kind of live on-disk mutation applied mid-benchmark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationKind {
    MarkdownReplace,
    MarkdownDelete,
    MarkdownCreate,
    BinaryReplace,
    BinaryCorrupt,
}

/// A single Live Vault Mutation & Stale-Source evaluation case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutationCase {
    pub id: String,
    pub kind: MutationKind,
    pub target_path: String,
    pub phase1_query: String,
    pub phase1_answerable: bool,
    #[serde(default)]
    pub phase1_expected_keypoints: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation_find: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation_replace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation_content: Option<String>,
    /// Relative path to a pre-generated replacement binary (`.pdf` / `.docx`) inside the dataset dir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation_binary_source: Option<String>,
    /// Delay after disk mutation before issuing the Phase 2 query (milliseconds).
    #[serde(default = "default_settle_ms")]
    pub settle_ms: u64,
    pub phase2_query: String,
    pub phase2_answerable: bool,
    #[serde(default)]
    pub phase2_expected_keypoints: Vec<Vec<String>>,
    /// Stale values from Phase 1 that must NOT appear in the Phase 2 answer.
    #[serde(default)]
    pub phase2_stale_substrings: Vec<String>,
}

fn default_settle_ms() -> u64 {
    150
}

/// Normalized status reported by a system under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerStatus {
    Grounded,
    Partial,
    Abstained,
    Error,
}

/// One verbatim citation returned by a system under test.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Citation {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub quote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_blake3: Option<String>,
}

/// Token usage reported for a single query turn (or sum across multi-step turns).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub cached_prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    /// Chain-of-thought reasoning tokens (subset of `completion_tokens` on DeepSeek/OpenAI thinking models;
    /// defaults to `0` for non-thinking models and legacy pre-v0.4 immutable traces).
    #[serde(default)]
    pub reasoning_tokens: u64,
}

impl TokenUsage {
    pub fn add_assign(&mut self, other: Self) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.cached_prompt_tokens = self.cached_prompt_tokens.saturating_add(other.cached_prompt_tokens);
        self.completion_tokens = self.completion_tokens.saturating_add(other.completion_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(other.reasoning_tokens);
    }
}

/// Normalized response produced by any baseline or black-box HTTP/MCP adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemAnswer {
    pub status: AnswerStatus,
    pub answer_markdown: String,
    #[serde(default)]
    pub citations: Vec<Citation>,
    #[serde(default)]
    pub retrieved_paths: Vec<String>,
    pub latency_ms: u64,
    #[serde(default)]
    pub usage: TokenUsage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
}

/// Deterministic on-disk verification result for a single citation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CitationCheckResult {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub file_exists: bool,
    pub file_extractable: bool,
    pub line_range_valid: bool,
    pub strict_verbatim: bool,
    pub exact_span_match: bool,
    pub window_match: bool,
    pub document_match: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3_matches: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

/// Deterministic verification outcome for a single evaluation case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseVerification {
    pub case_id: String,
    pub category: String,
    pub answerable: bool,
    pub detected_abstained: bool,
    pub file_retrieval_hit: bool,
    pub keypoints_matched: usize,
    pub keypoints_total: usize,
    pub keypoints_passed: bool,
    pub forbidden_hits: Vec<String>,
    pub citation_checks: Vec<CitationCheckResult>,
    pub quote_alignment_rate: f64,
    pub window_alignment_rate: f64,
    pub blake3_all_valid: bool,
    /// Strict end-to-end deterministic pass.
    pub verified_pass: bool,
    /// False Answer on an unanswerable trap.
    pub false_answer: bool,
    /// False Refusal on an answerable case.
    pub false_refusal: bool,
    /// Answer-level correctness regardless of citation strictness (diagnostic).
    pub answer_correct_ignoring_citations: bool,
}

/// One JSONL record written to `results/traces/<system>.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceRecord {
    pub system: String,
    pub model: String,
    pub trial: u32,
    pub case_id: String,
    pub category: String,
    pub language: String,
    pub answerable: bool,
    pub reliability_slice: bool,
    pub query: String,
    pub answer: SystemAnswer,
    pub verification: CaseVerification,
    pub estimated_cost_usd: f64,
}

/// One JSONL record written to `results/traces/mutation.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutationTraceRecord {
    pub system: String,
    pub model: String,
    pub case_id: String,
    pub kind: MutationKind,
    pub target_path: String,
    pub settle_ms: u64,
    pub phase1_answer: SystemAnswer,
    pub phase1_passed: bool,
    pub phase2_answer: SystemAnswer,
    pub phase2_passed: bool,
    pub stale_fact_leak: bool,
    pub stale_hits: Vec<String>,
    pub estimated_cost_usd: f64,
}

/// Atomic claim verdict produced by the cross-family RAGChecker/GaRAGe Rubric #3 judge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimLabel {
    EntailedDirect,
    EntailedComputed,
    Uncited,
    Unsupported,
    Contradicted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rubric3Claim {
    pub claim: String,
    pub cited_locator: Option<String>,
    pub label: ClaimLabel,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rubric3Record {
    pub system: String,
    pub judge_model: String,
    pub case_id: String,
    pub claims: Vec<Rubric3Claim>,
    pub entailed_direct: usize,
    pub entailed_computed: usize,
    pub uncited: usize,
    pub unsupported: usize,
    pub contradicted: usize,
}
