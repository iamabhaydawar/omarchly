//! Talking to Hyprland about the overlay window.

use omarchly_core::hypr::{self, Syntax};
use std::process::{Command, Stdio};

pub fn running() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// Omarchy 4 configures Hyprland in Lua; older setups use hyprlang.
pub fn syntax() -> Syntax {
    let lua = dirs::config_dir().map(|d| d.join("hypr/hyprland.lua").exists()).unwrap_or(false);
    if lua {
        Syntax::Lua
    } else {
        Syntax::Legacy
    }
}

/// The overlay window (this process also has the dashboard window).
fn selector() -> String {
    let pid = std::process::id();
    hyprctl_output(&["-j", "clients"])
        .and_then(|j| hypr::find_client(&j, pid))
        .filter(|c| !c.address.is_empty())
        .map(|c| format!("address:{}", c.address))
        .unwrap_or_else(|| format!("pid:{pid}"))
}

/// Runs hyprctl in the background; the overlay never waits on it.
pub fn hyprctl(args: Vec<String>) {
    if !running() {
        return;
    }
    std::thread::spawn(move || {
        let _ = Command::new("hyprctl").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

pub fn hyprctl_output(args: &[&str]) -> Option<String> {
    if !running() {
        return None;
    }
    let out = Command::new("hyprctl").args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Gives the overlay keyboard focus (window rules open it without focus).
pub fn focus_self() {
    hyprctl(hypr::focus_window(syntax(), &selector()));
}

/// Shows or hides every Omarchly window (the overlay and the dashboard)
/// in screenshots, recordings and screen shares. Hidden, Hyprland draws
/// them as black boxes there, the way banking apps are.
pub fn set_hidden_from_capture(hidden: bool) {
    if !running() {
        return;
    }
    std::thread::spawn(move || {
        let Some(json) = hyprctl_output(&["-j", "clients"]) else { return };
        for c in hypr::find_clients(&json, std::process::id()) {
            let args = hypr::set_prop(syntax(), &format!("address:{}", c.address), "no_screen_share", hidden);
            let _ = Command::new("hyprctl").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    });
}

/// The address of the window focused before the overlay took focus, so it
/// can be given back.
pub fn active_window_address() -> Option<String> {
    let json = hyprctl_output(&["-j", "activewindow"])?;
    if hypr::active_pid(&json) == Some(std::process::id() as i64) {
        return None;
    }
    hypr::active_address(&json)
}

pub fn focus_address(address: &str) {
    hyprctl(hypr::focus_window(syntax(), &format!("address:{address}")));
}

/// The overlay's window and the monitor it is on, read now.
pub fn self_geometry() -> Option<(hypr::Client, Option<hypr::Span>)> {
    let clients = hyprctl_output(&["-j", "clients"])?;
    let c = hypr::find_client(&clients, std::process::id())?;
    let span = hyprctl_output(&["-j", "monitors"]).and_then(|m| hypr::monitor_span(&m, c.monitor));
    Some((c, span))
}

/// Moves a window and waits for Hyprland to do it, so the next look at
/// the geometry sees the new position.
pub fn move_now(address: &str, x: i32, y: i32) {
    let args = hypr::move_window(syntax(), &format!("address:{address}"), x, y);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let _ = hyprctl_output(&refs);
}

/// Moves the overlay by (dx, dy) pixels, no further than the edge of the
/// screens. Waits for the move, so a held key's next step starts from the
/// new position.
pub fn nudge(dx: i32, dy: i32) {
    let Some(json) = hyprctl_output(&["-j", "clients"]) else { return };
    if let Some(c) = hypr::find_client(&json, std::process::id()) {
        let monitors = hyprctl_output(&["-j", "monitors"]).unwrap_or_default();
        let (x, y) = hypr::keep_on_screens(&monitors, (c.at.0 + dx, c.at.1 + dy), c.size.0);
        move_now(&c.address, x, y);
    }
}

/// The space bars take up along the left and top of a monitor.
pub fn bars(monitor: &str) -> (i32, i32) {
    hyprctl_output(&["-j", "monitors"]).map(|json| hypr::bars(&json, monitor)).unwrap_or_default()
}

/// Where the mouse pointer is on the whole desktop. Asked over the socket,
/// which is quick enough to do on every frame of a drag.
pub fn pointer() -> Option<(i32, i32)> {
    use std::io::{Read, Write};
    let (runtime, sig) = (std::env::var_os("XDG_RUNTIME_DIR")?, std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?);
    let path = std::path::Path::new(&runtime).join("hypr").join(sig).join(".socket.sock");
    let mut socket = std::os::unix::net::UnixStream::connect(path).ok()?;
    socket.set_read_timeout(Some(std::time::Duration::from_millis(50))).ok()?;
    socket.write_all(b"cursorpos").ok()?;
    let mut answer = String::new();
    socket.read_to_string(&mut answer).ok()?;
    hypr::parse_pointer(&answer)
}

/// Follows Hyprland's event socket and sends every capture starting or
/// stopping (`screencastv2`), on a thread of its own. Reconnects if
/// Hyprland restarts; ends when the receiver goes away.
pub fn watch_screencasts(tx: async_channel::Sender<hypr::Screencast>) {
    use std::io::{BufRead, BufReader};
    let (Some(runtime), Some(sig)) = (std::env::var_os("XDG_RUNTIME_DIR"), std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")) else { return };
    let path = std::path::Path::new(&runtime).join("hypr").join(sig).join(".socket2.sock");
    std::thread::Builder::new()
        .name("omarchly-screencast".into())
        .spawn(move || loop {
            if let Ok(stream) = std::os::unix::net::UnixStream::connect(&path) {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if let Some(event) = hypr::parse_screencast(&line) {
                        if tx.send_blocking(event).is_err() {
                            return;
                        }
                    }
                }
            }
            if tx.is_closed() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
        })
        .ok();
}

/// Whether Omarchly's capture plugin is loaded in Hyprland: then whole-screen
/// captures show what's behind hidden windows instead of black boxes.
pub fn capture_plugin_loaded() -> bool {
    running() && hyprctl_output(&["-j", "plugin", "list"]).map(|j| hypr::has_plugin(&j, CAPTURE_PLUGIN)).unwrap_or(false)
}

pub const CAPTURE_PLUGIN: &str = "omarchly-capture";
