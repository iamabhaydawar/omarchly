//! Omarchy's look, applied to the overlay as GTK CSS.
//!
//! Colors come from the theme's `colors.toml`. The rest follows what
//! Omarchy's own shell follows: `shell.toml` for the type scale and the
//! control states, and Hyprland's `decoration:rounding` for corners, so the
//! overlay sits next to the bar, the launcher and the notifications as one
//! of them.

use crate::config::UiConfig;

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub background: String,
    pub darker_background: String,
    pub lighter_background: String,
    pub foreground: String,
    pub dark_foreground: String,
    pub bright_foreground: String,
    pub accent: String,
    pub selection: String,
    pub red: String,
    pub green: String,
    pub yellow: String,
}

impl Default for Palette {
    /// Tokyo Night, Omarchy's default theme.
    fn default() -> Self {
        Palette {
            dark: true,
            background: "#1a1b26".into(),
            darker_background: "#0e0e14".into(),
            lighter_background: "#24283b".into(),
            foreground: "#a9b1d6".into(),
            dark_foreground: "#565f89".into(),
            bright_foreground: "#c0caf5".into(),
            accent: "#7aa2f7".into(),
            selection: "#292e42".into(),
            red: "#f7768e".into(),
            green: "#9ece6a".into(),
            yellow: "#e0af68".into(),
        }
    }
}

/// What Omarchy's shell reads from `shell.toml` and Hyprland, with the
/// shell's own defaults. Alphas are 0..1 over the foreground color.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    /// `[font] base-size`, in pixels: the root of the type scale.
    pub base_size: f64,
    /// Hyprland's `decoration:rounding`; 0 on Omarchy's default.
    pub radius: i32,
    pub normal_fill: f64,
    pub normal_border: f64,
    pub normal_border_width: i32,
    pub hover_fill: f64,
    pub hover_border: f64,
    pub selected_fill: f64,
    pub pressed_fill: f64,
    pub selection_fill: f64,
    /// `[popups] border-width`: the accent frame around cards.
    pub popup_border_width: i32,
}

impl Default for Shell {
    fn default() -> Self {
        Shell {
            base_size: 12.0,
            radius: 0,
            normal_fill: 0.04,
            normal_border: 0.4,
            normal_border_width: 1,
            hover_fill: 0.08,
            hover_border: 0.25,
            selected_fill: 0.18,
            pressed_fill: 0.22,
            selection_fill: 0.35,
            popup_border_width: 2,
        }
    }
}

impl Shell {
    /// Layers one `shell.toml` over these values: the theme's first, then
    /// the user's `~/.config/omarchy/shell.toml`. Keys it doesn't know,
    /// and values that aren't numbers, are left alone.
    pub fn apply_shell_toml(&mut self, text: &str) {
        let Ok(table) = toml::from_str::<toml::Table>(text) else { return };
        let num = |section: &str, key: &str| table.get(section).and_then(|s| s.get(key)).and_then(toml_number);
        if let Some(v) = num("font", "base-size") {
            self.base_size = v.max(1.0);
        }
        let alpha = |v: f64| v.clamp(0.0, 1.0);
        if let Some(v) = num("controls", "normal-fill-alpha") {
            self.normal_fill = alpha(v);
        }
        if let Some(v) = num("controls", "normal-border-alpha") {
            self.normal_border = alpha(v);
        }
        if let Some(v) = num("controls", "normal-border-width") {
            self.normal_border_width = v.round().clamp(0.0, 8.0) as i32;
        }
        if let Some(v) = num("controls", "hover-cursor-fill-alpha") {
            self.hover_fill = alpha(v);
        }
        if let Some(v) = num("controls", "hover-cursor-border-alpha") {
            self.hover_border = alpha(v);
        }
        if let Some(v) = num("controls", "selected-fill-alpha") {
            self.selected_fill = alpha(v);
        }
        if let Some(v) = num("controls", "pressed-fill-alpha") {
            self.pressed_fill = alpha(v);
        }
        if let Some(v) = num("controls", "selection-fill-alpha") {
            self.selection_fill = alpha(v);
        }
        if let Some(v) = num("popups", "border-width") {
            self.popup_border_width = v.round().clamp(0.0, 8.0) as i32;
        }
    }

