use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use kb_eval_verifier::document::resolve_contained_path;
use kb_eval_verifier::{
    AnswerStatus, LoadedDocument, SystemAnswer, TokenUsage, is_deepseek_thinking_model, load_vault_document,
    normalize_rel_path,
};

use crate::baselines::{BASELINE_CITATION_SYSTEM_PROMPT, parse_baseline_json};
use crate::chunker::is_ignored_vault_path;
use crate::embeddings::{EmbeddingClient, HybridIndex};
use crate::llm::{LlmClient, is_context_length_error};

/// Maximum per-file byte size readable by `read_lines` (guards against multi-hundred-MiB blobs).
const MAX_READ_LINES_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Default maximum tool-calling turns for the equal-compute `agentic-open` baseline
/// (matching KB-RAG's ~6-8 turn budget).
pub const DEFAULT_AGENTIC_MAX_TURNS: usize = 8;

/// Open, idiomatic multi-step agentic system prompt built directly on `BASELINE_CITATION_SYSTEM_PROMPT`.
///
/// Shares the exact same abstention, temporal, arithmetic, language, and verbatim-citation rules as
/// the single-shot baselines while granting iterative `search_chunks`, `read_lines`, and `list_files`
/// tool access — without KB-RAG's Read-Ledger verifier, HippoRAG PPR, definition boost, strict
/// `as_of` engine, or zero-retention tunnel.
#[must_use]
pub fn agentic_system_prompt() -> String {
    format!(
        "{BASELINE_CITATION_SYSTEM_PROMPT}\n\n\
         MULTI-STEP RESEARCH TOOLS:\n\
         You do not receive excerpts upfront; use your tools to locate and verify evidence before answering:\n\
         - `search_chunks(query, top_k)`: hybrid BM25 + dense embedding search over the vault (returns 1-indexed `L<n>:` excerpts).\n\
         - `read_lines(path, start_line, end_line)`: read exact 1-indexed lines directly from any vault file (follow wikilinks, Markdown links, adjacent table rows, or YAML frontmatter).\n\
         - `list_files(prefix, limit)`: list vault file paths matching an optional path prefix or keyword.\n\
         Strategy: run targeted searches (try alternate phrasings or translated terms if initial hits look tangential), follow linked documents with `read_lines`, check active vs. superseded policies, and verify exact wording before producing your final JSON object. Once you have sufficient evidence (or have confirmed the premise is false/unanswerable), stop calling tools and output ONLY the final JSON object."
    )
}

/// OpenAI-compatible function-calling tool definitions for `agentic-open`.
#[must_use]
pub fn agentic_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "search_chunks",
                "description": "Search the vault using hybrid BM25 + multilingual dense embeddings (RRF). Returns ranked excerpts with file paths, headings, and 1-indexed line numbers.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {
                            "type": "string",
                            "description": "Search query (keywords, entity names, or natural-language phrase)."
                        },
                        "top_k": {
                            "type": "integer",
                            "description": "Number of chunks to return (1-15, default 8)."
                        }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_lines",
                "description": "Read exact 1-indexed lines from a vault file on disk (Markdown, PDF, or DOCX text). Use this to inspect YAML frontmatter, full tables, or linked files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Relative path of the file inside the vault (e.g. 'policies/sla.md')."
                        },
                        "start_line": {
                            "type": "integer",
                            "description": "1-indexed first line to read (default 1)."
                        },
                        "end_line": {
                            "type": "integer",
                            "description": "1-indexed last line to read inclusive (max 120 lines per call)."
                        }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List relative file paths in the vault, optionally filtered by a case-insensitive prefix or substring.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "prefix": {
                            "type": "string",
                            "description": "Optional directory prefix or filename substring filter."
                        },
                        "limit": {
                            "type": "integer",
                            "description": "Maximum number of paths to return (1-100, default 40)."
                        }
                    }
                }
            }
        }),
    ]
}

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    top_k: Option<usize>,
}

#[derive(Deserialize)]
struct ReadLinesArgs {
    path: String,
    #[serde(default)]
    start_line: Option<u32>,
    #[serde(default)]
    end_line: Option<u32>,
}

