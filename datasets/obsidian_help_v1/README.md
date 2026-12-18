# `obsidian_help_v1` — External Real-World `6,557`-Note (`>1M`-Token) Corpus

`obsidian_help_v1` is a **100% real-world, zero-author-distractor** benchmark track grounded directly in the public [`obsidianmd/obsidian-help`](https://github.com/obsidianmd/obsidian-help) repository pinned at commit `50c20c5bae8441eb229711dd85c52f9c15f4e4b1`.

## Why This Track Exists (`v0.3.0`)

- **Zero synthetic distractors:** Every single one of the `6,557` Markdown files (`34.03 MiB` raw, `~8.92M` raw tokens / `~10.57M` line-numbered prompt tokens = **`8.5×–10.1×` a 1M context window**) is real public Obsidian documentation spanning English, Chinese (`zh/`), and 30+ natural-language translations.
- **Truly beyond 1M-window long-context:** Unlike `scale_kb_v2` (`585K` tokens, which fits on newer 1M-window APIs at `8×–30×` higher cost), `obsidian_help_v1` cannot fit in ANY 128K or 1M context window (`0%` feasible for full-vault long-context stuffing).
- **Deterministic reproduction:** Run:
  ```sh
  kb-eval-bench fetch-obsidian-help --out-dir datasets/obsidian_help_v1 --verify-manifest
  ```
  This fetches exact commit `50c20c5bae8441eb229711dd85c52f9c15f4e4b1` and verifies `vault_tree_blake3 = b2ef80c15b3d947e80a76d2aaee446392c879fd43a4631cf52c259ab59be3377`.

## Case Composition (`36` Cases)

| Category | Cases | Description |
|---|---:|---|
| `syntax_and_formatting` | 6 | Real Obsidian Callouts, Tags, Internal links, Properties, Bases `.base` syntax, Templates |
| `sync_publish_limits` | 6 | Real Sync Standard/Plus limits, AES-256-GCM/scrypt & regions, shared vault caps, Publish limits/domains, Catalyst tiers |
| `cli_uri_headless` | 5 | Real Obsidian URI actions/params, Obsidian Headless, `ob sync-config`, Obsidian CLI, `ob publish` |
| `multidoc_crosslinks` | 5 | Multi-document cross-links & block embeds (`^sync-geo-regions`, Refund/Discount, File recovery/Formats, Search/Publish, Web Clipper/Canvas) |
| `multilingual_zh` | 5 | Real Chinese (`zh/`) Obsidian documentation queries |
| `false_premise` | 9 | `25.0%` false-premise traps (7 EN + 2 ZH) referencing non-existent URI actions, CLI flags, plans, functions, or plugins (verified `0` hits across all `6,557` files) |
