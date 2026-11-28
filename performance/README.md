# Stability baseline

[Raw samples](baseline-2026-11-28.json), measured from clean commit
`a69747a9fa2aa4d779adbc853fade0afa3a5a4de`. This is historical evidence, not a
measurement of every later change. The report includes the optimized binary hash.

Command: `python3 tests/stability_smoke.py --cycles 1000 --idle-seconds 30`.
Environment: x86_64 Linux 6.1.189+, two logical CPUs, Xvfb/software GLES, one output.

| Measurement | Observed |
|---|---:|
| Warm-up / measured client lifecycles | 10 / 1,000 |
| Churn duration including settle | 148.22 s |
| Idle CPU over 30 s, one core = 100% | 0.73% |
| Warmed-up RSS / settled change | 113.71 MiB / +0.43 MiB |
| Settled descriptor change | 0, baseline 17 |
| IPC requests / median / p95 / maximum | 5,053 / 16.83 / 19.61 / 24.29 ms |
| Stalled connections / admitted peers | 32 / 16; recovered after expiry |

One persistent server alternated graceful and forced client disconnects, workspace
changes and cleanup checks. Metrics exclude Xvfb/client resources. RSS changes may
reflect allocator/driver caches; these are observations, not leak diagnoses or
hard budgets. IPC timing includes polling and Python scheduling, not presentation
latency. This short run does not replace hardware benchmarks or a multi-hour soak.
