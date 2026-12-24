# Android build notes (UNVERIFIED)

Android support is optional and has not been verified: this machine has no
Android SDK/NDK or `cargo-apk`. The desktop workspace is the supported target
for now.

## Prerequisites

- Android SDK with platform tools and build-tools
- Android NDK (r26 or newer)
- Rust targets: `aarch64-linux-android`, `armv7-linux-androideabi`,
  `x86_64-linux-android`
- `cargo-apk` (`cargo install cargo-apk`) or `xbuild`
- Environment: `ANDROID_HOME`, `ANDROID_NDK_HOME` (or `NDK_HOME`)

## Cargo metadata

`crates/spline-app/Cargo.toml` includes `[package.metadata.android]` with
package id `vip.ennio.spline`, app name `Spline`, and minimum SDK 24. eframe
provides the `android-game-activity` / `android-native-activity` features;
enable one of them when building for Android (for example add them to the
`android` feature in `spline-app/Cargo.toml`).

## Script

```
export ANDROID_HOME=/path/to/android-sdk
export ANDROID_NDK_HOME=/path/to/android-ndk
bash scripts/android-build.sh
```

The script checks the environment and toolchain, then runs
`cargo apk build -p spline-app --release` (or prints the exact steps when a
prerequisite is missing). Treat its output as unverified until run on a
machine with the Android toolchain.

## CI

`.github/workflows/release.yml` includes an optional `android` job gated by the
repository variable `ENABLE_ANDROID=true`. It is marked `continue-on-error`.
