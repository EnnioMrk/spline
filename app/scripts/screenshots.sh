#!/usr/bin/env bash
# Capture Spline native screenshots across scenes, themes and viewport sizes.
# Usage: scripts/screenshots.sh [outdir] [binary]
# Requires: xvfb-run, ImageMagick import.
set -u
OUT="${1:-docs/screenshots}"
BIN="${2:-./target/release/spline}"
mkdir -p "$OUT"
CAPTURE_MS=2100
# Local demo audio folder for the local scan screenshots.
LOCAL_DIR=/tmp/opencode/spline-local-demo
rm -rf "$LOCAL_DIR"
mkdir -p "$LOCAL_DIR"
python3 - "$LOCAL_DIR" <<'PYS'
import sys, pathlib
out = pathlib.Path(sys.argv[1])

def text_frame(fid, text):
    body = b"\x00" + text.encode()
    return fid + len(body).to_bytes(4, "big") + b"\x00\x00" + body

def mp3(name, title, artist, album):
    tag_body = text_frame(b"TIT2", title) + text_frame(b"TPE1", artist) + text_frame(b"TALB", album)
    data = bytearray()
    if tag_body:
        size = len(tag_body)
        sync = bytes([(size >> 21) & 0x7F, (size >> 14) & 0x7F, (size >> 7) & 0x7F, size & 0x7F])
        data += b"ID3" + b"\x03\x00\x00" + sync + tag_body
    for _ in range(400):
        data += b"\xff\xfb\x90\x00"
        data += b"\x00" * (417 - 4)
    (out / name).write_bytes(data)

mp3("Neon Demo.mp3", "Neon Demo", "Nova Hart", "Glass Hours")
mp3("Voice Memo 04.mp3", "Voice Memo 04", "Nova Hart", "Studio Notes")
mp3("Field Recording.mp3", "Field Recording", "Kori Lane", "Field Notes")
PYS

EXIT_MS=3200

shoot() {
  local name="$1" scene="$2" theme="$3" w="$4" h="$5" extra="${6:-}"
  local out="$OUT/${name}.png"
  local dis="SPLINE_DISABLE_EFFECTS=1 SPLINE_DISABLE_NATIVE=1"
  if [[ "$extra" == *"SPLINE_EFFECTS=1"* ]]; then
    dis="SPLINE_DISABLE_NATIVE=1"
    extra="${extra//SPLINE_EFFECTS=1/}"
  fi
  timeout 30 xvfb-run -a -s "-screen 0 ${w}x${h}x24" bash -c "
    env SPLINE_BACKEND=mock SPLINE_SCENE='${scene}' SPLINE_THEME='${theme}' ${dis} \
      SPLINE_WINDOW_SIZE="${w}x${h}" SPLINE_EXIT_AFTER_MS=${EXIT_MS} ${extra} '${BIN}' >/dev/null 2>&1 &
    pid=\$!
    sleep $(awk "BEGIN{print ${CAPTURE_MS}/1000}")
    if command -v /tmp/opencode/xwarp >/dev/null 2>&1; then
      /tmp/opencode/xwarp 2 2
      sleep 0.25
    fi
    import -window root '${out}' 2>/dev/null
    wait \$pid 2>/dev/null
  " || true
  if [ -s "$out" ]; then
    echo "ok  $name"
  else
    echo "ERR $name"
  fi
}

qshoot() {
  shoot "$@" &
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n 2>/dev/null || true; done
}
wait

