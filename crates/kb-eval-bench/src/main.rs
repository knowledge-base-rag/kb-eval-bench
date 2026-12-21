mod adapter;
mod agentic;
mod baselines;
mod bm25;
mod chunker;
mod demo;
mod embeddings;
mod fetch_scale;
mod judge;
mod llm;
mod mutation;
mod pdf_docx_v1;
mod report;
mod scale_v2;

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use kb_eval_verifier::{EvalCase, MutationCase, TraceRecord, is_loopback_base_url, verify_case};

use crate::adapter::{AdapterConfig, BlackBoxAdapter};
use crate::agentic::{DEFAULT_AGENTIC_MAX_TURNS, run_agentic_open};
use crate::baselines::{
    build_long_context_capped_corpus, build_long_context_corpus, estimate_prompt_tokens, run_bm25_fixed,
    run_hybrid_open, run_long_context,
};
use crate::bm25::Bm25Index;
use crate::chunker::{chunk_fixed_window, chunk_heading_aware, load_vault_documents};
use crate::embeddings::{EmbeddingClient, EmbeddingConfig, HybridIndex};
use crate::judge::{JudgeBackend, judge_trace_record};
use crate::llm::{BudgetGuard, LlmClient, LlmConfig};
use crate::mutation::{
    BaselineMutationOptions, measure_incremental_update_ms, run_mutation_track_adapter, run_mutation_track_baseline,
};
use crate::report::{SystemMeta, compute_benchmark_summary, load_jsonl, render_results_markdown};

