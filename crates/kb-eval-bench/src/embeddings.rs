use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::bm25::Bm25Index;
use crate::chunker::Chunk;

/// Configuration for any OpenAI-compatible `/v1/embeddings` server (local `multilingual-e5-small`,
/// Ollama, TEI, vLLM, or OpenAI).
#[derive(Debug, Clone)]
pub struct EmbeddingConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

/// Segment-boundary check for E5-family embedding models requiring `"query: "` / `"passage: "` prefixes.
#[must_use]
pub fn is_e5_model(model: &str) -> bool {
    model
        .split(|c: char| matches!(c, '/' | '-' | '_' | ':' | '.') || c.is_whitespace())
        .any(|seg| seg.eq_ignore_ascii_case("e5"))
}

#[derive(Serialize)]
struct EmbedRequest<'a> {
    model: &'a str,
    input: Vec<String>,
}

#[derive(Deserialize)]
struct EmbedResponse {
    data: Vec<EmbedItem>,
}

#[derive(Deserialize)]
struct EmbedItem {
    index: usize,
    embedding: Vec<f32>,
}

pub struct EmbeddingClient {
    http: Client,
    cfg: EmbeddingConfig,
}

impl EmbeddingClient {
    pub fn new(cfg: EmbeddingConfig) -> Result<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(180))
            .build()
            .context("failed to build embedding HTTP client")?;
        Ok(Self { http, cfg })
    }

    pub async fn embed_passages(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let is_e5 = is_e5_model(&self.cfg.model);
        let mut all = Vec::with_capacity(texts.len());
        let total = texts.len();
        for (batch_idx, batch) in texts.chunks(256).enumerate() {
            let input: Vec<String> = batch
                .iter()
                .map(|t| {
                    if is_e5 && !t.starts_with("passage: ") {
                        format!("passage: {t}")
                    } else {
                        t.clone()
                    }
                })
                .collect();
            let vecs = self.embed_batch(input).await?;
            all.extend(vecs);
            if total > 2000 && (all.len() == total || (batch_idx + 1) % 20 == 0) {
                println!("  [embed] {}/{} chunks embedded...", all.len(), total);
            }
        }
        Ok(all)
    }

    pub async fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let is_e5 = is_e5_model(&self.cfg.model);
        let input = if is_e5 && !query.starts_with("query: ") {
            format!("query: {query}")
        } else {
            query.to_owned()
        };
        let mut vecs = self.embed_batch(vec![input]).await?;
        vecs.pop().ok_or_else(|| anyhow::anyhow!("empty embedding response"))
    }

    async fn embed_batch(&self, input: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let url = if base.ends_with("/embeddings") {
            base.to_owned()
        } else if base.ends_with("/v1") {
            format!("{base}/embeddings")
        } else {
            format!("{base}/v1/embeddings")
        };

        let mut req = self.http.post(&url).json(&EmbedRequest {
            model: &self.cfg.model,
            input,
        });
        if let Some(key) = self.cfg.api_key.as_deref().filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }

        let resp = req
            .send()
            .await
            .with_context(|| format!("embedding request failed to {url}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let snippet: String = body.chars().take(300).collect();
            bail!("embedding server returned HTTP {status}: {snippet}");
        }

        let mut parsed: EmbedResponse = resp.json().await.context("invalid JSON from embedding server")?;
        parsed.data.sort_by_key(|item| item.index);
        Ok(parsed
            .data
            .into_iter()
            .map(|item| l2_normalize(item.embedding))
            .collect())
    }
}

