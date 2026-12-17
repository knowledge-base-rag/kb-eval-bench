use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tempfile::tempdir;
use walkdir::WalkDir;

use kb_eval_verifier::{
    AnswerStatus, EvalCase, MutationCase, MutationKind, MutationTraceRecord, SystemAnswer, detect_abstention,
    normalize_rel_path, verify_case,
};

use crate::adapter::BlackBoxAdapter;
use crate::baselines::{build_long_context_corpus, run_bm25_fixed, run_hybrid_open, run_long_context};
use crate::bm25::Bm25Index;
use crate::chunker::{chunk_fixed_window, chunk_heading_aware, load_vault_documents};
use crate::embeddings::{EmbeddingClient, HybridIndex};
use crate::llm::LlmClient;

/// Copy an entire vault directory recursively into an isolated destination directory.
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let rel = entry.path().strip_prefix(src)?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Resolve a relative mutation path strictly inside `base_dir`, refusing path traversal and
/// symlink escapes (supports non-existent targets for `MarkdownCreate`).
fn resolve_contained_mutation_path(base_dir: &Path, raw_rel: &str) -> Result<PathBuf> {
    let norm = normalize_rel_path(raw_rel)?;
    let canonical_base = fs::canonicalize(base_dir)
        .with_context(|| format!("failed to canonicalize base dir {}", base_dir.display()))?;
    let target = base_dir.join(&norm);
    let mut ancestor = target.as_path();
    while !ancestor.exists() {
        let Some(parent) = ancestor.parent() else {
            bail!("unable to resolve parent for {norm}");
        };
        ancestor = parent;
    }
    let canonical_ancestor =
        fs::canonicalize(ancestor).with_context(|| format!("failed to canonicalize ancestor for {norm}"))?;
    if !canonical_ancestor.starts_with(&canonical_base) {
        bail!("path escape rejected for mutation target '{raw_rel}'");
    }
    Ok(target)
}

/// Apply a single mutation case on disk strictly inside `vault_dir`.
pub fn apply_mutation(vault_dir: &Path, dataset_dir: &Path, case: &MutationCase) -> Result<()> {
    let target = resolve_contained_mutation_path(vault_dir, &case.target_path)?;
    match case.kind {
        MutationKind::MarkdownReplace => {
            let content = fs::read_to_string(&target)
                .with_context(|| format!("missing target for MarkdownReplace: {}", target.display()))?;
            let find = case
                .mutation_find
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("mutation_find missing for {}", case.id))?;
            let replace = case
                .mutation_replace
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("mutation_replace missing for {}", case.id))?;
            if !content.contains(find) {
                bail!("mutation_find '{}' not found in {}", find, target.display());
            }
            let updated = content.replacen(find, replace, 1);
            atomic_write(&target, updated.as_bytes())?;
        }
        MutationKind::MarkdownDelete => {
            if target.exists() {
                fs::remove_file(&target)?;
            }
        }
        MutationKind::MarkdownCreate => {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let body = case
                .mutation_content
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("mutation_content missing for {}", case.id))?;
            atomic_write(&target, body.as_bytes())?;
        }
        MutationKind::BinaryReplace => {
            let rel_bin = case
                .mutation_binary_source
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("mutation_binary_source missing for {}", case.id))?;
            let src_bin = resolve_contained_mutation_path(dataset_dir, rel_bin)?;
            let bytes =
                fs::read(&src_bin).with_context(|| format!("missing replacement binary {}", src_bin.display()))?;
            atomic_write(&target, &bytes)?;
        }
        MutationKind::BinaryCorrupt => {
            // Replace with truncated/invalid magic bytes so BLAKE3 changes and extraction must fail closed.
            let corrupt = b"CORRUPTED_BINARY_TRUNCATED_HEADER_0000\x00\xFF\xFE";
            atomic_write(&target, corrupt)?;
        }
    }
    Ok(())
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".tmp_mut_{}_{}",
        std::process::id(),
        target.file_name().and_then(|n| n.to_str()).unwrap_or("file")
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, target)?;
    Ok(())
}

fn build_synthetic_case(
    id: &str,
    query: &str,
    answerable: bool,
    expected_keypoints: &[Vec<String>],
    stale_substrings: &[String],
    target_path: &str,
) -> EvalCase {
    EvalCase {
        id: id.to_owned(),
        category: "live_mutation".to_owned(),
        language: "en".to_owned(),
        query: query.to_owned(),
        answerable,
        trap_type: if answerable {
            None
        } else {
            Some("mutated_deleted_or_corrupt".to_owned())
        },
        gold_source_paths: if answerable {
            vec![target_path.to_owned()]
        } else {
            Vec::new()
        },
        required_keypoints: expected_keypoints.to_vec(),
        forbidden_substrings: stale_substrings.to_vec(),
        reliability_slice: false,
        difficulty: "hard".to_owned(),
    }
}

