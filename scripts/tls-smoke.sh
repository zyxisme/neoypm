#!/usr/bin/env bash
# Smoke-test native HTTPS (rustls) support with a self-signed certificate.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/x86_64-unknown-linux-musl/release/neoypm}"
PORT="${PORT:-33101}"
TMP="$(mktemp -d)"
LOG="$TMP/server.log"
CERT="$TMP/cert.pem"
KEY="$TMP/key.pem"
BODY="$TMP/body"

if [ ! -x "$BIN" ]; then
  echo "binary not found: $BIN (run: cargo xtask dist)" >&2
  exit 1
fi

cleanup() {
  kill "$PID" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

openssl req -x509 -newkey rsa:2048 -nodes -days 1 \
  -keyout "$KEY" -out "$CERT" \
  -subj "/CN=localhost" \
  -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" >/dev/null 2>&1

"$BIN" --host 127.0.0.1 --port "$PORT" --data-dir "$TMP/data" --no-bootstrap \
  --tls-cert "$CERT" --tls-key "$KEY" >"$LOG" 2>&1 &
PID=$!

for _ in $(seq 1 50); do
  if curl -fsS -m 2 --cacert "$CERT" "https://127.0.0.1:$PORT/api/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.1
done

check_https() {
  local desc="$1" path="$2" expected="$3"
  local code
  code="$(curl -sS -m 10 --cacert "$CERT" -o "$BODY" -w '%{http_code}' \
    "https://127.0.0.1:$PORT$path")"
  if [ "$code" != "$expected" ]; then
    echo "FAIL: $desc -> HTTP $code (expected $expected)"
    cat "$BODY"
    exit 1
  fi
  echo "ok: $desc"
}

check_https "https health" "/api/health" 200
check_https "https spa fallback" "/playlist/12345" 200
check_https "https embedded wasm" "/neoypm_bg.wasm" 200

if curl --version | grep -q HTTP2; then
  version="$(curl -sS -m 10 --http2 --cacert "$CERT" -o /dev/null -w '%{http_version}' \
    "https://127.0.0.1:$PORT/api/health")"
  if [ "$version" != "2" ]; then
    echo "FAIL: ALPN did not negotiate HTTP/2 (got HTTP/$version)"
    exit 1
  fi
  echo "ok: https ALPN HTTP/2"
fi

# A plain-HTTP request to the TLS port must not be served as a normal response.
if curl -sS -m 5 -o /dev/null "http://127.0.0.1:$PORT/api/health" 2>/dev/null; then
  echo "FAIL: plain HTTP unexpectedly succeeded on TLS port"
  exit 1
fi
echo "ok: plain HTTP rejected on TLS port"

echo "tls smoke test passed"
