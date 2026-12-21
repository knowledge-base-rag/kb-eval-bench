use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use kb_eval_verifier::{AnswerStatus, Citation, SystemAnswer, TokenUsage, estimate_cost_usd};

use crate::llm::BudgetGuard;

/// Generic black-box system adapter configuration (HTTP REST or Streamable HTTP MCP).
///
/// Any external builder can plug in their own RAG or MCP endpoint without editing Rust code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterConfig {
    /// Display name for reports & traces (e.g., `"kb-rag"`, `"my-rag"`).
    pub name: String,
    /// Protocol: `"http_rest"` or `"mcp_http"`.
    pub protocol: String,
    /// Full endpoint URL (e.g., `"http://127.0.0.1:18080/api/v1/vaults/1/ask"` or `".../mcp"`).
    pub endpoint_url: String,
    /// Optional model name used solely for cost estimation if the endpoint returns token counts.
    #[serde(default = "default_model")]
    pub cost_model: String,
    /// Optional static headers (supports `${ENV_VAR}` interpolation; never logged to traces).
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// Extra JSON fields merged into the request body (or MCP tool `arguments`).
    #[serde(default)]
    pub extra_body: HashMap<String, Value>,
    /// JSON field name for the query string (default: `"query"`).
    #[serde(default = "default_query_field")]
    pub query_field: String,
    /// MCP tool name when `protocol == "mcp_http"` (default: `"vault_ask"`).
    #[serde(default = "default_mcp_tool")]
    pub mcp_tool_name: String,
    /// Request timeout in seconds (default: 120).
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Reported server-side persisted customer note bytes (`0` for zero-retention live tunnels).
    #[serde(default)]
    pub persisted_server_bytes: u64,
    /// Optional architecture note displayed in `RESULTS.md`.
    #[serde(default)]
    pub architecture_note: String,
}

fn default_model() -> String {
    "deepseek-chat".to_owned()
}
fn default_query_field() -> String {
    "query".to_owned()
}
fn default_mcp_tool() -> String {
    "vault_ask".to_owned()
}
fn default_timeout_secs() -> u64 {
    120
}

impl AdapterConfig {
    pub fn load(path: &Path) -> Result<Self> {
        let raw =
            fs::read_to_string(path).with_context(|| format!("failed to read adapter config {}", path.display()))?;
        let cfg: Self =
            serde_json::from_str(&raw).with_context(|| format!("invalid JSON in adapter config {}", path.display()))?;
        validate_adapter_name(&cfg.name)?;
        Ok(cfg)
    }
}

/// Validate adapter name so trace filename construction (`{name}.jsonl`) can never traverse directories.
fn validate_adapter_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || name.contains("..")
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        bail!("invalid adapter name '{name}': must be 1..=64 chars of [A-Za-z0-9._-] without '..'");
    }
    Ok(())
}

fn truncate_utf8(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Expand `${ENV_VAR}` placeholders strictly in memory (never written to trace output).
fn expand_env_vars(input: &str) -> Result<String> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            bail!("unclosed ${{...}} placeholder in adapter config");
        };
        let var_name = &after[..end];
        let val = std::env::var(var_name)
            .with_context(|| format!("missing required environment variable '{var_name}' for adapter config"))?;
        out.push_str(&val);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub struct BlackBoxAdapter {
    http: Client,
    cfg: AdapterConfig,
    resolved_headers: Vec<(String, String)>,
    resolved_url: String,
    budget: BudgetGuard,
}