# Dark 1440x900: every scene.
qshoot gate-1440-dark home dark 1440 900 "SPLINE_MOCK_SIGNED_OUT=1"
qshoot gate-error-1440-dark home dark 1440 900 "SPLINE_MOCK_SIGNED_OUT=1 SPLINE_GATE_ERROR=invalid_grant:_code_expired"
qshoot gate-waiting-1440-dark home dark 1440 900 "SPLINE_MOCK_SIGNED_OUT=1 SPLINE_GATE_WAITING=1"
qshoot gate-1440-light home light 1440 900 "SPLINE_MOCK_SIGNED_OUT=1"
qshoot home-1440-dark home dark 1440 900
qshoot library-1440-dark library dark 1440 900
qshoot playlist-1440-dark playlist dark 1440 900
qshoot playlist-shared-1440-dark playlist-shared dark 1440 900
qshoot liked-1440-dark liked dark 1440 900
qshoot album-1440-dark album dark 1440 900
qshoot artist-1440-dark artist dark 1440 900
qshoot local-1440-dark local dark 1440 900
qshoot local-scan-1440-dark local dark 1440 900 "SPLINE_LOCAL_FOLDER=${LOCAL_DIR}"
qshoot local-scan-error-1440-dark local dark 1440 900 "SPLINE_LOCAL_FOLDER=/no/such/local-folder"
qshoot show-1440-dark show dark 1440 900
qshoot audiobook-1440-dark audiobook dark 1440 900
qshoot search-1440-dark search dark 1440 900 "SPLINE_QUERY=neon"
qshoot search-shows-1440-dark search dark 1440 900 "SPLINE_QUERY=signal SPLINE_SEARCH_FILTER=shows"
qshoot search-episodes-1440-dark search dark 1440 900 "SPLINE_QUERY=echoes SPLINE_SEARCH_FILTER=episodes"
qshoot search-audiobooks-1440-dark search dark 1440 900 "SPLINE_QUERY=glass SPLINE_SEARCH_FILTER=audiobooks"
qshoot library-shows-1440-dark library dark 1440 900 "SPLINE_LIBRARY_TAB=shows"
qshoot library-audiobooks-1440-dark library dark 1440 900 "SPLINE_LIBRARY_TAB=audiobooks"
qshoot search-noresults-1440-dark search dark 1440 900 "SPLINE_QUERY=zzzzzz"
qshoot search-error-1440-dark search dark 1440 900 "SPLINE_QUERY=neon SPLINE_STATE=error"
qshoot search-loading-1440-dark search dark 1440 900 "SPLINE_QUERY=neon SPLINE_STATE=loading"
qshoot queue-1440-dark queue dark 1440 900
qshoot queue-empty-1440-dark queue dark 1440 900 "SPLINE_STATE=empty"
qshoot fullscreen-1440-dark fullscreen dark 1440 900
qshoot fullscreen-none-1440-dark fullscreen-none dark 1440 900
qshoot fullscreen-error-1440-dark fullscreen-error dark 1440 900
qshoot settings-account-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=account"
qshoot settings-diagnostics-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=diagnostics"
qshoot home-play-error-1440-dark home dark 1440 900 "SPLINE_PLAY_ERROR=Librespot%20playback%20error:%20audio%20key%20request%20failed:%20AES%20key%20timeout%20after%2010s"
qshoot settings-appearance-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=appearance"
qshoot settings-playback-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=playback"
qshoot settings-playback-scroll-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=300"
qshoot settings-desktop-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=desktop"
qshoot settings-shortcuts-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=shortcuts"
qshoot settings-about-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=about"
qshoot profile-1440-dark profile dark 1440 900
qshoot dialog-create-1440-dark create dark 1440 900
qshoot dialog-edit-1440-dark edit dark 1440 900
qshoot dialog-import-1440-dark dialog:importtracks dark 1440 900
qshoot dialog-add-1440-dark add dark 1440 900
qshoot dialog-share-1440-dark share dark 1440 900
qshoot dialog-blend-1440-dark blend dark 1440 900
qshoot dialog-stats-1440-dark stats dark 1440 900
qshoot dialog-report-1440-dark report dark 1440 900
qshoot dialog-confirm-1440-dark confirm dark 1440 900
qshoot menu-1440-dark home dark 1440 900 "SPLINE_MENU=1"
qshoot toast-1440-dark home dark 1440 900 "SPLINE_TOAST=1"
qshoot home-loading-1440-dark home dark 1440 900 "SPLINE_STATE=loading"
qshoot home-play-loading-1440-dark home dark 1440 900 "SPLINE_STATE=play-loading"
qshoot fullscreen-play-loading-1440-dark fullscreen dark 1440 900 "SPLINE_STATE=play-loading"
qshoot home-error-1440-dark home dark 1440 900 "SPLINE_STATE=error"
qshoot home-empty-1440-dark home dark 1440 900 "SPLINE_STATE=empty"
qshoot library-loading-1440-dark library dark 1440 900 "SPLINE_STATE=loading"
qshoot library-empty-1440-dark library dark 1440 900 "SPLINE_STATE=empty"
qshoot library-error-1440-dark library dark 1440 900 "SPLINE_STATE=error"
qshoot playlist-loading-1440-dark playlist dark 1440 900 "SPLINE_STATE=loading"
qshoot playlist-error-1440-dark playlist dark 1440 900 "SPLINE_STATE=error"
qshoot artist-1440-light artist light 1440 900
qshoot playlist-1440-light playlist light 1440 900
qshoot show-1440-light show light 1440 900
qshoot audiobook-1440-light audiobook light 1440 900
qshoot search-shows-1440-light search light 1440 900 "SPLINE_QUERY=signal SPLINE_SEARCH_FILTER=shows"
qshoot library-shows-1440-light library light 1440 900 "SPLINE_LIBRARY_TAB=shows"
qshoot library-audiobooks-1440-light library light 1440 900 "SPLINE_LIBRARY_TAB=audiobooks"
qshoot local-scan-1440-light local light 1440 900 "SPLINE_LOCAL_FOLDER=${LOCAL_DIR}"
qshoot dialog-edit-1440-light edit light 1440 900
qshoot dialog-import-1440-light dialog:importtracks light 1440 900
qshoot settings-desktop-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=desktop"
qshoot settings-diagnostics-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=diagnostics"
qshoot settings-playback-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=playback"
qshoot miniplayer-1440-dark miniplayer dark 1440 900 "SPLINE_WINDOW_SIZE=900x600 SPLINE_MINI_POS=0,0"

