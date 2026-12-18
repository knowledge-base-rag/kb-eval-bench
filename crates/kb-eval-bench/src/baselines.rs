use std::collections::HashSet;
use std::time::Instant;

use anyhow::Result;
use serde::Deserialize;

use kb_eval_verifier::{AnswerStatus, Citation, DocKind, LoadedDocument, SystemAnswer, TokenUsage};

use crate::bm25::Bm25Index;
use crate::chunker::Chunk;
use crate::embeddings::{EmbeddingClient, HybridIndex};
use crate::llm::{LlmClient, is_context_length_error};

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

pub(crate) fn parse_baseline_json(
    raw: &str,
    retrieved_paths: Vec<String>,
    latency_ms: u64,
    usage: TokenUsage,
) -> SystemAnswer {
    let trimmed = raw.trim();
    let cleaned = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);

    let parsed_res = serde_json::from_str::<BaselineJsonReply>(cleaned).or_else(|first_err| {
        // Fallback: extract outermost JSON object when a tool-calling model prefixes brief prose.
        if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}'))
            && end > start
        {
            serde_json::from_str::<BaselineJsonReply>(&cleaned[start..=end])
        } else {
            Err(first_err)
        }
    });

    match parsed_res {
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

/// Deterministic mixed-language prompt token estimator (ASCII ~3.8 chars/tok, CJK ~1.5 chars/tok).
#[must_use]
pub fn estimate_prompt_tokens(text: &str) -> usize {
    let mut ascii_chars = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ((ascii_chars as f64 / 3.8) + (non_ascii_chars as f64 / 1.5)).ceil() as usize
}

/// Extract a deterministic `YYYY-MM-DD` recency sort key from YAML frontmatter, filename, or
/// filesystem `mtime` fallback (ensuring binary PDF/DOCX attachments without YAML frontmatter
/// are ranked fairly by their modification date rather than dropped to `0000-00-00`).
#[must_use]
pub fn extract_doc_recency_key(doc: &LoadedDocument) -> String {
    let mut best = String::new();
    let mut in_frontmatter = false;
    for (idx, line) in doc.lines.iter().take(25).enumerate() {
        let trimmed = line.trim();
        if idx == 0 && trimmed == "---" {
            in_frontmatter = true;
            continue;
        }
        if in_frontmatter && trimmed == "---" {
            break;
        }
        if in_frontmatter {
            let lower = trimmed.to_ascii_lowercase();
            for key in ["updated:", "effective_date:", "date:", "as_of:", "published:"] {
                if let Some(rest) = lower.strip_prefix(key)
                    && let Some(d) = find_iso_date(rest.trim())
                    && d > best
                {
                    best = d;
                }
            }
        }
    }
    if best.is_empty()
        && let Some(d) = find_iso_date(&doc.rel_path)
    {
        best = d;
    }
    if best.is_empty()
        && let Some(d) = find_year_quarter_date(&doc.rel_path)
    {
        best = d;
    }
    if best.is_empty()
        && matches!(doc.kind, DocKind::Pdf | DocKind::Docx)
        && let Some(secs) = doc.modified_unix_secs
        && let Some(d) = unix_secs_to_iso_date(secs)
    {
        best = d;
    }
    if best.is_empty() { "0000-00-00".to_owned() } else { best }
}

/// Convert Unix timestamp (seconds, UTC) to `YYYY-MM-DD` using Howard Hinnant's civil-from-days formula.
#[must_use]
pub fn unix_secs_to_iso_date(secs: i64) -> Option<String> {
    let days = secs.div_euclid(86_400);
    let z = days.checked_add(719_468)?;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = y + i64::from(m <= 2);
    if !(0..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{m:02}-{d:02}"))
}

fn find_iso_date(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=bytes.len() - 10 {
        let sub = &bytes[i..i + 10];
        if sub[0..4].iter().all(u8::is_ascii_digit)
            && (sub[4] == b'-' || sub[4] == b'_')
            && sub[5..7].iter().all(u8::is_ascii_digit)
            && (sub[7] == b'-' || sub[7] == b'_')
            && sub[8..10].iter().all(u8::is_ascii_digit)
        {
            return Some(format!(
                "{}-{}-{}",
                std::str::from_utf8(&sub[0..4]).ok()?,
                std::str::from_utf8(&sub[5..7]).ok()?,
                std::str::from_utf8(&sub[8..10]).ok()?
            ));
        }
    }
    None
}

fn find_year_quarter_date(s: &str) -> Option<String> {
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() < 7 {
        return None;
    }
    for i in 0..=bytes.len() - 7 {
        let sub = &bytes[i..i + 7];
        if sub[0..4].iter().all(u8::is_ascii_digit)
            && (sub[4] == b'-' || sub[4] == b'_')
            && sub[5] == b'q'
            && matches!(sub[6], b'1'..=b'4')
        {
            let year = std::str::from_utf8(&sub[0..4]).ok()?;
            let month = match sub[6] {
                b'1' => "03",
                b'2' => "06",
                b'3' => "09",
                _ => "12",
            };
            return Some(format!("{year}-{month}-28"));
        }
    }
    None
}

/// Format a single document into the numbered prompt block format used by `long-context` controls.
fn format_doc_for_long_context(doc: &LoadedDocument) -> String {
    let mut block = String::new();
    if !doc.extractable {
        block.push_str(&format!(
            "=== FILE: {} (UNREADABLE / NO EXTRACTABLE TEXT) ===\n\n",
            doc.rel_path
        ));
        return block;
    }
    block.push_str(&format!("=== FILE: {} ===\n", doc.rel_path));
    for (idx, line) in doc.lines.iter().enumerate() {
        block.push_str(&format!("L{}: {line}\n", idx + 1));
    }
    block.push('\n');
    block
}

/// Build a fair recency-capped `long-context-128k` corpus keeping the newest whole files that fit
/// within `max_prompt_tokens` (leaving safe headroom inside a 128K window for instructions, query,
/// and completion).
#[must_use]
pub fn build_long_context_capped_corpus(
    docs: &[LoadedDocument],
    max_prompt_tokens: usize,
) -> (String, Vec<String>, usize, usize) {
    let mut ranked: Vec<(String, &LoadedDocument)> = docs.iter().map(|d| (extract_doc_recency_key(d), d)).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.rel_path.cmp(&a.1.rel_path)));

    let mut corpus = String::new();
    let mut included_paths = Vec::new();
    let mut est_tokens = 0usize;

    for (_date, doc) in ranked {
        let block = format_doc_for_long_context(doc);
        let block_tokens = estimate_prompt_tokens(&block);
        if est_tokens + block_tokens > max_prompt_tokens {
            break;
        }
        corpus.push_str(&block);
        included_paths.push(doc.rel_path.clone());
        est_tokens += block_tokens;
    }

    let included_count = included_paths.len();
    (corpus, included_paths, included_count, est_tokens)
}

