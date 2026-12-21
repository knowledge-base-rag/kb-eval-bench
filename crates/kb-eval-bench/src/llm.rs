use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use kb_eval_verifier::{
    REASONING_MODEL_MIN_MAX_TOKENS, TokenUsage, estimate_cost_usd_for_endpoint, is_loopback_base_url,
    is_openai_fixed_temperature_model, is_reasoning_model,
};

/// Thread-safe spend cap enforcing `--max-budget-usd` strictly across concurrent workers.
#[derive(Clone)]
pub struct BudgetGuard {
    spent_micros: Arc<AtomicU64>,
    cap_micros: u64,
}

impl BudgetGuard {
    #[must_use]
    pub fn new(max_budget_usd: f64) -> Self {
        let cap_micros = (max_budget_usd.max(0.0) * 1_000_000.0).round() as u64;
        Self {
            spent_micros: Arc::new(AtomicU64::new(0)),
            cap_micros,
        }
    }

    pub fn check_before_call(&self) -> Result<()> {
        let spent = self.spent_micros.load(Ordering::Relaxed);
        if spent >= self.cap_micros {
            bail!(
                "budget cap reached: spent ${:.4} >= cap ${:.4} (--max-budget-usd)",
                spent as f64 / 1_000_000.0,
                self.cap_micros as f64 / 1_000_000.0
            );
        }
        Ok(())
    }

    pub fn record_cost(&self, cost_usd: f64) -> f64 {
        let delta = (cost_usd.max(0.0) * 1_000_000.0).round() as u64;
        let total = self.spent_micros.fetch_add(delta, Ordering::Relaxed) + delta;
        total as f64 / 1_000_000.0
    }

    #[must_use]
    pub fn spent_usd(&self) -> f64 {
        self.spent_micros.load(Ordering::Relaxed) as f64 / 1_000_000.0
    }
}

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

#[derive(Debug, Clone)]
pub struct ChatCompletion {
    pub content: String,
    pub usage: TokenUsage,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone)]
pub struct ToolChatCompletion {
    pub content: Option<String>,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub usage: TokenUsage,
    pub cost_usd: f64,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
    #[serde(default)]
    usage: Value,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<RawToolCall>>,
}

#[derive(Deserialize)]
struct RawToolCall {
    #[serde(default)]
    id: String,
    function: RawToolFunction,
}

#[derive(Deserialize)]
struct RawToolFunction {
    name: String,
    #[serde(default)]
    arguments: String,
}

/// Build an OpenAI-compatible chat completion JSON payload with thinking-model headroom and
/// host-aware temperature rules.
#[must_use]
pub fn build_chat_payload(
    base_url: &str,
    model: &str,
    messages: &[Value],
    tools: Option<&[Value]>,
    force_json: bool,
) -> Value {
    let mut payload = json!({
        "model": model,
        "messages": messages,
    });
    let fixed_temp = is_openai_fixed_temperature_model(base_url, model);
    if !fixed_temp {
        payload["temperature"] = json!(0.0);
    }
    if is_reasoning_model(model) {
        if fixed_temp {
            payload["max_completion_tokens"] = json!(REASONING_MODEL_MIN_MAX_TOKENS);
        } else {
            payload["max_tokens"] = json!(REASONING_MODEL_MIN_MAX_TOKENS);
        }
    }
    if let Some(t) = tools
        && !t.is_empty()
    {
        payload["tools"] = Value::Array(t.to_vec());
        payload["tool_choice"] = Value::String("auto".to_owned());
    }
    if force_json {
        payload["response_format"] = json!({ "type": "json_object" });
    }
    payload
}

/// OpenAI-compatible Chat Completions client (DeepSeek, OpenAI, vLLM, etc.).
pub struct LlmClient {
    http: Client,
    cfg: LlmConfig,
    budget: BudgetGuard,
}