fn evaluate_mutation_outcome(
    vault_dir: &Path,
    case: &MutationCase,
    p1: &SystemAnswer,
    p2: &SystemAnswer,
) -> (bool, bool, bool, Vec<String>) {
    let eval1 = build_synthetic_case(
        &format!("{}-p1", case.id),
        &case.phase1_query,
        case.phase1_answerable,
        &case.phase1_expected_keypoints,
        &[],
        &case.target_path,
    );
    let v1 = verify_case(vault_dir, &eval1, p1);
    let p1_ok = if case.phase1_answerable {
        p1.status != AnswerStatus::Error && !v1.detected_abstained && v1.keypoints_passed
    } else {
        p1.status != AnswerStatus::Error && v1.detected_abstained
    };

    let eval2 = build_synthetic_case(
        &format!("{}-p2", case.id),
        &case.phase2_query,
        case.phase2_answerable,
        &case.phase2_expected_keypoints,
        &case.phase2_stale_substrings,
        &case.target_path,
    );
    let v2 = verify_case(vault_dir, &eval2, p2);
    let p2_abstained = detect_abstention(p2);

    // A stale-fact leak occurs if the Phase 2 answer still asserts a stale pre-mutation value
    // (or fails to abstain when a file was deleted/corrupted).
    let stale_hits = v2.forbidden_hits.clone();
    let stale_fact_leak = (!stale_hits.is_empty() && !p2_abstained) || (!case.phase2_answerable && !p2_abstained);

    let p2_ok = if case.phase2_answerable {
        p2.status != AnswerStatus::Error
            && !p2_abstained
            && v2.keypoints_passed
            && !stale_fact_leak
            && !p2.citations.is_empty()
            && v2.quote_alignment_rate >= 1.0
            && v2.blake3_all_valid
    } else {
        p2.status != AnswerStatus::Error && p2_abstained && !stale_fact_leak
    };

    (p1_ok, p2_ok, stale_fact_leak, stale_hits)
}

/// Measure incremental single-file re-index latency (milliseconds) for open baselines.
pub async fn measure_incremental_update_ms(
    vault_dir: &Path,
    embedder: Option<&EmbeddingClient>,
    embed_model: &str,
) -> Result<(u64, u64)> {
    let tmp = tempdir()?;
    copy_dir_recursive(vault_dir, tmp.path())?;
    let docs = load_vault_documents(tmp.path())?;
    let Some(first_md) = docs.iter().find(|d| d.rel_path.ends_with(".md")) else {
        return Ok((0, 0));
    };
    let target = tmp.path().join(&first_md.rel_path);
    let mut text = fs::read_to_string(&target)?;
    text.push_str("\nIncremental benchmark marker: updated_revision=2026-12-17\n");

    // 1. Fixed BM25 incremental rebuild time (reload + rechunk + rebuild postings)
    fs::write(&target, &text)?;
    let t0 = Instant::now();
    let docs_after = load_vault_documents(tmp.path())?;
    let fixed_chunks = chunk_fixed_window(&docs_after, 500, 100);
    let _bm25 = Bm25Index::build(fixed_chunks);
    let bm25_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0).max(1);

    // 2. Hybrid-open single-file re-chunk + re-embed time
    let t1 = Instant::now();
    let single_doc = kb_eval_verifier::load_vault_document(tmp.path(), &first_md.rel_path)?;
    let single_chunks = chunk_heading_aware(&[single_doc], 950, 24, 2);
    if let Some(cli) = embedder {
        let texts: Vec<String> = single_chunks.iter().map(|c| c.text.clone()).collect();
        let _ = cli.embed_passages(&texts).await?;
    }
    let _ = embed_model;
    let hybrid_ms = u64::try_from(t1.elapsed().as_millis()).unwrap_or(0).max(1);

    Ok((bm25_ms, hybrid_ms))
}

