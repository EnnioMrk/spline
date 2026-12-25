#!/usr/bin/env bash
# Regression proof for the non-blocking, route-scoped real backend worker.
# Starts a local Spotify Web API stub that delays every response, seeds a
# signed-in token store, runs the app under Xvfb with frame timing, and checks
# that no settled frame took more than 100 ms while only route data is fetched.
# Usage: scripts/slow-server-check.sh [binary]
set -euo pipefail
BIN="${1:-./target/release/spline}"
DELAY_SECS=2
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
stream_token = {
    "access_token": "slowtoken-stream",
    "token_type": "Bearer",
    "refresh_token": "slowrefresh-stream",
    "expires_at": int(time.time()) + 3600,
}
web_token = {
    "access_token": "slowtoken",
    "token_type": "Bearer",
    "refresh_token": "slowrefresh",
    "expires_at": int(time.time()) + 3600,
    "client_id": "d420a117a32841c2b3474932e49fb54b",
    "redirect_uri": "http://127.0.0.1:8989/ncspot_login",
}
# Legacy streaming token shape (no client_id) proves upgrade migration in the app.
store.write_text(json.dumps({"spotify.oauth.token": json.dumps(stream_token), "spotify.web.token": json.dumps(web_token)}))
PY

run_app() {
  local label="$1" scene="$2" tab="$3" run_ms="$4"
  : >"$TMP/requests.log"
  set +e
  timeout 45 xvfb-run -a -s "-screen 0 1280x800x24" env \
    SPLINE_BACKEND=real SPLINE_DISABLE_NATIVE=1 SPLINE_DISABLE_EFFECTS=1 \
    SPLINE_SPOTIFY_STREAMING=0 SPLINE_SPOTIFY_STORE="$TMP/store.json" \
    SPLINE_SPOTIFY_API_BASE="http://127.0.0.1:${PORT}/v1" \
    SPLINE_SCENE="$scene" SPLINE_QUERY=slow SPLINE_LIBRARY_TAB="$tab" \
    SPLINE_EXIT_AFTER_MS="$run_ms" SPLINE_FRAME_LOG=1 \
    "$BIN" >"$TMP/app-$label.log" 2>&1
  local app_exit=$?
  set -e
  local stats
  stats="$(grep 'spline: frame stats' "$TMP/app-$label.log" | tail -1 || true)"
  echo "--- $label requests ---"
  head -40 "$TMP/requests.log" || true
  echo "--- $label result ---"
  echo "app_exit=$app_exit"
  echo "$stats"
  if [ "$app_exit" -ne 0 ]; then
    echo "FAIL($label): app exit $app_exit" >&2
    exit 1
  fi
  if ! echo "$stats" | grep -q 'settled_over_100ms=0'; then
    echo "FAIL($label): a settled frame took more than 100 ms" >&2
    exit 1
  fi
  local warmup
  warmup="$(echo "$stats" | sed -n 's/.*warmup_max_ms=\([0-9.]*\).*/\1/p')"
  if [ -z "$warmup" ] || ! python3 -c 'import sys; sys.exit(0 if float(sys.argv[1]) < 1000.0 else 1)' "$warmup"; then
    echo "FAIL($label): startup warmup frame suggests a blocking call (warmup_max_ms=$warmup)" >&2
    exit 1
  fi
  WARMUP_LAST="$warmup"
}

# Run 1: Home with Search open. Fetch Home data and Search only; do not fire
# Library or secondary library endpoints.
run_app home search "" 12000
if ! grep -q '^/v1/me ' "$TMP/requests.log"; then
  echo "FAIL(home): slow profile/home bootstrap was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/me/player/recently-played' "$TMP/requests.log"; then
  echo "FAIL(home): slow home prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/search' "$TMP/requests.log"; then
  echo "FAIL(home): slow search prefetch was not requested" >&2
  exit 1
fi
for path in '/v1/me/tracks' '/v1/me/following' '/v1/me/shows' '/v1/me/audiobooks'; do
  if grep -q "^${path}" "$TMP/requests.log"; then
    echo "FAIL(home): startup fetched $path on the Home route" >&2
    exit 1
  fi
done
HOME_WARMUP="$WARMUP_LAST"

# Run 2: Library Playlists tab. Fetch liked tracks and playlists only; defer
# albums, followed artists, shows, and audiobooks to their own tabs.
run_app library library playlists 9000
if ! grep -q '^/v1/me/tracks' "$TMP/requests.log"; then
  echo "FAIL(library): slow liked/library prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^/v1/me/playlists' "$TMP/requests.log"; then
  echo "FAIL(library): slow playlists prefetch was not requested" >&2
  exit 1
fi
for path in '/v1/me/albums' '/v1/me/following' '/v1/me/shows' '/v1/me/audiobooks'; do
  if grep -q "^${path}" "$TMP/requests.log"; then
    echo "FAIL(library): Playlists tab fetched secondary $path" >&2
    exit 1
  fi
done

echo "PASS: settled UI frames stayed under 100 ms while the backend waited on 2 s HTTP responses; Home+Search and Library(Playlists) fetched only their route data (home_warmup_max_ms=$HOME_WARMUP, library_warmup_max_ms=$WARMUP_LAST)"
