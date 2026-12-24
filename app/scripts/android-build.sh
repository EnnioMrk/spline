#!/usr/bin/env bash
# Optional Android build helper for Spline. UNVERIFIED: needs Android SDK/NDK
# and cargo-apk. See docs/ANDROID.md.
set -euo pipefail

cd "$(dirname "$0")/.."

if [[ -z "${ANDROID_HOME:-}" && -z "${ANDROID_SDK_ROOT:-}" ]]; then
  echo "error: ANDROID_HOME or ANDROID_SDK_ROOT is not set." >&2
  echo "Install the Android SDK/NDK and see docs/ANDROID.md." >&2
  exit 1
fi

NDK="${ANDROID_NDK_HOME:-${NDK_HOME:-}}"
if [[ -z "$NDK" ]]; then
  echo "error: ANDROID_NDK_HOME or NDK_HOME is not set." >&2
  exit 1
fi

if ! command -v cargo-apk >/dev/null 2>&1; then
  echo "error: cargo-apk is not installed. Install it with: cargo install cargo-apk" >&2
  exit 1
fi

for target in aarch64-linux-android armv7-linux-androideabi x86_64-linux-android; do
  if ! rustup target list --installed | grep -qx "$target"; then
    echo "Installing Rust target $target"
    rustup target add "$target"
  fi
done

echo "Building Spline APK (unverified path)..."
cargo apk build -p spline-app --release --target aarch64-linux-android
echo "APK output: target/release/apk/"