    /// Takes the corner radius from `hyprctl -j getoption decoration:rounding`.
    pub fn apply_rounding_json(&mut self, json: &str) {
        if let Some(n) = serde_json::from_str::<serde_json::Value>(json).ok().and_then(|v| v["int"].as_i64()) {
            self.radius = n.clamp(0, 64) as i32;
        }
    }
}

fn toml_number(v: &toml::Value) -> Option<f64> {
    match v {
        toml::Value::Float(f) => Some(*f),
        toml::Value::Integer(i) => Some(*i as f64),
        _ => None,
    }
}

impl Palette {
    /// A light palette for `theme = "light"`.
    pub fn light() -> Self {
        Palette {
            dark: false,
            background: "#f6f6f9".into(),
            darker_background: "#e9e9ef".into(),
            lighter_background: "#ffffff".into(),
            foreground: "#343b58".into(),
            dark_foreground: "#6c6f85".into(),
            bright_foreground: "#1a1b26".into(),
            accent: "#2e5cb8".into(),
            selection: "#d5dcf0".into(),
            red: "#c0304a".into(),
            green: "#3f7d20".into(),
            yellow: "#946300".into(),
        }
    }
}

/// The palette for a `[ui] theme` value; `omarchy` is the current
/// Omarchy theme when there is one.
pub fn pick(theme: &str, omarchy: Option<Palette>) -> Palette {
    match theme.trim() {
        "light" => Palette::light(),
        "dark" => Palette::default(),
        _ => omarchy.unwrap_or_default(),
    }
}

pub fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.chars().take(6).collect() };
    if h.len() != 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

/// `rgba(r, g, b, a)` for CSS; unknown colors become gray.
pub fn rgba(hex: &str, alpha: f64) -> String {
    let (r, g, b) = parse_hex(hex).unwrap_or((128, 128, 128));
    format!("rgba({r}, {g}, {b}, {:.3})", alpha.clamp(0.0, 1.0))
}

/// Reads an Omarchy `colors.toml`, keeping the defaults for missing keys.
pub fn parse_colors_toml(text: &str) -> Palette {
    let mut p = Palette::default();
    let table: toml::Table = match toml::from_str(text) {
        Ok(t) => t,
        Err(_) => return p,
    };
    let get = |key: &str| table.get(key).and_then(|v| v.as_str()).filter(|s| parse_hex(s).is_some()).map(str::to_string);
    if let Some(mode) = table.get("mode").and_then(|v| v.as_str()) {
        p.dark = mode != "light";
    }
    macro_rules! take {
        ($field:ident, $($key:literal),+) => {
            for key in [$($key),+] {
                if let Some(v) = get(key) {
                    p.$field = v;
                    break;
                }
            }
        };
    }
    take!(background, "background");
    take!(darker_background, "darker_background", "dark_background");
    take!(lighter_background, "lighter_background");
    take!(foreground, "foreground");
    take!(dark_foreground, "dark_foreground", "muted");
    take!(bright_foreground, "bright_foreground", "light_foreground", "foreground");
    take!(accent, "accent", "blue");
    take!(selection, "selection");
    take!(red, "red");
    take!(green, "green");
    take!(yellow, "yellow");
    p
}

