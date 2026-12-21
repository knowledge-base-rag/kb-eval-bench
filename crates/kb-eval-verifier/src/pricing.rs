use serde::{Deserialize, Serialize};

use crate::schema::TokenUsage;

/// Minimum completion token ceiling for reasoning/thinking models so extended chain-of-thought
/// (`reasoning_content`) does not truncate JSON answers or tool calls.
pub const REASONING_MODEL_MIN_MAX_TOKENS: u32 = 8192;

/// Published USD per-1M token pricing rates (Standard / peak tier).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelPricing {
    pub uncached_input_per_1m: f64,
    pub cached_input_per_1m: f64,
    pub output_per_1m: f64,
}

fn has_model_token(model_name: &str, target: &str) -> bool {
    model_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == target)
}

fn normalized_host(base_url: &str) -> Option<String> {
    let lower = base_url.trim().to_ascii_lowercase();
    let without_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    let authority = without_scheme.split(['/', '?', '#']).next()?;
    let host_port = authority.split('@').next_back()?;
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split(']').next()?
    } else {
        host_port.split(':').next()?
    };
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Returns `true` when `base_url` points strictly to a local loopback endpoint
/// (`localhost`, `*.localhost`, `127.0.0.0/8`, or `::1`), such as local Ollama, LM Studio, or vLLM.
#[must_use]
pub fn is_loopback_base_url(base_url: &str) -> bool {
    let Some(host) = normalized_host(base_url) else {
        return false;
    };
    if host == "localhost" || host.ends_with(".localhost") || host == "::1" {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback(),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|mapped| mapped.is_loopback())
            }
        };
    }
    false
}

fn is_openai_reasoning_family(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let model_name = lower.rsplit_once('/').map_or(lower.as_str(), |(_, tail)| tail);
    model_name == "o1"
        || model_name.starts_with("o1-")
        || model_name == "o3"
        || model_name.starts_with("o3-")
        || model_name == "o4"
        || model_name.starts_with("o4-")
        || model_name == "gpt-5"
        || model_name.starts_with("gpt-5-")
        || model_name.starts_with("gpt-5.")
}

/// Returns `true` when `model_id` on `api.openai.com` rejects custom `temperature` values
/// (`o1`, `o3`, `o4`, `gpt-5` families).
#[must_use]
pub fn is_openai_fixed_temperature_model(base_url: &str, model_id: &str) -> bool {
    if normalized_host(base_url).as_deref() != Some("api.openai.com") {
        return false;
    }
    is_openai_reasoning_family(model_id)
}

/// Returns `true` when `(base_url, model_id)` targets a DeepSeek thinking model that emits
/// `reasoning_content` and requires echoing it back on multi-turn tool calls.
#[must_use]
pub fn is_deepseek_thinking_model(base_url: &str, model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let model_name = lower.rsplit_once('/').map_or(lower.as_str(), |(_, tail)| tail);
    let is_deepseek = lower.contains("deepseek") || normalized_host(base_url).as_deref() == Some("api.deepseek.com");
    if !is_deepseek {
        return false;
    }
    model_name.contains("reasoner")
        || model_name.contains("thinking")
        || has_model_token(model_name, "pro")
        || has_model_token(model_name, "r1")
}

/// Returns `true` when `model_id` denotes a reasoning/thinking model requiring elevated
/// completion-token headroom (`REASONING_MODEL_MIN_MAX_TOKENS`).
#[must_use]
pub fn is_reasoning_model(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let model_name = lower.rsplit_once('/').map_or(lower.as_str(), |(_, tail)| tail);
    let is_deepseek = lower.contains("deepseek");
    model_name.contains("reasoner")
        || model_name.contains("thinking")
        || (is_deepseek && has_model_token(model_name, "pro"))
        || has_model_token(model_name, "r1")
        || model_name.starts_with("qwq")
        || is_openai_reasoning_family(model_id)
}

