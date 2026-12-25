//! Safe audio output stream setup shared by local files and the integrated
//! Spotify engine.
//!
//! The librespot fork's rodio backend asks cpal for every supported output
//! config and then opens a custom 44.1 kHz stereo stream. cpal 0.16's `macOS`
//! `CoreAudio` path can crash in `supported_output_configs` or when a custom
//! format is rejected. This module opens the stream once with the device's
//! default config and keeps it on the audio thread that owns it. It never
//! probes and drops a stream, and never uses `open_stream_or_fallback`, which
//! calls the risky supported-config scan.

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Device, OutputStream, OutputStreamBuilder};

/// Open the default audio output stream with the device's default config.
///
/// Tries the system default output device first, then other output devices
/// with their own default config. Returns a clear error when no device opens.
pub fn open_default_output() -> Result<OutputStream, String> {
    let host = rodio::cpal::default_host();
    let mut last_error = String::from("no audio output device found");
    if let Some(device) = host.default_output_device() {
        let name = device.name().unwrap_or_else(|_| "default".into());
        match open_device(device) {
            Ok(mut stream) => {
                stream.log_on_drop(false);
                eprintln!("spline: audio: output opened on {name}");
                return Ok(stream);
            }
            Err(err) => {
                eprintln!("spline: audio: output device {name} failed: {err}");
                last_error = format!("default audio output device \"{name}\": {err}");
            }
        }
    }
    let devices = host
        .output_devices()
        .map_err(|err| format!("list audio output devices: {err}"))?;
    for device in devices {
        let name = device.name().unwrap_or_else(|_| "unknown".into());
        match open_device(device) {
            Ok(mut stream) => {
                stream.log_on_drop(false);
                eprintln!("spline: audio: output opened on {name}");
                return Ok(stream);
            }
            Err(err) => {
                eprintln!("spline: audio: output device {name} failed: {err}");
                last_error = format!("audio output device \"{name}\": {err}");
            }
        }
    }
    Err(last_error)
}

fn open_device(device: Device) -> Result<OutputStream, String> {
    let builder = OutputStreamBuilder::from_device(device)
        .map_err(|err| format!("default output config: {err}"))?;
    builder
        .open_stream()
        .map_err(|err| format!("open output stream: {err}"))
}