#[derive(Deserialize)]
struct ListFilesArgs {
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

fn execute_read_lines(
    vault_dir: &Path,
    path: &str,
    start_line: Option<u32>,
    end_line: Option<u32>,
    retrieved_set: &mut HashSet<String>,
    retrieved_paths: &mut Vec<String>,
) -> String {
    let norm = match normalize_rel_path(path) {
        Ok(n) => n,
        Err(err) => return format!("ERROR reading '{path}': {err}"),
    };
    if is_ignored_vault_path(&norm) {
        return format!("ERROR reading '{path}': ignored vault path");
    }
    let ext = Path::new(&norm)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !matches!(ext.as_str(), "md" | "markdown" | "pdf" | "docx") {
        return format!("ERROR reading '{path}': unsupported file extension '.{ext}'");
    }
    match resolve_contained_path(vault_dir, &norm) {
        Ok((_, abs_path)) => match fs::metadata(&abs_path) {
            Ok(meta) if meta.len() > MAX_READ_LINES_FILE_BYTES => {
                return format!(
                    "ERROR reading '{path}': file exceeds {} byte read_lines cap",
                    MAX_READ_LINES_FILE_BYTES
                );
            }
            Ok(_) => {}
            Err(err) => return format!("ERROR reading '{path}': {err}"),
        },
        Err(err) => return format!("ERROR reading '{path}': {err}"),
    }

    match load_vault_document(vault_dir, &norm) {
        Ok(doc) => {
            if retrieved_set.insert(doc.rel_path.clone()) {
                retrieved_paths.push(doc.rel_path.clone());
            }
            if !doc.extractable {
                return format!("=== FILE: {} (UNREADABLE / NO EXTRACTABLE TEXT) ===\n", doc.rel_path);
            }
            let total = u32::try_from(doc.lines.len()).unwrap_or(u32::MAX);
            if total == 0 {
                return format!("=== FILE: {} (EMPTY FILE) ===\n", doc.rel_path);
            }
            let lo = start_line.unwrap_or(1).max(1).min(total);
            let requested_hi = end_line.unwrap_or(lo.saturating_add(79)).max(lo);
            let hi = requested_hi.min(lo.saturating_add(119)).min(total);

            let mut out = format!("=== FILE: {} (lines {lo}-{hi} of {total}) ===\n", doc.rel_path);
            for line_no in lo..=hi {
                let idx = (line_no - 1) as usize;
                out.push_str(&format!("L{line_no}: {}\n", doc.lines[idx]));
            }
            out
        }
        Err(err) => format!("ERROR reading '{path}': {err}"),
    }
}

fn execute_list_files(docs: &[LoadedDocument], prefix: Option<&str>, limit: Option<usize>) -> String {
    let lim = limit.unwrap_or(40).clamp(1, 100);
    let needle = prefix.unwrap_or("").trim().to_ascii_lowercase();
    let mut matches: Vec<&str> = docs
        .iter()
        .map(|d| d.rel_path.as_str())
        .filter(|p| {
            if needle.is_empty() {
                true
            } else {
                let lower = p.to_ascii_lowercase();
                lower.starts_with(&needle) || lower.contains(&needle)
            }
        })
        .collect();
    let total_matches = matches.len();
    matches.truncate(lim);
    if matches.is_empty() {
        return format!("No files matched filter '{needle}'.");
    }
    let mut out = format!("Matched {total_matches} files (showing {}):\n", matches.len());
    for p in matches {
        out.push_str("- ");
        out.push_str(p);
        out.push('\n');
    }
    out
}

fn build_assistant_tool_call_message(
    base_url: &str,
    model: &str,
    content: Option<String>,
    reasoning_content: Option<String>,
    tool_calls: &[crate::llm::ToolCall],
) -> Value {
    let tool_call_values: Vec<Value> = tool_calls
        .iter()
        .map(|tc| {
            json!({
                "id": tc.id,
                "type": "function",
                "function": {
                    "name": tc.name,
                    "arguments": tc.arguments,
                }
            })
        })
        .collect();
    let mut assistant_msg = json!({
        "role": "assistant",
        "content": content.unwrap_or_default(),
        "tool_calls": tool_call_values,
    });
    let emit_rc = match reasoning_content.as_deref() {
        Some(rc) if !rc.is_empty() => true,
        Some(_) => is_deepseek_thinking_model(base_url, model),
        None => false,
    };
    if emit_rc && let Some(rc) = reasoning_content {
        assistant_msg["reasoning_content"] = Value::String(rc);
    }
    assistant_msg
}

/// Run the equal-compute open multi-step tool-calling RAG baseline (`agentic-open`) on one query.
pub async fn run_agentic_open(
    vault_dir: &Path,
    docs: &[LoadedDocument],
    index: &HybridIndex,
    embedder: Option<&EmbeddingClient>,
    llm: &LlmClient,
    query: &str,
    max_turns: usize,
) -> Result<(SystemAnswer, f64)> {
    let started = Instant::now();
    let tools = agentic_tool_definitions();
    let sys_prompt = agentic_system_prompt();

    let mut messages: Vec<Value> = vec![
        json!({ "role": "system", "content": sys_prompt }),
        json!({ "role": "user", "content": format!("QUESTION:\n{query}") }),
    ];

    let mut retrieved_set = HashSet::new();
    let mut retrieved_paths = Vec::new();
    let mut total_usage = TokenUsage::default();
    let mut total_cost = 0.0f64;
    let mut final_raw: Option<String> = None;

    let turns = max_turns.max(1);
    for _turn in 0..turns {
        let comp = match llm.complete_with_tools(&messages, Some(&tools), false).await {
            Ok(c) => c,
            Err(err) if is_context_length_error(&err) => {
                let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                return Ok((
                    SystemAnswer {
                        status: AnswerStatus::Error,
                        answer_markdown: String::new(),
                        citations: Vec::new(),
                        retrieved_paths,
                        latency_ms,
                        usage: total_usage,
                        raw_error: Some(format!("{err:#}")),
                        trace_id: None,
                    },
                    total_cost,
                ));
            }
            Err(err) => return Err(err),
        };
        total_usage.add_assign(comp.usage);
        total_cost += comp.cost_usd;

        if comp.tool_calls.is_empty() {
            final_raw = comp.content;
            break;
        }

        // Record assistant tool_calls turn in OpenAI chat message format, preserving
        // `reasoning_content` for DeepSeek thinking models so multi-turn tool calls never HTTP 400.
        messages.push(build_assistant_tool_call_message(
            llm.base_url(),
            llm.model(),
            comp.content,
            comp.reasoning_content,
            &comp.tool_calls,
        ));

        // Execute each requested tool call deterministically against the local hybrid index / vault.
        for tc in &comp.tool_calls {
            let tool_output = match tc.name.as_str() {
                "search_chunks" => match serde_json::from_str::<SearchArgs>(&tc.arguments) {
                    Ok(args) => {
                        let k = args.top_k.unwrap_or(8).clamp(1, 15);
                        match index.search(&args.query, embedder, k).await {
                            Ok(hit_indices) if hit_indices.is_empty() => {
                                "(No matching chunks found for this query.)".to_owned()
                            }
                            Ok(hit_indices) => {
                                let mut buf = String::new();
                                for idx in hit_indices {
                                    let chunk = &index.chunks()[idx];
                                    if retrieved_set.insert(chunk.rel_path.clone()) {
                                        retrieved_paths.push(chunk.rel_path.clone());
                                    }
                                    buf.push_str(&chunk.render_for_prompt());
                                    buf.push('\n');
                                }
                                buf
                            }
                            Err(err) => format!("ERROR executing search_chunks: {err}"),
                        }
                    }
                    Err(err) => format!("ERROR invalid search_chunks arguments: {err}"),
                },
                "read_lines" => match serde_json::from_str::<ReadLinesArgs>(&tc.arguments) {
                    Ok(args) => execute_read_lines(
                        vault_dir,
                        &args.path,
                        args.start_line,
                        args.end_line,
                        &mut retrieved_set,
                        &mut retrieved_paths,
                    ),
                    Err(err) => format!("ERROR invalid read_lines arguments: {err}"),
                },
                "list_files" => {
                    let trimmed_args = tc.arguments.trim();
                    if trimmed_args.is_empty() || trimmed_args == "{}" {
                        execute_list_files(docs, None, None)
                    } else {
                        match serde_json::from_str::<ListFilesArgs>(trimmed_args) {
                            Ok(args) => execute_list_files(docs, args.prefix.as_deref(), args.limit),
                            Err(err) => format!("ERROR invalid list_files arguments: {err}"),
                        }
                    }
                }
                other => format!("ERROR unknown tool '{other}'"),
            };

            messages.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "content": tool_output,
            }));
        }
    }

    // If tool turn budget was exhausted or the final response wasn't valid JSON, request one final
    // JSON-only synthesis turn with tools disabled.
    let raw_reply = match final_raw {
        Some(ref txt) if !txt.trim().is_empty() => {
            let probe = parse_baseline_json(txt, Vec::new(), 0, TokenUsage::default());
            if probe.raw_error.is_none() {
                txt.clone()
            } else {
                messages.push(json!({ "role": "assistant", "content": txt }));
                messages.push(json!({
                    "role": "user",
                    "content": "Return ONLY the strict JSON object matching the required schema (status, answer_markdown, citations) using the excerpts already read."
                }));
                let synth = match llm.complete_with_tools(&messages, None, true).await {
                    Ok(c) => c,
                    Err(err) if is_context_length_error(&err) => {
                        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                        return Ok((
                            SystemAnswer {
                                status: AnswerStatus::Error,
                                answer_markdown: String::new(),
                                citations: Vec::new(),
                                retrieved_paths,
                                latency_ms,
                                usage: total_usage,
                                raw_error: Some(format!("{err:#}")),
                                trace_id: None,
                            },
                            total_cost,
                        ));
                    }
                    Err(err) => return Err(err),
                };
                total_usage.add_assign(synth.usage);
                total_cost += synth.cost_usd;
                synth.content.unwrap_or_else(|| txt.clone())
            }
        }
        _ => {
            messages.push(json!({
                "role": "user",
                "content": "Tool call budget reached. Now synthesize and return ONLY the strict JSON object matching the required schema (status, answer_markdown, citations) based strictly on the excerpts already read."
            }));
            let synth = match llm.complete_with_tools(&messages, None, true).await {
                Ok(c) => c,
                Err(err) if is_context_length_error(&err) => {
                    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    return Ok((
                        SystemAnswer {
                            status: AnswerStatus::Error,
                            answer_markdown: String::new(),
                            citations: Vec::new(),
                            retrieved_paths,
                            latency_ms,
                            usage: total_usage,
                            raw_error: Some(format!("{err:#}")),
                            trace_id: None,
                        },
                        total_cost,
                    ));
                }
                Err(err) => return Err(err),
            };
            total_usage.add_assign(synth.usage);
            total_cost += synth.cost_usd;
            synth.content.unwrap_or_default()
        }
    };

    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let ans = parse_baseline_json(&raw_reply, retrieved_paths, latency_ms, total_usage);
    Ok((ans, total_cost))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn read_lines_clamps_window_and_rejects_traversal() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("note.md"), "line one\nline two\nline three\n").unwrap();
        let mut set = HashSet::new();
        let mut paths = Vec::new();

        let out = execute_read_lines(dir.path(), "note.md", Some(2), Some(50), &mut set, &mut paths);
        assert!(out.contains("L2: line two"));
        assert!(out.contains("L3: line three"));
        assert_eq!(paths, vec!["note.md".to_owned()]);

        let err = execute_read_lines(dir.path(), "../secret.md", Some(1), Some(5), &mut set, &mut paths);
        assert!(err.starts_with("ERROR"));

        fs::create_dir_all(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/config"), "[core]\n").unwrap();
        let dot_err = execute_read_lines(dir.path(), ".git/config", Some(1), Some(5), &mut set, &mut paths);
        assert!(dot_err.contains("ignored vault path"));

        fs::write(dir.path().join("image.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let ext_err = execute_read_lines(dir.path(), "image.png", Some(1), Some(5), &mut set, &mut paths);
        assert!(ext_err.contains("unsupported file extension"));
    }

    #[test]
    fn list_files_filters_case_insensitively() {
        let docs = vec![
            LoadedDocument {
                rel_path: "policies/enterprise_sla_v4_2026.md".to_owned(),
                blake3_hex: String::new(),
                byte_len: 10,
                kind: kb_eval_verifier::DocKind::Markdown,
                extractable: true,
                lines: vec![],
                modified_unix_secs: None,
            },
            LoadedDocument {
                rel_path: "zh_notes/预算.md".to_owned(),
                blake3_hex: String::new(),
                byte_len: 10,
                kind: kb_eval_verifier::DocKind::Markdown,
                extractable: true,
                lines: vec![],
                modified_unix_secs: None,
            },
        ];
        let out = execute_list_files(&docs, Some("POLICIES"), Some(10));
        assert!(out.contains("policies/enterprise_sla_v4_2026.md"));
        assert!(!out.contains("zh_notes/预算.md"));
    }

    #[test]
    fn assistant_tool_call_message_echoes_reasoning_content_safely() {
        let calls = vec![crate::llm::ToolCall {
            id: "call_1".to_owned(),
            name: "search_chunks".to_owned(),
            arguments: r#"{"query":"sla"}"#.to_owned(),
        }];

        let with_rc = build_assistant_tool_call_message(
            "https://api.deepseek.com/v1",
            "deepseek-reasoner",
            None,
            Some("Check SLA note.".to_owned()),
            &calls,
        );
        assert_eq!(with_rc["reasoning_content"].as_str(), Some("Check SLA note."));

        let empty_rc_ds = build_assistant_tool_call_message(
            "https://api.deepseek.com/v1",
            "deepseek-reasoner",
            None,
            Some(String::new()),
            &calls,
        );
        assert_eq!(empty_rc_ds["reasoning_content"].as_str(), Some(""));

        let empty_rc_non_thinking = build_assistant_tool_call_message(
            "https://api.openai.com/v1",
            "gpt-4o-mini",
            None,
            Some(String::new()),
            &calls,
        );
        assert!(empty_rc_non_thinking.get("reasoning_content").is_none());

        let none_rc =
            build_assistant_tool_call_message("https://api.deepseek.com/v1", "deepseek-reasoner", None, None, &calls);
        assert!(none_rc.get("reasoning_content").is_none());
    }
}