/// The overlay stylesheet for a palette and the shell's tokens.
///
/// Type sizes are the shell's scale off `base-size` (caption 0.833, body
/// 1, title 1.167, heading 1.333), spacing grows with it the way the
/// shell's does, and every corner takes Hyprland's rounding, with small
/// pieces capped at 4px as Omarchy's apps do.
pub fn css(p: &Palette, ui: &UiConfig, shell: &Shell) -> String {
    let opacity = ui.opacity.clamp(0.3, 1.0);
    // A font size in the config pins the body size in points; 0 follows
    // Omarchy's text size.
    let base = if ui.font_size > 0.0 { ui.font_size.clamp(7.0, 24.0) * 96.0 / 72.0 } else { shell.base_size.clamp(6.0, 48.0) };
    let px = |mult: f64| (base * mult).round().max(1.0) as i32;
    let (caption, small, body, subtitle, title, heading) = (px(0.833), px(0.917), px(1.0), px(1.083), px(1.167), px(1.333));
    let scale = (base / 12.0).max(1.0 / 12.0);
    let sp = |n: f64| (n * scale).round().max(0.0) as i32;
    let (control_h, pad_x, pad_y, gap, panel_pad) = (sp(28.0), sp(10.0), sp(6.0), sp(8.0), sp(14.0));
    let radius = shell.radius.max(0);
    let small_radius = radius.min(4);
    let border_w = shell.normal_border_width.max(0);
    let frame_w = shell.popup_border_width.max(0);
    format!(
        r#"
window.omarchly-window {{ background: transparent; box-shadow: none; }}
.omarchly-panel {{
  background-color: {bg};
  color: {fg};
  border: {frame_w}px solid {accent};
  border-radius: {radius}px;
  padding: {panel_pad}px;
  font-family: monospace;
  font-size: {body}px;
}}
.omarchly-panel * {{ outline-style: none; outline-width: 0; }}
.omarchly-panel.drop {{ border-style: dashed; }}
.omarchly-panel selection, .omarchly-panel entry selection {{ background-color: {sel_fill}; color: {bright}; }}

.bar {{ min-height: {control_h}px; }}
.mark {{ min-width: {heading}px; min-height: {heading}px; margin-right: {pad_y}px; }}
.brand {{ font-weight: 700; color: {accent}; font-size: {subtitle}px; margin-right: {gap}px; }}
.status {{ color: {muted}; font-size: {small}px; margin-right: {gap}px; }}
.status.live {{ color: {red}; }}
.status.busy {{ color: {yellow}; }}

.omarchly-panel button, .omarchly-panel dropdown > button, .omarchly-panel menubutton > button {{
  min-height: {control_h}px; min-width: 0; padding: 0 {pad_x}px;
  border-radius: {radius}px;
  background-color: {n_fill}; color: {fg};
  border: {border_w}px solid {n_border};
  box-shadow: none; text-shadow: none; -gtk-icon-shadow: none;
  font-weight: 400; font-size: {body}px;
  transition: background-color 120ms ease-out, border-color 120ms ease-out;
}}
.omarchly-panel button:hover, .omarchly-panel dropdown > button:hover, .omarchly-panel menubutton > button:hover {{
  background-color: {h_fill}; border-color: {h_border};
}}
.omarchly-panel button:active, .omarchly-panel dropdown > button:active {{ background-color: {p_fill}; }}
.omarchly-panel button.active, .omarchly-panel button:checked {{
  background-color: {s_fill}; color: {accent}; font-weight: 700; border-color: transparent;
}}
.omarchly-panel button.active:hover, .omarchly-panel button:checked:hover {{ border-color: {h_border}; }}
.omarchly-panel button.icon {{ padding: 0 {icon_pad}px; }}
.omarchly-panel .linked > button:not(:first-child) {{ border-top-left-radius: 0; border-bottom-left-radius: 0; border-left-width: 0; }}
.omarchly-panel .linked > button:not(:last-child) {{ border-top-right-radius: 0; border-bottom-right-radius: 0; }}
.omarchly-panel dropdown > button {{ padding-right: {pad_y}px; }}
.omarchly-panel dropdown > button > box {{ border-spacing: {pad_y}px; }}
.omarchly-panel dropdown arrow {{ color: {muted}; min-width: {small}px; min-height: {small}px; }}
.omarchly-panel menubutton > button > box {{ border-spacing: {pad_y}px; }}
.omarchly-panel menubutton arrow {{ color: {muted}; min-width: {small}px; min-height: {small}px; }}

.models {{ margin-top: {gap}px; }}
.chips {{ margin-top: {gap}px; }}
.chip {{ border: {border_w}px solid {n_border}; border-radius: {small_radius}px; padding: 0 2px 0 {pad_y}px; font-size: {small}px; }}
.chip .uploaded {{ color: {accent}; }}
.chip button.icon {{ min-height: {small_h}px; padding: 0 {pad_y}px; border-color: transparent; background-color: transparent; }}

.notice {{ color: {yellow}; margin-top: {pad_y}px; font-size: {small}px; }}
.error {{ color: {red}; }}

.transcript, .answer, .settings {{ margin-top: {gap}px; padding-top: {gap}px; border-top: 1px solid {line}; }}
.transcript label {{ color: {muted}; font-size: {small}px; }}
.transcript label.them {{ color: {fg}; }}
.answer-title {{ font-weight: 700; color: {accent}; font-size: {title}px; }}
.answer-meta {{ color: {muted}; font-size: {small}px; }}
.ask {{ margin-top: {gap}px; }}

.md-h1 {{ font-size: {heading}px; font-weight: 700; }}
.md-h2 {{ font-size: {title}px; font-weight: 700; }}
.md-h3, .md-h4 {{ font-size: {subtitle}px; font-weight: 700; }}
.md-quote {{ border-left: 2px solid {accent}; padding-left: {pad_x}px; color: {muted}; }}
.md-code {{ background-color: {code_bg}; border: 1px solid {line}; border-radius: {small_radius}px; padding: {pad_y}px {pad_x}px; }}
.md-code-lang {{ color: {muted}; font-size: {caption}px; }}
.md-code .code {{ color: {bright}; font-size: {small}px; }}
.md-code button {{ min-height: {small_h}px; padding: 0 {pad_y}px; font-size: {caption}px; }}
.md-table {{ border: 1px solid {line}; border-radius: {small_radius}px; padding: 2px; }}
.md-table label {{ padding: 2px {pad_y}px; }}
.md-table label.head {{ font-weight: 700; color: {accent}; }}
separator {{ background-color: {line}; min-height: 1px; margin: {pad_y}px 0; }}

entry {{
  background-color: {n_fill}; color: {bright};
  border: {border_w}px solid {n_border}; border-radius: {radius}px;
  min-height: {control_h}px; padding: 0 {pad_x}px;
  caret-color: {accent}; box-shadow: none; font-size: {body}px;
}}
entry:focus-within {{ border-color: {accent}; }}
entry > placeholder, entry placeholder {{ color: {muted}; }}
entry > image {{ color: {muted}; }}

switch {{
  min-height: {switch_h}px; min-width: {switch_w}px;
  background-color: {s_fill}; border: {border_w}px solid {n_border}; border-radius: 999px;
  box-shadow: none; transition: background-color 120ms ease-out;
}}
switch:checked {{ background-color: {accent}; border-color: {accent}; }}
switch > slider {{
  min-width: {knob}px; min-height: {knob}px; margin: 2px;
  background-color: {fg}; border: none; border-radius: 999px; box-shadow: none;
}}
switch:checked > slider {{ background-color: {bg_solid}; }}
switch > image {{ color: transparent; -gtk-icon-size: 0; }}

.settings .section {{ font-weight: 700; color: {accent}; margin-top: {gap}px; }}
.settings .hint {{ color: {muted}; font-size: {small}px; }}

scrollbar, scrollbar > range, scrollbar > range > trough {{ background: transparent; border: none; box-shadow: none; }}
scrollbar > range > trough > slider {{ min-width: 4px; min-height: {control_h}px; margin: 0; background-color: {line_strong}; border: none; border-radius: 999px; }}
scrollbar > range > trough > slider:hover {{ background-color: {fg}; }}

popover {{ background: transparent; }}
popover > contents {{
  background-color: {bg_solid}; color: {fg};
  border: {frame_w}px solid {accent}; border-radius: {radius}px;
  padding: {pad_y}px; box-shadow: none;
  font-family: monospace; font-size: {body}px;
}}
popover > contents button.flat {{ background-color: transparent; border-color: transparent; border-radius: {small_radius}px; }}
popover > contents button.flat:hover {{ background-color: {h_fill}; }}
popover.menu listview > row {{ padding: {pad_y}px {pad_x}px; border-radius: {small_radius}px; color: {fg}; }}
popover.menu listview > row:hover {{ background-color: {h_fill}; }}
popover.menu listview > row:selected {{ background-color: {s_fill}; color: {accent}; font-weight: 700; }}
popover.menu listview > row:selected label {{ color: {accent}; }}
popover.menu entry {{ margin-bottom: {pad_y}px; }}

tooltip, tooltip.background {{
  background-color: {tip_bg}; color: {fg};
  border: 1px solid {fg}; border-radius: {radius}px;
  padding: {pad_y}px {pad_x}px; box-shadow: none;
  font-family: monospace; font-size: {small}px;
}}
tooltip label, tooltip.background label {{ color: {fg}; padding: 0; }}
"#,
        bg = rgba(&p.background, opacity),
        bg_solid = p.background,
        tip_bg = rgba(&p.background, 0.97),
        fg = p.foreground,
        bright = p.bright_foreground,
        muted = p.dark_foreground,
        accent = p.accent,
        red = p.red,
        yellow = p.yellow,
        n_fill = rgba(&p.foreground, shell.normal_fill),
        n_border = rgba(&p.foreground, shell.normal_border),
        h_fill = rgba(&p.foreground, shell.hover_fill),
        h_border = rgba(&p.foreground, shell.hover_border),
        s_fill = rgba(&p.foreground, shell.selected_fill),
        p_fill = rgba(&p.foreground, shell.pressed_fill),
        sel_fill = rgba(&p.accent, shell.selection_fill),
        line = rgba(&p.foreground, 0.12),
        line_strong = rgba(&p.foreground, 0.35),
        code_bg = rgba(&p.darker_background, 0.85),
        icon_pad = (pad_x as f64 * 0.7).round() as i32,
        small_h = sp(20.0),
        switch_h = sp(20.0),
        switch_w = sp(36.0),
        knob = sp(14.0),
    )
}

