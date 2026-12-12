//! Hyprland control: `hyprctl` arguments and JSON parsing.
//!
//! Hyprland with a Lua config (Omarchy 4) takes Lua dispatcher expressions
//! (`hyprctl dispatch 'hl.dsp.focus({ window = "pid:1" })'`); older
//! hyprlang setups take the classic dispatcher names.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Lua,
    Legacy,
}

/// A Lua string literal.
pub fn lua_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn focus_window(syntax: Syntax, selector: &str) -> Vec<String> {
    match syntax {
        Syntax::Lua => vec!["dispatch".into(), format!("hl.dsp.focus({{ window = {} }})", lua_quote(selector))],
        Syntax::Legacy => vec!["dispatch".into(), "focuswindow".into(), selector.into()],
    }
}

/// Moves a floating window to global layout coordinates.
pub fn move_window(syntax: Syntax, selector: &str, x: i32, y: i32) -> Vec<String> {
    match syntax {
        Syntax::Lua => vec![
            "dispatch".into(),
            format!("hl.dsp.window.move({{ window = {}, x = {x}, y = {y}, relative = false }})", lua_quote(selector)),
        ],
        Syntax::Legacy => vec!["dispatch".into(), "movewindowpixel".into(), format!("exact {x} {y},{selector}")],
    }
}

/// Sets a dynamic window property such as `no_screen_share`.
pub fn set_prop(syntax: Syntax, selector: &str, prop: &str, value: bool) -> Vec<String> {
    let v = if value { "1" } else { "0" };
    match syntax {
        Syntax::Lua => vec![
            "dispatch".into(),
            format!("hl.dsp.window.set_prop({{ window = {}, prop = {}, value = {} }})", lua_quote(selector), lua_quote(prop), lua_quote(v)),
        ],
        Syntax::Legacy => {
            let legacy = prop.replace('_', "");
            vec!["dispatch".into(), "setprop".into(), format!("{selector} {legacy} {v}")]
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub address: String,
    pub pid: i64,
    pub at: (i32, i32),
    pub size: (i32, i32),
}

fn pair(v: &Value) -> (i32, i32) {
    (v[0].as_i64().unwrap_or(0) as i32, v[1].as_i64().unwrap_or(0) as i32)
}

/// Finds this process's window in `hyprctl -j clients`.
pub fn find_client(clients_json: &str, pid: u32) -> Option<Client> {
    let v: Value = serde_json::from_str(clients_json).ok()?;
    v.as_array()?.iter().find(|c| c["pid"].as_i64() == Some(pid as i64)).map(|c| Client {
        address: c["address"].as_str().unwrap_or("").to_string(),
        pid: c["pid"].as_i64().unwrap_or(0),
        at: pair(&c["at"]),
        size: pair(&c["size"]),
    })
}

/// The address of the focused window from `hyprctl -j activewindow`.
pub fn active_address(activewindow_json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(activewindow_json).ok()?;
    v["address"].as_str().filter(|a| !a.is_empty()).map(str::to_string)
}

pub fn active_pid(activewindow_json: &str) -> Option<i64> {
    let v: Value = serde_json::from_str(activewindow_json).ok()?;
    v["pid"].as_i64()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub name: String,
    /// Physical pixels.
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// The focused monitor from `hyprctl -j monitors`.
pub fn focused_monitor(monitors_json: &str) -> Option<Monitor> {
    let v: Value = serde_json::from_str(monitors_json).ok()?;
    let list = v.as_array()?;
    let m = list.iter().find(|m| m["focused"].as_bool() == Some(true)).or_else(|| list.first())?;
    Some(Monitor {
        name: m["name"].as_str()?.to_string(),
        width: m["width"].as_u64().unwrap_or(1920) as u32,
        height: m["height"].as_u64().unwrap_or(1080) as u32,
        scale: m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0),
    })
}

/// The `grim -s` factor that keeps a monitor screenshot at most `max_width`
/// pixels wide. grim scales logical pixels (physical / monitor scale), so a
/// 2880 px panel at 2x is 1440 logical pixels. `None` keeps grim's default.
pub fn screenshot_scale(physical_width: u32, monitor_scale: f64, max_width: u32) -> Option<f64> {
    if max_width == 0 || physical_width <= max_width {
        return None;
    }
    let logical = physical_width as f64 / monitor_scale.max(0.1);
    Some((max_width as f64 / logical * 1000.0).floor() / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_and_legacy_dispatch() {
        assert_eq!(focus_window(Syntax::Lua, "pid:42"), vec!["dispatch", "hl.dsp.focus({ window = \"pid:42\" })"]);
        assert_eq!(focus_window(Syntax::Legacy, "pid:42"), vec!["dispatch", "focuswindow", "pid:42"]);
        assert_eq!(
            move_window(Syntax::Lua, "address:0xab", 10, -5)[1],
            "hl.dsp.window.move({ window = \"address:0xab\", x = 10, y = -5, relative = false })"
        );
        assert_eq!(move_window(Syntax::Legacy, "pid:1", 1, 2)[2], "exact 1 2,pid:1");
        assert_eq!(
            set_prop(Syntax::Lua, "pid:1", "no_screen_share", false)[1],
            "hl.dsp.window.set_prop({ window = \"pid:1\", prop = \"no_screen_share\", value = \"0\" })"
        );
        assert_eq!(set_prop(Syntax::Legacy, "pid:1", "no_screen_share", true)[2], "pid:1 noscreenshare 1");
        assert_eq!(lua_quote("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn parses_clients_and_monitors() {
        let clients = r#"[{"address":"0x1","pid":7,"at":[10,20],"size":[300,40]},{"address":"0x2","pid":9,"at":[0,0],"size":[1,1]}]"#;
        let c = find_client(clients, 9).unwrap();
        assert_eq!(c.address, "0x2");
        assert_eq!(find_client(clients, 7).unwrap().at, (10, 20));
        assert!(find_client(clients, 8).is_none());
        assert_eq!(active_address(r#"{"address":"0x5","pid":3}"#).as_deref(), Some("0x5"));
        assert_eq!(active_address("{}"), None);
        let monitors = r#"[{"name":"DP-1","width":3840,"height":2160,"focused":false},{"name":"eDP-1","width":2880,"height":1800,"focused":true}]"#;
        assert_eq!(focused_monitor(monitors).unwrap().name, "eDP-1");
        let m = focused_monitor(monitors).unwrap();
        assert_eq!(m.scale, 1.0);
        assert_eq!(screenshot_scale(3840, 1.0, 1920), Some(0.5));
        assert_eq!(screenshot_scale(2880, 2.0, 1920), Some(1.333));
        assert_eq!(screenshot_scale(1600, 1.0, 1920), None);
    }
}