fn l2_normalize(mut v: Vec<f32>) -> Vec<f32> {
    let norm = v.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>().sqrt() as f32;
    if norm > 1e-12 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Hybrid BM25 + dense vector index fused via Reciprocal Rank Fusion (RRF, `k = 60`).
pub struct HybridIndex {
    bm25: Bm25Index,
    vectors: Vec<Vec<f32>>,
    dims: usize,
    min_cosine: f32,
}

impl HybridIndex {
    pub async fn build(chunks: Vec<Chunk>, client: Option<&EmbeddingClient>, model_id: &str) -> Result<Self> {
        Self::build_with_cache(chunks, client, model_id, None).await
    }

    pub async fn build_with_cache(
        chunks: Vec<Chunk>,
        client: Option<&EmbeddingClient>,
        model_id: &str,
        cache_dir: Option<&Path>,
    ) -> Result<Self> {
        let cache_key = compute_embed_cache_key(&chunks, model_id);
        let cache_path = cache_dir.map(|dir| dir.join(format!("embed_cache_{cache_key}.bin")));

        let vectors = match client {
            Some(cli) if !chunks.is_empty() => {
                if let Some(ref p) = cache_path
                    && let Some(cached) = try_load_embed_cache(p, chunks.len())
                {
                    println!(
                        "  [embed-cache] Loaded {} cached vectors from {}",
                        cached.len(),
                        p.display()
                    );
                    cached
                } else {
                    let passage_texts: Vec<String> = chunks
                        .iter()
                        .map(|c| {
                            if c.heading_breadcrumb.is_empty() {
                                format!("{}\n{}", c.rel_path, c.text)
                            } else {
                                format!("{} | {}\n{}", c.rel_path, c.heading_breadcrumb, c.text)
                            }
                        })
                        .collect();
                    let vecs = cli.embed_passages(&passage_texts).await?;
                    if vecs.len() != chunks.len() {
                        bail!(
                            "embedding server returned {} vectors for {} chunks",
                            vecs.len(),
                            chunks.len()
                        );
                    }
                    if let Some(ref p) = cache_path
                        && let Err(err) = save_embed_cache(p, &vecs)
                    {
                        eprintln!("  [warn] failed to persist embed cache {}: {err}", p.display());
                    }
                    vecs
                }
            }
            _ => Vec::new(),
        };
        let dims = vectors.first().map_or(0, Vec::len);
        let min_cosine = if is_e5_model(model_id) { 0.74 } else { 0.38 };
        let bm25 = Bm25Index::build(chunks);
        Ok(Self {
            bm25,
            vectors,
            dims,
            min_cosine,
        })
    }

    #[must_use]
    pub fn chunks(&self) -> &[Chunk] {
        self.bm25.chunks()
    }

    /// Persisted server storage in bytes (chunks + BM25 postings + f32 dense vector store).
    #[must_use]
    pub fn persisted_bytes(&self) -> u64 {
        let vec_bytes = (self.vectors.len() * self.dims * std::mem::size_of::<f32>()) as u64;
        self.bm25.persisted_bytes() + vec_bytes
    }

    /// Hybrid RRF search with per-file diversity capping (`max_per_file = 3`) so multi-hop queries
    /// receive broad document coverage.
    pub async fn search(&self, query: &str, client: Option<&EmbeddingClient>, top_k: usize) -> Result<Vec<usize>> {
        let bm25_hits = self.bm25.search(query, 40);
        let mut rrf_scores: HashMap<usize, f64> = HashMap::new();
        let rrf_k = 60.0;

        for (rank, (idx, _score)) in bm25_hits.iter().enumerate() {
            *rrf_scores.entry(*idx).or_insert(0.0) += 1.0 / (rrf_k + (rank + 1) as f64);
        }

        if let Some(cli) = client
            && !self.vectors.is_empty()
        {
            let q_vec = cli.embed_query(query).await?;
            let mut dense: Vec<(usize, f32)> = self
                .vectors
                .iter()
                .enumerate()
                .map(|(i, v)| (i, dot(&q_vec, v)))
                .filter(|&(_, sim)| sim >= self.min_cosine)
                .collect();
            dense.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            dense.truncate(40);
            for (rank, (idx, _sim)) in dense.iter().enumerate() {
                *rrf_scores.entry(*idx).or_insert(0.0) += 1.0 / (rrf_k + (rank + 1) as f64);
            }
        }

        let mut fused: Vec<(usize, f64)> = rrf_scores.into_iter().collect();
        fused.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        // Cap chunks per file at 3 so multi-hop / cross-document queries aren't crowded out.
        let mut per_file: HashMap<&str, usize> = HashMap::new();
        let mut selected = Vec::with_capacity(top_k);
        for (idx, _) in fused {
            let path = self.bm25.chunks()[idx].rel_path.as_str();
            let count = per_file.entry(path).or_insert(0);
            if *count < 3 {
                *count += 1;
                selected.push(idx);
                if selected.len() >= top_k {
                    break;
                }
            }
        }
        Ok(selected)
    }
}

fn compute_embed_cache_key(chunks: &[Chunk], model_id: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(model_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(&(chunks.len() as u64).to_le_bytes());
    for c in chunks {
        hasher.update(c.rel_path.as_bytes());
        hasher.update(b":");
        hasher.update(&c.start_line.to_le_bytes());
        hasher.update(&c.end_line.to_le_bytes());
        hasher.update(c.source_blake3.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_hex()[..16].to_owned()
}

fn try_load_embed_cache(path: &Path, expected_count: usize) -> Option<Vec<Vec<f32>>> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 8 {
        return None;
    }
    let count = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let dims = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    if count != expected_count || dims == 0 {
        return None;
    }
    let expected_bytes = 8usize.checked_add(count.checked_mul(dims)?.checked_mul(4)?)?;
    if bytes.len() != expected_bytes {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    let mut cursor = 8usize;
    for _ in 0..count {
        let mut v = Vec::with_capacity(dims);
        for _ in 0..dims {
            v.push(f32::from_le_bytes(bytes[cursor..cursor + 4].try_into().ok()?));
            cursor += 4;
        }
        out.push(v);
    }
    Some(out)
}

fn save_embed_cache(path: &Path, vecs: &[Vec<f32>]) -> Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let Some(first) = vecs.first() else {
        return Ok(());
    };
    let expected_dims = first.len();
    if expected_dims == 0 {
        bail!("cannot persist empty embedding vectors");
    }
    for (idx, v) in vecs.iter().enumerate() {
        if v.len() != expected_dims {
            bail!(
                "non-uniform embedding dimension at index {idx}: got {}, expected {expected_dims}",
                v.len()
            );
        }
    }
    let count = u32::try_from(vecs.len()).context("too many vectors for cache")?;
    let dims = u32::try_from(expected_dims).context("too many dims for cache")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut buf = Vec::with_capacity(8 + vecs.len() * expected_dims * 4);
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&dims.to_le_bytes());
    for v in vecs {
        for &x in v {
            buf.extend_from_slice(&x.to_le_bytes());
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("embed_cache.bin");
    let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = fs::write(&tmp, &buf).and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_e5_models_accurately() {
        assert!(is_e5_model("intfloat/multilingual-e5-small"));
        assert!(is_e5_model("e5-large-v2"));
        assert!(!is_e5_model("BAAI/bge-m3"));
        assert!(!is_e5_model("text-embedding-3-small"));
    }
}