#[derive(Parser)]
#[command(
    name = "kb-eval-bench",
    version,
    about = "Open-source black-box citation-verification & personal-KB RAG benchmark"
)]
struct Cli {
    /// Run a $0, zero-API-key, <1s smoke test of the deterministic citation verifier & statistics engine.
    #[arg(long)]
    offline_demo: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Run benchmark cases against open baselines and/or a black-box HTTP/MCP adapter.
    Run {
        /// Dataset directory containing `vault/` and `cases.jsonl`.
        #[arg(long, default_value = "datasets/personal_kb_v1")]
        dataset_dir: PathBuf,

        /// Output directory for `traces/*.jsonl` and `pareto_meta.json`.
        #[arg(long, default_value = "results")]
        out_dir: PathBuf,

        /// Comma-separated list of built-in systems (`bm25-fixed,hybrid-open,agentic-open,long-context,long-context-1m,long-context-128k`).
        #[arg(long, default_value = "bm25-fixed,hybrid-open,long-context")]
        systems: String,

        /// Optional suffix appended to built-in system IDs and trace filenames (e.g. `-reasoner` -> `long-context-1m-reasoner.jsonl`).
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        system_suffix: String,

        /// Maximum estimated prompt tokens for the recency-capped `long-context-128k` baseline.
        #[arg(long, default_value_t = 92_000)]
        long_context_max_tokens: usize,

        /// Maximum tool-calling turns for the equal-compute `agentic-open` baseline (default: 8).
        #[arg(long, default_value_t = DEFAULT_AGENTIC_MAX_TURNS)]
        agentic_max_turns: usize,

        /// Optional disk cache directory for `hybrid-open` / `agentic-open` dense embeddings.
        #[arg(long, env = "KB_BENCH_EMBED_CACHE_DIR")]
        embed_cache_dir: Option<PathBuf>,

        /// Optional JSON adapter config for a black-box HTTP REST or MCP endpoint (repeatable).
        #[arg(long)]
        adapter: Vec<PathBuf>,

        /// OpenAI-compatible LLM base URL for baselines (e.g. `https://api.deepseek.com/v1` or local Ollama `http://127.0.0.1:11434/v1`).
        #[arg(
            long,
            alias = "base-url",
            env = "KB_BENCH_LLM_BASE_URL",
            default_value = "https://api.deepseek.com/v1"
        )]
        llm_base_url: String,

        /// LLM model ID for baselines.
        #[arg(long, env = "KB_BENCH_LLM_MODEL", default_value = "deepseek-chat")]
        llm_model: String,

        /// LLM API key (never written to traces or reports).
        #[arg(long, env = "KB_BENCH_LLM_API_KEY", default_value = "")]
        llm_api_key: String,

        /// Local/OpenAI-compatible embedding server URL for `hybrid-open`.
        #[arg(long, env = "KB_BENCH_EMBED_URL")]
        embed_url: Option<String>,

        /// Embedding model ID (default: `intfloat/multilingual-e5-small`).
        #[arg(long, env = "KB_BENCH_EMBED_MODEL", default_value = "intfloat/multilingual-e5-small")]
        embed_model: String,

        /// Number of consecutive trials on `reliability_slice` cases (`pass^k`; default 3).
        #[arg(long, default_value_t = 3)]
        pass_k: u32,

        /// Hard USD budget guardrail across all LLM calls in this invocation.
        #[arg(long, default_value_t = 8.0)]
        max_budget_usd: f64,

        /// Maximum concurrent in-flight benchmark queries (default: 4).
        #[arg(long, default_value_t = 4)]
        concurrency: usize,

        /// Optional max cases limit for quick dry-runs.
        #[arg(long)]
        limit: Option<usize>,

        /// Only run cases with `reliability_slice == true`.
        #[arg(long)]
        reliability_only: bool,
    },

    /// Run the Live Vault Mutation & Stale PDF/DOCX track.
    Mutate {
        #[arg(long, default_value = "datasets/personal_kb_v1")]
        dataset_dir: PathBuf,

        #[arg(long, default_value = "results")]
        out_dir: PathBuf,

        /// Comma-separated baselines (`bm25-fixed,hybrid-open,long-context,long-context-128k`, or empty when running adapter only).
        #[arg(long, default_value = "bm25-fixed,hybrid-open,long-context")]
        systems: String,

        /// Maximum estimated prompt tokens for the recency-capped `long-context-128k` baseline.
        #[arg(long, default_value_t = 92_000)]
        long_context_max_tokens: usize,

        /// Optional black-box HTTP/MCP adapter config.
        #[arg(long)]
        adapter: Option<PathBuf>,

        /// Isolated live vault directory watched by the black-box adapter (required when `--adapter` is set).
        #[arg(long)]
        live_vault_dir: Option<PathBuf>,

        #[arg(
            long,
            alias = "base-url",
            env = "KB_BENCH_LLM_BASE_URL",
            default_value = "https://api.deepseek.com/v1"
        )]
        llm_base_url: String,

        #[arg(long, env = "KB_BENCH_LLM_MODEL", default_value = "deepseek-chat")]
        llm_model: String,

        #[arg(long, env = "KB_BENCH_LLM_API_KEY", default_value = "")]
        llm_api_key: String,

        #[arg(long, env = "KB_BENCH_EMBED_URL")]
        embed_url: Option<String>,

        #[arg(long, env = "KB_BENCH_EMBED_MODEL", default_value = "intfloat/multilingual-e5-small")]
        embed_model: String,

        #[arg(long, default_value_t = 4.0)]
        max_budget_usd: f64,
    },

    /// Run cross-family RAGChecker/GaRAGe Rubric #3 atomic claim entailment over saved traces.
    Judge {
        #[arg(long, default_value = "datasets/personal_kb_v1")]
        dataset_dir: PathBuf,

        #[arg(long, default_value = "results")]
        results_dir: PathBuf,

        /// Judge backend: `agy-run` ($0 Gemini 4 Neon) or `openai`.
        #[arg(long, default_value = "agy-run")]
        provider: String,

        /// Path to `agy-run` binary when `--provider agy-run`.
        #[arg(long, default_value = "agy-run")]
        agy_bin: String,

        /// Judge model name.
        #[arg(long, default_value = "gemini-4-neon")]
        judge_model: String,

        /// OpenAI-compatible judge base URL (when `--provider openai`).
        #[arg(long, env = "KB_BENCH_JUDGE_BASE_URL")]
        judge_base_url: Option<String>,

        /// OpenAI-compatible judge API key (when `--provider openai`).
        #[arg(long, env = "KB_BENCH_JUDGE_API_KEY", default_value = "")]
        judge_api_key: String,

        /// Optional max cases per system to judge.
        #[arg(long)]
        max_per_system: Option<usize>,

        /// Only judge `reliability_slice` cases.
        #[arg(long)]
        reliability_only: bool,

        /// Optional comma-separated list of system stems to judge (merges into existing `judge_rubric3.jsonl`).
        #[arg(long)]
        only_systems: Option<String>,

        /// Maximum concurrent judge calls (default: 4).
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
    },

    /// Aggregate `results/traces/*.jsonl` into `results/summary.json` and print/write Markdown tables.
    Report {
        #[arg(long, default_value = "results")]
        results_dir: PathBuf,

        #[arg(long, default_value = "personal_kb_v1")]
        dataset_name: String,

        /// Timestamp label recorded in summary.json & report header.
        #[arg(long, default_value = "2026-12-17")]
        date: String,

        /// Optional Markdown output file path (e.g., `RESULTS.generated.md`).
        #[arg(long)]
        out_md: Option<PathBuf>,
    },

    /// Fetch a reproducible 5,000+ note public Markdown vault and benchmark scale indexing/storage.
    FetchScale {
        /// Public source: `obsidian-help` or `kubernetes-docs`.
        #[arg(long, default_value = "obsidian-help")]
        source: String,

        #[arg(long, default_value = ".hillclimb/scale")]
        out_dir: PathBuf,
    },

    /// Fetch the pinned external real-world `obsidianmd/obsidian-help` corpus (`datasets/obsidian_help_v1/vault`).
    FetchObsidianHelp {
        #[arg(long, default_value = "datasets/obsidian_help_v1")]
        out_dir: PathBuf,

        /// Optional explicit commit SHA override (defaults to `manifest.json` pin).
        #[arg(long)]
        commit: Option<String>,

        /// Verify checkout commit SHA and `vault_tree_blake3` against `manifest.json`.
        #[arg(long)]
        verify_manifest: bool,
    },

    /// Deterministically generate the 1,240-file `datasets/scale_kb_v2` corpus and verify manifest hashes.
    GenerateScaleV2 {
        #[arg(long, default_value = "datasets/scale_kb_v2")]
        out_dir: PathBuf,

        /// Verify generated vault/mutations BLAKE3 tree hashes against an existing `manifest.json`
        /// instead of overwriting `cases.jsonl`/`mutation_cases.jsonl`/`manifest.json`.
        #[arg(long)]
        verify_manifest: bool,
    },

    /// Deterministically generate the 15-file digital PDF & DOCX verification corpus (`datasets/pdf_docx_v1`).
    GeneratePdfDocxV1 {
        #[arg(long, default_value = "datasets/pdf_docx_v1")]
        out_dir: PathBuf,

        /// Verify generated vault BLAKE3 tree hash against an existing `manifest.json`
        /// instead of overwriting `cases.jsonl`/`manifest.json`.
        #[arg(long)]
        verify_manifest: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.offline_demo {
        return demo::run_offline_demo();
    }

    let Some(cmd) = cli.command else {
        println!("Run `kb-eval-bench --offline-demo` for a $0 smoke test, or `--help` for all commands.");
        return Ok(());
    };

    match cmd {
        Commands::Run {
            dataset_dir,
            out_dir,
            systems,
            system_suffix,
            long_context_max_tokens,
            agentic_max_turns,
            embed_cache_dir,
            adapter,
            llm_base_url,
            llm_model,
            llm_api_key,
            embed_url,
            embed_model,
            pass_k,
            max_budget_usd,
            concurrency,
            limit,
            reliability_only,
        } => {
            validate_system_suffix(&system_suffix)?;
            let max_conc = concurrency.max(1);
            let vault_dir = Arc::new(dataset_dir.join("vault"));
            ensure_vault_dir_exists(&dataset_dir, &vault_dir)?;
            let cases_path = dataset_dir.join("cases.jsonl");
            let mut cases: Vec<EvalCase> = load_jsonl(&cases_path)?;
            if reliability_only {
                cases.retain(|c| c.reliability_slice);
            }
            if let Some(lim) = limit {
                cases.truncate(lim);
            }
            if cases.is_empty() {
                bail!("no evaluation cases found in {}", cases_path.display());
            }

            let traces_dir = out_dir.join("traces");
            fs::create_dir_all(&traces_dir)?;
            let budget = BudgetGuard::new(max_budget_usd);

            let embedder = match embed_url {
                Some(url) if !url.trim().is_empty() => Some(Arc::new(EmbeddingClient::new(EmbeddingConfig {
                    base_url: url,
                    model: embed_model.clone(),
                    api_key: None,
                })?)),
                _ => None,
            };

            let sys_list: Vec<String> = systems
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();

            let mut metas = load_existing_meta(&out_dir)?;

            if !sys_list.is_empty() {
                if llm_api_key.trim().is_empty() && !is_loopback_base_url(&llm_base_url) {
                    bail!(
                        "KB_BENCH_LLM_API_KEY / --llm-api-key is required for remote endpoints ({}) when running live baselines ({:?}); local loopback endpoints like Ollama (`http://127.0.0.1:11434/v1`) require no API key",
                        llm_base_url,
                        sys_list
                    );
                }
                let llm = Arc::new(LlmClient::new(
                    LlmConfig {
                        base_url: llm_base_url,
                        model: llm_model.clone(),
                        api_key: llm_api_key,
                    },
                    budget.clone(),
                )?);
                let docs = Arc::new(load_vault_documents(&vault_dir)?);
                let needs_inc_ms = sys_list
                    .iter()
                    .any(|s| matches!(s.as_str(), "bm25-fixed" | "hybrid-open" | "agentic-open"));
                let (bm25_inc_ms, hybrid_inc_ms) = if needs_inc_ms {
                    measure_incremental_update_ms(&vault_dir, embedder.as_deref(), &embed_model).await?
                } else {
                    (0, 0)
                };

                for sys in &sys_list {
                    let trace_sys = format!("{sys}{system_suffix}");
                    let trace_path = traces_dir.join(format!("{trace_sys}.jsonl"));
                    let mut out_records = Vec::new();
                    println!(
                        "Running baseline '{trace_sys}' (kind '{sys}') on {} cases (pass_k={pass_k}, concurrency={max_conc})...",
                        cases.len()
                    );
                    let sem = Arc::new(Semaphore::new(max_conc));
                    let mut join_set: JoinSet<Result<TraceRecord>> = JoinSet::new();

                    match sys.as_str() {
                        "bm25-fixed" => {
                            let idx = Arc::new(Bm25Index::build(chunk_fixed_window(&docs, 500, 100)));
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: idx.persisted_bytes(),
                                    incremental_update_ms: bm25_inc_ms,
                                    architecture_note: "500-char fixed-window chunks + CJK Okapi BM25 top-8".to_owned(),
                                },
                            );
                            for case in &cases {
                                let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                for trial in 1..=trials {
                                    let sem_c = sem.clone();
                                    let idx_c = idx.clone();
                                    let llm_c = llm.clone();
                                    let vault_c = vault_dir.clone();
                                    let case_c = case.clone();
                                    let sys_c = trace_sys.clone();
                                    let model_c = llm_model.clone();
                                    join_set.spawn(async move {
                                        let _permit = sem_c.acquire_owned().await?;
                                        let (ans, cost) = run_bm25_fixed(&idx_c, &llm_c, &case_c.query, 8).await?;
                                        let ver = verify_case(&vault_c, &case_c, &ans);
                                        Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                                    });
                                }
                            }
                        }
                        "hybrid-open" => {
                            let chunks = chunk_heading_aware(&docs, 950, 24, 2);
                            let idx = Arc::new(
                                HybridIndex::build_with_cache(
                                    chunks,
                                    embedder.as_deref(),
                                    &embed_model,
                                    embed_cache_dir.as_deref(),
                                )
                                .await?,
                            );
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: idx.persisted_bytes(),
                                    incremental_update_ms: hybrid_inc_ms,
                                    architecture_note: format!(
                                        "Heading-aware chunks + CJK BM25 + {} RRF (k=60) top-10",
                                        embed_model
                                    ),
                                },
                            );
                            for case in &cases {
                                let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                for trial in 1..=trials {
                                    let sem_c = sem.clone();
                                    let idx_c = idx.clone();
                                    let emb_c = embedder.clone();
                                    let llm_c = llm.clone();
                                    let vault_c = vault_dir.clone();
                                    let case_c = case.clone();
                                    let sys_c = trace_sys.clone();
                                    let model_c = llm_model.clone();
                                    join_set.spawn(async move {
                                        let _permit = sem_c.acquire_owned().await?;
                                        let (ans, cost) =
                                            run_hybrid_open(&idx_c, emb_c.as_deref(), &llm_c, &case_c.query, 10)
                                                .await?;
                                        let ver = verify_case(&vault_c, &case_c, &ans);
                                        Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                                    });
                                }
                            }
                        }
                        "agentic-open" => {
                            let chunks = chunk_heading_aware(&docs, 950, 24, 2);
                            let idx = Arc::new(
                                HybridIndex::build_with_cache(
                                    chunks,
                                    embedder.as_deref(),
                                    &embed_model,
                                    embed_cache_dir.as_deref(),
                                )
                                .await?,
                            );
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: idx.persisted_bytes(),
                                    incremental_update_ms: hybrid_inc_ms,
                                    architecture_note: format!(
                                        "Equal-compute multi-step tool-calling RAG (search_chunks + read_lines + list_files over hybrid-open BM25 + {}, max {} turns; no Read-Ledger verifier or HippoRAG)",
                                        embed_model, agentic_max_turns
                                    ),
                                },
                            );
                            for case in &cases {
                                let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                for trial in 1..=trials {
                                    let sem_c = sem.clone();
                                    let idx_c = idx.clone();
                                    let docs_c = docs.clone();
                                    let emb_c = embedder.clone();
                                    let llm_c = llm.clone();
                                    let vault_c = vault_dir.clone();
                                    let case_c = case.clone();
                                    let sys_c = trace_sys.clone();
                                    let model_c = llm_model.clone();
                                    join_set.spawn(async move {
                                        let _permit = sem_c.acquire_owned().await?;
                                        let (ans, cost) = run_agentic_open(
                                            &vault_c,
                                            &docs_c,
                                            &idx_c,
                                            emb_c.as_deref(),
                                            &llm_c,
                                            &case_c.query,
                                            agentic_max_turns,
                                        )
                                        .await?;
                                        let ver = verify_case(&vault_c, &case_c, &ans);
                                        Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                                    });
                                }
                            }
                        }
                        "long-context-1m" => {
                            let (corpus, all_paths) = build_long_context_corpus(&docs);
                            let est_tokens = estimate_prompt_tokens(&corpus);
                            println!(
                                "  {trace_sys} packed ALL {} files ({:.2} MiB, ~{} est tokens); running 2 sequential warmup queries to verify prefix cache...",
                                docs.len(),
                                corpus.len() as f64 / (1024.0 * 1024.0),
                                est_tokens
                            );

                            // Sequential warmup query #1 (primes provider KV prefix cache).
                            let first_case = &cases[0];
                            let (first_ans, first_cost) =
                                run_long_context(&corpus, &all_paths, &llm, &first_case.query).await?;
                            let first_ver = verify_case(&vault_dir, first_case, &first_ans);
                            let overflow_err = if first_ans.status == kb_eval_verifier::AnswerStatus::Error {
                                first_ans.raw_error.clone()
                            } else {
                                None
                            };
                            let hit1_pct = if first_ans.usage.prompt_tokens > 0 {
                                first_ans.usage.cached_prompt_tokens as f64 / first_ans.usage.prompt_tokens as f64
                                    * 100.0
                            } else {
                                0.0
                            };
                            println!(
                                "  warmup #1 ({}): prompt={}, cached={} ({:.2}%), completion={}, reasoning={}, cost=${:.5}, pass={}",
                                first_case.id,
                                first_ans.usage.prompt_tokens,
                                first_ans.usage.cached_prompt_tokens,
                                hit1_pct,
                                first_ans.usage.completion_tokens,
                                first_ans.usage.reasoning_tokens,
                                first_cost,
                                first_ver.verified_pass
                            );
                            let first_prompt_tok = first_ans.usage.prompt_tokens;
                            out_records.push(make_trace(
                                &trace_sys, &llm_model, 1, first_case, first_ans, first_ver, first_cost,
                            ));

                            let arch_note = if let Some(ref err_msg) = overflow_err {
                                format!(
                                    "Full vault stuffed into 1M-window prompt ({:.2} MiB, ~{} est tokens; API context overflow: {})",
                                    corpus.len() as f64 / (1024.0 * 1024.0),
                                    est_tokens,
                                    err_msg.chars().take(160).collect::<String>()
                                )
                            } else {
                                format!(
                                    "Full vault stuffed into 1M-window prompt ({:.2} MiB, {} verified prompt tokens, sequential prefix-cached; 0 B persisted, full-vault egress every call)",
                                    corpus.len() as f64 / (1024.0 * 1024.0),
                                    first_prompt_tok
                                )
                            };
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: 0,
                                    incremental_update_ms: 0,
                                    architecture_note: arch_note,
                                },
                            );

                            if let Some(ref err_msg) = overflow_err {
                                println!("  [overflow] {trace_sys} exceeded API window on warmup #1: {err_msg}");
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let ans = kb_eval_verifier::SystemAnswer {
                                            status: kb_eval_verifier::AnswerStatus::Error,
                                            answer_markdown: String::new(),
                                            citations: Vec::new(),
                                            retrieved_paths: Vec::new(),
                                            latency_ms: 0,
                                            usage: kb_eval_verifier::TokenUsage::default(),
                                            raw_error: Some(err_msg.clone()),
                                            trace_id: None,
                                        };
                                        let ver = verify_case(&vault_dir, case, &ans);
                                        out_records
                                            .push(make_trace(&trace_sys, &llm_model, trial, case, ans, ver, 0.0));
                                    }
                                }
                            } else {
                                // Run remaining cases strictly sequentially (concurrency = 1) so DeepSeek
                                // prefix cache remains ~99.9% warm and spend stays minimal.
                                let mut checked_warmup2 = false;
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let (ans, cost) =
                                            run_long_context(&corpus, &all_paths, &llm, &case.query).await?;
                                        let ver = verify_case(&vault_dir, case, &ans);
                                        let hit_pct = if ans.usage.prompt_tokens > 0 {
                                            ans.usage.cached_prompt_tokens as f64 / ans.usage.prompt_tokens as f64
                                                * 100.0
                                        } else {
                                            0.0
                                        };
                                        if !checked_warmup2 {
                                            checked_warmup2 = true;
                                            println!(
                                                "  warmup #2 ({}): prompt={}, cached={} ({:.2}%), completion={}, reasoning={}, cost=${:.5}, pass={}",
                                                case.id,
                                                ans.usage.prompt_tokens,
                                                ans.usage.cached_prompt_tokens,
                                                hit_pct,
                                                ans.usage.completion_tokens,
                                                ans.usage.reasoning_tokens,
                                                cost,
                                                ver.verified_pass
                                            );
                                            if ans.usage.prompt_tokens > 200_000 && hit_pct < 75.0 {
                                                out_records.push(make_trace(
                                                    &trace_sys, &llm_model, trial, case, ans, ver, cost,
                                                ));
                                                write_jsonl(&trace_path, &out_records)?;
                                                bail!(
                                                    "aborting {trace_sys} after warmup #2: prefix cache hit rate was {:.1}% (<75%), preventing uncached spend spike",
                                                    hit_pct
                                                );
                                            }
                                        } else if (idx + 1) % 8 == 0 || idx + 1 == cases.len() {
                                            println!(
                                                "  [{}/{}] {}: cached={:.1}%, reasoning={}, cost=${:.5}, cum=${:.4}, pass={}",
                                                idx + 1,
                                                cases.len(),
                                                case.id,
                                                hit_pct,
                                                ans.usage.reasoning_tokens,
                                                cost,
                                                budget.spent_usd(),
                                                ver.verified_pass
                                            );
                                        }
                                        out_records
                                            .push(make_trace(&trace_sys, &llm_model, trial, case, ans, ver, cost));
                                    }
                                }
                            }
                        }
                        "long-context" => {
                            let (corpus, all_paths) = build_long_context_corpus(&docs);
                            let est_tokens = estimate_prompt_tokens(&corpus);
                            let corpus = Arc::new(corpus);
                            let all_paths = Arc::new(all_paths);

                            // Probe Case 0 Trial 1 first: warms prefix cache on small vaults and
                            // captures real API context-length overflow cleanly on large vaults
                            // without spamming redundant HTTP 400 calls.
                            let first_case = &cases[0];
                            let (first_ans, first_cost) =
                                run_long_context(&corpus, &all_paths, &llm, &first_case.query).await?;
                            let first_ver = verify_case(&vault_dir, first_case, &first_ans);
                            let overflow_err = if first_ans.status == kb_eval_verifier::AnswerStatus::Error {
                                first_ans.raw_error.clone()
                            } else {
                                None
                            };
                            out_records.push(make_trace(
                                &trace_sys, &llm_model, 1, first_case, first_ans, first_ver, first_cost,
                            ));

                            let arch_note = if let Some(ref err_msg) = overflow_err {
                                format!(
                                    "Full vault stuffed into prompt ({} KiB, ~{} est tokens; API context overflow: {})",
                                    corpus.len() / 1024,
                                    est_tokens,
                                    err_msg.chars().take(160).collect::<String>()
                                )
                            } else {
                                format!(
                                    "Full vault stuffed into prompt ({} KiB, ~{} est tokens, prefix-cached; stateless 0 B persisted)",
                                    corpus.len() / 1024,
                                    est_tokens
                                )
                            };
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: 0,
                                    incremental_update_ms: 0,
                                    architecture_note: arch_note,
                                },
                            );

                            if let Some(ref err_msg) = overflow_err {
                                println!("  [overflow] Full-vault {trace_sys} exceeded API window on probe: {err_msg}");
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let ans = kb_eval_verifier::SystemAnswer {
                                            status: kb_eval_verifier::AnswerStatus::Error,
                                            answer_markdown: String::new(),
                                            citations: Vec::new(),
                                            retrieved_paths: Vec::new(),
                                            latency_ms: 0,
                                            usage: kb_eval_verifier::TokenUsage::default(),
                                            raw_error: Some(err_msg.clone()),
                                            trace_id: None,
                                        };
                                        let ver = verify_case(&vault_dir, case, &ans);
                                        out_records
                                            .push(make_trace(&trace_sys, &llm_model, trial, case, ans, ver, 0.0));
                                    }
                                }
                            } else {
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let sem_c = sem.clone();
                                        let corp_c = corpus.clone();
                                        let paths_c = all_paths.clone();
                                        let llm_c = llm.clone();
                                        let vault_c = vault_dir.clone();
                                        let case_c = case.clone();
                                        let sys_c = trace_sys.clone();
                                        let model_c = llm_model.clone();
                                        join_set.spawn(async move {
                                            let _permit = sem_c.acquire_owned().await?;
                                            let (ans, cost) =
                                                run_long_context(&corp_c, &paths_c, &llm_c, &case_c.query).await?;
                                            let ver = verify_case(&vault_c, &case_c, &ans);
                                            Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                                        });
                                    }
                                }
                            }
                        }
                        "long-context-128k" => {
                            let (corpus, included_paths, included_count, est_tokens) =
                                build_long_context_capped_corpus(&docs, long_context_max_tokens);
                            let corpus = Arc::new(corpus);
                            let included_paths = Arc::new(included_paths);
                            println!(
                                "  {trace_sys} packed {}/{} newest files ({} KiB, ~{} est tokens); warming prefix cache on case 1...",
                                included_count,
                                docs.len(),
                                corpus.len() / 1024,
                                est_tokens
                            );
                            metas.insert(
                                trace_sys.clone(),
                                SystemMeta {
                                    system: trace_sys.clone(),
                                    model: llm_model.clone(),
                                    persisted_server_bytes: 0,
                                    incremental_update_ms: 0,
                                    architecture_note: format!(
                                        "Recency-capped 128K-safe window ({}/{} newest files, {} KiB, ~{} est tokens, prefix-cached; 0 B persisted)",
                                        included_count,
                                        docs.len(),
                                        corpus.len() / 1024,
                                        est_tokens
                                    ),
                                },
                            );

                            // Warm up the provider prefix cache with Case 0 Trial 1 before concurrent workers launch.
                            let first_case = &cases[0];
                            let (first_ans, first_cost) =
                                run_long_context(&corpus, &included_paths, &llm, &first_case.query).await?;
                            let first_ver = verify_case(&vault_dir, first_case, &first_ans);
                            let overflow_err = if first_ans.status == kb_eval_verifier::AnswerStatus::Error {
                                first_ans.raw_error.clone()
                            } else {
                                None
                            };
                            println!(
                                "  warmup probe: prompt_tokens={}, cached_tokens={}, completion_tokens={}, reasoning_tokens={}, cost=${:.5}",
                                first_ans.usage.prompt_tokens,
                                first_ans.usage.cached_prompt_tokens,
                                first_ans.usage.completion_tokens,
                                first_ans.usage.reasoning_tokens,
                                first_cost
                            );
                            out_records.push(make_trace(
                                &trace_sys, &llm_model, 1, first_case, first_ans, first_ver, first_cost,
                            ));

                            if let Some(ref err_msg) = overflow_err {
                                println!("  [overflow] {trace_sys} exceeded API window on warmup probe: {err_msg}");
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let ans = kb_eval_verifier::SystemAnswer {
                                            status: kb_eval_verifier::AnswerStatus::Error,
                                            answer_markdown: String::new(),
                                            citations: Vec::new(),
                                            retrieved_paths: Vec::new(),
                                            latency_ms: 0,
                                            usage: kb_eval_verifier::TokenUsage::default(),
                                            raw_error: Some(err_msg.clone()),
                                            trace_id: None,
                                        };
                                        let ver = verify_case(&vault_dir, case, &ans);
                                        out_records
                                            .push(make_trace(&trace_sys, &llm_model, trial, case, ans, ver, 0.0));
                                    }
                                }
                            } else {
                                let capped_sem = Arc::new(Semaphore::new(max_conc.min(2)));
                                for (idx, case) in cases.iter().enumerate() {
                                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                                    let start_trial = if idx == 0 { 2 } else { 1 };
                                    for trial in start_trial..=trials {
                                        let sem_c = capped_sem.clone();
                                        let corp_c = corpus.clone();
                                        let paths_c = included_paths.clone();
                                        let llm_c = llm.clone();
                                        let vault_c = vault_dir.clone();
                                        let case_c = case.clone();
                                        let sys_c = trace_sys.clone();
                                        let model_c = llm_model.clone();
                                        join_set.spawn(async move {
                                            let _permit = sem_c.acquire_owned().await?;
                                            let (ans, cost) =
                                                run_long_context(&corp_c, &paths_c, &llm_c, &case_c.query).await?;
                                            let ver = verify_case(&vault_c, &case_c, &ans);
                                            Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                                        });
                                    }
                                }
                            }
                        }
                        other => bail!("unknown built-in system '{other}'"),
                    }

                    while let Some(res) = join_set.join_next().await {
                        out_records.push(res??);
                    }
                    out_records.sort_by(|a, b| a.case_id.cmp(&b.case_id).then_with(|| a.trial.cmp(&b.trial)));

                    write_jsonl(&trace_path, &out_records)?;
                    println!(
                        "  -> Saved {} records to {} (cumulative spend: ${:.4})",
                        out_records.len(),
                        trace_path.display(),
                        budget.spent_usd()
                    );
                }
            }

            // Run any black-box HTTP/MCP adapters
            for adapter_path in &adapter {
                let cfg = AdapterConfig::load(adapter_path)?;
                let sys_name = cfg.name.clone();
                let cost_model = cfg.cost_model.clone();
                let persisted = cfg.persisted_server_bytes;
                let note = cfg.architecture_note.clone();
                let black_box = Arc::new(BlackBoxAdapter::new(cfg, budget.clone())?);
                println!(
                    "Running black-box adapter '{}' on {} cases (pass_k={pass_k}, concurrency={max_conc})...",
                    sys_name,
                    cases.len()
                );

                metas.insert(
                    sys_name.clone(),
                    SystemMeta {
                        system: sys_name.clone(),
                        model: cost_model.clone(),
                        persisted_server_bytes: persisted,
                        incremental_update_ms: 150,
                        architecture_note: note,
                    },
                );

                let sem = Arc::new(Semaphore::new(max_conc));
                let mut join_set: JoinSet<Result<TraceRecord>> = JoinSet::new();
                for case in &cases {
                    let trials = if case.reliability_slice { pass_k.max(1) } else { 1 };
                    for trial in 1..=trials {
                        let sem_c = sem.clone();
                        let bb_c = black_box.clone();
                        let vault_c = vault_dir.clone();
                        let case_c = case.clone();
                        let sys_c = sys_name.clone();
                        let model_c = cost_model.clone();
                        join_set.spawn(async move {
                            let _permit = sem_c.acquire_owned().await?;
                            let (ans, cost) = bb_c.ask(&case_c.query).await?;
                            let ver = verify_case(&vault_c, &case_c, &ans);
                            Ok(make_trace(&sys_c, &model_c, trial, &case_c, ans, ver, cost))
                        });
                    }
                }
                let mut out_records = Vec::new();
                while let Some(res) = join_set.join_next().await {
                    out_records.push(res??);
                }
                out_records.sort_by(|a, b| a.case_id.cmp(&b.case_id).then_with(|| a.trial.cmp(&b.trial)));
                let trace_path = traces_dir.join(format!("{sys_name}.jsonl"));
                write_jsonl(&trace_path, &out_records)?;
                println!(
                    "  -> Saved {} records to {} (cumulative spend: ${:.4})",
                    out_records.len(),
                    trace_path.display(),
                    budget.spent_usd()
                );
            }

            save_meta(&out_dir, &metas)?;
            println!("Done. Total estimated LLM spend this run: ${:.4}", budget.spent_usd());
            Ok(())
        }

        Commands::Mutate {
            dataset_dir,
            out_dir,
            systems,
            long_context_max_tokens,
            adapter,
            live_vault_dir,
            llm_base_url,
            llm_model,
            llm_api_key,
            embed_url,
            embed_model,
            max_budget_usd,
        } => {
            let vault_dir = dataset_dir.join("vault");
            let sys_list: Vec<String> = systems
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if !sys_list.is_empty() {
                ensure_vault_dir_exists(&dataset_dir, &vault_dir)?;
            }
            let cases: Vec<MutationCase> = load_jsonl(&dataset_dir.join("mutation_cases.jsonl"))?;
            if cases.is_empty() {
                bail!("no mutation cases found");
            }
            let traces_dir = out_dir.join("traces");
            fs::create_dir_all(&traces_dir)?;
            let mut_path = traces_dir.join("mutation.jsonl");

            let budget = BudgetGuard::new(max_budget_usd);
            let embedder = match embed_url {
                Some(url) if !url.trim().is_empty() => Some(EmbeddingClient::new(EmbeddingConfig {
                    base_url: url,
                    model: embed_model.clone(),
                    api_key: None,
                })?),
                _ => None,
            };

            let mut all_new = Vec::new();
            if !sys_list.is_empty() {
                if llm_api_key.trim().is_empty() && !is_loopback_base_url(&llm_base_url) {
                    bail!(
                        "KB_BENCH_LLM_API_KEY / --llm-api-key required for remote endpoint ({llm_base_url}) during baseline mutation run"
                    );
                }
                let llm = LlmClient::new(
                    LlmConfig {
                        base_url: llm_base_url,
                        model: llm_model,
                        api_key: llm_api_key,
                    },
                    budget.clone(),
                )?;
                for sys in &sys_list {
                    println!(
                        "Running Live Vault Mutation track on baseline '{sys}' ({} cases)...",
                        cases.len()
                    );
                    let opts = BaselineMutationOptions {
                        system_name: sys,
                        vault_src: &vault_dir,
                        dataset_dir: &dataset_dir,
                        llm: &llm,
                        embedder: embedder.as_ref(),
                        embed_model: &embed_model,
                        long_context_max_tokens,
                    };
                    let recs = run_mutation_track_baseline(&opts, &cases).await?;
                    all_new.extend(recs);
                }
            }

            if let Some(adapter_path) = adapter {
                let live_dir = live_vault_dir.ok_or_else(|| {
                    anyhow::anyhow!("--live-vault-dir is required when running mutation track with --adapter")
                })?;
                let cfg = AdapterConfig::load(&adapter_path)?;
                let name = cfg.name.clone();
                let black_box = BlackBoxAdapter::new(cfg, budget.clone())?;
                println!(
                    "Running Live Vault Mutation track on black-box adapter '{name}' ({} cases)...",
                    cases.len()
                );
                let recs = run_mutation_track_adapter(&black_box, &live_dir, &dataset_dir, &cases).await?;
                all_new.extend(recs);
            }

            // Merge with existing mutation records (replacing matching system names so re-runs stay clean).
            let mut existing: Vec<kb_eval_verifier::MutationTraceRecord> = load_jsonl(&mut_path)?;
            let new_systems: std::collections::HashSet<String> = all_new.iter().map(|r| r.system.clone()).collect();
            existing.retain(|r| !new_systems.contains(&r.system));
            existing.extend(all_new);
            write_jsonl(&mut_path, &existing)?;
            println!(
                "Saved {} total mutation records to {} (spend: ${:.4})",
                existing.len(),
                mut_path.display(),
                budget.spent_usd()
            );
            Ok(())
        }

        Commands::Judge {
            dataset_dir,
            results_dir,
            provider,
            agy_bin,
            judge_model,
            judge_base_url,
            judge_api_key,
            max_per_system,
            reliability_only,
            only_systems,
            concurrency,
        } => {
            let max_conc = concurrency.max(1);
            let vault_dir = Arc::new(dataset_dir.join("vault"));
            ensure_vault_dir_exists(&dataset_dir, &vault_dir)?;
            let traces_dir = results_dir.join("traces");
            let backend = Arc::new(match provider.as_str() {
                "agy-run" => JudgeBackend::AgyRun {
                    binary: agy_bin,
                    model: judge_model,
                },
                "openai" => {
                    let base_url = judge_base_url
                        .ok_or_else(|| anyhow::anyhow!("--judge-base-url is required for --provider openai"))?;
                    let cli = LlmClient::new(
                        LlmConfig {
                            base_url,
                            model: judge_model,
                            api_key: judge_api_key,
                        },
                        BudgetGuard::new(5.0),
                    )?;
                    JudgeBackend::OpenAi(Arc::new(cli))
                }
                other => bail!("unsupported judge provider '{other}' (expected 'agy-run' or 'openai')"),
            });

            let filter_set: Option<std::collections::HashSet<String>> = only_systems.map(|s| {
                s.split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
                    .collect()
            });

            let out_path = traces_dir.join("judge_rubric3.jsonl");
            let mut judged_map: std::collections::BTreeMap<(String, String), kb_eval_verifier::Rubric3Record> =
                if filter_set.is_some() && out_path.exists() {
                    let existing: Vec<kb_eval_verifier::Rubric3Record> = load_jsonl(&out_path)?;
                    existing
                        .into_iter()
                        .map(|r| ((r.system.clone(), r.case_id.clone()), r))
                        .collect()
                } else {
                    std::collections::BTreeMap::new()
                };
            let sem = Arc::new(Semaphore::new(max_conc));
            for entry in fs::read_dir(&traces_dir)? {
                let path = entry?.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_owned();
                if stem == "mutation" || stem == "judge_rubric3" {
                    continue;
                }
                if let Some(ref only) = filter_set
                    && !only.contains(&stem)
                {
                    continue;
                }
                let recs: Vec<TraceRecord> = load_jsonl(&path)?;
                let mut candidates: Vec<TraceRecord> = recs
                    .into_iter()
                    .filter(|r| {
                        r.trial == 1
                            && r.answerable
                            && r.answer.status != kb_eval_verifier::AnswerStatus::Error
                            && !r.verification.detected_abstained
                            && (!reliability_only || r.reliability_slice)
                    })
                    .collect();
                candidates.sort_by(|a, b| a.case_id.cmp(&b.case_id));
                if let Some(lim) = max_per_system {
                    candidates.truncate(lim);
                }

                println!(
                    "Judging {} non-abstained answerable traces for '{}' with {} (concurrency={max_conc})...",
                    candidates.len(),
                    stem,
                    backend.model_label()
                );
                let mut join_set = JoinSet::new();
                for rec in candidates {
                    let sem_c = sem.clone();
                    let vault_c = vault_dir.clone();
                    let backend_c = backend.clone();
                    let stem_c = stem.clone();
                    join_set.spawn(async move {
                        let _permit = sem_c.acquire_owned().await?;
                        let cid = rec.case_id.clone();
                        match judge_trace_record(&vault_c, &rec, &backend_c).await {
                            Ok(j) => Ok(Some(j)),
                            Err(err) => {
                                eprintln!("  [warn] judge failed for {stem_c} / {cid}: {err}");
                                Ok::<_, anyhow::Error>(None)
                            }
                        }
                    });
                }
                while let Some(res) = join_set.join_next().await {
                    if let Some(j) = res?? {
                        judged_map.insert((j.system.clone(), j.case_id.clone()), j);
                    }
                }
            }
            let judged: Vec<kb_eval_verifier::Rubric3Record> = judged_map.into_values().collect();

            write_jsonl(&out_path, &judged)?;
            println!("Saved {} Rubric #3 verdicts to {}", judged.len(), out_path.display());
            Ok(())
        }

        Commands::Report {
            results_dir,
            dataset_name,
            date,
            out_md,
        } => {
            let summary = compute_benchmark_summary(&results_dir, &dataset_name, &date)?;
            let summary_path = results_dir.join("summary.json");
            fs::write(&summary_path, serde_json::to_string_pretty(&summary)?)?;
            let md = render_results_markdown(&summary);
            if let Some(path) = out_md {
                fs::write(&path, &md)?;
                println!("Wrote {} and {}", summary_path.display(), path.display());
            } else {
                println!("{md}");
            }
            Ok(())
        }

        Commands::FetchScale { source, out_dir } => fetch_scale::fetch_and_bench_scale(&source, &out_dir),

        Commands::FetchObsidianHelp {
            out_dir,
            commit,
            verify_manifest,
        } => {
            let m = fetch_scale::fetch_obsidian_help(&out_dir, commit.as_deref(), verify_manifest)?;
            println!(
                "Fetched {} ({} files, {:.2} MiB raw, ~{} est tokens = {:.1}x 1M)",
                m.dataset,
                m.vault_file_count,
                m.raw_vault_bytes as f64 / (1024.0 * 1024.0),
                m.estimated_prompt_tokens,
                m.estimated_prompt_tokens as f64 / 1_048_576.0
            );
            println!("  commit_sha:        {}", m.commit_sha);
            println!("  vault_tree_blake3: {}", m.vault_tree_blake3);
            Ok(())
        }

        Commands::GenerateScaleV2 {
            out_dir,
            verify_manifest,
        } => {
            let generated = scale_v2::generate_scale_v2(&out_dir, !verify_manifest)?;
            if verify_manifest {
                let manifest_path = out_dir.join("manifest.json");
                let raw = fs::read_to_string(&manifest_path)
                    .with_context(|| format!("missing manifest {}", manifest_path.display()))?;
                let expected: scale_v2::ScaleV2Manifest = serde_json::from_str(&raw)?;
                if generated.vault_tree_blake3 != expected.vault_tree_blake3
                    || generated.mutations_tree_blake3 != expected.mutations_tree_blake3
                {
                    bail!(
                        "manifest hash mismatch! expected vault={} mutations={}, got vault={} mutations={}",
                        expected.vault_tree_blake3,
                        expected.mutations_tree_blake3,
                        generated.vault_tree_blake3,
                        generated.mutations_tree_blake3
                    );
                }
                println!("Verified manifest BLAKE3 hashes cleanly.");
            }
            println!(
                "Generated {} ({} files: {} md, {} pdf, {} docx; {:.2} MiB raw; ~{} est prompt tokens = {:.1}x 128K)",
                generated.dataset,
                generated.vault_file_count,
                generated.markdown_files,
                generated.pdf_files,
                generated.docx_files,
                generated.raw_vault_bytes as f64 / (1024.0 * 1024.0),
                generated.estimated_prompt_tokens,
                generated.estimated_prompt_tokens as f64 / 128_000.0
            );
            println!("  vault_tree_blake3:     {}", generated.vault_tree_blake3);
            println!("  mutations_tree_blake3: {}", generated.mutations_tree_blake3);
            Ok(())
        }

        Commands::GeneratePdfDocxV1 {
            out_dir,
            verify_manifest,
        } => {
            let generated = pdf_docx_v1::generate_pdf_docx_v1(&out_dir, !verify_manifest)?;
            if verify_manifest {
                let manifest_path = out_dir.join("manifest.json");
                let raw = fs::read_to_string(&manifest_path)
                    .with_context(|| format!("missing manifest {}", manifest_path.display()))?;
                let expected: pdf_docx_v1::PdfDocxV1Manifest = serde_json::from_str(&raw)?;
                if generated.vault_tree_blake3 != expected.vault_tree_blake3 {
                    bail!(
                        "manifest hash mismatch! expected vault={}, got vault={}",
                        expected.vault_tree_blake3,
                        generated.vault_tree_blake3
                    );
                }
                println!("Verified pdf_docx_v1 manifest BLAKE3 hash cleanly.");
            }
            println!(
                "Generated {} ({} files: {} digital pdf, {} scanned pdf trap, {} docx; {:.1} KiB raw; ~{} est prompt tokens; {} cases incl. {} traps)",
                generated.dataset,
                generated.vault_file_count,
                generated.digital_pdf_files,
                generated.scanned_pdf_files,
                generated.docx_files,
                generated.raw_vault_bytes as f64 / 1024.0,
                generated.estimated_prompt_tokens,
                generated.total_cases,
                generated.unanswerable_cases
            );
            println!("  vault_tree_blake3: {}", generated.vault_tree_blake3);
            Ok(())
        }
    }
}

