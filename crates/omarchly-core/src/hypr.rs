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
    pub monitor: i64,
}

fn pair(v: &Value) -> (i32, i32) {
    (v[0].as_i64().unwrap_or(0) as i32, v[1].as_i64().unwrap_or(0) as i32)
}

/// Finds this process's overlay window in `hyprctl -j clients`: the one
/// titled like the overlay, or else the process's first window.
pub fn find_client(clients_json: &str, pid: u32) -> Option<Client> {
    let v: Value = serde_json::from_str(clients_json).ok()?;
    let mine: Vec<&Value> = v.as_array()?.iter().filter(|c| c["pid"].as_i64() == Some(pid as i64)).collect();
    let pick = mine.iter().find(|c| c["title"].as_str() == Some(crate::WINDOW_TITLE)).or(mine.first());
    pick.map(|c| Client {
        address: c["address"].as_str().unwrap_or("").to_string(),
        pid: c["pid"].as_i64().unwrap_or(0),
        at: pair(&c["at"]),
        size: pair(&c["size"]),
        monitor: c["monitor"].as_i64().unwrap_or(-1),
    })
}

/// Every window this process has (the overlay and the dashboard).
pub fn find_clients(clients_json: &str, pid: u32) -> Vec<Client> {
    let Ok(v) = serde_json::from_str::<Value>(clients_json) else { return Vec::new() };
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter(|c| c["pid"].as_i64() == Some(pid as i64))
        .map(|c| Client {
            address: c["address"].as_str().unwrap_or("").to_string(),
            pid: c["pid"].as_i64().unwrap_or(0),
            at: pair(&c["at"]),
            size: pair(&c["size"]),
            monitor: c["monitor"].as_i64().unwrap_or(-1),
        })
        .filter(|c| !c.address.is_empty())
        .collect()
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

/// A monitor's vertical extent in layout coordinates (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub y: i32,
    pub height: i32,
}

/// The vertical extent of monitor `id` from `hyprctl -j monitors`.
pub fn monitor_span(monitors_json: &str, id: i64) -> Option<Span> {
    let v: Value = serde_json::from_str(monitors_json).ok()?;
    let m = v.as_array()?.iter().find(|m| m["id"].as_i64() == Some(id))?;
    let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
    // Transforms 1, 3, 5 and 7 turn the panel on its side.
    let rotated = m["transform"].as_i64().unwrap_or(0) % 2 == 1;
    let physical = if rotated { m["width"].as_i64()? } else { m["height"].as_i64()? };
    Some(Span { y: m["y"].as_i64().unwrap_or(0) as i32, height: (physical as f64 / scale).round() as i32 })
}

/// The space bars take up along the left and top of a monitor, from
/// `hyprctl -j monitors`. Layer surfaces are placed from inside it.
pub fn bars(monitors_json: &str, name: &str) -> (i32, i32) {
    let v: Value = serde_json::from_str(monitors_json).unwrap_or_default();
    let m = v.as_array().into_iter().flatten().find(|m| m["name"] == name);
    let edge = |i: usize| m.and_then(|m| m["reserved"][i].as_i64()).unwrap_or(0) as i32;
    (edge(0), edge(1))
}

/// Reads `hyprctl cursorpos`: "412, 96".
pub fn parse_pointer(answer: &str) -> Option<(i32, i32)> {
    let (x, y) = answer.trim().split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// The nearest place to `at` that keeps a window `win_w` wide on the screens
/// in `hyprctl -j monitors`: its whole width, and at least its bar. It can
/// still move from one monitor to the next.
pub fn keep_on_screens(monitors_json: &str, at: (i32, i32), win_w: i32) -> (i32, i32) {
    let v: Value = serde_json::from_str(monitors_json).unwrap_or_default();
    let mut edges: Option<(i32, i32, i32, i32)> = None;
    for m in v.as_array().into_iter().flatten() {
        let (Some(mut w), Some(mut h)) = (m["width"].as_f64(), m["height"].as_f64()) else { continue };
        if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
            std::mem::swap(&mut w, &mut h);
        }
        let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
        let (x, y) = (m["x"].as_i64().unwrap_or(0) as i32, m["y"].as_i64().unwrap_or(0) as i32);
        let (right, bottom) = (x + (w / scale).round() as i32, y + (h / scale).round() as i32);
        let e = edges.unwrap_or((x, y, right, bottom));
        edges = Some((e.0.min(x), e.1.min(y), e.2.max(right), e.3.max(bottom)));
    }
    let Some((left, top, right, bottom)) = edges else { return at };
    (at.0.min(right - win_w).max(left), at.1.min(bottom - 40).max(top))
}