/// Resolve transparent Standard-tier per-1M token pricing for a model ID.
///
/// Mirrors `kb-rag`'s `crates/kb-agent-core/src/pricing.rs` exactly so reported costs are
/// consistent and auditable across both repositories.
#[must_use]
pub fn pricing_for_model(model_id: &str) -> ModelPricing {
    let lower = model_id.trim().to_ascii_lowercase();
    if lower.contains("fallback")
        || lower.contains("offline")
        || lower.contains("local")
        || lower.contains("ollama")
        || lower.contains("mock")
        || lower.contains("agy-run")
        || lower.starts_with("agy:")
    {
        return ModelPricing {
            uncached_input_per_1m: 0.0,
            cached_input_per_1m: 0.0,
            output_per_1m: 0.0,
        };
    }

    let model_name = lower.rsplit_once('/').map_or(lower.as_str(), |(_, tail)| tail);
    let is_deepseek = lower.contains("deepseek");

    if is_deepseek && has_model_token(model_name, "flash") {
        // DeepSeek-V4.1-Flash (`deepseek-flash` / `deepseek-v4.1-flash`, Standard tier)
        ModelPricing {
            uncached_input_per_1m: 0.30,
            cached_input_per_1m: 0.006,
            output_per_1m: 1.20,
        }
    } else if is_deepseek && has_model_token(model_name, "pro") {
        // DeepSeek-V4-Pro (`deepseek-v4-pro`, Standard tier)
        ModelPricing {
            uncached_input_per_1m: 1.32,
            cached_input_per_1m: 0.044,
            output_per_1m: 3.96,
        }
    } else if is_deepseek && (model_name.contains("reasoner") || has_model_token(model_name, "r1")) {
        // DeepSeek-Reasoner / R1
        ModelPricing {
            uncached_input_per_1m: 0.55,
            cached_input_per_1m: 0.14,
            output_per_1m: 2.19,
        }
    } else if is_deepseek {
        // Legacy DeepSeek-Chat / V3 (and other DeepSeek variants such as deepseek-prover)
        ModelPricing {
            uncached_input_per_1m: 0.27,
            cached_input_per_1m: 0.07,
            output_per_1m: 1.10,
        }
    } else if lower.contains("gpt-4o-mini") {
        ModelPricing {
            uncached_input_per_1m: 0.15,
            cached_input_per_1m: 0.075,
            output_per_1m: 0.60,
        }
    } else if lower.contains("gemini") && lower.contains("flash") {
        ModelPricing {
            uncached_input_per_1m: 0.15,
            cached_input_per_1m: 0.0375,
            output_per_1m: 0.60,
        }
    } else if lower.contains("qwen") || lower.contains("glm") {
        ModelPricing {
            uncached_input_per_1m: 0.15,
            cached_input_per_1m: 0.04,
            output_per_1m: 0.60,
        }
    } else if lower.contains("o4-mini") || lower.contains("o3-mini") {
        ModelPricing {
            uncached_input_per_1m: 1.10,
            cached_input_per_1m: 0.275,
            output_per_1m: 4.40,
        }
    } else if lower.contains("gpt-4o") || lower.contains("gpt-5") {
        ModelPricing {
            uncached_input_per_1m: 2.50,
            cached_input_per_1m: 1.25,
            output_per_1m: 10.00,
        }
    } else if lower.contains("claude") {
        ModelPricing {
            uncached_input_per_1m: 3.00,
            cached_input_per_1m: 0.30,
            output_per_1m: 15.00,
        }
    } else {
        ModelPricing {
            uncached_input_per_1m: 0.50,
            cached_input_per_1m: 0.12,
            output_per_1m: 1.50,
        }
    }
}

/// Estimate USD cost for a single query from exact token usage.
#[must_use]
pub fn estimate_cost_usd(model_id: &str, usage: TokenUsage) -> f64 {
    let rate = pricing_for_model(model_id);
    let cached = usage.cached_prompt_tokens.min(usage.prompt_tokens) as f64;
    let uncached = usage.prompt_tokens.saturating_sub(usage.cached_prompt_tokens) as f64;
    let output = usage.completion_tokens as f64;
    let total =
        (uncached * rate.uncached_input_per_1m + cached * rate.cached_input_per_1m + output * rate.output_per_1m)
            / 1_000_000.0;
    (total * 1_000_000.0).round() / 1_000_000.0
}

/// Endpoint-aware USD cost estimator: returns `$0.0` for local loopback endpoints
/// (e.g., Ollama at `http://127.0.0.1:11434/v1` running `qwen2.5:7b` or `llama3.1:8b`),
/// falling back to [`estimate_cost_usd`] for remote cloud APIs.
#[must_use]
pub fn estimate_cost_usd_for_endpoint(base_url: &str, model_id: &str, usage: TokenUsage) -> f64 {
    if is_loopback_base_url(base_url) {
        return 0.0;
    }
    estimate_cost_usd(model_id, usage)
}

