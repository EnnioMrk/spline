#!/bin/sh
# Spline installer for macOS and Linux.
# Usage: curl -fsSL https://spline.ennio.vip/install.sh | sh
#        sh install.sh [--uninstall]
set -eu

DOWNLOAD_URL="${SPLINE_DOWNLOAD_URL:-https://spline.ennio.vip/download/spline.zip}"
SPICETIFY_INSTALL_URL="https://raw.githubusercontent.com/spicetify/cli/main/install.sh"
THEME_NAME="spline"
EXT_NAME="spline.js"
TMP_DIR=""

say() {
  printf '%s\n' "$*"
}

fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Spline installer for macOS and Linux.

Usage:
  curl -fsSL https://spline.ennio.vip/install.sh | sh
  sh install.sh --uninstall

Options:
  --uninstall   Remove the Spline theme, extension file, and extension entry.
  -h, --help    Show this help.

The installer installs the official Spicetify CLI when it is missing and runs
'spicetify spotify-updates block' after Spotify is closed. Uninstall leaves
Spotify automatic updates unchanged.

Environment:
  SPICETIFY_CONFIG_DIR  Override the Spicetify config folder.
  SPLINE_DOWNLOAD_URL   Override the spline.zip download URL.
EOF
}

cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

trap cleanup EXIT HUP INT TERM

find_spicetify() {
  if [ -n "${HOME:-}" ] && [ -x "$HOME/.spicetify/spicetify" ]; then
    PATH="$HOME/.spicetify:$PATH"
    export PATH
    return 0
  fi
  if command -v spicetify >/dev/null 2>&1; then
    return 0
  fi
  return 1
}

install_spicetify_cli() {
  if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
    fail "curl or wget is required to install the Spicetify CLI."
  fi
  say "Spicetify CLI was not found. Installing Spicetify..."
  if command -v curl >/dev/null 2>&1; then
    if command -v setsid >/dev/null 2>&1; then
      setsid sh -c "curl -fsSL '$SPICETIFY_INSTALL_URL' | sh" </dev/null || true
    else
      sh -c "curl -fsSL '$SPICETIFY_INSTALL_URL' | sh" </dev/null || true
    fi
  else
    if command -v setsid >/dev/null 2>&1; then
      setsid sh -c "wget -qO- '$SPICETIFY_INSTALL_URL' | sh" </dev/null || true
    else
      sh -c "wget -qO- '$SPICETIFY_INSTALL_URL' | sh" </dev/null || true
    fi
  fi
  if ! find_spicetify; then
    fail "Spicetify CLI installation failed. Install it manually, then run this installer again: curl -fsSL $SPICETIFY_INSTALL_URL | sh"
  fi
  say "Spicetify CLI is ready: $(command -v spicetify)"
}

ensure_spicetify() {
  if find_spicetify; then
    return 0
  fi
  install_spicetify_cli
}

MODE="install"
for arg in "$@"; do
  case "$arg" in
    --uninstall) MODE="uninstall" ;;
    -h|--help) usage; exit 0 ;;
    *) fail "Unknown option: $arg. Run with --help for usage." ;;
  esac
done

if [ "$MODE" = "install" ]; then
  ensure_spicetify
elif ! find_spicetify; then
  say "Warning: Spicetify CLI was not found. Files will be removed, but config entries cannot be updated."
fi

find_config_dir() {
  if [ -n "${SPICETIFY_CONFIG_DIR:-}" ]; then
    printf '%s\n' "$SPICETIFY_CONFIG_DIR"
    return 0
  fi
  # Use -c (config file path). Do not use "config-dir": that command opens
  # the user's file manager (Explorer/Finder/xdg-open).
  if out=$(spicetify -c 2>/dev/null) && [ -n "$out" ]; then
    file=$(printf '%s\n' "$out" | tail -n 1 | tr -d '\r')
    case "$file" in
      *config-xpui.ini)
        dir=${file%config-xpui.ini}
        dir=${dir%/}
        dir=${dir%\\}
        ;;
      *)
        dir=$(dirname -- "$file" 2>/dev/null || true)
        ;;
    esac
    if [ -n "$dir" ] && [ "$dir" != "." ]; then
      printf '%s\n' "$dir"
      return 0
    fi
  fi
  if [ -n "${HOME:-}" ]; then
    printf '%s\n' "$HOME/.config/spicetify"
    return 0
  fi
  return 1
}