impl BlackBoxAdapter {
    pub fn new(cfg: AdapterConfig, budget: BudgetGuard) -> Result<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(cfg.timeout_secs.max(10)))
            .build()
            .context("failed to build adapter HTTP client")?;
        let resolved_url = expand_env_vars(&cfg.endpoint_url)?;
        let mut resolved_headers = Vec::with_capacity(cfg.headers.len());
        for (k, v) in &cfg.headers {
            resolved_headers.push((k.clone(), expand_env_vars(v)?));
        }
        Ok(Self {
            http,
            cfg,
            resolved_headers,
            resolved_url,
            budget,
        })
    }

    #[must_use]
    pub fn config(&self) -> &AdapterConfig {
        &self.cfg
    }

    pub async fn ask(&self, query: &str) -> Result<(SystemAnswer, f64)> {
        self.budget.check_before_call()?;
        let started = Instant::now();

        let payload = match self.cfg.protocol.as_str() {
            "http_rest" => {
                let mut map = serde_json::Map::new();
                for (k, v) in &self.cfg.extra_body {
                    map.insert(k.clone(), v.clone());
                }
                map.insert(self.cfg.query_field.clone(), Value::String(query.to_owned()));
                Value::Object(map)
            }
            "mcp_http" => {
                let mut args = serde_json::Map::new();
                for (k, v) in &self.cfg.extra_body {
                    args.insert(k.clone(), v.clone());
                }
                args.insert(self.cfg.query_field.clone(), Value::String(query.to_owned()));
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": self.cfg.mcp_tool_name,
                        "arguments": Value::Object(args)
                    }
                })
            }
            other => bail!("unsupported adapter protocol '{other}' (expected 'http_rest' or 'mcp_http')"),
        };

        let mut req = self
            .http
            .post(&self.resolved_url)
            .header("Accept", "application/json")
            .json(&payload);
        for (k, v) in &self.resolved_headers {
            req = req.header(k.as_str(), v.as_str());
        }

        let resp = req
            .send()
            .await
            .with_context(|| format!("black-box adapter '{}' request failed", self.cfg.name))?;
        let status_code = resp.status();
        let body_text = resp.text().await.unwrap_or_default();
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        if !status_code.is_success() {
            return Ok((
                SystemAnswer {
                    status: AnswerStatus::Error,
                    answer_markdown: String::new(),
                    citations: Vec::new(),
                    retrieved_paths: Vec::new(),
                    latency_ms,
                    usage: TokenUsage::default(),
                    raw_error: Some(format!("HTTP {status_code}: {}", truncate_utf8(&body_text, 300))),
                    trace_id: None,
                },
                0.0,
            ));
        }

        let raw_json: Value =
            serde_json::from_str(&body_text).with_context(|| format!("non-JSON response from '{}'", self.cfg.name))?;

        let inner = if self.cfg.protocol == "mcp_http" {
            extract_mcp_payload(&raw_json)?
        } else {
            raw_json
        };

        let answer = normalize_black_box_response(&inner, latency_ms);
        let cost_model = inner["model_id"].as_str().unwrap_or(&self.cfg.cost_model);
        let cost_usd = estimate_cost_usd(cost_model, answer.usage);
        self.budget.record_cost(cost_usd);
        Ok((answer, cost_usd))
    }
}

