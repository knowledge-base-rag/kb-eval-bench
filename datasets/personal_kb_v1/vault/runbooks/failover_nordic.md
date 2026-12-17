---
status: active
region: eu-north
tags: [runbook, failover, nordic]
---
# Runbook: Nordic Edge Failover (`eu-north`)

1. Verify gateway health at `https://status.helios-internal.example/eu-north`.
2. Drain Oslo ingress POP to Stockholm secondary using `edge-ctl drain --pop osl-1 --target arn-2`.
3. Expected DNS convergence RTO: **75 seconds**.
4. Historical reference for the summer solstice fiber incident: [[incidents/inc_2026_0621]].
