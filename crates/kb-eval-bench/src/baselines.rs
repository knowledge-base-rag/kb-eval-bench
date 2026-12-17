use std::collections::HashSet;
use std::time::Instant;

use anyhow::Result;
use serde::Deserialize;

use kb_eval_verifier::{AnswerStatus, Citation, LoadedDocument, SystemAnswer, TokenUsage};

use crate::bm25::Bm25Index;
use crate::chunker::Chunk;
use crate::embeddings::{EmbeddingClient, HybridIndex};
use crate::llm::LlmClient;

/// Open, transparent system prompt shared identically across `bm25-fixed`, `hybrid-open`,
/// and `long-context` (zero strawman handicapping).
pub const BASELINE_CITATION_SYSTEM_PROMPT: &str = r#"You are a rigorous, verification-first personal knowledge base assistant.
Answer the user's question ONLY using the provided vault excerpts. Never rely on outside knowledge or guess missing facts.

Rules:
1. Check every premise carefully. If the requested entity, time period, metric, or document does not exist in the provided excerpts, if a premise in the question is contradicted by the notes, or if a source document is unreadable/corrupted/empty, set "status": "abstained" and clearly explain why without inventing an answer.
2. Respect temporal versions and YAML frontmatter: if a note is marked "status: superseded" or replaced by a newer policy/version, answer strictly from the active/current document and do NOT report superseded numbers as current.
3. For arithmetic, sums, ratios, or multi-hop questions, show the numbers from each relevant source and compute the exact final value carefully.
4. Respond in the same language as the user's question (or preserve exact original values/units alongside translations).
5. Every factual claim MUST be backed by at least one citation referencing the exact relative file path, 1-indexed start_line and end_line (from the L<n>: prefixes), and an EXACT VERBATIM substring copied character-for-character from those lines (do NOT include the "L12: " prefix inside "quote").
6. Return strictly a JSON object matching this schema:
{
  "status": "grounded" | "partial" | "abstained",
  "answer_markdown": "Concise, accurate answer (or clear explanation of why the vault lacks evidence / why the premise is false).",
  "citations": [
    {
      "path": "relative/path/to/file.md",
      "start_line": 12,
      "end_line": 14,
      "quote": "exact verbatim substring from lines 12..=14"
    }
  ]
}"#;

#[derive(Deserialize)]
struct BaselineJsonReply {
    #[serde(default)]
    status: String,
    #[serde(default)]
    answer_markdown: String,
    #[serde(default)]
    citations: Vec<BaselineCitation>,
}

#[derive(Deserialize)]
struct BaselineCitation {
    path: String,
    start_line: u32,
    end_line: u32,
    quote: String,
}

fn parse_baseline_json(raw: &str, retrieved_paths: Vec<String>, latency_ms: u64, usage: TokenUsage) -> SystemAnswer {
    let trimmed = raw.trim();
    let cleaned = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);

    match serde_json::from_str::<BaselineJsonReply>(cleaned) {
        Ok(parsed) => {
            let status = match parsed.status.trim().to_ascii_lowercase().as_str() {
                "grounded" | "answered" => AnswerStatus::Grounded,
                "partial" => AnswerStatus::Partial,
                "abstained" | "insufficient_evidence" => AnswerStatus::Abstained,
                _ => {
                    if parsed.citations.is_empty() {
                        AnswerStatus::Abstained
                    } else {
                        AnswerStatus::Grounded
                    }
                }
            };
            let citations = parsed
                .citations
                .into_iter()
                .map(|c| Citation {
                    path: c.path,
                    start_line: c.start_line,
                    end_line: c.end_line,
                    quote: c.quote,
                    page: None,
                    source_blake3: None,
                })
                .collect();
            SystemAnswer {
                status,
                answer_markdown: parsed.answer_markdown,
                citations,
                retrieved_paths,
                latency_ms,
                usage,
                raw_error: None,
                trace_id: None,
            }
        }
        Err(err) => SystemAnswer {
            status: AnswerStatus::Partial,
            answer_markdown: raw.to_owned(),
            citations: Vec::new(),
            retrieved_paths,
            latency_ms,
            usage,
            raw_error: Some(format!("non-JSON baseline response: {err}")),
            trace_id: None,
        },
    }
}

