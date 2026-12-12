//! Screenshots with grim (and slurp for a region), as JPEG for Claude.

use base64::Engine;
use omarchly_core::claude::ImageData;
use omarchly_core::config::{CaptureTarget, ScreenConfig};
use omarchly_core::hypr;
use std::time::Duration;
use tokio::process::Command;

async fn run(cmd: &mut Command, what: &str) -> Result<Vec<u8>, String> {
    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| format!("{what} timed out"))?
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("{what} isn't installed (sudo pacman -S grim slurp)")
            } else {
                format!("{what}: {e}")
            }
        })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("{what} failed") } else { format!("{what}: {err}") });
    }
    Ok(out.stdout)
}

/// Captures the focused monitor, every monitor, or a region the user drags.
/// Returns `Ok(None)` when the region selection was cancelled.
pub async fn capture(cfg: &ScreenConfig, region: bool) -> Result<Option<ImageData>, String> {
    let quality = cfg.jpeg_quality.clamp(30, 95).to_string();
    let mut grim = Command::new("grim");
    grim.args(["-t", "jpeg", "-q", &quality]);

    if region {
        let geometry = match run(Command::new("slurp").arg("-d"), "slurp").await {
            Ok(g) => String::from_utf8_lossy(&g).trim().to_string(),
            // slurp exits non-zero when the selection is cancelled with Esc.
            Err(_) => return Ok(None),
        };
        if geometry.is_empty() {
            return Ok(None);
        }
        grim.args(["-g", &geometry]);
    } else if cfg.capture == CaptureTarget::Monitor {
        if let Ok(json) = run(Command::new("hyprctl").args(["-j", "monitors"]), "hyprctl").await {
            if let Some(m) = hypr::focused_monitor(&String::from_utf8_lossy(&json)) {
                if let Some(scale) = hypr::screenshot_scale(m.width, m.scale, cfg.max_width) {
                    grim.args(["-s", &format!("{scale}")]);
                }
                grim.args(["-o", &m.name]);
            }
        }
    }
    grim.arg("-");
    let jpeg = run(&mut grim, "grim").await?;
    if jpeg.is_empty() {
        return Err("grim returned an empty image".into());
    }
    Ok(Some(ImageData { media_type: "image/jpeg".into(), base64: base64::engine::general_purpose::STANDARD.encode(jpeg) }))
}
