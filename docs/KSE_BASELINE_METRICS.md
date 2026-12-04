# KSE-09.1 — Baseline Metrics & Benchmark Specification

Implementation: `kira/kse/benchmark.py`. Reports are content-addressed, write-once JSON.

| Metric | Unit | Min samples | Method |
|---|---|---|---|
| startup_time | ms | 5 | launch to ready; COLD = first launch after reboot |
| idle_cpu | percent | 30 | 1 s interval, after 60 s idle |
| idle_ram | MiB | 30 | working set of Kira processes, after 60 s idle |
| task_latency | ms | 10 | same fixed task, request to completion |
| retrieval_latency | ms | 10 | same fixed query set |
| model_routing_latency | ms | 10 | request to provider selection, excluding model time |
| ui_response_latency | ms | 10 | input to visible response |

Each measured sample set records median (P50), P95 and P99. Missing or short samples are `UNAVAILABLE`. Compare only reports with the same origin, environment and temperature. No automatic collectors are wired in and no baseline has been recorded yet; owner hardware numbers must come from the owner's PC.
