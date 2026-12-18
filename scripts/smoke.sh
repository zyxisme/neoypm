#!/usr/bin/env bash
# Smoke-test the musl static binary: API, SPA fallback and embedded assets.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/x86_64-unknown-linux-musl/release/neoypm}"
PORT="${PORT:-33100}"
DATA_DIR="$(mktemp -d)"
LOG="$(mktemp)"

if [ ! -x "$BIN" ]; then
  echo "binary not found: $BIN (run: cargo xtask dist)" >&2
  exit 1
fi

"$BIN" --host 127.0.0.1 --port "$PORT" --data-dir "$DATA_DIR" --no-bootstrap >"$LOG" 2>&1 &
PID=$!
trap 'kill "$PID" 2>/dev/null || true; rm -rf "$DATA_DIR" "$LOG"' EXIT

for _ in $(seq 1 50); do
  if curl -fsS -m 2 "http://127.0.0.1:$PORT/api/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.1
done

check() {
  local desc="$1" path="$2" expected="$3"
  local code
  code="$(curl -sS -m 10 -o /tmp/neoypm-smoke-body -w '%{http_code}' "http://127.0.0.1:$PORT$path")"
  if [ "$code" != "$expected" ]; then
    echo "FAIL: $desc -> HTTP $code (expected $expected)"
    cat /tmp/neoypm-smoke-body
    exit 1
  fi
  echo "ok: $desc"
}

check "health" "/api/health" 200
check "spa fallback" "/playlist/12345" 200
check "embedded css" "/styles.css" 200
check "embedded wasm" "/neoypm_bg.wasm" 200
check "unknown api -> 501" "/api/not-an-endpoint" 501
check "local qr generation" "/api/login/qr/create?key=smoke&qrimg=true" 200

if grep -q "data:image/png;base64" /tmp/neoypm-smoke-body; then
  echo "ok: qr png data url"
else
  echo "FAIL: qr png missing"
  exit 1
fi

echo "smoke test passed"