impl std::fmt::Debug for LlmClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmClient")
            .field("base_url", &self.cfg.base_url)
            .field("model", &self.cfg.model)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl LlmClient {
    pub fn new(cfg: LlmConfig, budget: BudgetGuard) -> Result<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(180))
            .build()
            .context("failed to build LLM HTTP client")?;
        Ok(Self { http, cfg, budget })
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.cfg.model
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.cfg.base_url
    }

    pub async fn complete_json(&self, system_prompt: &str, user_prompt: &str) -> Result<ChatCompletion> {
        if !is_loopback_base_url(&self.cfg.base_url) {
            self.budget.check_before_call()?;
        }

        let base = self.cfg.base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };

        let messages = [
            json!({ "role": "system", "content": system_prompt }),
            json!({ "role": "user", "content": user_prompt }),
        ];
        let payload = build_chat_payload(&self.cfg.base_url, &self.cfg.model, &messages, None, true);

        let mut last_err = None;
        for attempt in 0..3u32 {
            let mut req = self.http.post(&url).json(&payload);
            if !self.cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(&self.cfg.api_key);
            }
            let resp = req.send().await;

            match resp {
                Ok(r) if r.status().is_success() => {
                    let parsed: ChatResponse = r.json().await.context("invalid JSON response from LLM endpoint")?;
                    let content = parsed
                        .choices
                        .first()
                        .and_then(|c| c.message.content.clone())
                        .unwrap_or_default();
                    let usage = parse_usage(&parsed.usage);
                    let cost_usd = estimate_cost_usd_for_endpoint(&self.cfg.base_url, &self.cfg.model, usage);
                    self.budget.record_cost(cost_usd);
                    return Ok(ChatCompletion {
                        content,
                        usage,
                        cost_usd,
                    });
                }
                Ok(r) => {
                    let status = r.status();
                    let body = r.text().await.unwrap_or_default();
                    let snippet: String = body.chars().take(300).collect();
                    if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(800 * u64::from(attempt + 1))).await;
                        last_err = Some(anyhow::anyhow!("HTTP {status}: {snippet}"));
                        continue;
                    }
                    bail!("LLM request failed with HTTP {status}: {snippet}");
                }
                Err(err) => {
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(800 * u64::from(attempt + 1))).await;
                        last_err = Some(err.into());
                        continue;
                    }
                    return Err(err).context("LLM network request failed");
                }
            }
        }

        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("LLM request failed after retries")))
    }

    /// OpenAI-compatible Chat Completions with optional function-calling tools for multi-step
    /// agentic baselines (`agentic-open`).
    pub async fn complete_with_tools(
        &self,
        messages: &[Value],
        tools: Option<&[Value]>,
        force_json: bool,
    ) -> Result<ToolChatCompletion> {
        if !is_loopback_base_url(&self.cfg.base_url) {
            self.budget.check_before_call()?;
        }

        let base = self.cfg.base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };

        let payload = build_chat_payload(&self.cfg.base_url, &self.cfg.model, messages, tools, force_json);

        let mut last_err = None;
        for attempt in 0..3u32 {
            let mut req = self.http.post(&url).json(&payload);
            if !self.cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(&self.cfg.api_key);
            }
            let resp = req.send().await;

            match resp {
                Ok(r) if r.status().is_success() => {
                    let parsed: ChatResponse = r.json().await.context("invalid JSON response from LLM endpoint")?;
                    let first = parsed.choices.into_iter().next();
                    let (content, reasoning_content, tool_calls) = match first {
                        Some(choice) => {
                            let calls = choice
                                .message
                                .tool_calls
                                .unwrap_or_default()
                                .into_iter()
                                .map(|tc| ToolCall {
                                    id: tc.id,
                                    name: tc.function.name,
                                    arguments: tc.function.arguments,
                                })
                                .collect();
                            (choice.message.content, choice.message.reasoning_content, calls)
                        }
                        None => (None, None, Vec::new()),
                    };
                    let usage = parse_usage(&parsed.usage);
                    let cost_usd = estimate_cost_usd_for_endpoint(&self.cfg.base_url, &self.cfg.model, usage);
                    self.budget.record_cost(cost_usd);
                    return Ok(ToolChatCompletion {
                        content,
                        reasoning_content,
                        tool_calls,
                        usage,
                        cost_usd,
                    });
                }
                Ok(r) => {
                    let status = r.status();
                    let body = r.text().await.unwrap_or_default();
                    let snippet: String = body.chars().take(300).collect();
                    if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(800 * u64::from(attempt + 1))).await;
                        last_err = Some(anyhow::anyhow!("HTTP {status}: {snippet}"));
                        continue;
                    }
                    bail!("LLM tool request failed with HTTP {status}: {snippet}");
                }
                Err(err) => {
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(800 * u64::from(attempt + 1))).await;
                        last_err = Some(err.into());
                        continue;
                    }
                    return Err(err).context("LLM tool network request failed");
                }
            }
        }

        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("LLM tool request failed after retries")))
    }
}

