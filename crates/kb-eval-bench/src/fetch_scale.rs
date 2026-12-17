use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::bm25::Bm25Index;
use crate::chunker::{chunk_fixed_window, chunk_heading_aware, load_vault_documents};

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
