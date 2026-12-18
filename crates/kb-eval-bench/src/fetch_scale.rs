use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::baselines::{build_long_context_corpus, estimate_prompt_tokens};
use crate::bm25::Bm25Index;
use crate::chunker::{chunk_fixed_window, chunk_heading_aware, load_vault_documents};

/// Deterministic manifest for `datasets/obsidian_help_v1` pinning an exact public upstream commit
/// of `obsidianmd/obsidian-help` with verified `vault_tree_blake3`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObsidianHelpManifest {
    pub dataset: String,
    pub version: String,
    pub repo_url: String,
    pub commit_sha: String,
    pub vault_file_count: usize,
    pub raw_vault_bytes: u64,
    pub estimated_prompt_tokens: usize,
    pub total_cases: usize,
    pub unanswerable_cases: usize,
    pub reliability_slice_cases: usize,
    pub vault_tree_blake3: String,
}

/// Compute a cross-OS deterministic BLAKE3 tree digest across all loaded vault documents.
#[must_use]
pub fn compute_vault_tree_blake3(docs: &[kb_eval_verifier::LoadedDocument]) -> String {
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    for d in docs {
        map.insert(d.rel_path.as_str(), d.blake3_hex.as_str());
    }
    let mut hasher = blake3::Hasher::new();
    for (rel, hex) in map {
        hasher.update(rel.as_bytes());
        hasher.update(b":");
        hasher.update(hex.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_hex().to_string()
}

/// Fetch `obsidianmd/obsidian-help` at a pinned commit SHA into `<out_dir>/vault`, verifying
/// `vault_tree_blake3` against `<out_dir>/manifest.json` when requested.
pub fn fetch_obsidian_help(
    out_dir: &Path,
    commit_override: Option<&str>,
    verify_manifest: bool,
) -> Result<ObsidianHelpManifest> {
    const REPO_URL: &str = "https://github.com/obsidianmd/obsidian-help.git";
    fs::create_dir_all(out_dir)?;

    let manifest_path = out_dir.join("manifest.json");
    let existing_manifest: Option<ObsidianHelpManifest> = if manifest_path.exists() {
        let raw = fs::read_to_string(&manifest_path)
            .with_context(|| format!("failed to read {}", manifest_path.display()))?;
        Some(serde_json::from_str(&raw)?)
    } else {
        None
    };

    let target_commit = commit_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| existing_manifest.as_ref().map(|m| m.commit_sha.clone()));

    let vault_dir = out_dir.join("vault");
    if !vault_dir.exists() {
        let tmp_vault_dir = out_dir.join(format!(".vault.tmp.{}", std::process::id()));
        if tmp_vault_dir.exists() {
            let _ = fs::remove_dir_all(&tmp_vault_dir);
        }
        let fetch_res: Result<()> = (|| {
            if let Some(ref sha) = target_commit {
                validate_git_commit_sha(sha)?;
                println!(
                    "Fetching pinned obsidian-help commit {sha} into {}...",
                    vault_dir.display()
                );
                fs::create_dir_all(&tmp_vault_dir)?;
                run_git(&tmp_vault_dir, &["init", "-q"])?;
                run_git(&tmp_vault_dir, &["remote", "add", "origin", REPO_URL])?;
                run_git(&tmp_vault_dir, &["fetch", "--depth", "1", "origin", "--", sha])?;
                run_git(&tmp_vault_dir, &["checkout", "-q", "FETCH_HEAD"])?;
            } else {
                println!("Cloning {REPO_URL} (shallow) into {}...", vault_dir.display());
                let status = Command::new("git")
                    .args(["clone", "--depth", "1", REPO_URL])
                    .arg(&tmp_vault_dir)
                    .status()
                    .context("failed to execute git clone")?;
                if !status.success() {
                    bail!("git clone failed with status {status}");
                }
            }
            fs::rename(&tmp_vault_dir, &vault_dir).with_context(|| {
                format!(
                    "failed to move fetched vault {} -> {}",
                    tmp_vault_dir.display(),
                    vault_dir.display()
                )
            })?;
            Ok(())
        })();
        if let Err(err) = fetch_res {
            let _ = fs::remove_dir_all(&tmp_vault_dir);
            return Err(err);
        }
    }

    let head_out = Command::new("git")
        .arg("-C")
        .arg(&vault_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .context("failed to read git HEAD of obsidian-help vault")?;
    if !head_out.status.success() {
        bail!("git rev-parse HEAD failed in {}", vault_dir.display());
    }
    let commit_sha = String::from_utf8_lossy(&head_out.stdout).trim().to_owned();

    if let Some(ref expected_sha) = target_commit
        && !commit_sha.eq_ignore_ascii_case(expected_sha)
    {
        bail!(
            "obsidian-help checkout commit mismatch: expected {expected_sha}, found {commit_sha} in {}",
            vault_dir.display()
        );
    }

    let docs = load_vault_documents(&vault_dir)?;
    let raw_vault_bytes: u64 = docs.iter().map(|d| d.byte_len).sum();
    let (full_corpus, _) = build_long_context_corpus(&docs);
    let estimated_prompt_tokens = estimate_prompt_tokens(&full_corpus);
    let vault_tree_blake3 = compute_vault_tree_blake3(&docs);

    if verify_manifest {
        let expected = existing_manifest
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("missing manifest {}", manifest_path.display()))?;
        if expected.vault_tree_blake3 != vault_tree_blake3 || expected.commit_sha != commit_sha {
            bail!(
                "obsidian-help manifest mismatch! expected commit={} blake3={}, got commit={} blake3={}",
                expected.commit_sha,
                expected.vault_tree_blake3,
                commit_sha,
                vault_tree_blake3
            );
        }
        println!("Verified obsidian-help manifest commit & BLAKE3 tree hash cleanly.");
    }

    let total_cases = existing_manifest.as_ref().map_or(0, |m| m.total_cases);
    let unanswerable_cases = existing_manifest.as_ref().map_or(0, |m| m.unanswerable_cases);
    let reliability_slice_cases = existing_manifest.as_ref().map_or(0, |m| m.reliability_slice_cases);

    Ok(ObsidianHelpManifest {
        dataset: "obsidian_help_v1".to_owned(),
        version: "0.3.0".to_owned(),
        repo_url: REPO_URL.to_owned(),
        commit_sha,
        vault_file_count: docs.len(),
        raw_vault_bytes,
        estimated_prompt_tokens,
        total_cases,
        unanswerable_cases,
        reliability_slice_cases,
        vault_tree_blake3,
    })
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .status()
        .with_context(|| format!("failed to run git {args:?}"))?;
    if !status.success() {
        bail!("git {args:?} failed with status {status}");
    }
    Ok(())
}

/// Fetch a reproducible 5,000+ note public Markdown corpus at a pinned repository URL and
/// benchmark indexing latency, chunk count, and persisted server index bytes.
pub fn fetch_and_bench_scale(source: &str, out_dir: &Path) -> Result<()> {
    let (repo_url, subdir) = match source {
        "obsidian-help" => ("https://github.com/obsidianmd/obsidian-help.git", ""),
        "kubernetes-docs" => ("https://github.com/kubernetes/website.git", "content"),
        other => bail!("unsupported scale source '{other}' (supported: 'obsidian-help', 'kubernetes-docs')"),
    };

    fs::create_dir_all(out_dir)?;
    let clone_dir = out_dir.join(source);
    if !clone_dir.exists() {
        println!("Cloning {repo_url} (shallow) into {}...", clone_dir.display());
        let status = Command::new("git")
            .args(["clone", "--depth", "1", repo_url])
            .arg(&clone_dir)
            .status()
            .context("failed to execute git clone")?;
        if !status.success() {
            bail!("git clone failed with status {status}");
        }
    }

    let vault_root = if subdir.is_empty() {
        clone_dir.clone()
    } else {
        clone_dir.join(subdir)
    };

    let t0 = Instant::now();
    let docs = load_vault_documents(&vault_root)?;
    let load_ms = t0.elapsed().as_millis();
    let total_raw_bytes: u64 = docs.iter().map(|d| d.byte_len).sum();

    let t1 = Instant::now();
    let fixed = chunk_fixed_window(&docs, 500, 100);
    let bm25_fixed = Bm25Index::build(fixed);
    let fixed_ms = t1.elapsed().as_millis();

    let t2 = Instant::now();
    let heading = chunk_heading_aware(&docs, 950, 24, 2);
    let bm25_heading = Bm25Index::build(heading);
    let heading_ms = t2.elapsed().as_millis();

    // Estimate f32 vector store size for 384-dim multilingual-e5-small
    let est_e5_vec_bytes = (bm25_heading.chunks().len() as u64) * 384 * 4;

    println!("=== Scale Corpus Benchmark ({source}) ===");
    println!("Documents loaded:              {}", docs.len());
    println!(
        "Raw corpus bytes:              {:.2} MiB ({total_raw_bytes} B)",
        total_raw_bytes as f64 / (1024.0 * 1024.0)
    );
    println!("Load time:                     {load_ms} ms");
    println!(
        "bm25-fixed chunks / build:     {} chunks in {} ms | persisted: {:.2} MiB",
        bm25_fixed.chunks().len(),
        fixed_ms,
        bm25_fixed.persisted_bytes() as f64 / (1024.0 * 1024.0)
    );
    println!(
        "hybrid-open chunks / build:    {} chunks in {} ms | persisted (+e5-small f32): {:.2} MiB",
        bm25_heading.chunks().len(),
        heading_ms,
        (bm25_heading.persisted_bytes() + est_e5_vec_bytes) as f64 / (1024.0 * 1024.0)
    );
    println!(
        "long-context feasibility:      ~{} tokens (exceeds 128K context window by {:.1}x)",
        total_raw_bytes / 4,
        (total_raw_bytes as f64 / 4.0) / 128_000.0
    );
    Ok(())
}

fn validate_git_commit_sha(sha: &str) -> Result<()> {
    if !(7..=40).contains(&sha.len()) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid git commit SHA '{sha}' (expected 7..=40 ASCII hex characters)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_sha_validation_blocks_git_flags() {
        assert!(validate_git_commit_sha("50c20c5bae8441eb229711dd85c52f9c15f4e4b1").is_ok());
        assert!(validate_git_commit_sha("50c20c5").is_ok());
        assert!(validate_git_commit_sha("--upload-pack=evil").is_err());
        assert!(validate_git_commit_sha("-x").is_err());
        assert!(validate_git_commit_sha("not-a-hex-sha").is_err());
    }
}