/// Build the full-vault numbered context block once for the `long-context` stuffing control
/// (enabling automatic LLM prompt-prefix caching across queries).
#[must_use]
pub fn build_long_context_corpus(docs: &[LoadedDocument]) -> (String, Vec<String>) {
    let mut corpus = String::new();
    let mut all_paths = Vec::new();
    for doc in docs {
        all_paths.push(doc.rel_path.clone());
        corpus.push_str(&format_doc_for_long_context(doc));
    }
    (corpus, all_paths)
}

/// Run `long-context` stuffing control on one query.
///
/// Context-window overflow HTTP errors (e.g. >128K tokens) are recorded cleanly as
/// `AnswerStatus::Error` with the verbatim API error message rather than aborting the run.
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
    match llm.complete_json(&system_with_vault, &user_prompt).await {
        Ok(completion) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let ans = parse_baseline_json(&completion.content, all_paths.to_vec(), latency_ms, completion.usage);
            Ok((ans, completion.cost_usd))
        }
        Err(err) if is_context_length_error(&err) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            Ok((
                SystemAnswer {
                    status: AnswerStatus::Error,
                    answer_markdown: String::new(),
                    citations: Vec::new(),
                    retrieved_paths: Vec::new(),
                    latency_ms,
                    usage: TokenUsage::default(),
                    raw_error: Some(format!("{err:#}")),
                    trace_id: None,
                },
                0.0,
            ))
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_eval_verifier::DocKind;

    #[test]
    fn recency_key_uses_frontmatter_then_filename_then_mtime_for_binaries() {
        // 2026-11-18 12:00:00 UTC
        let nov_2026_secs: i64 = 1_794_998_400; // 2026-11-18
        assert_eq!(unix_secs_to_iso_date(nov_2026_secs).as_deref(), Some("2026-11-18"));

        let pdf_doc = LoadedDocument {
            rel_path: "docs/soc2_2026_executive_report.pdf".to_owned(),
            blake3_hex: String::new(),
            byte_len: 1024,
            kind: DocKind::Pdf,
            extractable: true,
            lines: vec!["--- Page 1 ---".to_owned(), "SOC 2 Report".to_owned()],
            modified_unix_secs: Some(nov_2026_secs),
        };
        assert_eq!(extract_doc_recency_key(&pdf_doc), "2026-11-18");

        let md_doc = LoadedDocument {
            rel_path: "policies/old.md".to_owned(),
            blake3_hex: String::new(),
            byte_len: 128,
            kind: DocKind::Markdown,
            extractable: true,
            lines: vec![
                "---".to_owned(),
                "updated: 2024-03-10".to_owned(),
                "---".to_owned(),
                "# Old Policy".to_owned(),
            ],
            modified_unix_secs: Some(nov_2026_secs),
        };
        // Frontmatter takes precedence over OS mtime
        assert_eq!(extract_doc_recency_key(&md_doc), "2024-03-10");

        let undated_md = LoadedDocument {
            rel_path: "en/Getting started.md".to_owned(),
            blake3_hex: String::new(),
            byte_len: 64,
            kind: DocKind::Markdown,
            extractable: true,
            lines: vec!["# Getting started".to_owned()],
            modified_unix_secs: Some(nov_2026_secs),
        };
        // Undated Markdown must not pick up git checkout mtime (keeps selection deterministic).
        assert_eq!(extract_doc_recency_key(&undated_md), "0000-00-00");
    }
}