# Dark 1024x700.
qshoot home-1024-dark home dark 1024 700
qshoot home-play-loading-1024-dark home dark 1024 700 "SPLINE_STATE=play-loading"
qshoot library-1024-dark library dark 1024 700
qshoot playlist-1024-dark playlist dark 1024 700
qshoot album-1024-dark album dark 1024 700
qshoot artist-1024-dark artist dark 1024 700
qshoot search-1024-dark search dark 1024 700 "SPLINE_QUERY=neon"
qshoot queue-1024-dark queue dark 1024 700
qshoot fullscreen-1024-dark fullscreen dark 1024 700
qshoot settings-1024-dark settings dark 1024 700 "SPLINE_SETTINGS_TAB=appearance"
qshoot settings-diagnostics-1024-dark settings dark 1024 700 "SPLINE_SETTINGS_TAB=diagnostics"
qshoot home-play-error-1024-dark home dark 1024 700 "SPLINE_PLAY_ERROR=Librespot%20playback%20error:%20audio%20key%20request%20failed:%20AES%20key%20timeout%20after%2010s"
qshoot show-1024-dark show dark 1024 700
qshoot audiobook-1024-dark audiobook dark 1024 700
qshoot search-shows-1024-dark search dark 1024 700 "SPLINE_QUERY=signal SPLINE_SEARCH_FILTER=shows"
qshoot library-shows-1024-dark library dark 1024 700 "SPLINE_LIBRARY_TAB=shows"
qshoot profile-1024-dark profile dark 1024 700

# Light 1440x900.
qshoot home-1440-light home light 1440 900
qshoot home-play-loading-1440-light home light 1440 900 "SPLINE_STATE=play-loading"
qshoot library-1440-light library light 1440 900
qshoot search-1440-light search light 1440 900 "SPLINE_QUERY=neon"
qshoot queue-1440-light queue light 1440 900
qshoot fullscreen-1440-light fullscreen light 1440 900
qshoot settings-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=appearance"
qshoot profile-1440-light profile light 1440 900

# Additional coverage: history, tooltip, instrumental, library list, about dialog,
# settings search states, 1024 overlays, and GPU effects ON.
qshoot search-history-1440-dark search dark 1440 900 "SPLINE_QUERY="
qshoot tooltip-1440-dark tooltip dark 1440 900
qshoot fullscreen-inst-1440-dark fullscreen-inst dark 1440 900
qshoot library-list-1440-dark library dark 1440 900 "SPLINE_LIBRARY_VIEW=list"
qshoot dialog-aboutartist-1440-dark dialog:aboutartist dark 1440 900
qshoot settings-search-empty-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_QUERY=zzzzzz"
qshoot settings-search-account-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_QUERY=profile"
qshoot dialog-create-1024-dark create dark 1024 700
qshoot menu-1024-dark home dark 1024 700 "SPLINE_MENU=1"
qshoot toast-1024-dark home dark 1024 700 "SPLINE_TOAST=1"
qshoot fullscreen-inst-1024-dark fullscreen-inst dark 1024 700
qshoot search-history-1024-dark search dark 1024 700 "SPLINE_QUERY="
qshoot home-ribbons-1440-dark home dark 1440 900 "SPLINE_EFFECTS=1"
qshoot fullscreen-veil-1440-dark fullscreen dark 1440 900 "SPLINE_EFFECTS=1"
qshoot home-ribbons-1024-dark home dark 1024 700 "SPLINE_EFFECTS=1"
qshoot fullscreen-veil-1024-dark fullscreen dark 1024 700 "SPLINE_EFFECTS=1"
qshoot home-ribbons-1440-light home light 1440 900 "SPLINE_EFFECTS=1"

