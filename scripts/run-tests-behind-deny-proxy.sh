#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
proxy_pid=""
cleanup() {
  if [[ -n "$proxy_pid" ]]; then kill "$proxy_pid" 2>/dev/null || true; wait "$proxy_pid" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap cleanup EXIT

python3 "$root/scripts/deny-proxy.py" --log "$tmp/proxy.log" --port-file "$tmp/proxy.port" &
proxy_pid=$!
for _ in $(seq 1 100); do [[ -s "$tmp/proxy.port" ]] && break; sleep 0.05; done
if [[ ! -s "$tmp/proxy.port" ]]; then echo "deny proxy failed to start" >&2; exit 1; fi
proxy="http://127.0.0.1:$(cat "$tmp/proxy.port")"
export HTTP_PROXY="$proxy" HTTPS_PROXY="$proxy" ALL_PROXY="$proxy"
export http_proxy="$proxy" https_proxy="$proxy" all_proxy="$proxy"
export NO_PROXY="localhost,127.0.0.1,::1" no_proxy="localhost,127.0.0.1,::1"

run_suites() {
  (cd "$root/windows" && cargo test -p jicho-core -p jichobot-hook --offline --locked)
  if [[ -d "$root/windows/node_modules" ]]; then
    (cd "$root/windows" && node --import ./tests/setup.mjs --test tests/*.test.mjs)
  else
    echo "Skipping Node tests: windows/node_modules is absent."
  fi
}

run_suites
if [[ -s "$tmp/proxy.log" ]]; then
  echo "Outbound requests were blocked by the proxy:" >&2
  cat "$tmp/proxy.log" >&2
  exit 1
fi

if [[ "${NETWORK_GUARD_IN_NAMESPACE:-}" != 1 ]] && [[ "$(uname -s)" == Linux ]] && command -v unshare >/dev/null 2>&1; then
  if unshare -rn true 2>/dev/null; then
    echo "Running the suites again in a network namespace."
    NETWORK_GUARD_IN_NAMESPACE=1 unshare -rn env NETWORK_GUARD_IN_NAMESPACE=1 \
      bash "$root/scripts/run-tests-behind-deny-proxy.sh"
  else
    echo "Skipping network namespace guard: unshare -rn is unavailable."
  fi
elif [[ "$(uname -s)" == Linux && "${NETWORK_GUARD_IN_NAMESPACE:-}" != 1 ]]; then
  echo "Skipping network namespace guard: unshare is unavailable."
fi
