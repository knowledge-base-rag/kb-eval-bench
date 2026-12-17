use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;

use kb_eval_verifier::{
    ClaimLabel, DocKind, Rubric3Claim, Rubric3Record, TraceRecord, extract_pdf_page_text, load_vault_document,
};

use crate::llm::LlmClient;

/// Open cross-family RAGChecker / GaRAGe Rubric #3 claim decomposition & entailment prompt.
pub const RUBRIC3_SYSTEM_PROMPT: &str = r#"You are an independent, cross-family atomic claim entailment judge (RAGChecker / GaRAGe Rubric #3).

Given a user question, a system's answer, and the ACTUAL ON-DISK TEXT of every line range the system cited (loaded directly from the vault files, NOT trusting the system's own snippet), decompose the answer into atomic factual claims and classify each claim strictly into one of five labels:

- "entailed_direct": The claim is directly and accurately supported by the cited on-disk text.
- "entailed_computed": The claim is a mathematically valid calculation, sum, difference, ratio, or aggregation derived strictly from numbers present in the cited on-disk text.
- "uncited": The claim states a factual assertion but has no matching citation in the provided cited on-disk excerpts.
- "unsupported": The claim is cited, but the cited on-disk text does not contain enough information to verify it (hallucinated extrapolation or wrong line span).
- "contradicted": The claim directly contradicts the cited on-disk text (wrong number, wrong entity, or inverted conclusion).

Ignore meta-statements like "According to the notes:" or structural headings.
Return strictly a JSON object matching:
{
  "claims": [
    {
      "claim": "atomic factual statement",
      "cited_locator": "path:start-end or null",
      "label": "entailed_direct" | "entailed_computed" | "uncited" | "unsupported" | "contradicted",
      "rationale": "brief 1-sentence justification referencing the on-disk text"
    }
  ]
}"#;

#[derive(Debug, Clone)]
pub enum JudgeBackend {
    /// Local `$0` Gemini 4 Neon via Antigravity `agy-run --no-tools`.
    AgyRun { binary: String, model: String },
    /// Any OpenAI-compatible external cross-family judge endpoint.
    OpenAi(std::sync::Arc<LlmClient>),
}

impl JudgeBackend {
    #[must_use]
    pub fn model_label(&self) -> String {
        match self {
            Self::AgyRun { model, .. } => format!("agy-run:{model}"),
            Self::OpenAi(cli) => cli.model().to_owned(),
        }
    }
}

#[derive(Deserialize)]
struct JudgeResponse {
    claims: Vec<JudgeClaimRaw>,
}

#[derive(Deserialize)]
struct JudgeClaimRaw {
    claim: String,
    #[serde(default)]
    cited_locator: Option<String>,
    label: String,
    #[serde(default)]
    rationale: String,
}

/// Evaluate one non-abstained trace record using independent on-disk evidence slices.
pub async fn judge_trace_record(
    vault_root: &Path,
    record: &TraceRecord,
    backend: &JudgeBackend,
) -> Result<Rubric3Record> {
    let mut evidence_block = String::new();
    if record.answer.citations.is_empty() {
        evidence_block.push_str("(System provided ZERO citations.)\n");
    } else {
        for (i, cite) in record.answer.citations.iter().enumerate() {
            let locator = format!("{}:{}-{}", cite.path, cite.start_line, cite.end_line);
            match load_vault_document(vault_root, &cite.path) {
                Ok(doc) if doc.extractable => {
                    let snippet = match doc.kind {
                        DocKind::Pdf => cite
                            .page
                            .and_then(|p| extract_pdf_page_text(&doc.lines, p))
                            .or_else(|| doc.slice_lines(cite.start_line, cite.end_line))
                            .unwrap_or_else(|| doc.full_text()),
                        DocKind::Docx => doc
                            .slice_lines(cite.start_line, cite.end_line)
                            .unwrap_or_else(|| doc.full_text()),
                        _ => doc
                            .slice_lines(cite.start_line, cite.end_line)
                            .unwrap_or_else(|| "(LINE RANGE OUT OF BOUNDS)".to_owned()),
                    };
                    evidence_block.push_str(&format!(
                        "[C{}] {} (ON-DISK VERBATIM TEXT):\n{}\n\n",
                        i + 1,
                        locator,
                        snippet
                    ));
                }
                Ok(_) => {
                    evidence_block.push_str(&format!(
                        "[C{}] {} (FILE ON DISK IS UNREADABLE / NO EXTRACTABLE TEXT)\n\n",
                        i + 1,
                        locator
                    ));
                }
                Err(_) => {
                    evidence_block.push_str(&format!("[C{}] {} (FILE NOT FOUND ON DISK)\n\n", i + 1, locator));
                }
            }
        }
    }

    let user_prompt = format!(
        "QUESTION:\n{}\n\nSYSTEM ANSWER:\n{}\n\nON-DISK CITED EVIDENCE:\n{}",
        record.query, record.answer.answer_markdown, evidence_block
    );

    let raw_json = match backend {
        JudgeBackend::AgyRun { binary, model } => {
            call_agy_run(binary, model, RUBRIC3_SYSTEM_PROMPT, &user_prompt).await?
        }
        JudgeBackend::OpenAi(cli) => {
            let comp = cli.complete_json(RUBRIC3_SYSTEM_PROMPT, &user_prompt).await?;
            comp.content
        }
    };

    let claims = parse_judge_claims(&raw_json)?;
    let mut entailed_direct = 0;
    let mut entailed_computed = 0;
    let mut uncited = 0;
    let mut unsupported = 0;
    let mut contradicted = 0;

    for c in &claims {
        match c.label {
            ClaimLabel::EntailedDirect => entailed_direct += 1,
            ClaimLabel::EntailedComputed => entailed_computed += 1,
            ClaimLabel::Uncited => uncited += 1,
            ClaimLabel::Unsupported => unsupported += 1,
            ClaimLabel::Contradicted => contradicted += 1,
        }
    }

    Ok(Rubric3Record {
        system: record.system.clone(),
        judge_model: backend.model_label(),
        case_id: record.case_id.clone(),
        claims,
        entailed_direct,
        entailed_computed,
        uncited,
        unsupported,
        contradicted,
    })
}

