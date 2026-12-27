#!/usr/bin/env bash
# Phase 8 research measurement for WAR process-model evidence.
# This does not start a Servlet container.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
src="$root/research/phase-8-war/ProcessModelProbe.java"
out_dir="$root/research/phase-8-war/out"
report_dir="$root/docs/reports"
mkdir -p "$out_dir" "$report_dir"

java_home="${JAVA_HOME:-}"
if [[ -z "$java_home" || ! -x "$java_home/bin/java" ]]; then
  javac_bin="$(command -v javac)"
  java_bin="$(command -v java)"
else
  javac_bin="$java_home/bin/javac"
  java_bin="$java_home/bin/java"
fi

"$javac_bin" -d "$out_dir" "$src"

count=4
hold_ms=8000
work="$(mktemp -d)"
cleanup() { rm -rf "$work"; }
trap cleanup EXIT

rss_kb() {
  awk '/VmRSS:/ { print $2 }' "/proc/$1/status"
}

wait_ready() {
  local path="$1"
  local i
  for i in $(seq 1 300); do
    [[ -f "$path" ]] && return 0
    sleep 0.05
  done
  echo "probe did not become ready: $path" >&2
  exit 1
}

isolated_pids=()
start_ns="$(date +%s%N)"
for i in $(seq 0 $((count - 1))); do
  ready="$work/isolated-$i.ready"
  "$java_bin" -Dyooz.probe.ready="$ready" -Dyooz.probe.holdMs="$hold_ms" \
    -cp "$out_dir" ProcessModelProbe isolated "$i" >/dev/null 2>&1 &
  isolated_pids+=("$!")
done
for i in $(seq 0 $((count - 1))); do
  wait_ready "$work/isolated-$i.ready"
done
end_ns="$(date +%s%N)"
isolated_startup_ms="$(awk -v s="$start_ns" -v e="$end_ns" 'BEGIN { printf "%.1f", (e-s)/1000000 }')"
sleep 0.5
isolated_rss=0
for pid in "${isolated_pids[@]}"; do
  isolated_rss=$((isolated_rss + $(rss_kb "$pid") * 1024))
done
for pid in "${isolated_pids[@]}"; do
  kill "$pid" >/dev/null 2>&1 || true
done

shared_ready="$work/shared.ready"
start_ns="$(date +%s%N)"
"$java_bin" -Dyooz.probe.ready="$shared_ready" -Dyooz.probe.holdMs="$hold_ms" \
  -cp "$out_dir" ProcessModelProbe shared "$count" >/dev/null 2>&1 &
shared_pid="$!"
wait_ready "$shared_ready"
end_ns="$(date +%s%N)"
shared_startup_ms="$(awk -v s="$start_ns" -v e="$end_ns" 'BEGIN { printf "%.1f", (e-s)/1000000 }')"
sleep 0.5
shared_rss=$(( $(rss_kb "$shared_pid") * 1024 ))
kill "$shared_pid" >/dev/null 2>&1 || true

java_version="$("$java_bin" -version 2>&1)"
report="$report_dir/phase-8-process-model.md"
cat > "$report" <<EOF
# Phase 8 WAR process-model probe

Generated: $(date -u +"%Y-%m-%dT%H:%M:%SZ")
This probe is research evidence only. It is not a Servlet container and does not
run WAR applications.

## Workload

- Application slots: $count
- Payload per slot: 8 MiB
- Hold time: $hold_ms ms
- Isolated model: one JVM process per slot
- Shared model: one JVM with $count child URLClassLoaders

## Results

- Isolated startup until all ready files existed: ${isolated_startup_ms} ms
- Isolated combined RSS: ${isolated_rss} bytes
- Shared startup until ready file existed: ${shared_startup_ms} ms
- Shared RSS: ${shared_rss} bytes

## Environment

- OS: $(uname -srm)
- Java:
$java_version

Re-run \`scripts/phase-8-process-model.sh\` to reproduce the measurement procedure.
Numbers vary by machine load and JVM ergonomics.
EOF

cat "$report"
echo "wrote $report"