CONFIG_DIR=$(find_config_dir) || fail "Could not find the Spicetify config folder. Set SPICETIFY_CONFIG_DIR."
[ -n "$CONFIG_DIR" ] || fail "Could not find the Spicetify config folder. Set SPICETIFY_CONFIG_DIR."

THEMES_DIR="$CONFIG_DIR/Themes"
THEME_DIR="$THEMES_DIR/$THEME_NAME"
EXTENSIONS_DIR="$CONFIG_DIR/Extensions"
EXTENSION_FILE="$EXTENSIONS_DIR/$EXT_NAME"


close_spotify() {
  # Close Spotify so Spicetify can patch the client cleanly.
  if command -v pgrep >/dev/null 2>&1 && command -v pkill >/dev/null 2>&1; then
    if pgrep -x Spotify >/dev/null 2>&1 || pgrep -x spotify >/dev/null 2>&1; then
      say "Closing Spotify..."
      pkill -x Spotify 2>/dev/null || true
      pkill -x spotify 2>/dev/null || true
      i=0
      while [ "$i" -lt 20 ]; do
        if ! pgrep -x Spotify >/dev/null 2>&1 && ! pgrep -x spotify >/dev/null 2>&1; then
          return 0
        fi
        sleep 0.5
        i=$((i + 1))
      done
      pkill -9 -x Spotify 2>/dev/null || true
      pkill -9 -x spotify 2>/dev/null || true
      sleep 0.5
    fi
  elif command -v pkill >/dev/null 2>&1; then
    say "Closing Spotify..."
    pkill -x Spotify 2>/dev/null || true
    pkill -x spotify 2>/dev/null || true
    sleep 1
  fi
}

if [ "$MODE" = "uninstall" ]; then
  rm -rf "$THEME_DIR"
  rm -f "$EXTENSION_FILE"
  say "Removed theme: $THEME_DIR"
  say "Removed extension: $EXTENSION_FILE"

  if command -v spicetify >/dev/null 2>&1; then
    if ! spicetify config extensions "$EXT_NAME-"; then
      say "Warning: could not update the Spicetify extensions list."
      say "Run: spicetify config extensions $EXT_NAME-"
    fi

    current_theme=$(spicetify config current_theme 2>/dev/null | tail -n 1 | tr -d '\r' || true)
    if [ "$current_theme" = "$THEME_NAME" ]; then
      if ! spicetify config current_theme default; then
        say "Warning: could not reset current_theme. Run: spicetify config current_theme default"
      fi
    fi
  else
    say "Skipped Spicetify config updates because the Spicetify CLI is not available."
  fi

  say "Spline is uninstalled."
  say "Spotify automatic updates were left unchanged by this uninstall."
  say "Run 'spicetify restore backup apply' with Spotify closed to restore the previous look."
  exit 0
fi

if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
  fail "curl or wget is required to download spline.zip."
fi

TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/spline.XXXXXX") || fail "Could not create a temporary folder."
ZIP_FILE="$TMP_DIR/spline.zip"
EXTRACT_DIR="$TMP_DIR/extracted"
mkdir -p "$EXTRACT_DIR"

say "Downloading spline.zip..."
if command -v curl >/dev/null 2>&1; then
  curl -fsSL -o "$ZIP_FILE" "$DOWNLOAD_URL" || fail "Could not download spline.zip from $DOWNLOAD_URL."
else
  wget -q -O "$ZIP_FILE" "$DOWNLOAD_URL" || fail "Could not download spline.zip from $DOWNLOAD_URL."