/// Estimate worst-case uncached USD cost (assuming 0% prefix-cache hit, e.g. after any vault edit).
#[must_use]
pub fn estimate_uncached_cost_usd(model_id: &str, usage: TokenUsage) -> f64 {
    estimate_cost_usd(
        model_id,
        TokenUsage {
            cached_prompt_tokens: 0,
            ..usage
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_deepseek_v4_and_zero_cost_local() {
        let usage = TokenUsage {
            prompt_tokens: 1_000_000,
            cached_prompt_tokens: 500_000,
            completion_tokens: 1_000_000,
            reasoning_tokens: 800_000,
        };

        // DeepSeek-Chat / V3: 0.5*0.27 + 0.5*0.07 + 1.0*1.10 = 1.27
        assert!((estimate_cost_usd("deepseek-chat", usage) - 1.27).abs() < 1e-6);
        assert!((estimate_cost_usd("deepseek-prover-v2", usage) - 1.27).abs() < 1e-6);

        // DeepSeek-Reasoner / R1: 0.5*0.55 + 0.5*0.14 + 1.0*2.19 = 2.535
        assert!((estimate_cost_usd("deepseek-reasoner", usage) - 2.535).abs() < 1e-6);
        assert!((estimate_cost_usd("deepseek/r1-0528", usage) - 2.535).abs() < 1e-6);

        // DeepSeek-V4.1-Flash: 0.5*0.30 + 0.5*0.006 + 1.0*1.20 = 1.353
        assert!((estimate_cost_usd("deepseek-flash", usage) - 1.353).abs() < 1e-6);
        assert!((estimate_cost_usd("deepseek-v4.1-flash", usage) - 1.353).abs() < 1e-6);

        // DeepSeek-V4-Pro: 0.5*1.32 + 0.5*0.044 + 1.0*3.96 = 4.642
        assert!((estimate_cost_usd("deepseek-v4-pro", usage) - 4.642).abs() < 1e-6);

        // Worst-case uncached DeepSeek-Reasoner: 1.0*0.55 + 1.0*2.19 = 2.74
        assert!((estimate_uncached_cost_usd("deepseek-reasoner", usage) - 2.74).abs() < 1e-6);

        // Zero-cost local / agy-run
        assert_eq!(estimate_cost_usd("agy-run:gemini-4-neon", usage), 0.0);
        assert_eq!(estimate_cost_usd("ollama/qwen2.5:14b", usage), 0.0);

        // Endpoint-aware loopback pricing ($0 for local Ollama even with bare open-weight model IDs)
        assert!(is_loopback_base_url("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_base_url("http://localhost:11434/v1"));
        assert!(is_loopback_base_url("http://[::1]:11434/v1"));
        assert!(!is_loopback_base_url("https://api.deepseek.com/v1"));
        assert_eq!(
            estimate_cost_usd_for_endpoint("http://127.0.0.1:11434/v1", "qwen2.5:7b", usage),
            0.0
        );
        assert_eq!(
            estimate_cost_usd_for_endpoint("http://localhost:11434/v1", "llama3.1:8b", usage),
            0.0
        );
        assert!(estimate_cost_usd_for_endpoint("https://api.deepseek.com/v1", "deepseek-chat", usage) > 0.0);
    }

    #[test]
    fn classifies_reasoning_and_thinking_models() {
        for m in ["deepseek-reasoner", "deepseek-v4-pro", "deepseek/r1-0528"] {
            assert!(is_reasoning_model(m));
            assert!(is_deepseek_thinking_model("https://api.deepseek.com/v1", m));
        }
        for m in ["deepseek-chat", "deepseek-flash", "deepseek-prover-v2"] {
            assert!(!is_reasoning_model(m));
            assert!(!is_deepseek_thinking_model("https://api.deepseek.com/v1", m));
        }
        assert!(is_openai_fixed_temperature_model(
            "https://api.openai.com/v1",
            "o4-mini"
        ));
        assert!(is_openai_fixed_temperature_model(
            "HTTPS://API.OPENAI.COM?foo=1",
            "o4-mini"
        ));
        assert!(!is_openai_fixed_temperature_model(
            "https://api.deepseek.com/v1",
            "deepseek-reasoner"
        ));
    }

    #[test]
    fn token_usage_deserializes_legacy_traces_without_reasoning_tokens() {
        let legacy_json = r#"{"prompt_tokens":1200,"cached_prompt_tokens":600,"completion_tokens":80}"#;
        let legacy: TokenUsage = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.prompt_tokens, 1200);
        assert_eq!(legacy.cached_prompt_tokens, 600);
        assert_eq!(legacy.completion_tokens, 80);
        assert_eq!(legacy.reasoning_tokens, 0);

        let with_reasoning_json =
            r#"{"prompt_tokens":1200,"cached_prompt_tokens":600,"completion_tokens":480,"reasoning_tokens":400}"#;
        let modern: TokenUsage = serde_json::from_str(with_reasoning_json).unwrap();
        assert_eq!(modern.reasoning_tokens, 400);

        let mut acc = legacy;
        acc.add_assign(modern);
        assert_eq!(acc.prompt_tokens, 2400);
        assert_eq!(acc.completion_tokens, 560);
        assert_eq!(acc.reasoning_tokens, 400);
    }
}
