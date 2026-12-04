# Phase 4I performance benchmarks

The reproducible command is:

```bash
BENCH_RUNS=3 ./scripts/phase4i-benchmark.sh
```

It measures local Rust library-test and frontend production-build wall time
and peak RSS using `/usr/bin/time`, then syntax-checks public and built
JavaScript. It deliberately does not load-test the real Codex daemon or spend
model quota.

## Recorded run

Environment: Debian host, Rust release toolchain already present, Node 20,
Vite production build, repository fixtures and dependency lockfiles as checked
out on this branch.

| Workload | Samples | Result |
|---|---:|---|
| Rust library tests | 3 | 0.11 s median, 0.12 s max; 16 tests per run; 74,404 KiB peak RSS |
| Frontend production build | 3 | 2.84 s median, 2.87 s max; 1,832 modules transformed; 360,028 KiB peak RSS |
| Rust release build | 1 validation sample | 9.18 s |
| Public/build JavaScript syntax | all discovered `.js` assets | PASS |
| Real Service Worker lifecycle | 1 browser run | PASS; activation/controller/cache/no API cache |

The command records three samples when run for benchmarking; the values above
are the bounded local measurements from this delivery session, not fabricated
p95/p99 production claims. Native RPC latency, SQLite query
latency, browser memory, background polling cost and physical iPhone battery
impact were not load-tested because doing so would require production access or
unnecessary native traffic. They remain measurement follow-ups, not hidden
performance passes.

No performance bottleneck requiring a code change was demonstrated. The
application retains bounded pagination, bounded subprocesses, bounded push
concurrency and bounded telemetry retention.

## Phase 5 release-preparation measurements

The v1.0.0 package build produced a 5,832,919-byte Linux x86_64 archive in
the isolated release workspace. Archive verification, checksum verification,
two local installer runs and invalid-checksum rejection passed. A read-only
runtime benchmark was attempted against the default loopback health endpoint,
but no CodexPilot service was active in the release-preparation environment;
the refused connection is recorded rather than converted into a performance
number. No native daemon or model request was made for this benchmark.