fi

if command -v unzip >/dev/null 2>&1; then
  unzip -q -o "$ZIP_FILE" -d "$EXTRACT_DIR" || fail "Could not extract spline.zip."
else
  PYTHON_BIN=""
  if command -v python3 >/dev/null 2>&1; then
    PYTHON_BIN=$(command -v python3)
  elif command -v python >/dev/null 2>&1; then
    PYTHON_BIN=$(command -v python)
  fi
  [ -n "$PYTHON_BIN" ] || fail "unzip or python3 is required to extract spline.zip."
  "$PYTHON_BIN" - "$ZIP_FILE" "$EXTRACT_DIR" <<'PY' || fail "Could not extract spline.zip."
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as archive:
    archive.extractall(sys.argv[2])
PY
fi

[ -f "$EXTRACT_DIR/theme/color.ini" ] || fail "The archive is missing theme/color.ini."
[ -f "$EXTRACT_DIR/theme/user.css" ] || fail "The archive is missing theme/user.css."
[ -f "$EXTRACT_DIR/extensions/$EXT_NAME" ] || fail "The archive is missing extensions/$EXT_NAME."

mkdir -p "$THEMES_DIR" "$EXTENSIONS_DIR"
rm -rf "$THEME_DIR"
mkdir -p "$THEME_DIR"
cp "$EXTRACT_DIR/theme/color.ini" "$THEME_DIR/color.ini"
cp "$EXTRACT_DIR/theme/user.css" "$THEME_DIR/user.css"
cp "$EXTRACT_DIR/extensions/$EXT_NAME" "$EXTENSION_FILE"
say "Installed theme: $THEME_DIR"
say "Installed extension: $EXTENSION_FILE"

# Spicetify stores the backup in the state folder or the config folder.
has_backup() {
  for dir in "$@"; do
    [ -d "$dir" ] || continue
    for file in "$dir"/*.spa; do
      if [ -f "$file" ]; then
        return 0
      fi
    done
  done
  return 1
}

BACKUP_FOUND=0
if [ -n "${SPICETIFY_STATE:-}" ]; then
  if has_backup "$SPICETIFY_STATE/Backup" "$CONFIG_DIR/Backup"; then
    BACKUP_FOUND=1
  fi
else
  STATE_BASE="${XDG_STATE_HOME:-${HOME:-}/.local/state}"
  if has_backup "$STATE_BASE/spicetify/Backup" "$CONFIG_DIR/Backup"; then
    BACKUP_FOUND=1
  fi
fi

close_spotify

block_spotify_updates() {
  os_name=$(uname -s 2>/dev/null || printf 'unknown')
  say "Disabling Spotify automatic updates..."
  if [ "$os_name" = "Linux" ]; then
    spicetify spotify-updates block || true
    say "Linux: disable Spotify automatic updates in the package manager that installed Spotify (for example, hold or mask the Spotify package)."
  else
    if spicetify spotify-updates block; then
      say "Spotify automatic updates are blocked."
    else
      say "Warning: could not disable Spotify automatic updates automatically."
      say "Retry with: spicetify spotify-updates block"
    fi
  fi
}

block_spotify_updates

if [ "$BACKUP_FOUND" -eq 0 ]; then
  say "Creating the Spicetify backup..."
  if ! spicetify backup; then
    fail "spicetify backup failed. Close Spotify and run: spicetify backup apply"
  fi
fi

say "Selecting Spline..."
spicetify config current_theme "$THEME_NAME" || fail "spicetify config current_theme failed."
spicetify config color_scheme Base || fail "spicetify config color_scheme failed."
spicetify config extensions "$EXT_NAME" || fail "spicetify config extensions failed."

say "Applying Spline..."
if ! spicetify apply; then
  cat >&2 <<'EOF'
spicetify apply failed. Close Spotify, then run:
  spicetify apply
If Spotify was updated recently, run:
  spicetify restore backup apply
EOF
  exit 1
fi

say "Done. Spotify is ready."