fn validate_system_suffix(suffix: &str) -> Result<()> {
    if suffix.is_empty() {
        return Ok(());
    }
    if suffix.len() > 32
        || suffix.contains("..")
        || !suffix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        bail!("invalid --system-suffix '{suffix}': must be <=32 chars of [A-Za-z0-9._-] without '..'");
    }
    Ok(())
}

fn ensure_vault_dir_exists(dataset_dir: &Path, vault_dir: &Path) -> Result<()> {
    if !vault_dir.exists() {
        if dataset_dir.join("manifest.json").exists() {
            if dataset_dir.to_string_lossy().contains("obsidian_help") {
                bail!(
                    "vault directory '{}' not found; fetch it first with `kb-eval-bench fetch-obsidian-help --out-dir {} --verify-manifest`",
                    vault_dir.display(),
                    dataset_dir.display()
                );
            }
            if dataset_dir.to_string_lossy().contains("pdf_docx") {
                bail!(
                    "vault directory '{}' not found; generate it first with `kb-eval-bench generate-pdf-docx-v1 --out-dir {} --verify-manifest`",
                    vault_dir.display(),
                    dataset_dir.display()
                );
            }
            bail!(
                "vault directory '{}' not found; generate it first with `kb-eval-bench generate-scale-v2 --out-dir {} --verify-manifest`",
                vault_dir.display(),
                dataset_dir.display()
            );
        }
        bail!("vault directory '{}' does not exist", vault_dir.display());
    }
    Ok(())
}

