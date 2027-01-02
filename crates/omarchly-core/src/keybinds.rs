//! Global shortcuts. Hyprland owns them: `omarchly.lua` reads
//! `~/.config/omarchly/keybinds.conf` (written by the dashboard) and binds
//! each action, falling back to the defaults below.

use std::collections::BTreeMap;

pub struct Binding {
    /// Key in keybinds.conf.
    pub id: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

pub const BINDINGS: &[Binding] = &[
    Binding { id: "toggle", label: "Show or hide Omarchly", default: "SUPER + ALT + backslash" },
    Binding { id: "assist", label: "Assist now (screen and conversation)", default: "SUPER + ALT + A" },
    Binding { id: "ask", label: "Type a question", default: "SUPER + ALT + Q" },
    Binding { id: "voice", label: "Dictate a question (Superwhisper)", default: "SUPER + ALT + V" },
    Binding { id: "listen", label: "Start or stop the session", default: "SUPER + ALT + M" },
    Binding { id: "region", label: "Ask about a screen region", default: "SUPER + ALT + R" },
    Binding { id: "notes", label: "Meeting notes", default: "SUPER + ALT + period" },
    Binding { id: "clear", label: "New session", default: "SUPER + ALT + N" },
    Binding { id: "dashboard", label: "Open the dashboard", default: "SUPER + ALT + D" },
    Binding { id: "palette", label: "Command palette", default: "none" },
    Binding { id: "pause", label: "Pause or resume the session", default: "none" },
    Binding { id: "live", label: "Live answers on or off", default: "none" },
    Binding { id: "detectable", label: "Detectable / undetectable (screenshots and screen share)", default: "none" },
    Binding { id: "clickthrough", label: "Click-through: the mouse goes through the overlay", default: "none" },
    Binding { id: "panic", label: "Panic: hide the overlay and the dashboard at once", default: "none" },
];

/// Shortcuts inside the overlay (not editable; GTK handles them).
pub const OVERLAY_KEYS: &[(&str, &str)] = &[
    ("Ctrl + Enter", "Assist"),
    ("Ctrl + K", "Command palette"),
    ("Ctrl + P", "Pause or resume the session"),
    ("Ctrl + T", "Whole transcript or the last lines"),
    ("Ctrl + R", "New session"),
    ("Ctrl + Shift + \\", "Start or stop the session"),
    ("Ctrl + \\ or Esc", "Hide"),
    ("Ctrl + arrows", "Move the overlay"),
    ("Ctrl + Shift + Up/Down", "Scroll the answer"),
];

pub fn default_for(id: &str) -> Option<&'static str> {
    BINDINGS.iter().find(|b| b.id == id).map(|b| b.default)
}

/// Reads keybinds.conf: `id = SUPER + ALT + A` lines; `none` unbinds.
pub fn parse(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if default_for(k).is_some() && !v.is_empty() {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map
}

/// The effective shortcut for each action.
pub fn effective(saved: &BTreeMap<String, String>) -> Vec<(&'static Binding, String)> {
    BINDINGS.iter().map(|b| (b, saved.get(b.id).cloned().unwrap_or_else(|| b.default.to_string()))).collect()
}

pub fn render(map: &BTreeMap<String, String>) -> String {
    let mut s = String::from(
        "# Omarchly global shortcuts, read by ~/.config/hypr/omarchly.lua.\n# Edit in the dashboard (Settings > Keybinds) or here, then run `hyprctl reload`.\n# Use \"none\" to turn one off.\n",
    );
    for b in BINDINGS {
        if let Some(v) = map.get(b.id) {
            s.push_str(&format!("{} = {}\n", b.id, v));
        }
    }
    s
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub super_: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// A key press as Hyprland writes it: "SUPER + ALT + A". `key` is the GDK
/// key name ("a", "backslash", "F5"). Modifier keys alone, and plain keys
/// with no modifier, give None.
pub fn combo(mods: Mods, key: &str) -> Option<String> {
    let lower = key.to_ascii_lowercase();
    let modifier_names = ["super_l", "super_r", "control_l", "control_r", "alt_l", "alt_r", "shift_l", "shift_r", "meta_l", "meta_r", "iso_level3_shift", "hyper_l", "hyper_r"];
    if key.is_empty() || modifier_names.contains(&lower.as_str()) {
        return None;
    }
    if !(mods.super_ || mods.ctrl || mods.alt) && !lower.starts_with('f') {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if mods.super_ {
        parts.push("SUPER".into());
    }
    if mods.ctrl {
        parts.push("CTRL".into());
    }
    if mods.alt {
        parts.push("ALT".into());
    }
    if mods.shift {
        parts.push("SHIFT".into());
    }
    let key = if key.chars().count() == 1 { key.to_ascii_uppercase() } else { key.to_string() };
    parts.push(key);
    Some(parts.join(" + "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_render_and_effective() {
        let map = parse("# comment\nassist = SUPER + SHIFT + A\nbogus = X\nnotes = none\nask =\n");
        assert_eq!(map.len(), 2);
        let eff = effective(&map);
        assert_eq!(eff.iter().find(|(b, _)| b.id == "assist").unwrap().1, "SUPER + SHIFT + A");
        assert_eq!(eff.iter().find(|(b, _)| b.id == "ask").unwrap().1, "SUPER + ALT + Q");
        let text = render(&map);
        assert!(text.contains("assist = SUPER + SHIFT + A\nnotes = none\n"));
        assert_eq!(parse(&text), map);
    }

    #[test]
    fn key_presses_to_hyprland() {
        let sa = Mods { super_: true, alt: true, ..Default::default() };
        assert_eq!(combo(sa, "a").as_deref(), Some("SUPER + ALT + A"));
        assert_eq!(combo(sa, "backslash").as_deref(), Some("SUPER + ALT + backslash"));
        assert_eq!(combo(Mods { ctrl: true, shift: true, ..Default::default() }, "period").as_deref(), Some("CTRL + SHIFT + period"));
        assert_eq!(combo(sa, "Super_L"), None);
        assert_eq!(combo(Mods::default(), "a"), None);
        assert_eq!(combo(Mods::default(), "F9").as_deref(), Some("F9"));
    }
}
