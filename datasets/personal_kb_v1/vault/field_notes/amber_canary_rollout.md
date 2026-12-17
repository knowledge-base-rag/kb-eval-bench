---
date: 2026-08-04
tags: [release, canary, field-note]
---
# Release Diary: Midnight Canary Rollback

Before promoting daemon build `0.14.2` to general availability, our automated canary ring flagged a 2.3x spike in RSS memory on arm64 NAS boxes after indexing vaults with > 4,000 symlinks.
The watchdog halted rollout at **6% fleet exposure** and rolled back cleanly in 42 seconds.
