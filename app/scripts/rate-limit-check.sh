#!/usr/bin/env bash
# Persistent internal rate-limit regression check: every internal data request
# answers 429 with Retry-After: 59 while token setup succeeds. Spline must fail
# fast, show the countdown, stay sticky after it reaches 0, and make no secondary
# request burst over 71 seconds. The UI may auto-retry once when the countdown
# ends (one repeat pathfinder `profileAttributes`); the repeated 429 re-arms the hold and no
# other endpoints fire. Public Web API calls must stay at zero.
# Usage: scripts/rate-limit-check.sh [binary]
# Optional: SPLINE_RATE_SHOT=/path/expired.png captures the expired-state screen.
set -euo pipefail
BIN="${1:-./target/release/spline}"
RUN_MS="${SPLINE_RATE_RUN_MS:-71000}"
SHOT_DELAY="${SPLINE_RATE_SHOT_AT:-69}"
TMP="$(mktemp -d /tmp/spline-rate-limit.XXXXXX)"
SERVER_PID=""
cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"

python3 - "$PORT" "$TMP/requests.log" >"$TMP/server.out" 2>&1 <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse

PORT = int(sys.argv[1])
LOGFILE = sys.argv[2]

def setup_payload(path):
    if path == "/":
        return "<!doctype html><script src=\"/web-player.abc123.js\"></script>", "text/html"
    if path == "/web-player.abc123.js":
        return "var x={secret:\"TESTSECRET\",version:61};", "application/javascript"
    if path == "/api/server-time":
        return json.dumps({"serverTime": int(time.time())}), "application/json"
    if path == "/api/token":
        return json.dumps({
            "accessToken": "rate-user-token",
            "clientId": "0123456789abcdef0123456789abcdef",
            "accessTokenExpirationTimestampMs": int(time.time() * 1000) + 3_600_000,
            "isAnonymous": False,
        }), "application/json"
    if path == "/v1/clienttoken":
        return json.dumps({
            "granted_token": {
                "token": "rate-client-token",
                "refreshAfterTimestampMs": int(time.time() * 1000) + 3_600_000,
            }
        }), "application/json"
    return None

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, fmt, *args):
        pass
    def do_GET(self):
        self._handle("GET")
    def do_PUT(self):
        self._handle("PUT")
    def do_POST(self):
        self._handle("POST")
    def do_DELETE(self):
        self._handle("DELETE")
    def _handle(self, method):
        length = int(self.headers.get("content-length", "0") or "0")
        body = self.rfile.read(length) if length else b""
        operation = ""
        if self.path.split("?", 1)[0] == "/pathfinder/v2/query":
            try:
                operation = json.loads(body.decode()).get("operationName", "")
            except Exception:
                operation = ""
        path = urlparse(self.path).path
        setup = setup_payload(path)
        if setup is not None:
            text, content_type = setup
            status = 200
            extra = {}
        else:
            text = json.dumps({"error": {"status": 429, "message": "rate limited"}})
            content_type = "application/json"
            status = 429
            extra = {"retry-after": "59"}
        data = text.encode()
        try:
            self.send_response(status)
            self.send_header("content-type", content_type)
            for name, value in extra.items():
                self.send_header(name, value)
            self.send_header("content-length", str(len(data)))
            self.send_header("connection", "close")
            self.end_headers()
            self.wfile.write(data)
            self.wfile.flush()
        except BrokenPipeError:
            pass
        with open(LOGFILE, "a") as log:
            suffix = f" op={operation}" if operation else ""
            log.write(f"{status} {method} {path}{suffix}\n")

