use serde::{Deserialize, Serialize};

use crate::schema::TokenUsage;

/// Published USD per-1M token pricing rates.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ModelPricing {
    pub uncached_input_per_1m: f64,
    pub cached_input_per_1m: f64,
    pub output_per_1m: f64,
}

/// Resolve transparent per-1M token pricing for a model ID.
#[must_use]
pub fn pricing_for_model(model_id: &str) -> ModelPricing {
    let lower = model_id.to_ascii_lowercase();
    if lower.contains("offline")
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

    if lower.contains("deepseek-reasoner") {
        ModelPricing {
            uncached_input_per_1m: 0.55,
            cached_input_per_1m: 0.14,
            output_per_1m: 2.19,
        }
    } else if lower.contains("deepseek") {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_deepseek_and_zero_cost_local() {
        let usage = TokenUsage {
            prompt_tokens: 1_000_000,
            cached_prompt_tokens: 500_000,
            completion_tokens: 100_000,
        };
        let cost = estimate_cost_usd("deepseek-chat", usage);
        // 0.5 * 0.27 + 0.5 * 0.07 + 0.1 * 1.10 = 0.135 + 0.035 + 0.11 = 0.28
        assert!((cost - 0.28).abs() < 1e-6);
        assert_eq!(estimate_cost_usd("agy-run:gemini-4-neon", usage), 0.0);
    }
}
