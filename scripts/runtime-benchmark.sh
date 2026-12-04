#!/usr/bin/env bash
set -euo pipefail
base=${CODEXPILOT_BENCHMARK_URL:-http://127.0.0.1:8787}; samples=${CODEXPILOT_BENCHMARK_SAMPLES:-20}; tmp=$(mktemp); trap 'rm -f "$tmp"' EXIT
for _ in $(seq 1 "$samples"); do curl --silent --show-error --max-time 5 -o /dev/null -w '%{time_total}\n' "$base/health" >> "$tmp"; done
sort -n "$tmp" | awk -v n="$samples" 'BEGIN {printf "health samples=%d median_ms=", n} {a[NR]=$1*1000} END {m=int((n+1)/2); if(n%2==0) printf "%.2f",(a[n/2]+a[n/2+1])/2; else printf "%.2f",a[m]; p=int((n*95+99)/100); printf " p95_ms=%.2f max_ms=%.2f\n",a[p],a[n]}'
echo "read-only health benchmark only; no native mutation or model request was made"