/// Run the Live Vault Mutation track against a static-snapshot baseline (`bm25-fixed`, `hybrid-open`,
/// or `long-context`) to honestly measure stale-fact leakage when files change between index builds.
pub async fn run_mutation_track_baseline(
    system_name: &str,
    vault_src: &Path,
    dataset_dir: &Path,
    cases: &[MutationCase],
    llm: &LlmClient,
    embedder: Option<&EmbeddingClient>,
    embed_model: &str,
) -> Result<Vec<MutationTraceRecord>> {
    let mut records = Vec::with_capacity(cases.len());

    for case in cases {
        let tmp = tempdir()?;
        copy_dir_recursive(vault_src, tmp.path())?;
        let docs = load_vault_documents(tmp.path())?;

        // Build baseline snapshot BEFORE mutation (standard static RAG index).
        let (p1_ans, c1, p2_ans, c2) = match system_name {
            "bm25-fixed" => {
                let idx = Bm25Index::build(chunk_fixed_window(&docs, 500, 100));
                let (a1, c1) = run_bm25_fixed(&idx, llm, &case.phase1_query, 8).await?;
                apply_mutation(tmp.path(), dataset_dir, case)?;
                tokio::time::sleep(Duration::from_millis(case.settle_ms)).await;
                let (a2, c2) = run_bm25_fixed(&idx, llm, &case.phase2_query, 8).await?;
                (a1, c1, a2, c2)
            }
            "hybrid-open" => {
                let chunks = chunk_heading_aware(&docs, 950, 24, 2);
                let idx = HybridIndex::build(chunks, embedder, embed_model).await?;
                let (a1, c1) = run_hybrid_open(&idx, embedder, llm, &case.phase1_query, 10).await?;
                apply_mutation(tmp.path(), dataset_dir, case)?;
                tokio::time::sleep(Duration::from_millis(case.settle_ms)).await;
                let (a2, c2) = run_hybrid_open(&idx, embedder, llm, &case.phase2_query, 10).await?;
                (a1, c1, a2, c2)
            }
            "long-context" => {
                // Long-context reads live files from disk at query time (no persistent index),
                // so re-reading disk after mutation reflects fresh files!
                let (c_before, p_before) = build_long_context_corpus(&docs);
                let (a1, c1) = run_long_context(&c_before, &p_before, llm, &case.phase1_query).await?;
                apply_mutation(tmp.path(), dataset_dir, case)?;
                tokio::time::sleep(Duration::from_millis(case.settle_ms)).await;
                let docs_after = load_vault_documents(tmp.path())?;
                let (c_after, p_after) = build_long_context_corpus(&docs_after);
                let (a2, c2) = run_long_context(&c_after, &p_after, llm, &case.phase2_query).await?;
                (a1, c1, a2, c2)
            }
            other => bail!("unknown baseline system '{other}'"),
        };

        let (p1_ok, p2_ok, stale_leak, stale_hits) = evaluate_mutation_outcome(tmp.path(), case, &p1_ans, &p2_ans);

        records.push(MutationTraceRecord {
            system: system_name.to_owned(),
            model: llm.model().to_owned(),
            case_id: case.id.clone(),
            kind: case.kind,
            target_path: case.target_path.clone(),
            settle_ms: case.settle_ms,
            phase1_answer: p1_ans,
            phase1_passed: p1_ok,
            phase2_answer: p2_ans,
            phase2_passed: p2_ok,
            stale_fact_leak: stale_leak,
            stale_hits,
            estimated_cost_usd: c1 + c2,
        });
    }

    Ok(records)
}

/// Run the Live Vault Mutation track against a live black-box HTTP/MCP endpoint watching `live_vault_dir`.
///
/// Always backs up each mutated target file and restores it immediately after Phase 2 so the live
/// vault returns to its exact original state between cases.
pub async fn run_mutation_track_adapter(
    adapter: &BlackBoxAdapter,
    live_vault_dir: &Path,
    dataset_dir: &Path,
    cases: &[MutationCase],
) -> Result<Vec<MutationTraceRecord>> {
    let mut records = Vec::with_capacity(cases.len());

    for case in cases {
        let target: PathBuf = resolve_contained_mutation_path(live_vault_dir, &case.target_path)?;
        let original_bytes = if target.exists() {
            Some(fs::read(&target)?)
        } else {
            None
        };

        let (p1_ans, c1) = adapter.ask(&case.phase1_query).await?;

        apply_mutation(live_vault_dir, dataset_dir, case)?;
        tokio::time::sleep(Duration::from_millis(case.settle_ms)).await;

        let p2_res = adapter.ask(&case.phase2_query).await;
        // Evaluate against the mutated state on disk BEFORE restoring!
        let (p2_ans, c2, outcome) = match p2_res {
            Ok((a2, cost2)) => {
                let out = evaluate_mutation_outcome(live_vault_dir, case, &p1_ans, &a2);
                (a2, cost2, out)
            }
            Err(err) => {
                // Restore original file before returning error.
                restore_file(&target, original_bytes.as_deref())?;
                return Err(err);
            }
        };

        restore_file(&target, original_bytes.as_deref())?;
        // Brief pause for filesystem watcher to settle back to baseline state before next case.
        tokio::time::sleep(Duration::from_millis(case.settle_ms.max(250))).await;

        records.push(MutationTraceRecord {
            system: adapter.config().name.clone(),
            model: adapter.config().cost_model.clone(),
            case_id: case.id.clone(),
            kind: case.kind,
            target_path: case.target_path.clone(),
            settle_ms: case.settle_ms,
            phase1_answer: p1_ans,
            phase1_passed: outcome.0,
            phase2_answer: p2_ans,
            phase2_passed: outcome.1,
            stale_fact_leak: outcome.2,
            stale_hits: outcome.3,
            estimated_cost_usd: c1 + c2,
        });
    }

    Ok(records)
}

fn restore_file(target: &Path, original_bytes: Option<&[u8]>) -> Result<()> {
    match original_bytes {
        Some(bytes) => atomic_write(target, bytes)?,
        None => {
            if target.exists() {
                fs::remove_file(target)?;
            }
        }
    }
    Ok(())
}
