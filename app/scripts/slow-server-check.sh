#!/usr/bin/env bash
# Regression proof for the non-blocking, route-scoped real backend worker.
# Starts a local internal Spotify API stub that delays every data response,
# seeds a signed-in token store plus an sp_dc web cookie, runs the app under
# Xvfb with frame timing, and checks that no settled frame took more than
# 100 ms while only route data is fetched. The stub logs every request and
# the check asserts zero public Web API calls.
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

SETUP_PATHS = {"/", "/web-player.abc123.js", "/api/server-time", "/api/token", "/v1/clienttoken"}

OPERATIONS = {
    "home": {"data": {"home": {"sectionContainer": {"sections": {"items": []}}}}},
    "profileAttributes": {
        "data": {
            "me": {
                "profile": {
                    "uri": "spotify:user:slowuser",
                    "username": "slowuser",
                    "name": "Slow User",
                    "id": "slowuser",
                    "avatar": {"sources": []},
                }
            }
        }
    },
    "accountAttributes": {
        "data": {
            "me": {
                "account": {
                    "product": "PREMIUM",
                    "country": "US",
                    "attributes": [],
                }
            }
        }
    },
    "searchDesktop": {
        "data": {
            "searchV2": {
                "tracksV2": {"items": []},
                "artists": {"items": []},
                "albums": {"items": []},
                "playlists": {"items": []},
                "podcasts": {"items": []},
                "episodes": {"items": []},
                "audiobooks": {"items": []},
                "users": {"items": []},
            }
        }
    },
    "fetchLibraryTracks": {
        "data": {
            "me": {
                "library": {
                    "tracks": {"totalCount": 0, "items": []}
                }
            }
        }
    },
    "libraryV3": {"data": {"me": {"libraryV3": {"totalCount": 0, "items": []}}}},
}

def payload(path, operation):
    if path == "/":
        return "<!doctype html><script src=\"/web-player.abc123.js\"></script>", "text/html"
    if path == "/web-player.abc123.js":
        return "var x={secret:\"TESTSECRET\",version:61};", "application/javascript"
    if path == "/api/server-time":
        return json.dumps({"serverTime": int(time.time())}), "application/json"
    if path == "/api/token":
        return json.dumps({
            "accessToken": "slow-user-token",
            "clientId": "0123456789abcdef0123456789abcdef",
            "accessTokenExpirationTimestampMs": int(time.time() * 1000) + 3_600_000,
            "isAnonymous": False,
        }), "application/json"
    if path == "/v1/clienttoken":
        return json.dumps({
            "granted_token": {
                "token": "slow-client-token",
                "refreshAfterTimestampMs": int(time.time() * 1000) + 3_600_000,
            }
        }), "application/json"
    if path == "/pathfinder/v2/query":
        return json.dumps(OPERATIONS.get(operation, {"data": {}})), "application/json"
    if path == "/connect-state/v1/cluster":
        return json.dumps({"active_device_id": "", "devices": {}}), "application/json"
    if path.startswith("/playlist/v2/") and path.endswith("/rootlist"):
        return json.dumps({"playlists": {"items": []}}), "application/json"
    if path.startswith("/recently-played/"):
        return json.dumps({"playContexts": []}), "application/json"
    return json.dumps({"items": [], "total": 0, "limit": 50, "offset": 0, "next": None}), "application/json"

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
        started = time.time()
        if path not in SETUP_PATHS:
            time.sleep(DELAY)
        text, content_type = payload(path, operation)
        data = text.encode()
        try:
            self.send_response(200)
            self.send_header("content-type", content_type)
            self.send_header("content-length", str(len(data)))
            self.send_header("connection", "close")
            self.end_headers()
            self.wfile.write(data)
            self.wfile.flush()
        except BrokenPipeError:
            pass
        with open(LOGFILE, "a") as log:
            suffix = f" op={operation}" if operation else ""
            log.write(f"{method} {path}{suffix} {time.time() - started:.2f}s\n")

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
# The sp_dc cookie lets the internal client mint a first-party user token.
store.write_text(json.dumps({
    "spotify.oauth.token": json.dumps(stream_token),
    "spotify.web.token": json.dumps(web_token),
    "spotify.web.sp_dc": "slow-cookie",
}))
PY

