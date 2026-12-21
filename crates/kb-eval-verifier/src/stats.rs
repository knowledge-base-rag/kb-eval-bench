use serde::{Deserialize, Serialize};

/// Non-parametric bootstrap 95% confidence interval (`[low_95, high_95]`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct BootstrapCi {
    pub mean: f64,
    pub low_95: f64,
    pub high_95: f64,
}

/// Multi-trial reliability summary (`pass@1` vs `pass^k`, tau-bench style).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ReliabilitySummary {
    pub cases: usize,
    pub trials: usize,
    pub pass_at_1: BootstrapCi,
    pub pass_pow_k: BootstrapCi,
}

/// Deterministic SplitMix64 PRNG so bootstrap CIs are 100% reproducible across machines and OSes.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_index(&mut self, len: usize) -> usize {
        if len <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % len
    }
}

/// Compute a seeded percentile bootstrap 95% confidence interval for the mean of `values`.
#[must_use]
pub fn bootstrap_mean_ci(values: &[f64], resamples: usize, seed: u64) -> BootstrapCi {
    if values.is_empty() {
        return BootstrapCi::default();
    }
    let n = values.len();
    let mean = values.iter().sum::<f64>() / n as f64;
    if n == 1 || resamples == 0 {
        return BootstrapCi {
            mean,
            low_95: mean,
            high_95: mean,
        };
    }

    let mut rng = SplitMix64::new(seed);
    let mut means = Vec::with_capacity(resamples);
    for _ in 0..resamples {
        let mut sum = 0.0;
        for _ in 0..n {
            sum += values[rng.gen_index(n)];
        }
        means.push(sum / n as f64);
    }
    means.sort_by(f64::total_cmp);

    let lo_idx = ((resamples as f64) * 0.025).floor() as usize;
    let hi_idx = (((resamples as f64) * 0.975).ceil() as usize).min(resamples - 1);

    BootstrapCi {
        mean,
        low_95: means[lo_idx],
        high_95: means[hi_idx],
    }
}

/// Two-sided paired bootstrap p-value testing H0: `mean(a) == mean(b)`.
#[must_use]
pub fn paired_bootstrap_pvalue(a: &[f64], b: &[f64], resamples: usize, seed: u64) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 || resamples == 0 {
        return 1.0;
    }
    let diffs: Vec<f64> = (0..n).map(|i| a[i] - b[i]).collect();
    let obs_mean = diffs.iter().sum::<f64>() / n as f64;
    if obs_mean.abs() < 1e-12 {
        return 1.0;
    }

    // Center the paired differences under H0 (mean 0) and resample.
    let centered: Vec<f64> = diffs.iter().map(|d| d - obs_mean).collect();
    let mut rng = SplitMix64::new(seed);
    let mut extreme = 0usize;
    for _ in 0..resamples {
        let mut sum = 0.0;
        for _ in 0..n {
            sum += centered[rng.gen_index(n)];
        }
        let boot_mean = sum / n as f64;
        if boot_mean.abs() >= obs_mean.abs() - 1e-12 {
            extreme += 1;
        }
    }
    (extreme + 1) as f64 / (resamples + 1) as f64
}

/// Compute `pass@1` (mean per-trial pass rate) and `pass^k` (fraction passing ALL `k` trials)
/// with 95% bootstrap confidence intervals across cases.
#[must_use]
pub fn compute_reliability(case_trials: &[Vec<bool>], resamples: usize, seed: u64) -> ReliabilitySummary {
    if case_trials.is_empty() {
        return ReliabilitySummary::default();
    }
    let trials = case_trials.iter().map(Vec::len).min().unwrap_or(0);
    if trials == 0 {
        return ReliabilitySummary::default();
    }

    let per_case_pass1: Vec<f64> = case_trials
        .iter()
        .map(|ts| ts.iter().filter(|&&ok| ok).count() as f64 / ts.len() as f64)
        .collect();
    let per_case_pass_pow_k: Vec<f64> = case_trials
        .iter()
        .map(|ts| if ts.iter().all(|&ok| ok) { 1.0 } else { 0.0 })
        .collect();

    ReliabilitySummary {
        cases: case_trials.len(),
        trials,
        pass_at_1: bootstrap_mean_ci(&per_case_pass1, resamples, seed),
        pass_pow_k: bootstrap_mean_ci(&per_case_pass_pow_k, resamples, seed ^ 0xA5A5_5A5A),
    }
}

