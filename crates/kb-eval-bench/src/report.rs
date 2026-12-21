use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use kb_eval_verifier::{
    BootstrapCi, MutationTraceRecord, ReliabilitySummary, Rubric3Record, TraceRecord, bootstrap_mean_ci,
    compute_cost_predictability, compute_reliability, estimate_uncached_cost_usd, paired_bootstrap_pvalue,
    percentile_u64,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemMeta {
    pub system: String,
    pub model: String,
    pub persisted_server_bytes: u64,
    pub incremental_update_ms: u64,
    pub architecture_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSummary {
    pub system: String,
    pub model: String,
    pub total_cases: usize,
    pub answerable_cases: usize,
    pub unanswerable_cases: usize,
    pub verified_answer_rate: BootstrapCi,
    pub quote_alignment_rate: BootstrapCi,
    pub window_alignment_rate: f64,
    pub keypoint_exact_rate: f64,
    pub retrieval_recall: f64,
    pub synth_given_ret: f64,
    pub false_answer_rate: f64,
    pub false_refusal_rate: f64,
    pub reliability: Option<ReliabilitySummary>,
    pub total_cost_usd: f64,
    pub cost_per_verified_answer_usd: f64,
    #[serde(default)]
    pub avg_cost_usd: f64,
    #[serde(default)]
    pub p50_cost_usd: f64,
    #[serde(default)]
    pub p95_cost_usd: f64,
    #[serde(default)]
    pub max_cost_usd: f64,
    #[serde(default)]
    pub cost_cv: f64,
    #[serde(default)]
    pub uncached_cost_per_verified_answer_usd: f64,
    #[serde(default)]
    pub avg_reasoning_tokens: f64,
    #[serde(default)]
    pub p50_reasoning_tokens: u64,
    #[serde(default)]
    pub p95_reasoning_tokens: u64,
    #[serde(default)]
    pub total_reasoning_tokens: u64,
    pub p50_latency_ms: u64,
    pub p95_latency_ms: u64,
    pub incremental_update_ms: u64,
    pub persisted_server_bytes: u64,
    pub architecture_note: String,
    pub per_category_verified: BTreeMap<String, f64>,
    pub failed_case_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutationSystemSummary {
    pub system: String,
    pub cases: usize,
    pub phase1_passed: usize,
    pub phase2_passed: usize,
    pub stale_fact_leaks: usize,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rubric3SystemSummary {
    pub system: String,
    pub judge_model: String,
    pub judged_cases: usize,
    pub total_claims: usize,
    pub entailed_direct: usize,
    pub entailed_computed: usize,
    pub uncited: usize,
    pub unsupported: usize,
    pub contradicted: usize,
    pub claim_entailment_rate: f64,
    pub claim_citation_coverage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkSummary {
    pub generated_at: String,
    pub dataset: String,
    pub bootstrap_resamples: usize,
    pub bootstrap_seed: u64,
    pub total_spend_usd: f64,
    pub systems: Vec<SystemSummary>,
    pub paired_p_values: BTreeMap<String, f64>,
    pub mutation: Vec<MutationSystemSummary>,
    pub rubric3: Vec<Rubric3SystemSummary>,
}

pub fn load_jsonl<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let mut out = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let item: T =
            serde_json::from_str(t).with_context(|| format!("invalid JSONL at {}:{}", path.display(), idx + 1))?;
        out.push(item);
    }
    Ok(out)
}

pub fn compute_benchmark_summary(
    results_dir: &Path,
    dataset_name: &str,
    generated_at: &str,
) -> Result<BenchmarkSummary> {
    let traces_dir = results_dir.join("traces");
    let meta_path = results_dir.join("pareto_meta.json");
    let meta_map: HashMap<String, SystemMeta> = if meta_path.exists() {
        let raw = fs::read_to_string(&meta_path)?;
        let vec: Vec<SystemMeta> = serde_json::from_str(&raw)?;
        vec.into_iter().map(|m| (m.system.clone(), m)).collect()
    } else {
        HashMap::new()
    };

    let system_order = [
        "bm25-fixed",
        "hybrid-open",
        "agentic-open",
        "long-context",
        "long-context-1m",
        "long-context-128k",
        "kb-rag",
        "long-context-128k-reasoner",
        "long-context-1m-reasoner",
        "agentic-open-reasoner",
        "kb-rag-reasoner",
        "long-context-1m-v4pro",
    ];
    let mut system_traces: BTreeMap<String, Vec<TraceRecord>> = BTreeMap::new();

    if traces_dir.exists() {
        for entry in fs::read_dir(&traces_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let fname = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if fname == "mutation" || fname == "judge_rubric3" {
                continue;
            }
            let recs: Vec<TraceRecord> = load_jsonl(&path)?;
            for r in recs {
                system_traces.entry(r.system.clone()).or_default().push(r);
            }
        }
    }

    let mut ordered_names: Vec<String> = system_order
        .iter()
        .filter(|&&s| system_traces.contains_key(s))
        .map(|&s| s.to_owned())
        .collect();
    for name in system_traces.keys() {
        if !ordered_names.contains(name) {
            ordered_names.push(name.clone());
        }
    }

    let bootstrap_resamples = 2000usize;
    let bootstrap_seed = 42u64;
    let mut summaries = Vec::new();
    let mut trial1_vectors: HashMap<String, BTreeMap<String, f64>> = HashMap::new();
    let mut total_spend = 0.0;

    for sys in &ordered_names {
        let recs = &system_traces[sys];
        let sys_spend: f64 = recs.iter().map(|r| r.estimated_cost_usd).sum();
        total_spend += sys_spend;

        // Trial 1 is the primary full-suite run; trials 1..=3 on reliability_slice form pass^3.
        let mut trial1: Vec<&TraceRecord> = recs.iter().filter(|r| r.trial == 1).collect();
        trial1.sort_by(|a, b| a.case_id.cmp(&b.case_id));

        let total_cases = trial1.len();
        let answerable: Vec<&&TraceRecord> = trial1.iter().filter(|r| r.answerable).collect();
        let unanswerable: Vec<&&TraceRecord> = trial1.iter().filter(|r| !r.answerable).collect();

        let verified_vec: Vec<f64> = trial1
            .iter()
            .map(|r| if r.verification.verified_pass { 1.0 } else { 0.0 })
            .collect();
        let verified_ci = bootstrap_mean_ci(&verified_vec, bootstrap_resamples, bootstrap_seed);

        let mut map_t1 = BTreeMap::new();
        for r in &trial1 {
            map_t1.insert(r.case_id.clone(), if r.verification.verified_pass { 1.0 } else { 0.0 });
        }
        trial1_vectors.insert(sys.clone(), map_t1);

        // Quote alignment across all answerable cases that produced non-abstained responses (or all answerable).
        let qa_vec: Vec<f64> = answerable.iter().map(|r| r.verification.quote_alignment_rate).collect();
        let quote_ci = bootstrap_mean_ci(&qa_vec, bootstrap_resamples, bootstrap_seed + 1);

        let window_alignment_rate = if answerable.is_empty() {
            0.0
        } else {
            answerable
                .iter()
                .map(|r| r.verification.window_alignment_rate)
                .sum::<f64>()
                / answerable.len() as f64
        };

        let keypoint_exact_rate = if answerable.is_empty() {
            0.0
        } else {
            answerable
                .iter()
                .filter(|r| r.verification.keypoints_passed && r.verification.forbidden_hits.is_empty())
                .count() as f64
                / answerable.len() as f64
        };

        let retrieved_ok: Vec<&&&TraceRecord> = answerable
            .iter()
            .filter(|r| r.verification.file_retrieval_hit)
            .collect();
        let retrieval_recall = if answerable.is_empty() {
            0.0
        } else {
            retrieved_ok.len() as f64 / answerable.len() as f64
        };
        let synth_given_ret = if retrieved_ok.is_empty() {
            0.0
        } else {
            retrieved_ok.iter().filter(|r| r.verification.verified_pass).count() as f64 / retrieved_ok.len() as f64
        };

        let false_answer_rate = if unanswerable.is_empty() {
            0.0
        } else {
            unanswerable.iter().filter(|r| r.verification.false_answer).count() as f64 / unanswerable.len() as f64
        };
        let false_refusal_rate = if answerable.is_empty() {
            0.0
        } else {
            answerable.iter().filter(|r| r.verification.false_refusal).count() as f64 / answerable.len() as f64
        };

        // pass@1 vs pass^k on reliability_slice cases with >= 2 trials
        let mut by_case_rel: BTreeMap<String, Vec<(u32, bool)>> = BTreeMap::new();
        for r in recs.iter().filter(|r| r.reliability_slice) {
            by_case_rel
                .entry(r.case_id.clone())
                .or_default()
                .push((r.trial, r.verification.verified_pass));
        }
        let multi_trial_cases: Vec<Vec<bool>> = by_case_rel
            .into_values()
            .filter(|v| v.len() >= 2)
            .map(|mut v| {
                v.sort_by_key(|(t, _)| *t);
                v.into_iter().map(|(_, ok)| ok).collect()
            })
            .collect();
        let reliability = if multi_trial_cases.is_empty() {
            None
        } else {
            Some(compute_reliability(
                &multi_trial_cases,
                bootstrap_resamples,
                bootstrap_seed + 7,
            ))
        };

        let trial1_costs: Vec<f64> = trial1.iter().map(|r| r.estimated_cost_usd).collect();
        let trial1_cost: f64 = trial1_costs.iter().sum();
        let verified_count = trial1.iter().filter(|r| r.verification.verified_pass).count();
        let cost_per_verified_answer_usd = if verified_count == 0 {
            0.0
        } else {
            trial1_cost / verified_count as f64
        };
        let cost_stats = compute_cost_predictability(&trial1_costs);
        let uncached_trial1_cost: f64 = trial1
            .iter()
            .map(|r| {
                // Local loopback endpoints (e.g., Ollama running bare open-weight IDs like
                // `qwen2.5:7b`) record `estimated_cost_usd == 0.0` with non-zero token usage;
                // preserve `$0.0` uncached cost instead of applying cloud rate cards.
                if r.estimated_cost_usd == 0.0
                    && (r.answer.usage.prompt_tokens > 0 || r.answer.usage.completion_tokens > 0)
                {
                    0.0
                } else {
                    estimate_uncached_cost_usd(&r.model, r.answer.usage)
                }
            })
            .sum();
        let uncached_cost_per_verified_answer_usd = if verified_count == 0 {
            0.0
        } else {
            uncached_trial1_cost / verified_count as f64
        };

        let reasoning_tokens_vec: Vec<u64> = trial1.iter().map(|r| r.answer.usage.reasoning_tokens).collect();
        let total_reasoning_tokens: u64 = reasoning_tokens_vec.iter().copied().sum();
        let avg_reasoning_tokens = if reasoning_tokens_vec.is_empty() {
            0.0
        } else {
            total_reasoning_tokens as f64 / reasoning_tokens_vec.len() as f64
        };
        let p50_reasoning_tokens = percentile_u64(&reasoning_tokens_vec, 50.0);
        let p95_reasoning_tokens = percentile_u64(&reasoning_tokens_vec, 95.0);

        let latencies: Vec<u64> = trial1.iter().map(|r| r.answer.latency_ms).collect();
        let p50_latency_ms = percentile_u64(&latencies, 50.0);
        let p95_latency_ms = percentile_u64(&latencies, 95.0);

        // Per-category breakdown
        let mut cat_buckets: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut failed_case_ids = Vec::new();
        for r in &trial1 {
            let entry = cat_buckets.entry(r.category.clone()).or_insert((0, 0));
            entry.1 += 1;
            if r.verification.verified_pass {
                entry.0 += 1;
            } else {
                failed_case_ids.push(r.case_id.clone());
            }
        }
        let per_category_verified: BTreeMap<String, f64> = cat_buckets
            .into_iter()
            .map(|(cat, (ok, tot))| (cat, ok as f64 / tot.max(1) as f64))
            .collect();

        let meta = meta_map.get(sys);
        let model = trial1
            .first()
            .map(|r| r.model.clone())
            .or_else(|| meta.map(|m| m.model.clone()))
            .unwrap_or_else(|| "unknown".to_owned());

        summaries.push(SystemSummary {
            system: sys.clone(),
            model,
            total_cases,
            answerable_cases: answerable.len(),
            unanswerable_cases: unanswerable.len(),
            verified_answer_rate: verified_ci,
            quote_alignment_rate: quote_ci,
            window_alignment_rate,
            keypoint_exact_rate,
            retrieval_recall,
            synth_given_ret,
            false_answer_rate,
            false_refusal_rate,
            reliability,
            total_cost_usd: trial1_cost,
            cost_per_verified_answer_usd,
            avg_cost_usd: cost_stats.avg_cost_usd,
            p50_cost_usd: cost_stats.p50_cost_usd,
            p95_cost_usd: cost_stats.p95_cost_usd,
            max_cost_usd: cost_stats.max_cost_usd,
            cost_cv: cost_stats.cost_cv,
            uncached_cost_per_verified_answer_usd,
            avg_reasoning_tokens,
            p50_reasoning_tokens,
            p95_reasoning_tokens,
            total_reasoning_tokens,
            p50_latency_ms,
            p95_latency_ms,
            incremental_update_ms: meta.map_or(0, |m| m.incremental_update_ms),
            persisted_server_bytes: meta.map_or(0, |m| m.persisted_server_bytes),
            architecture_note: meta.map_or_else(String::new, |m| m.architecture_note.clone()),
            per_category_verified,
            failed_case_ids,
        });
    }

    // Paired bootstrap p-values comparing kb-rag (and kb-rag-reasoner when present) against peers on common cases.
    let mut paired_p_values = BTreeMap::new();
    for anchor in ["kb-rag", "kb-rag-reasoner"] {
        if let Some(anchor_vec) = trial1_vectors.get(anchor) {
            for other in &ordered_names {
                if other == anchor {
                    continue;
                }
                if anchor == "kb-rag-reasoner" && other == "kb-rag" {
                    continue;
                }
                if let Some(other_vec) = trial1_vectors.get(other) {
                    let mut a = Vec::new();
                    let mut b = Vec::new();
                    for (cid, &va) in anchor_vec {
                        if let Some(&vb) = other_vec.get(cid) {
                            a.push(va);
                            b.push(vb);
                        }
                    }
                    if !a.is_empty() {
                        let p = paired_bootstrap_pvalue(&a, &b, bootstrap_resamples, bootstrap_seed + 99);
                        paired_p_values.insert(format!("{anchor}_vs_{other}"), p);
                    }
                }
            }
        }
    }

    // Mutation track summary
    let mut_records: Vec<MutationTraceRecord> = load_jsonl(&traces_dir.join("mutation.jsonl"))?;
    total_spend += mut_records.iter().map(|r| r.estimated_cost_usd).sum::<f64>();
    let mut mut_by_sys: BTreeMap<String, Vec<&MutationTraceRecord>> = BTreeMap::new();
    for r in &mut_records {
        mut_by_sys.entry(r.system.clone()).or_default().push(r);
    }
    let mut mutation = Vec::new();
    for sys in &ordered_names {
        if let Some(list) = mut_by_sys.get(sys) {
            mutation.push(MutationSystemSummary {
                system: sys.clone(),
                cases: list.len(),
                phase1_passed: list.iter().filter(|r| r.phase1_passed).count(),
                phase2_passed: list.iter().filter(|r| r.phase2_passed).count(),
                stale_fact_leaks: list.iter().filter(|r| r.stale_fact_leak).count(),
                total_cost_usd: list.iter().map(|r| r.estimated_cost_usd).sum(),
            });
        }
    }

    // Cross-family Rubric #3 summary
    let judge_records: Vec<Rubric3Record> = load_jsonl(&traces_dir.join("judge_rubric3.jsonl"))?;
    let mut judge_by_sys: BTreeMap<String, Vec<&Rubric3Record>> = BTreeMap::new();
    for r in &judge_records {
        judge_by_sys.entry(r.system.clone()).or_default().push(r);
    }
    let mut rubric3 = Vec::new();
    for sys in &ordered_names {
        if let Some(list) = judge_by_sys.get(sys) {
            let judge_model = list.first().map(|r| r.judge_model.clone()).unwrap_or_default();
            let entailed_direct: usize = list.iter().map(|r| r.entailed_direct).sum();
            let entailed_computed: usize = list.iter().map(|r| r.entailed_computed).sum();
            let uncited: usize = list.iter().map(|r| r.uncited).sum();
            let unsupported: usize = list.iter().map(|r| r.unsupported).sum();
            let contradicted: usize = list.iter().map(|r| r.contradicted).sum();
            let total_claims = entailed_direct + entailed_computed + uncited + unsupported + contradicted;
            let claim_entailment_rate = if total_claims == 0 {
                0.0
            } else {
                (entailed_direct + entailed_computed) as f64 / total_claims as f64
            };
            let claim_citation_coverage = if total_claims == 0 {
                0.0
            } else {
                (total_claims - uncited) as f64 / total_claims as f64
            };
            rubric3.push(Rubric3SystemSummary {
                system: sys.clone(),
                judge_model,
                judged_cases: list.len(),
                total_claims,
                entailed_direct,
                entailed_computed,
                uncited,
                unsupported,
                contradicted,
                claim_entailment_rate,
                claim_citation_coverage,
            });
        }
    }

    Ok(BenchmarkSummary {
        generated_at: generated_at.to_owned(),
        dataset: dataset_name.to_owned(),
        bootstrap_resamples,
        bootstrap_seed,
        total_spend_usd: total_spend,
        systems: summaries,
        paired_p_values,
        mutation,
        rubric3,
    })
}

/// Render publication-grade Markdown tables for `RESULTS.md`.
#[must_use]
pub fn render_results_markdown(summary: &BenchmarkSummary) -> String {
    let mut md = String::new();
    md.push_str("# `kb-eval-bench` Published Benchmark Results\n\n");
    md.push_str(&format!(
        "- **Dataset:** `{}`\n- **Generated:** `{}`\n- **Bootstrap:** `B = {}` resamples (deterministic seed `{}`)\n- **Total Measured LLM API Spend (all runs + `pass^3` + mutation track):** `${:.4}`\n- **Raw Traces:** [`results/traces/`](results/traces/) · **Machine Summary:** [`results/summary.json`](results/summary.json)\n\n",
        summary.dataset,
        summary.generated_at,
        summary.bootstrap_resamples,
        summary.bootstrap_seed,
        summary.total_spend_usd,
    ));

    md.push_str("## 1. Headline Results — 100% Deterministic `$0` On-Disk Verifiers\n\n");
    md.push_str("Every metric below requires **zero LLM judges** and verifies citations directly against the raw vault files on disk.\n\n");
    md.push_str("| System | Verified Answer Rate (95% CI) | On-Disk Quote Align (95% CI) | Keypoint Exact | Retrieval Recall | Synth\\|Ret | FAR ↓ (Unans.) | FRR ↓ (Ans.) |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|---:|---:|\n");
    for s in &summary.systems {
        md.push_str(&format!(
            "| `{}` | **{:.1}%** [{:.1}, {:.1}] | {:.1}% [{:.1}, {:.1}] | {:.1}% | {:.1}% | {:.1}% | {:.1}% | {:.1}% |\n",
            s.system,
            s.verified_answer_rate.mean * 100.0,
            s.verified_answer_rate.low_95 * 100.0,
            s.verified_answer_rate.high_95 * 100.0,
            s.quote_alignment_rate.mean * 100.0,
            s.quote_alignment_rate.low_95 * 100.0,
            s.quote_alignment_rate.high_95 * 100.0,
            s.keypoint_exact_rate * 100.0,
            s.retrieval_recall * 100.0,
            s.synth_given_ret * 100.0,
            s.false_answer_rate * 100.0,
            s.false_refusal_rate * 100.0,
        ));
    }

    if !summary.paired_p_values.is_empty() {
        md.push_str("\n**Paired Bootstrap Significance (Verified Answer Rate):** ");
        let items: Vec<String> = summary
            .paired_p_values
            .iter()
            .map(|(k, p)| format!("`{k}`: `p = {p:.4}`"))
            .collect();
        md.push_str(&items.join(" · "));
        md.push_str("\n\n");
    }

    // Reliability table
    if summary.systems.iter().any(|s| s.reliability.is_some()) {
        md.push_str("## 2. Multi-Trial Reliability (`pass@1` vs. `pass^3` on Stratified Core Slice)\n\n");
        md.push_str("| System | Slice Cases | Trials (`k`) | `pass@1` (95% CI) | `pass^3` (95% CI) | Drop (`pass@1 - pass^3`) |\n");
        md.push_str("|---|---:|---:|---:|---:|---:|\n");
        for s in &summary.systems {
            if let Some(rel) = s.reliability {
                let drop = (rel.pass_at_1.mean - rel.pass_pow_k.mean) * 100.0;
                md.push_str(&format!(
                    "| `{}` | {} | {} | {:.1}% [{:.1}, {:.1}] | **{:.1}%** [{:.1}, {:.1}] | -{:.1} pp |\n",
                    s.system,
                    rel.cases,
                    rel.trials,
                    rel.pass_at_1.mean * 100.0,
                    rel.pass_at_1.low_95 * 100.0,
                    rel.pass_at_1.high_95 * 100.0,
                    rel.pass_pow_k.mean * 100.0,
                    rel.pass_pow_k.low_95 * 100.0,
                    rel.pass_pow_k.high_95 * 100.0,
                    drop,
                ));
            }
        }
        md.push('\n');
    }

    // Pareto table
    md.push_str("## 3. Cost-per-Verified-Answer, Cost Predictability, Latency & Privacy Pareto Frontier\n\n");
    md.push_str("| System | Model | Cost / Verified Ans | Total Suite Cost | Uncached / Verified | Avg / p50 / p95 / Max Cost | Cost CV | p50 / p95 Latency | Incr. Update | Persisted Server Bytes |\n");
    md.push_str("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for s in &summary.systems {
        let bytes_str = if s.persisted_server_bytes == 0 {
            "**0 B**".to_owned()
        } else if s.persisted_server_bytes < 1024 * 1024 {
            format!("{:.1} KiB", s.persisted_server_bytes as f64 / 1024.0)
        } else {
            format!("{:.2} MiB", s.persisted_server_bytes as f64 / (1024.0 * 1024.0))
        };
        md.push_str(&format!(
            "| `{}` | `{}` | `${:.5}` | `${:.4}` | `${:.5}` | `${:.5}` / `${:.5}` / `${:.5}` / `${:.5}` | `{:.2}` | {} / {} ms | {} ms | {} |\n",
            s.system,
            s.model,
            s.cost_per_verified_answer_usd,
            s.total_cost_usd,
            s.uncached_cost_per_verified_answer_usd,
            s.avg_cost_usd,
            s.p50_cost_usd,
            s.p95_cost_usd,
            s.max_cost_usd,
            s.cost_cv,
            s.p50_latency_ms,
            s.p95_latency_ms,
            s.incremental_update_ms,
            bytes_str,
        ));
    }
    md.push('\n');

    if summary.systems.iter().any(|s| s.total_reasoning_tokens > 0) {
        md.push_str("### Reasoning Token Budget & Tail Predictability\n\n");
        md.push_str("| System | Model | Avg Reasoning Tok | p50 Reasoning Tok | p95 Reasoning Tok | Total Reasoning Tok | Cost CV | Max Query Cost |\n");
        md.push_str("|---|---|---:|---:|---:|---:|---:|---:|\n");
        for s in &summary.systems {
            md.push_str(&format!(
                "| `{}` | `{}` | {:.0} | {} | {} | {} | `{:.2}` | `${:.5}` |\n",
                s.system,
                s.model,
                s.avg_reasoning_tokens,
                s.p50_reasoning_tokens,
                s.p95_reasoning_tokens,
                s.total_reasoning_tokens,
                s.cost_cv,
                s.max_cost_usd,
            ));
        }
        md.push('\n');
    }

    // Mutation track table
    if !summary.mutation.is_empty() {
        md.push_str("## 4. Live Vault Mutation & Stale PDF/DOCX Track\n\n");
        md.push_str("Files are mutated on disk mid-benchmark (Markdown edits, deletions, new notes, PDF/DOCX replacements, and corrupted PDF bytes) and re-queried after 150–400 ms. Static baselines represent hosted RAG between syncs (explicitly without a filesystem watcher; local BM25 rebuilds in ~83 ms when paired with a watcher).\n\n");
        md.push_str("| System | Cases | Phase 1 Pass | Phase 2 Pass (Post-Mutation) | Stale-Fact Leaks ↓ |\n");
        md.push_str("|---|---:|---:|---:|---:|\n");
        for m in &summary.mutation {
            let label = match m.system.as_str() {
                "bm25-fixed" => "bm25-static (no watcher)",
                "hybrid-open" => "hybrid-static (no watcher)",
                other => other,
            };
            md.push_str(&format!(
                "| `{}` | {} | {}/{} | **{}/{}** | {} |\n",
                label, m.cases, m.phase1_passed, m.cases, m.phase2_passed, m.cases, m.stale_fact_leaks
            ));
        }
        md.push('\n');
    }

    // Per-category breakdown
    let mut all_cats: Vec<String> = Vec::new();
    for s in &summary.systems {
        for c in s.per_category_verified.keys() {
            if !all_cats.contains(c) {
                all_cats.push(c.clone());
            }
        }
    }
    all_cats.sort();
    if !all_cats.is_empty() {
        md.push_str("## 5. Per-Axis Verified Answer Rate Breakdown\n\n");
        md.push_str("| Axis / Category |");
        for s in &summary.systems {
            md.push_str(&format!(" `{}` |", s.system));
        }
        md.push('\n');
        md.push_str("|---|");
        for _ in &summary.systems {
            md.push_str("---:|");
        }
        md.push('\n');
        for cat in &all_cats {
            md.push_str(&format!("| `{cat}` |"));
            for s in &summary.systems {
                let v = s.per_category_verified.get(cat).copied().unwrap_or(0.0);
                md.push_str(&format!(" {:.1}% |", v * 100.0));
            }
            md.push('\n');
        }
        md.push('\n');
    }

    // Secondary Rubric #3 cross-family judge table
    if !summary.rubric3.is_empty() {
        md.push_str("## 6. Secondary Table — Cross-Family Atomic Claim Entailment (RAGChecker / GaRAGe Rubric #3)\n\n");
        md.push_str("Clearly separated from the `$0` deterministic headline metrics above. Every non-abstained answer is decomposed into atomic claims and verified strictly against **on-disk cited lines** using an independent cross-family judge (`prompts/judge_rubric_v1.md`).\n\n");
        md.push_str("| System | Judge | Cases | Claims | Entailed Direct | Entailed Computed | Uncited | Unsupported | Contradicted | Claim Entailment | Citation Coverage |\n");
        md.push_str("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
        for r in &summary.rubric3 {
            md.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} | {} | {} | {} | {} | **{:.1}%** | {:.1}% |\n",
                r.system,
                r.judge_model,
                r.judged_cases,
                r.total_claims,
                r.entailed_direct,
                r.entailed_computed,
                r.uncited,
                r.unsupported,
                r.contradicted,
                r.claim_entailment_rate * 100.0,
                r.claim_citation_coverage * 100.0,
            ));
        }
        md.push('\n');
    }

    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_eval_verifier::{AnswerStatus, CaseVerification, SystemAnswer, TokenUsage};
    use tempfile::tempdir;

    fn sample_trace(system: &str, model: &str, case_id: &str, pass: bool, reasoning: u64, cost: f64) -> TraceRecord {
        TraceRecord {
            system: system.to_owned(),
            model: model.to_owned(),
            trial: 1,
            case_id: case_id.to_owned(),
            category: "needle".to_owned(),
            language: "en".to_owned(),
            answerable: true,
            reliability_slice: false,
            query: "q".to_owned(),
            answer: SystemAnswer {
                status: AnswerStatus::Grounded,
                answer_markdown: "a".to_owned(),
                citations: Vec::new(),
                retrieved_paths: Vec::new(),
                latency_ms: 1000,
                usage: TokenUsage {
                    prompt_tokens: 100_000,
                    cached_prompt_tokens: 90_000,
                    completion_tokens: reasoning + 100,
                    reasoning_tokens: reasoning,
                },
                raw_error: None,
                trace_id: None,
            },
            verification: CaseVerification {
                case_id: case_id.to_owned(),
                category: "needle".to_owned(),
                answerable: true,
                detected_abstained: false,
                file_retrieval_hit: true,
                keypoints_matched: usize::from(pass),
                keypoints_total: 1,
                keypoints_passed: pass,
                forbidden_hits: Vec::new(),
                citation_checks: Vec::new(),
                quote_alignment_rate: if pass { 1.0 } else { 0.0 },
                window_alignment_rate: if pass { 1.0 } else { 0.0 },
                blake3_all_valid: true,
                verified_pass: pass,
                false_answer: false,
                false_refusal: false,
                answer_correct_ignoring_citations: pass,
            },
            estimated_cost_usd: cost,
        }
    }

    #[test]
    fn summarizes_reasoning_tokens_cost_predictability_and_legacy_traces() {
        let dir = tempdir().unwrap();
        let traces_dir = dir.path().join("traces");
        fs::create_dir_all(&traces_dir).unwrap();

        // Legacy trace with no `reasoning_tokens` key in JSON
        let legacy_rec = sample_trace("kb-rag", "deepseek-chat", "c1", true, 0, 0.005);
        let mut legacy_val = serde_json::to_value(&legacy_rec).unwrap();
        legacy_val["answer"]["usage"]
            .as_object_mut()
            .unwrap()
            .remove("reasoning_tokens");
        let legacy_rec2 = sample_trace("kb-rag", "deepseek-chat", "c2", true, 0, 0.005);
        let mut legacy_val2 = serde_json::to_value(&legacy_rec2).unwrap();
        legacy_val2["answer"]["usage"]
            .as_object_mut()
            .unwrap()
            .remove("reasoning_tokens");
        fs::write(
            traces_dir.join("kb-rag.jsonl"),
            format!("{}\n{}\n", legacy_val, legacy_val2),
        )
        .unwrap();

        // Modern reasoning trace
        let r1 = sample_trace("long-context-1m-reasoner", "deepseek-reasoner", "c1", true, 600, 0.04);
        let r2 = sample_trace("long-context-1m-reasoner", "deepseek-reasoner", "c2", true, 1400, 0.08);
        fs::write(
            traces_dir.join("long-context-1m-reasoner.jsonl"),
            format!(
                "{}\n{}\n",
                serde_json::to_string(&r1).unwrap(),
                serde_json::to_string(&r2).unwrap()
            ),
        )
        .unwrap();

        let summary = compute_benchmark_summary(dir.path(), "scale_kb_v2", "2026-12-22").unwrap();
        assert_eq!(summary.systems.len(), 2);

        let kbrag = summary.systems.iter().find(|s| s.system == "kb-rag").unwrap();
        assert_eq!(kbrag.total_reasoning_tokens, 0);
        assert_eq!(kbrag.cost_cv, 0.0);
        assert!((kbrag.avg_cost_usd - 0.005).abs() < 1e-9);

        let lc = summary
            .systems
            .iter()
            .find(|s| s.system == "long-context-1m-reasoner")
            .unwrap();
        assert_eq!(lc.total_reasoning_tokens, 2000);
        assert!((lc.avg_reasoning_tokens - 1000.0).abs() < 1e-9);
        assert_eq!(lc.p50_reasoning_tokens, 600);
        assert_eq!(lc.p95_reasoning_tokens, 1400);
        assert!((lc.avg_cost_usd - 0.06).abs() < 1e-9);
        assert!((lc.max_cost_usd - 0.08).abs() < 1e-9);
        assert!(lc.cost_cv > 0.4);
        assert!(
            summary
                .paired_p_values
                .contains_key("kb-rag_vs_long-context-1m-reasoner")
        );

        let md = render_results_markdown(&summary);
        assert!(md.contains("Reasoning Token Budget & Tail Predictability"));
        assert!(md.contains("long-context-1m-reasoner"));

        // Local Ollama trace with bare model ID (`qwen2.5:7b`) and $0.0 estimated_cost_usd
        // must keep $0.0 uncached_cost_per_verified_answer_usd rather than cloud Qwen rates.
        let o1 = sample_trace("bm25-fixed-ollama", "qwen2.5:7b", "c1", true, 0, 0.0);
        fs::write(
            traces_dir.join("bm25-fixed-ollama.jsonl"),
            format!("{}\n", serde_json::to_string(&o1).unwrap()),
        )
        .unwrap();
        let summary2 = compute_benchmark_summary(dir.path(), "pdf_docx_v1", "2026-12-22").unwrap();
        let ollama_sys = summary2
            .systems
            .iter()
            .find(|s| s.system == "bm25-fixed-ollama")
            .unwrap();
        assert_eq!(ollama_sys.cost_per_verified_answer_usd, 0.0);
        assert_eq!(ollama_sys.uncached_cost_per_verified_answer_usd, 0.0);
    }
}
