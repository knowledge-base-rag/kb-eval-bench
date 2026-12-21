use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use kb_eval_verifier::{
    REASONING_MODEL_MIN_MAX_TOKENS, TokenUsage, estimate_cost_usd, is_openai_fixed_temperature_model,
    is_reasoning_model,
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
        self.budget.check_before_call()?;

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
            let resp = self
                .http
                .post(&url)
                .bearer_auth(&self.cfg.api_key)
                .json(&payload)
                .send()
                .await;

            match resp {
                Ok(r) if r.status().is_success() => {
                    let parsed: ChatResponse = r.json().await.context("invalid JSON response from LLM endpoint")?;
                    let content = parsed
                        .choices
                        .first()
                        .and_then(|c| c.message.content.clone())
                        .unwrap_or_default();
                    let usage = parse_usage(&parsed.usage);
                    let cost_usd = estimate_cost_usd(&self.cfg.model, usage);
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
        self.budget.check_before_call()?;

        let base = self.cfg.base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };

        let payload = build_chat_payload(&self.cfg.base_url, &self.cfg.model, messages, tools, force_json);

        let mut last_err = None;
        for attempt in 0..3u32 {
            let resp = self
                .http
                .post(&url)
                .bearer_auth(&self.cfg.api_key)
                .json(&payload)
                .send()
                .await;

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
                    let cost_usd = estimate_cost_usd(&self.cfg.model, usage);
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
}