run_app() {
  local label="$1" scene="$2" tab="$3" run_ms="$4"
  : >"$TMP/requests.log"
  rm -rf "$TMP/internal-cache"
  set +e
  timeout 45 xvfb-run -a -s "-screen 0 1280x800x24" env \
    SPLINE_BACKEND=real SPLINE_DISABLE_NATIVE=1 SPLINE_DISABLE_EFFECTS=1 \
    SPLINE_SPOTIFY_STREAMING=0 SPLINE_SPOTIFY_STORE="$TMP/store.json" \
    SPLINE_SPOTIFY_API_BASE="http://127.0.0.1:${PORT}/v1" \
    SPLINE_INTERNAL_BASE="http://127.0.0.1:${PORT}" \
    SPLINE_INTERNAL_CACHE="$TMP/internal-cache" \
    SPLINE_SCENE="$scene" SPLINE_QUERY=slow SPLINE_LIBRARY_TAB="$tab" \
    SPLINE_EXIT_AFTER_MS="$run_ms" SPLINE_FRAME_LOG=1 \
    "$BIN" >"$TMP/app-$label.log" 2>&1
  local app_exit=$?
  set -e
  local stats
  stats="$(grep 'spline: frame stats' "$TMP/app-$label.log" | tail -1 || true)"
  echo "--- $label requests ---"
  head -60 "$TMP/requests.log" || true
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
  if ! python3 - "$TMP/requests.log" "$label" <<'PY'
import sys
path = sys.argv[1]
label = sys.argv[2]
lines = [line.split() for line in open(path) if line.strip()]
web_api = []
for parts in lines:
    if len(parts) < 2:
        continue
    request_path = parts[1]
    if request_path.startswith("/v1/") and request_path != "/v1/clienttoken":
        web_api.append(f"{parts[0]} {request_path}")
if web_api:
    print(f"FAIL({label}): public Web API was called: {web_api}", file=sys.stderr)
    sys.exit(1)
PY
  then
    exit 1
  fi
}

# Run 1: Home with Search open. Fetch Home data, profile, and Search; do not
# fire Library or secondary library endpoints.
run_app home search "" 14000
if ! grep -q 'POST /pathfinder/v2/query op=home' "$TMP/requests.log"; then
  echo "FAIL(home): slow Home data was not requested" >&2
  exit 1
fi
if ! grep -q 'POST /pathfinder/v2/query op=searchDesktop' "$TMP/requests.log"; then
  echo "FAIL(home): slow search prefetch was not requested" >&2
  exit 1
fi
if ! grep -q 'POST /pathfinder/v2/query op=profileAttributes' "$TMP/requests.log"; then
  echo "FAIL(home): slow profile bootstrap was not requested" >&2
  exit 1
fi
for op in fetchLibraryTracks libraryV3 getAudiobooksMetadata; do
  if grep -q " op=${op} " "$TMP/requests.log"; then
    echo "FAIL(home): startup fetched secondary library operation $op on the Home route" >&2
    exit 1
  fi
done
HOME_WARMUP="$WARMUP_LAST"

# Run 2: Library Playlists tab. Fetch liked tracks, profile, and playlists only;
# defer albums, followed artists, shows, and audiobooks to their own tabs.
run_app library library playlists 12000
if ! grep -q 'POST /pathfinder/v2/query op=fetchLibraryTracks' "$TMP/requests.log"; then
  echo "FAIL(library): slow liked/library prefetch was not requested" >&2
  exit 1
fi
if ! grep -q '^GET /playlist/v2/user/.*/rootlist' "$TMP/requests.log"; then
  echo "FAIL(library): slow playlists prefetch was not requested" >&2
  exit 1
fi
if grep -q ' op=libraryV3' "$TMP/requests.log"; then
  echo "FAIL(library): Playlists tab fetched secondary libraryV3 lists" >&2
  exit 1
fi
for op in getAudiobooksMetadata; do
  if grep -q " op=${op} " "$TMP/requests.log"; then
    echo "FAIL(library): Playlists tab fetched secondary $op" >&2
    exit 1
  fi
done

echo "PASS: settled UI frames stayed under 100 ms while the internal backend waited on 2 s data responses; zero public Web API calls; Home+Search and Library(Playlists) fetched only their route data (home_warmup_max_ms=$HOME_WARMUP, library_warmup_max_ms=$WARMUP_LAST)"