/// Where the overlay's top edge belongs after its height changed from
/// `old_h` to `new_h`. Hyprland keeps a floating window's centre when the
/// app resizes it, so a panel opening below the bar pushes the bar up and
/// off the screen. The top edge it had before is `anchor` when the window
/// hasn't been moved since (or Hyprland left it in place); otherwise it is
/// worked back from the re-centred position. The result stays on the
/// window's monitor, bottom edge first, then top.
pub fn top_after_resize(at_y: i32, old_h: i32, new_h: i32, anchor: i32, span: Option<Span>) -> i32 {
    let recentred = at_y + (new_h - old_h) / 2;
    let top = if (at_y - anchor).abs() <= 2 || (recentred - anchor).abs() <= 2 { anchor } else { recentred };
    match span {
        Some(s) => top.min(s.y + s.height - new_h).max(s.y),
        None => top,
    }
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

/// Whether `hyprctl -j plugin list` lists a plugin of this name.
pub fn has_plugin(plugins_json: &str, name: &str) -> bool {
    serde_json::from_str::<Value>(plugins_json)
        .ok()
        .and_then(|v| v.as_array().map(|a| a.iter().any(|p| p.get("name").and_then(Value::as_str) == Some(name))))
        .unwrap_or(false)
}

/// A capture starting or stopping, from Hyprland's event socket:
/// `screencastv2>>1,monitor,HDMI-A-1`. Screenshots send one too, briefly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screencast {
    pub active: bool,
    /// What is captured: "monitor" (the whole screen), "window", ...
    pub kind: String,
    /// The monitor or window.
    pub target: String,
}

impl Screencast {
    /// A copy of the screen as it looks, where Hyprland can only cover a
    /// hidden window with black. Window and workspace captures leave it out.
    pub fn copies_screen(&self) -> bool {
        matches!(self.kind.as_str(), "monitor" | "output" | "region")
    }
}