/// Nearest-rank percentile (`pct` in `0.0..=100.0`) for latency or token-count vectors.
#[must_use]
pub fn percentile_u64(values: &[u64], pct: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let clamped = pct.clamp(0.0, 100.0);
    let rank = ((clamped / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

/// Nearest-rank percentile (`pct` in `0.0..=100.0`) for floating-point cost vectors.
#[must_use]
pub fn percentile_f64(values: &[f64], pct: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let clamped = pct.clamp(0.0, 100.0);
    let rank = ((clamped / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

/// Per-query cost predictability summary (`avg`, `p50`, `p95`, `max`, and coefficient of variation `std / mean`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct CostPredictability {
    pub avg_cost_usd: f64,
    pub p50_cost_usd: f64,
    pub p95_cost_usd: f64,
    pub max_cost_usd: f64,
    /// Sample standard deviation divided by mean (`0.0` when `n <= 1` or `mean <= 0`).
    pub cost_cv: f64,
}

/// Compute per-query cost distribution and coefficient of variation (`sample_std / mean`).
#[must_use]
pub fn compute_cost_predictability(costs: &[f64]) -> CostPredictability {
    if costs.is_empty() {
        return CostPredictability::default();
    }
    let n = costs.len() as f64;
    let mean = costs.iter().sum::<f64>() / n;
    let p50 = percentile_f64(costs, 50.0);
    let p95 = percentile_f64(costs, 95.0);
    let max = costs.iter().copied().fold(0.0_f64, f64::max);
    let cv = if costs.len() <= 1 || mean <= 1e-12 {
        0.0
    } else {
        let var = costs.iter().map(|c| (c - mean).powi(2)).sum::<f64>() / (n - 1.0);
        let ratio = var.sqrt() / mean;
        if ratio < 1e-12 { 0.0 } else { ratio }
    };
    CostPredictability {
        avg_cost_usd: mean,
        p50_cost_usd: p50,
        p95_cost_usd: p95,
        max_cost_usd: max,
        cost_cv: cv,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_ci_is_deterministic_and_ordered() {
        let vals = vec![1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0];
        let ci1 = bootstrap_mean_ci(&vals, 2000, 42);
        let ci2 = bootstrap_mean_ci(&vals, 2000, 42);
        assert!((ci1.mean - 0.7).abs() < 1e-9);
        assert_eq!(ci1.low_95, ci2.low_95);
        assert_eq!(ci1.high_95, ci2.high_95);
        assert!(ci1.low_95 <= ci1.mean && ci1.mean <= ci1.high_95);
    }

    #[test]
    fn reliability_distinguishes_pass_at_1_and_pass_pow_3() {
        let trials = vec![
            vec![true, true, true],
            vec![true, false, true],
            vec![true, true, false],
            vec![false, false, false],
        ];
        let rel = compute_reliability(&trials, 1000, 42);
        assert!((rel.pass_at_1.mean - (7.0 / 12.0)).abs() < 1e-9);
        assert!((rel.pass_pow_k.mean - 0.25).abs() < 1e-9);
    }

    #[test]
    fn percentiles_and_cost_predictability_work() {
        let v = vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        assert_eq!(percentile_u64(&v, 50.0), 50);
        assert_eq!(percentile_u64(&v, 95.0), 100);

        let costs = vec![0.01, 0.01, 0.01, 0.05];
        let cp = compute_cost_predictability(&costs);
        assert!((cp.avg_cost_usd - 0.02).abs() < 1e-12);
        assert!((cp.p50_cost_usd - 0.01).abs() < 1e-12);
        assert!((cp.p95_cost_usd - 0.05).abs() < 1e-12);
        assert!((cp.max_cost_usd - 0.05).abs() < 1e-12);
        // Sample variance = (3*(0.01)^2 + (0.03)^2) / 3 = 0.0012 / 3 = 0.0004 => std = 0.02 => CV = 1.0
        assert!((cp.cost_cv - 1.0).abs() < 1e-9);

        let constant = compute_cost_predictability(&[0.05, 0.05, 0.05]);
        assert_eq!(constant.cost_cv, 0.0);
        assert_eq!(compute_cost_predictability(&[]).avg_cost_usd, 0.0);
    }
}