/// Run `bm25-fixed` baseline on one query.
pub async fn run_bm25_fixed(
    index: &Bm25Index,
    llm: &LlmClient,
    query: &str,
    top_k: usize,
) -> Result<(SystemAnswer, f64)> {
    let started = Instant::now();
    let hits = index.search(query, top_k);
    let selected: Vec<&Chunk> = hits.iter().map(|(i, _)| &index.chunks()[*i]).collect();
    run_with_chunks(&selected, llm, query, started).await
}

/// Run `hybrid-open` baseline (heading-aware chunks + BM25 + E5 embeddings RRF) on one query.
pub async fn run_hybrid_open(
    index: &HybridIndex,
    embedder: Option<&EmbeddingClient>,
    llm: &LlmClient,
    query: &str,
    top_k: usize,
) -> Result<(SystemAnswer, f64)> {
    let started = Instant::now();
    let hit_indices = index.search(query, embedder, top_k).await?;
    let selected: Vec<&Chunk> = hit_indices.iter().map(|&i| &index.chunks()[i]).collect();
    run_with_chunks(&selected, llm, query, started).await
}

async fn run_with_chunks(
    selected: &[&Chunk],
    llm: &LlmClient,
    query: &str,
    started: Instant,
) -> Result<(SystemAnswer, f64)> {
    let mut retrieved_set = HashSet::new();
    let mut retrieved_paths = Vec::new();
    let mut context = String::new();

    if selected.is_empty() {
        context.push_str("(No matching excerpts were retrieved from the vault.)\n");
    } else {
        for chunk in selected {
            if retrieved_set.insert(chunk.rel_path.clone()) {
                retrieved_paths.push(chunk.rel_path.clone());
            }
            context.push_str(&chunk.render_for_prompt());
            context.push('\n');
        }
    }

    let user_prompt = format!("VAULT EXCERPTS:\n{context}\nQUESTION:\n{query}");
    let completion = llm.complete_json(BASELINE_CITATION_SYSTEM_PROMPT, &user_prompt).await?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let ans = parse_baseline_json(&completion.content, retrieved_paths, latency_ms, completion.usage);
    Ok((ans, completion.cost_usd))
}

/// Build the full-vault numbered context block once for the `long-context` stuffing control
/// (enabling automatic LLM prompt-prefix caching across queries).
#[must_use]
pub fn build_long_context_corpus(docs: &[LoadedDocument]) -> (String, Vec<String>) {
    let mut corpus = String::new();
    let mut all_paths = Vec::new();
    for doc in docs {
        all_paths.push(doc.rel_path.clone());
        if !doc.extractable {
            corpus.push_str(&format!(
                "=== FILE: {} (UNREADABLE / NO EXTRACTABLE TEXT) ===\n\n",
                doc.rel_path
            ));
            continue;
        }
        corpus.push_str(&format!("=== FILE: {} ===\n", doc.rel_path));
        for (idx, line) in doc.lines.iter().enumerate() {
            corpus.push_str(&format!("L{}: {line}\n", idx + 1));
        }
        corpus.push('\n');
    }
    (corpus, all_paths)
}

/// Run `long-context` stuffing control on one query.
pub async fn run_long_context(
    full_corpus: &str,
    all_paths: &[String],
    llm: &LlmClient,
    query: &str,
) -> Result<(SystemAnswer, f64)> {
    let started = Instant::now();
    // Place the entire vault in the system prompt prefix (after instructions) so DeepSeek/OpenAI
    // prompt caching applies across all queries identically, giving long-context its best possible
    // cost and latency.
    let system_with_vault = format!(
        "{BASELINE_CITATION_SYSTEM_PROMPT}\n\nCOMPLETE VAULT CONTENTS (with 1-indexed line numbers):\n{full_corpus}"
    );
    let user_prompt = format!("QUESTION:\n{query}");
    let completion = llm.complete_json(&system_with_vault, &user_prompt).await?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let ans = parse_baseline_json(&completion.content, all_paths.to_vec(), latency_ms, completion.usage);
    Ok((ans, completion.cost_usd))
}
