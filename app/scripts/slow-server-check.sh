#!/usr/bin/env bash
# Regression proof for the non-blocking real backend worker.
# Starts a local Spotify Web API stub that delays every response, seeds a
# signed-in token store, runs the app under Xvfb with frame timing, and checks
# that no frame took more than 100 ms.
# Usage: scripts/slow-server-check.sh [binary]
set -euo pipefail
BIN="${1:-./target/release/spline}"
DELAY_SECS=2
RUN_MS=32000
TMP="$(mktemp -d /tmp/spline-slow-server.XXXXXX)"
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

python3 - "$PORT" "$TMP/requests.log" "$DELAY_SECS" >"$TMP/server.out" 2>&1 <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse

PORT = int(sys.argv[1])
LOGFILE = sys.argv[2]
DELAY = float(sys.argv[3])

def payload(path):
    if path == "/v1/me":
        return {"id": "slowuser", "display_name": "Slow User", "product": "premium"}
    if path == "/v1/me/following":
        return {"artists": {"items": [], "total": 0, "limit": 50, "offset": 0, "next": None}}
    if path == "/v1/me/player":
        return {"is_playing": False, "progress_ms": 0, "item": None, "currently_playing_type": "unknown"}
    if path == "/v1/me/player/devices":
        return {"devices": []}
    if path == "/v1/me/player/queue":
        return {"currently_playing": None, "queue": []}
    if path.startswith("/v1/search"):
        return {
            "tracks": {"items": []}, "artists": {"items": []}, "albums": {"items": []},
            "playlists": {"items": []}, "shows": {"items": []}, "episodes": {"items": []},
            "audiobooks": {"items": []},
        }
    if path.startswith("/v1/playlists/"):
        pid = path.rsplit("/", 1)[-1]
        return {
            "id": pid, "name": "Slow Playlist",
            "owner": {"id": "slowuser", "display_name": "Slow User"},
            "items": {"items": [], "total": 0, "limit": 100, "offset": 0},
        }
    return {"items": [], "total": 0, "limit": 50, "offset": 0, "next": None}

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, fmt, *args):
        pass
    def do_GET(self):
        self._handle()
    def do_PUT(self):
        self._handle()
    def do_POST(self):
        self._handle()
    def do_DELETE(self):
        self._handle()
    def _handle(self):
        length = int(self.headers.get("content-length", "0") or "0")
        if length:
            self.rfile.read(length)
        path = urlparse(self.path).path
        started = time.time()
        time.sleep(DELAY)
        body = json.dumps(payload(path)).encode()
        try:
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.send_header("connection", "close")
            self.end_headers()
            self.wfile.write(body)
            self.wfile.flush()
        except BrokenPipeError:
            pass
        with open(LOGFILE, "a") as log:
            log.write(f"{path} {time.time() - started:.2f}s\n")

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
token = {
    "access_token": "slowtoken",
    "token_type": "Bearer",
    "refresh_token": "slowrefresh",
    "expires_at": int(time.time()) + 3600,
}
store.write_text(json.dumps({"spotify.oauth.token": json.dumps(token)}))
PY

set +e
timeout 75 xvfb-run -a -s "-screen 0 1280x800x24" env \
  SPLINE_BACKEND=real SPLINE_DISABLE_NATIVE=1 SPLINE_DISABLE_EFFECTS=1 \
  SPLINE_SPOTIFY_STREAMING=0 SPLINE_SPOTIFY_STORE="$TMP/store.json" \
  SPLINE_SPOTIFY_API_BASE="http://127.0.0.1:${PORT}/v1" \
  SPLINE_SCENE=search SPLINE_QUERY=slow \
  SPLINE_EXIT_AFTER_MS="$RUN_MS" SPLINE_FRAME_LOG=1 \
  "$BIN" >"$TMP/app.log" 2>&1
APP_EXIT=$?
set -e
cat "$TMP/app.log"
echo "--- slow server requests ---"
head -40 "$TMP/requests.log" 2>/dev/null || true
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
if ! grep -q '^/v1/me ' "$TMP/requests.log"; then
  echo "FAIL: slow profile/library prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/me/tracks' "$TMP/requests.log"; then
  echo "FAIL: slow library prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/me/player/recently-played' "$TMP/requests.log"; then
  echo "FAIL: slow home prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/search' "$TMP/requests.log"; then
  echo "FAIL: slow search prefetch was not requested" >&2
  exit 1
fi
echo "PASS: settled UI frames stayed under 100 ms while the backend waited on 2 s HTTP responses; library, home, profile and search prefetches all ran (warmup_max_ms=$WARMUP_MS)"