/// Returns `true` when an LLM HTTP error indicates the prompt exceeded the model's context window.
#[must_use]
pub fn is_context_length_error(err: &anyhow::Error) -> bool {
    let msg = format!("{err:#}").to_ascii_lowercase();
    msg.contains("maximum context length")
        || msg.contains("context_length_exceeded")
        || msg.contains("context window")
        || msg.contains("too many tokens")
}

fn parse_usage(val: &Value) -> TokenUsage {
    let prompt_tokens = val["prompt_tokens"].as_u64().unwrap_or(0);
    let completion_tokens = val["completion_tokens"].as_u64().unwrap_or(0);
    let cached_prompt_tokens = val["prompt_cache_hit_tokens"]
        .as_u64()
        .or_else(|| val["prompt_tokens_details"]["cached_tokens"].as_u64())
        .unwrap_or(0);
    let reasoning_tokens = val["completion_tokens_details"]["reasoning_tokens"]
        .as_u64()
        .or_else(|| val["reasoning_tokens"].as_u64())
        .unwrap_or(0);
    TokenUsage {
        prompt_tokens,
        cached_prompt_tokens,
        completion_tokens,
        reasoning_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_budget_guard_blocks_paid_calls() {
        let g = BudgetGuard::new(0.0);
        assert!(g.check_before_call().is_err());
        let g2 = BudgetGuard::new(1.0);
        assert!(g2.check_before_call().is_ok());
    }

    #[test]
    fn parses_reasoning_tokens_and_defaults_to_zero_when_absent() {
        let thinking = json!({
            "prompt_tokens": 584928,
            "prompt_cache_hit_tokens": 584700,
            "completion_tokens": 1420,
            "completion_tokens_details": { "reasoning_tokens": 1180 }
        });
        let u = parse_usage(&thinking);
        assert_eq!(u.prompt_tokens, 584_928);
        assert_eq!(u.cached_prompt_tokens, 584_700);
        assert_eq!(u.completion_tokens, 1_420);
        assert_eq!(u.reasoning_tokens, 1_180);

        let non_thinking = json!({
            "prompt_tokens": 500,
            "prompt_tokens_details": { "cached_tokens": 250 },
            "completion_tokens": 90
        });
        let u2 = parse_usage(&non_thinking);
        assert_eq!(u2.cached_prompt_tokens, 250);
        assert_eq!(u2.reasoning_tokens, 0);
    }

    #[test]
    fn formats_thinking_model_payloads_with_safe_max_tokens_and_temperature() {
        let msgs = vec![json!({"role": "user", "content": "hi"})];

        let chat = build_chat_payload("https://api.deepseek.com/v1", "deepseek-chat", &msgs, None, true);
        assert_eq!(chat["temperature"].as_f64(), Some(0.0));
        assert!(chat.get("max_tokens").is_none());
        assert_eq!(chat["response_format"]["type"].as_str(), Some("json_object"));

        let ds_reasoner = build_chat_payload("https://api.deepseek.com/v1", "deepseek-reasoner", &msgs, None, true);
        assert_eq!(ds_reasoner["temperature"].as_f64(), Some(0.0));
        assert_eq!(
            ds_reasoner["max_tokens"].as_u64(),
            Some(u64::from(REASONING_MODEL_MIN_MAX_TOKENS))
        );

        let ds_pro = build_chat_payload("https://api.deepseek.com/v1", "deepseek-v4-pro", &msgs, None, false);
        assert_eq!(
            ds_pro["max_tokens"].as_u64(),
            Some(u64::from(REASONING_MODEL_MIN_MAX_TOKENS))
        );

        let o4 = build_chat_payload("https://api.openai.com/v1", "o4-mini", &msgs, None, true);
        assert!(o4.get("temperature").is_none());
        assert_eq!(
            o4["max_completion_tokens"].as_u64(),
            Some(u64::from(REASONING_MODEL_MIN_MAX_TOKENS))
        );
    }

    #[tokio::test]
    async fn ollama_loopback_endpoint_runs_zero_cloud_without_api_key_and_records_zero_cost() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock Ollama");
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            let mut captured_headers = Vec::new();
            for req_idx in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept mock Ollama connection");
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut raw = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut content_len = 0usize;
                let mut header_end = None;
                loop {
                    let n = stream.read(&mut chunk).expect("read request");
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                    if header_end.is_none()
                        && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let hdr_str = String::from_utf8_lossy(&raw[..pos]);
                        for line in hdr_str.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && raw.len() >= end + content_len
                    {
                        break;
                    }
                }
                let hdr_text = String::from_utf8_lossy(&raw[..header_end.unwrap_or(raw.len())]).into_owned();
                captured_headers.push(hdr_text);

                let body = if req_idx == 0 {
                    json!({
                        "id": "chatcmpl-ollama-1",
                        "object": "chat.completion",
                        "model": "qwen2.5:7b",
                        "choices": [{
                            "index": 0,
                            "message": {
                                "role": "assistant",
                                "content": "{\"status\":\"grounded\",\"answer_markdown\":\"Verified $192.6M\",\"citations\":[]}"
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": {
                            "prompt_tokens": 1240,
                            "completion_tokens": 48
                        }
                    })
                } else {
                    json!({
                        "id": "chatcmpl-ollama-2",
                        "object": "chat.completion",
                        "model": "qwen2.5:7b",
                        "choices": [{
                            "index": 0,
                            "message": {
                                "role": "assistant",
                                "content": null,
                                "tool_calls": [{
                                    "id": "call_ollama_1",
                                    "type": "function",
                                    "function": {
                                        "name": "search_chunks",
                                        "arguments": "{\"query\":\"meridian revenue\"}"
                                    }
                                }]
                            },
                            "finish_reason": "tool_calls"
                        }],
                        "usage": {
                            "prompt_tokens": 980,
                            "completion_tokens": 32
                        }
                    })
                }
                .to_string();

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).expect("write mock response");
            }
            captured_headers
        });

        // Zero-dollar budget cap (`--max-budget-usd 0`) still allows $0 local loopback inference.
        let budget = BudgetGuard::new(0.0);
        let client = LlmClient::new(
            LlmConfig {
                base_url: format!("http://{addr}/v1"),
                model: "qwen2.5:7b".to_owned(),
                api_key: String::new(),
            },
            budget.clone(),
        )
        .expect("build loopback Ollama client");

        // 1. Single-shot JSON completion without API key
        let comp = client
            .complete_json("Return JSON.", "What was FY2025 cloud revenue?")
            .await
            .expect("Ollama complete_json succeeds");
        assert!(comp.content.contains("$192.6M"));
        assert_eq!(comp.usage.prompt_tokens, 1240);
        assert_eq!(comp.cost_usd, 0.0);

        // 2. Multi-step tool-calling completion without API key
        let tools = vec![json!({
            "type": "function",
            "function": {
                "name": "search_chunks",
                "description": "Search chunks",
                "parameters": { "type": "object", "properties": { "query": { "type": "string" } } }
            }
        })];
        let msgs = vec![json!({"role": "user", "content": "Search Meridian revenue"})];
        let tool_comp = client
            .complete_with_tools(&msgs, Some(&tools), false)
            .await
            .expect("Ollama complete_with_tools succeeds");
        assert_eq!(tool_comp.tool_calls.len(), 1);
        assert_eq!(tool_comp.tool_calls[0].name, "search_chunks");
        assert_eq!(tool_comp.cost_usd, 0.0);
        assert_eq!(budget.spent_usd(), 0.0);

        let headers = server.join().expect("mock server thread finished");
        assert_eq!(headers.len(), 2);
        for hdr in &headers {
            assert!(
                hdr.starts_with("POST /v1/chat/completions "),
                "expected OpenAI-compatible Ollama path, got: {hdr}"
            );
            assert!(
                !hdr.to_ascii_lowercase().contains("authorization:"),
                "must omit Authorization header when local Ollama api_key is empty"
            );
        }
    }
}