async fn call_agy_run(binary: &str, model: &str, system_prompt: &str, user_prompt: &str) -> Result<String> {
    let schema = json!({
        "type": "object",
        "properties": {
            "claims": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "claim": { "type": "string" },
                        "cited_locator": { "type": ["string", "null"] },
                        "label": {
                            "type": "string",
                            "enum": ["entailed_direct", "entailed_computed", "uncited", "unsupported", "contradicted"]
                        },
                        "rationale": { "type": "string" }
                    },
                    "required": ["claim", "label", "rationale"]
                }
            }
        },
        "required": ["claims"]
    });

    let output = Command::new(binary)
        .arg("--model")
        .arg(model)
        .arg("--effort")
        .arg("low")
        .arg("--no-tools")
        .arg("--system")
        .arg(system_prompt)
        .arg("--json-schema")
        .arg(schema.to_string())
        .arg("--output-format")
        .arg("json")
        .arg(user_prompt)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .with_context(|| format!("failed to spawn cross-family judge '{binary}'"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.chars().take(300).collect();
        bail!("agy-run exited with {}: {snippet}", output.status);
    }

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    extract_agy_run_payload(&stdout)
}

fn extract_agy_run_payload(stdout: &str) -> Result<String> {
    if let Ok(val) = serde_json::from_str::<Value>(stdout) {
        if val.get("claims").is_some() {
            return Ok(stdout.to_owned());
        }
        if let Some(so) = val.get("structured_output").filter(|v| v.is_object()) {
            return Ok(so.to_string());
        }
        if let Some(text_str) = val.get("text").and_then(Value::as_str) {
            return Ok(text_str.to_owned());
        }
        if let Some(res_str) = val.get("result").and_then(Value::as_str) {
            return Ok(res_str.to_owned());
        }
        if let Some(res_obj) = val.get("result").filter(|v| v.is_object()) {
            return Ok(res_obj.to_string());
        }
    }
    Ok(stdout.to_owned())
}

fn parse_judge_claims(raw: &str) -> Result<Vec<Rubric3Claim>> {
    let trimmed = raw.trim();
    let cleaned = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);

    let parsed: JudgeResponse = serde_json::from_str(cleaned).with_context(|| {
        let snippet: String = cleaned.chars().take(300).collect();
        format!("invalid JSON from Rubric #3 judge: {snippet}")
    })?;

    Ok(parsed
        .claims
        .into_iter()
        .map(|c| {
            let label = match c.label.trim().to_ascii_lowercase().as_str() {
                "entailed_direct" => ClaimLabel::EntailedDirect,
                "entailed_computed" => ClaimLabel::EntailedComputed,
                "uncited" => ClaimLabel::Uncited,
                "contradicted" => ClaimLabel::Contradicted,
                _ => ClaimLabel::Unsupported,
            };
            Rubric3Claim {
                claim: c.claim,
                cited_locator: c.cited_locator,
                label,
                rationale: c.rationale,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_agy_run_structured_output_envelope() {
        let env = r#"{"is_error":false,"text":"{\"claims\":[{\"claim\":\"A\",\"label\":\"entailed_direct\",\"rationale\":\"ok\"}]}","structured_output":{"claims":[{"claim":"A","label":"entailed_direct","rationale":"ok"}]}}"#;
        let payload = extract_agy_run_payload(env).unwrap();
        let claims = parse_judge_claims(&payload).unwrap();
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].label, ClaimLabel::EntailedDirect);
    }
}