# Real backend, no token: the signed-out gate must show without panic.
rm -f /tmp/spline-empty-store.json
qshoot gate-real-1440-dark home dark 1440 900 "SPLINE_BACKEND=real SPLINE_SPOTIFY_STORE=/tmp/spline-empty-store.json"

# Light 1024x700.
qshoot home-1024-light home light 1024 700
qshoot playlist-1024-light playlist light 1024 700
qshoot search-1024-light search light 1024 700 "SPLINE_QUERY=neon"
qshoot fullscreen-1024-light fullscreen light 1024 700
qshoot settings-1024-light settings light 1024 700 "SPLINE_SETTINGS_TAB=appearance"

wait

# Strand s17: browse, radio, recommendations, related artists, credits, users,
# profiles, advanced account, friend activity, Now Playing panel, Blend,
# storage/offline and fade in/out.
qshoot browse-1440-dark browse dark 1440 900
qshoot browse-page-1440-dark new-releases dark 1440 900
qshoot radio-1440-dark radio dark 1440 900
qshoot playlist-recommended-1440-dark playlist dark 1440 900 "SPLINE_COLLECTION_SCROLL=140"
qshoot artist-related-1440-dark artist dark 1440 900 "SPLINE_ARTIST_SCROLL=610"
qshoot dialog-credits-1440-dark credits dark 1440 900
qshoot search-users-1440-dark search dark 1440 900 "SPLINE_QUERY=maya SPLINE_SEARCH_FILTER=users"
qshoot user-profile-1440-dark user:maya dark 1440 900
qshoot settings-account-advanced-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=account SPLINE_SETTINGS_SCROLL=95"
qshoot friends-1440-dark friends dark 1440 900
qshoot nowplaying-1440-dark nowplaying dark 1440 900
qshoot nowplaying-scroll-1440-dark nowplaying dark 1440 900 "SPLINE_SIDE_SCROLL=520"
qshoot dialog-blend-joined-1440-dark blend dark 1440 900 "SPLINE_BLEND_JOINED=1"
qshoot settings-playback-crossfade-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=240"
qshoot settings-storage-1440-dark settings dark 1440 900 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=850"

qshoot browse-1440-light browse light 1440 900
qshoot browse-page-1440-light new-releases light 1440 900
qshoot radio-1440-light radio light 1440 900
qshoot playlist-recommended-1440-light playlist light 1440 900 "SPLINE_COLLECTION_SCROLL=140"
qshoot artist-related-1440-light artist light 1440 900 "SPLINE_ARTIST_SCROLL=610"
qshoot dialog-credits-1440-light credits light 1440 900
qshoot search-users-1440-light search light 1440 900 "SPLINE_QUERY=maya SPLINE_SEARCH_FILTER=users"
qshoot user-profile-1440-light user:maya light 1440 900
qshoot settings-account-advanced-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=account SPLINE_SETTINGS_SCROLL=95"
qshoot friends-1440-light friends light 1440 900
qshoot nowplaying-1440-light nowplaying light 1440 900
qshoot dialog-blend-1440-light blend light 1440 900
qshoot settings-playback-crossfade-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=240"
qshoot settings-storage-1440-light settings light 1440 900 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=850"

qshoot browse-1024-dark browse dark 1024 700
qshoot browse-page-1024-dark new-releases dark 1024 700
qshoot playlist-recommended-1024-dark playlist dark 1024 700 "SPLINE_COLLECTION_SCROLL=280"
qshoot artist-related-1024-dark artist dark 1024 700 "SPLINE_ARTIST_SCROLL=520"
qshoot dialog-credits-1024-dark credits dark 1024 700
qshoot search-users-1024-dark search dark 1024 700 "SPLINE_QUERY=maya SPLINE_SEARCH_FILTER=users"
qshoot user-profile-1024-dark user:maya dark 1024 700
qshoot settings-account-advanced-1024-dark settings dark 1024 700 "SPLINE_SETTINGS_TAB=account SPLINE_SETTINGS_SCROLL=190"
qshoot friends-1024-dark friends dark 1024 700
qshoot nowplaying-1024-dark nowplaying dark 1024 700
qshoot dialog-blend-1024-dark blend dark 1024 700
qshoot settings-playback-crossfade-1024-dark settings dark 1024 700 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=240"
qshoot settings-storage-1024-dark settings dark 1024 700 "SPLINE_SETTINGS_TAB=playback SPLINE_SETTINGS_SCROLL=925"
wait