fn extract_mcp_payload(rpc: &Value) -> Result<Value> {
    if let Some(err) = rpc.get("error") {
        bail!("MCP JSON-RPC error: {err}");
    }
    let result = rpc.get("result").unwrap_or(rpc);
    if let Some(sc) = result.get("structuredContent") {
        return Ok(sc.clone());
    }
    if let Some(arr) = result.get("content").and_then(Value::as_array) {
        for item in arr {
            if let Some(txt) = item.get("text").and_then(Value::as_str)
                && let Ok(parsed) = serde_json::from_str::<Value>(txt)
            {
                return Ok(parsed);
            }
        }
        let joined = arr
            .iter()
            .filter_map(|i| i.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(json!({ "answer_markdown": joined }));
    }
    Ok(result.clone())
}

/// Normalize either a KB-RAG `AskVaultResult` or any generic RAG JSON response into `SystemAnswer`.
#[must_use]
pub fn normalize_black_box_response(val: &Value, measured_latency_ms: u64) -> SystemAnswer {
    let status_str = val["status"]
        .as_str()
        .or_else(|| val["grounding_status"].as_str())
        .unwrap_or("grounded")
        .to_ascii_lowercase();
    let status = match status_str.as_str() {
        "abstained" | "insufficient_evidence" | "refused" => AnswerStatus::Abstained,
        "partial" => AnswerStatus::Partial,
        "error" => AnswerStatus::Error,
        _ => AnswerStatus::Grounded,
    };

    let answer_markdown = val["answer_markdown"]
        .as_str()
        .or_else(|| val["answer"].as_str())
        .or_else(|| val["content"].as_str())
        .unwrap_or_default()
        .to_owned();

    let mut citations = Vec::new();
    if let Some(arr) = val["citations"].as_array() {
        for c in arr {
            if let Some(parsed) = parse_citation_value(c) {
                citations.push(parsed);
            }
        }
    }

    let mut retrieved_paths: Vec<String> = val["retrieved_paths"]
        .as_array()
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if retrieved_paths.is_empty() {
        for c in &citations {
            if !retrieved_paths.contains(&c.path) {
                retrieved_paths.push(c.path.clone());
            }
        }
    }

    let usage = TokenUsage {
        prompt_tokens: val["prompt_tokens"]
            .as_u64()
            .or_else(|| val["usage"]["prompt_tokens"].as_u64())
            .unwrap_or(0),
        cached_prompt_tokens: val["cached_prompt_tokens"]
            .as_u64()
            .or_else(|| val["usage"]["cached_prompt_tokens"].as_u64())
            .unwrap_or(0),
        completion_tokens: val["completion_tokens"]
            .as_u64()
            .or_else(|| val["usage"]["completion_tokens"].as_u64())
            .unwrap_or(0),
        reasoning_tokens: val["reasoning_tokens"]
            .as_u64()
            .or_else(|| val["usage"]["reasoning_tokens"].as_u64())
            .or_else(|| val["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64())
            .unwrap_or(0),
    };

    let trace_id = val["trace_id"].as_str().map(str::to_owned);

    SystemAnswer {
        status,
        answer_markdown,
        citations,
        retrieved_paths,
        latency_ms: measured_latency_ms,
        usage,
        raw_error: None,
        trace_id,
    }
}

fn parse_citation_value(c: &Value) -> Option<Citation> {
    let quote = c["quote"]
        .as_str()
        .or_else(|| c["text"].as_str())
        .unwrap_or_default()
        .to_owned();

    // Format A: flat { path, start_line, end_line, quote, source_blake3? }
    if let Some(path) = c["path"].as_str() {
        return Some(Citation {
            path: path.to_owned(),
            start_line: c["start_line"].as_u64().unwrap_or(1) as u32,
            end_line: c["end_line"].as_u64().unwrap_or(1) as u32,
            quote,
            page: c["page"].as_u64().map(|p| p as u32),
            source_blake3: c["source_blake3"].as_str().map(str::to_owned),
        });
    }

    // Format B: typed SourceLocator enum { locator: { MarkdownLines | DocumentPage | DocumentSection | kind: ... } }
    let loc = c.get("locator")?;
    if let Some(inner) = loc
        .get("MarkdownLines")
        .or_else(|| loc.get("markdown_lines"))
        .or_else(|| loc.get("DocumentPage"))
        .or_else(|| loc.get("document_page"))
        .or_else(|| loc.get("DocumentSection"))
        .or_else(|| loc.get("document_section"))
    {
        return Some(Citation {
            path: inner["path"].as_str()?.to_owned(),
            start_line: inner["start_line"].as_u64().unwrap_or(1) as u32,
            end_line: inner["end_line"].as_u64().unwrap_or(1) as u32,
            quote,
            page: inner["page"].as_u64().map(|p| p as u32),
            source_blake3: inner["source_blake3"].as_str().map(str::to_owned),
        });
    }
    // Format C: internally tagged SourceLocator { locator: { kind: "markdown_lines", path, ... } }
    if let Some(path) = loc["path"].as_str() {
        return Some(Citation {
            path: path.to_owned(),
            start_line: loc["start_line"].as_u64().unwrap_or(1) as u32,
            end_line: loc["end_line"].as_u64().unwrap_or(1) as u32,
            quote,
            page: loc["page"].as_u64().map(|p| p as u32),
            source_blake3: loc["source_blake3"].as_str().map(str::to_owned),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_both_tagged_and_flat_citation_schemas() {
        let kb_rag_json = json!({
            "status": "grounded",
            "answer_markdown": "SLA is 15%.",
            "citations": [{
                "id": "E1",
                "locator": {
                    "kind": "markdown_lines",
                    "path": "policies/sla.md",
                    "start_line": 4,
                    "end_line": 5
                },
                "quote": "Maximum credit is 15%"
            }],
            "prompt_tokens": 1200,
            "cached_prompt_tokens": 600,
            "completion_tokens": 80,
            "reasoning_tokens": 45,
            "trace_id": "tr-1"
        });
        let ans = normalize_black_box_response(&kb_rag_json, 450);
        assert_eq!(ans.status, AnswerStatus::Grounded);
        assert_eq!(ans.citations.len(), 1);
        assert_eq!(ans.citations[0].path, "policies/sla.md");
        assert_eq!(ans.citations[0].start_line, 4);
        assert_eq!(ans.usage.cached_prompt_tokens, 600);
        assert_eq!(ans.usage.reasoning_tokens, 45);
    }

    #[test]
    fn rejects_traversal_in_adapter_name() {
        assert!(validate_adapter_name("kb-rag").is_ok());
        assert!(validate_adapter_name("my_rag.v1").is_ok());
        assert!(validate_adapter_name("../../pwn").is_err());
        assert!(validate_adapter_name("foo/bar").is_err());
        assert!(validate_adapter_name("").is_err());
    }
}