fn make_trace(
    system: &str,
    model: &str,
    trial: u32,
    case: &EvalCase,
    answer: kb_eval_verifier::SystemAnswer,
    verification: kb_eval_verifier::CaseVerification,
    estimated_cost_usd: f64,
) -> TraceRecord {
    TraceRecord {
        system: system.to_owned(),
        model: model.to_owned(),
        trial,
        case_id: case.id.clone(),
        category: case.category.clone(),
        language: case.language.clone(),
        answerable: case.answerable,
        reliability_slice: case.reliability_slice,
        query: case.query.clone(),
        answer,
        verification,
        estimated_cost_usd,
    }
}

fn write_jsonl<T: serde::Serialize>(path: &Path, rows: &[T]) -> Result<()> {
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .with_context(|| format!("failed to write {}", path.display()))?;
    for row in rows {
        serde_json::to_writer(&mut f, row)?;
        f.write_all(b"\n")?;
    }
    Ok(())
}

fn load_existing_meta(out_dir: &Path) -> Result<HashMap<String, SystemMeta>> {
    let p = out_dir.join("pareto_meta.json");
    if !p.exists() {
        return Ok(HashMap::new());
    }
    let raw = fs::read_to_string(&p)?;
    let list: Vec<SystemMeta> = serde_json::from_str(&raw)?;
    Ok(list.into_iter().map(|m| (m.system.clone(), m)).collect())
}

fn save_meta(out_dir: &Path, map: &HashMap<String, SystemMeta>) -> Result<()> {
    let mut list: Vec<&SystemMeta> = map.values().collect();
    list.sort_by(|a, b| a.system.cmp(&b.system));
    fs::write(out_dir.join("pareto_meta.json"), serde_json::to_string_pretty(&list)?)?;
    Ok(())
}