/// The dashboard window: opaque, roomy, the same colors as the overlay.
pub fn dashboard_css(p: &Palette) -> String {
    format!(
        r#"
window.omarchly-dashboard {{ background-color: {bg}; color: {fg}; }}
.omarchly-dashboard label {{ color: {fg}; }}
.omarchly-dashboard .sidebar {{ background-color: {side}; border-right: 1px solid {line}; padding: 10px 8px; }}
.omarchly-dashboard .sidebar button {{ background: none; border: none; box-shadow: none; padding: 7px 10px; border-radius: 8px; color: {fg}; }}
.omarchly-dashboard .sidebar button:hover {{ background: {hover}; }}
.omarchly-dashboard .sidebar button.selected {{ background: {sel}; color: {bright}; font-weight: 700; }}
.omarchly-dashboard .side-title {{ color: {muted}; font-size: 0.85em; font-weight: 700; margin: 12px 10px 4px 10px; }}
.omarchly-dashboard .page {{ padding: 22px 30px; }}
.omarchly-dashboard .hero {{ background-color: {side}; border-bottom: 1px solid {line}; padding: 20px 30px; }}
.omarchly-dashboard .app-title {{ font-size: 1.7em; font-weight: 300; color: {bright}; }}
.omarchly-dashboard .page-title {{ font-size: 1.35em; font-weight: 800; color: {bright}; }}
.omarchly-dashboard .section-title {{ font-weight: 800; color: {bright}; margin-top: 14px; }}
.omarchly-dashboard .muted, .omarchly-dashboard label.muted {{ color: {muted}; }}
.omarchly-dashboard .small {{ font-size: 0.9em; }}
.omarchly-dashboard .day {{ color: {muted}; font-weight: 700; font-size: 0.9em; margin-top: 16px; margin-bottom: 4px; }}
.omarchly-dashboard .card {{ background-color: {card}; border: 1px solid {line}; border-radius: 12px; padding: 12px 14px; }}
.omarchly-dashboard .setting {{ background-color: {card}; border: 1px solid {line}; border-radius: 12px; padding: 10px 14px; }}
.omarchly-dashboard .setting-icon {{ background-color: {hover}; border-radius: 10px; min-width: 40px; min-height: 40px; font-size: 1.2em; }}
.omarchly-dashboard .setting-title {{ font-weight: 700; color: {bright}; }}
.omarchly-dashboard button.session-row {{ background: none; border: none; box-shadow: none; border-radius: 10px; padding: 9px 12px; }}
.omarchly-dashboard button.session-row:hover {{ background: {hover}; }}
.omarchly-dashboard .row-title {{ font-weight: 700; color: {bright}; }}
.omarchly-dashboard .badge {{ background-color: {hover}; border-radius: 8px; padding: 1px 8px; font-family: monospace; font-weight: 700; color: {bright}; }}
.omarchly-dashboard button {{ border-radius: 9px; }}
.omarchly-dashboard button.primary {{ background: {accent}; color: {on_accent}; font-weight: 700; padding: 8px 22px; border: none; box-shadow: 0 2px 12px {glow}; }}
.omarchly-dashboard button.primary label {{ color: {on_accent}; }}
.omarchly-dashboard button.primary.live {{ background: {red}; box-shadow: 0 2px 12px {red_glow}; }}
.omarchly-dashboard button.danger, .omarchly-dashboard button.danger label {{ color: {red}; }}
.omarchly-dashboard button.pill {{ border-radius: 999px; padding: 4px 12px; }}
.omarchly-dashboard .live-dot {{ color: {red}; }}
.omarchly-dashboard .ok {{ color: {green}; }}
.omarchly-dashboard .warn {{ color: {yellow}; }}
.omarchly-dashboard .error {{ color: {red}; }}
.omarchly-dashboard .mono {{ font-family: monospace; }}
.omarchly-dashboard textview, .omarchly-dashboard textview text {{ background-color: {input}; color: {bright}; }}
.omarchly-dashboard .editor {{ border: 1px solid {line}; border-radius: 10px; padding: 8px; background-color: {input}; }}
.omarchly-dashboard .keycap {{ font-family: monospace; background-color: {hover}; border: 1px solid {line}; border-radius: 6px; padding: 2px 8px; color: {bright}; }}
.omarchly-dashboard levelbar block.filled {{ background-color: {green}; }}
.omarchly-dashboard .news {{ background-color: {news_bg}; color: {green}; border-radius: 8px; padding: 3px 10px; }}
"#,
        bg = p.background,
        side = p.darker_background,
        card = p.lighter_background,
        input = rgba(&p.darker_background, 0.7),
        fg = p.foreground,
        bright = p.bright_foreground,
        muted = p.dark_foreground,
        accent = p.accent,
        on_accent = if p.dark { p.darker_background.clone() } else { "#ffffff".to_string() },
        glow = rgba(&p.accent, 0.35),
        red = p.red,
        red_glow = rgba(&p.red, 0.35),
        green = p.green,
        yellow = p.yellow,
        line = rgba(&p.foreground, 0.12),
        hover = rgba(&p.foreground, 0.08),
        sel = rgba(&p.accent, 0.22),
        news_bg = rgba(&p.green, 0.14),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_choice_and_dashboard_css() {
        assert!(!pick("light", None).dark);
        assert_eq!(pick("dark", Some(Palette::light())), Palette::default());
        assert_eq!(pick("omarchy", Some(Palette::light())), Palette::light());
        assert_eq!(pick("omarchy", None), Palette::default());
        let css = dashboard_css(&Palette::light());
        assert!(css.contains("window.omarchly-dashboard { background-color: #f6f6f9;"));
        assert!(css.contains("color: #ffffff; font-weight: 700"));
    }

    const TOKYO: &str = include_str!("../tests/fixtures/colors.toml");

    #[test]
    fn parses_omarchy_palette() {
        let p = parse_colors_toml(TOKYO);
        assert!(p.dark);
        assert_eq!(p.background, "#1a1b26");
        assert_eq!(p.accent, "#7aa2f7");
        assert_eq!(p.darker_background, "#0e0e14");
    }

    #[test]
    fn light_theme_and_fallbacks() {
        let p = parse_colors_toml("mode = \"light\"\nbackground = \"#ffffff\"\nforeground = \"not-a-color\"\nblue = \"#0000ff\"\n");
        assert!(!p.dark);
        assert_eq!(p.background, "#ffffff");
        assert_eq!(p.foreground, Palette::default().foreground);
        assert_eq!(p.accent, "#0000ff");
        assert_eq!(parse_colors_toml("not toml ["), Palette::default());
    }

    #[test]
    fn hex_and_rgba() {
        assert_eq!(parse_hex("#fff"), Some((255, 255, 255)));
        assert_eq!(parse_hex("1a1b26"), Some((26, 27, 38)));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(rgba("#1a1b26", 0.5), "rgba(26, 27, 38, 0.500)");
    }

    #[test]
    fn shell_toml_layers_over_defaults() {
        let mut s = Shell::default();
        s.apply_shell_toml("[font]\nbase-size = 14\n[controls]\nnormal-border-alpha = 0.6\nnormal-border-width = 2\n[popups]\nborder-width = 3\n");
        assert_eq!(s.base_size, 14.0);
        assert_eq!(s.normal_border, 0.6);
        assert_eq!(s.normal_border_width, 2);
        assert_eq!(s.popup_border_width, 3);
        assert_eq!(s.hover_fill, Shell::default().hover_fill);
        // The user's file only overrides what it sets.
        s.apply_shell_toml("[font]\nbase-size = 16\n");
        assert_eq!(s.base_size, 16.0);
        assert_eq!(s.normal_border_width, 2);
        // Junk changes nothing.
        s.apply_shell_toml("not toml [");
        s.apply_shell_toml("[font]\nbase-size = \"big\"\n");
        assert_eq!(s.base_size, 16.0);
    }

    #[test]
    fn rounding_from_hyprctl() {
        let mut s = Shell::default();
        s.apply_rounding_json(r#"{"option":"decoration:rounding","int":8,"set":true}"#);
        assert_eq!(s.radius, 8);
        s.apply_rounding_json("garbage");
        assert_eq!(s.radius, 8);
    }

    #[test]
    fn css_uses_palette_shell_and_opacity() {
        let out = css(&Palette::default(), &UiConfig::default(), &Shell::default());
        assert!(out.contains("rgba(26, 27, 38, 0.960)"));
        assert!(out.contains("window.omarchly-window"));
        // Omarchy's defaults: 12px monospace, sharp corners, a 2px accent frame.
        assert!(out.contains("font-family: monospace"));
        assert!(out.contains("font-size: 12px"));
        assert!(out.contains("border: 2px solid #7aa2f7"));
        assert!(out.contains("border-radius: 0px"));
        // A pinned font size in points wins over the shell's base size.
        let pinned = UiConfig { font_size: 12.0, ..UiConfig::default() };
        assert!(css(&Palette::default(), &pinned, &Shell::default()).contains("font-size: 16px"));
        // Rounded windows round the overlay too.
        let round = Shell { radius: 10, ..Shell::default() };
        assert!(css(&Palette::default(), &UiConfig::default(), &round).contains("border-radius: 10px"));
    }
}