class Server(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

Server(("127.0.0.1", PORT), Handler).serve_forever()
PY
SERVER_PID=$!

python3 - "$PORT" <<'PY'
import socket, sys, time
port = int(sys.argv[1])
deadline = time.time() + 5
while time.time() < deadline:
    s = socket.socket()
    try:
        s.connect(("127.0.0.1", port))
        s.close()
        sys.exit(0)
    except OSError:
        s.close()
        time.sleep(0.05)
sys.exit(1)
PY

python3 - "$TMP/store.json" <<'PY'
import json, pathlib, sys, time
store = pathlib.Path(sys.argv[1])
stream_token = {
    "access_token": "ratetoken-stream",
    "token_type": "Bearer",
    "refresh_token": "raterefresh-stream",
    "expires_at": int(time.time()) + 3600,
}
web_token = {
    "access_token": "ratetoken",
    "token_type": "Bearer",
    "refresh_token": "raterefresh",
    "expires_at": int(time.time()) + 3600,
    "client_id": "d420a117a32841c2b3474932e49fb54b",
    "redirect_uri": "http://127.0.0.1:8989/ncspot_login",
}
# Legacy streaming token shape (no client_id) proves upgrade migration in the app.
# The sp_dc cookie lets the internal client mint a first-party user token.
store.write_text(json.dumps({
    "spotify.oauth.token": json.dumps(stream_token),
    "spotify.web.token": json.dumps(web_token),
    "spotify.web.sp_dc": "rate-cookie",
}))
PY

SHOT="${SPLINE_RATE_SHOT:-}"
set +e
timeout 95 xvfb-run -a -s "-screen 0 1280x800x24" bash -c "
  env SPLINE_BACKEND=real SPLINE_DISABLE_NATIVE=1 SPLINE_DISABLE_EFFECTS=1 \
    SPLINE_SPOTIFY_STREAMING=0 SPLINE_SPOTIFY_STORE='$TMP/store.json' \
    SPLINE_SPOTIFY_API_BASE='http://127.0.0.1:${PORT}/v1' \
    SPLINE_INTERNAL_BASE='http://127.0.0.1:${PORT}' \
    SPLINE_INTERNAL_CACHE='$TMP/internal-cache' \
    SPLINE_EXIT_AFTER_MS='$RUN_MS' SPLINE_FRAME_LOG=1 \
    '$BIN' >'$TMP/app.log' 2>&1 &
  pid=\$!
  sleep '$SHOT_DELAY'
  if [ -n '$SHOT' ]; then
    import -window root '$SHOT' 2>/dev/null || true
  fi
  wait \$pid
"
APP_EXIT=$?
set -e
cat "$TMP/app.log"
echo "--- 429 server requests ---"
cat "$TMP/requests.log" 2>/dev/null || true
STATS="$(grep 'spline: frame stats' "$TMP/app.log" | tail -1 || true)"
echo "--- result ---"
echo "app_exit=$APP_EXIT"
echo "$STATS"
if [ "$APP_EXIT" -ne 0 ]; then
  echo "FAIL: app exit $APP_EXIT" >&2
  exit 1
fi
if ! echo "$STATS" | grep -q 'settled_over_100ms=0'; then
  echo "FAIL: a settled frame took more than 100 ms" >&2
  exit 1
fi
WARMUP_MS="$(echo "$STATS" | sed -n 's/.*warmup_max_ms=\([0-9.]*\).*/\1/p')"
if [ -z "$WARMUP_MS" ] || ! python3 -c 'import sys; sys.exit(0 if float(sys.argv[1]) < 1000.0 else 1)' "$WARMUP_MS"; then
  echo "FAIL: startup warmup frame suggests a blocking call (warmup_max_ms=$WARMUP_MS)" >&2
  exit 1
fi
python3 - "$TMP/requests.log" <<'PY'
import sys
path = sys.argv[1]
rows = []
for line in open(path):
    parts = line.split()
    if len(parts) < 3:
        continue
    status, method, request_path = parts[0], parts[1], parts[2]
    op = ""
    for part in parts[3:]:
        if part.startswith("op="):
            op = part[3:]
    rows.append((status, method, request_path, op))
web_api = [
    f"{method} {p}"
    for status, method, p, _ in rows
    if p.startswith("/v1/") and p != "/v1/clienttoken"
]
if web_api:
    print(f"FAIL: public Web API was called under rate limit: {web_api}", file=sys.stderr)
    sys.exit(1)
data = [row for row in rows if row[2].startswith("/pathfinder/") or row[2].startswith("/playlist/") or row[2].startswith("/recently-played/") or row[2].startswith("/connect-state/")]
if not data:
    print("FAIL: Home did not try an internal data endpoint", file=sys.stderr)
    sys.exit(1)
if any(status != "429" for status, _, _, _ in data):
    print(f"FAIL: internal data endpoints did not answer 429: {data}", file=sys.stderr)
    sys.exit(1)
unexpected = [
    row for row in data
    if not (
        row[1] == "POST"
        and row[2] == "/pathfinder/v2/query"
        and row[3] == "profileAttributes"
    )
]
if unexpected:
    print(f"FAIL: unexpected data request during hold or after auto retry: {unexpected}", file=sys.stderr)
    sys.exit(1)
if len(data) < 1 or len(data) > 2:
    print(f"FAIL: expected 1-2 internal 429 requests over 71 s, got {len(data)}: {data}", file=sys.stderr)
    sys.exit(1)
print(f"internal_429_requests={len(data)} pathfinder_profile_requests={sum(1 for row in data if row[3] == 'profileAttributes')}")
PY
echo "PASS: persistent internal 429 with Retry-After: 59 failed fast (warmup_max_ms=$WARMUP_MS); zero public Web API calls; hold stayed sticky, at most one auto retry when the countdown ended, no secondary requests, frames stayed under 100 ms"