/// Reads a `screencastv2` event line; anything else is `None`.
pub fn parse_screencast(line: &str) -> Option<Screencast> {
    let data = line.trim().strip_prefix("screencastv2>>")?;
    let mut parts = data.splitn(3, ',');
    let active = match parts.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let kind = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    Some(Screencast { active, kind, target })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_list() {
        let json = r#"[{"name":"hyprbars","author":"Vaxry"},{"name":"omarchly-capture","author":"Omarchly"}]"#;
        assert!(has_plugin(json, "omarchly-capture"));
        assert!(!has_plugin(r#"[{"name":"hyprbars"}]"#, "omarchly-capture"));
        assert!(!has_plugin("no plugins loaded", "omarchly-capture"));
    }

    #[test]
    fn screencast_events() {
        let on = parse_screencast("screencastv2>>1,monitor,HDMI-A-1").unwrap();
        assert!(on.active && on.copies_screen());
        assert_eq!(on.target, "HDMI-A-1");
        let off = parse_screencast("screencastv2>>0,monitor,HDMI-A-1\n").unwrap();
        assert!(!off.active);
        let win = parse_screencast("screencastv2>>1,window,5a1b2c3d").unwrap();
        assert!(win.active && !win.copies_screen());
        // The older event and others are ignored.
        assert_eq!(parse_screencast("screencast>>1,monitor"), None);
        assert_eq!(parse_screencast("activewindow>>foot,~"), None);
        assert_eq!(parse_screencast("screencastv2>>x,monitor,A"), None);
    }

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
        let two = r#"[{"address":"0xd","pid":5,"title":"Omarchly Dashboard","at":[0,0],"size":[1,1]},{"address":"0xo","pid":5,"title":"Omarchly","at":[0,0],"size":[1,1]}]"#;
        assert_eq!(find_client(two, 5).unwrap().address, "0xo");
        assert_eq!(active_address(r#"{"address":"0x5","pid":3}"#).as_deref(), Some("0x5"));
        assert_eq!(active_address("{}"), None);
        let monitors = r#"[{"name":"DP-1","width":3840,"height":2160,"focused":false},{"name":"eDP-1","width":2880,"height":1800,"focused":true}]"#;
        assert_eq!(focused_monitor(monitors).unwrap().name, "eDP-1");
        let m = focused_monitor(monitors).unwrap();
        assert_eq!(m.scale, 1.0);
        assert_eq!(screenshot_scale(3840, 1.0, 1920), Some(0.5));
        assert_eq!(screenshot_scale(2880, 2.0, 1920), Some(1.333));
        assert_eq!(screenshot_scale(1600, 1.0, 1920), None);
        assert_eq!(find_client(clients, 9).unwrap().monitor, -1);
        let two = r#"[{"address":"0x1","pid":7,"title":"Omarchly"},{"address":"0x2","pid":9},{"address":"0x3","pid":7,"title":"Omarchly Dashboard"}]"#;
        let mine: Vec<String> = find_clients(two, 7).into_iter().map(|c| c.address).collect();
        assert_eq!(mine, vec!["0x1", "0x3"]);
        assert!(find_clients("junk", 7).is_empty());
        let mons = r#"[{"id":1,"x":1536,"y":0,"width":1920,"height":1080,"scale":1.25,"transform":0},{"id":2,"y":-900,"width":1080,"height":1920,"scale":1.0,"transform":1}]"#;
        assert_eq!(monitor_span(mons, 1), Some(Span { y: 0, height: 864 }));
        assert_eq!(monitor_span(mons, 2), Some(Span { y: -900, height: 1080 }));
        assert_eq!(monitor_span(mons, 3), None);
    }

    #[test]
    fn knows_how_much_room_bars_take() {
        let two = r#"[{"name":"eDP-2","reserved":[0,26,0,0]},{"name":"HDMI-A-1","reserved":[40,0,0,30]}]"#;
        assert_eq!(bars(two, "eDP-2"), (0, 26));
        assert_eq!(bars(two, "HDMI-A-1"), (40, 0));
        assert_eq!(bars(two, "DP-9"), (0, 0));
        assert_eq!(bars("", "eDP-2"), (0, 0));
    }

    #[test]
    fn reads_where_the_pointer_is() {
        assert_eq!(parse_pointer("412, 96"), Some((412, 96)));
        assert_eq!(parse_pointer("-1080, 20\n"), Some((-1080, 20)));
        assert_eq!(parse_pointer("unknown request"), None);
    }

    #[test]
    fn moving_the_overlay_stops_at_the_edge_of_the_screens() {
        let two = r#"[{"id":0,"x":0,"y":0,"width":1920,"height":1080,"scale":1.25,"transform":0},{"id":1,"x":1536,"y":0,"width":1920,"height":1080,"scale":1.25,"transform":0}]"#;
        assert_eq!(keep_on_screens(two, (438, 266), 660), (438, 266));
        assert_eq!(keep_on_screens(two, (-20, -14), 660), (0, 0));
        // On to the second monitor, and no further than its far edge.
        assert_eq!(keep_on_screens(two, (1200, 26), 660), (1200, 26));
        assert_eq!(keep_on_screens(two, (2440, 900), 660), (3072 - 660, 864 - 40));
        let upright = r#"[{"id":2,"x":-1080,"y":-900,"width":1920,"height":1080,"scale":1.0,"transform":1}]"#;
        assert_eq!(keep_on_screens(upright, (-2000, 5000), 660), (-1080, 1920 - 900 - 40));
        // Wider than the screen: its left side stays.
        assert_eq!(keep_on_screens(upright, (0, 0), 2000), (-1080, 0));
        assert_eq!(keep_on_screens("", (-20, 5), 660), (-20, 5));
    }

    #[test]
    fn keeps_the_top_edge_when_resized() {
        let span = Some(Span { y: 0, height: 864 });
        // Settings open: 100 -> 655 tall, Hyprland re-centred it at -135.
        assert_eq!(top_after_resize(-135, 100, 655, 142, span), 142);
        // And closing again: 655 -> 100, re-centred 277 lower.
        assert_eq!(top_after_resize(142 + 277, 655, 100, 142, span), 142);
        // Hyprland left it where it was.
        assert_eq!(top_after_resize(26, 100, 655, 26, span), 26);
        // Moved since the last look (dragged or nudged): worked back from the centre.
        assert_eq!(top_after_resize(-100, 100, 400, 300, span), 50);
        // Too tall to fit below the top: lifted until the bottom is on screen.
        assert_eq!(top_after_resize(400 - 277, 100, 655, 400, span), 864 - 655);
        // Taller than the screen: the top stays visible.
        assert_eq!(top_after_resize(-500, 100, 1000, 26, span), 0);
        // Unknown monitor: no clamping.
        assert_eq!(top_after_resize(-135, 100, 655, 142, None), 142);
    }
}
