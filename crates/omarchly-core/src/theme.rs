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

/// The body text's size in pixels. A font size in the config pins it, in
/// points; 0 follows Omarchy's text size.
pub fn text_px(ui: &UiConfig, shell: &Shell) -> f64 {
    if ui.font_size > 0.0 {
        ui.font_size.clamp(7.0, 24.0) * 96.0 / 72.0
    } else {
        shell.base_size.clamp(6.0, 48.0)
    }
}

/// The overlay stylesheet for a palette and the shell's tokens.
///
/// GTK's Adwaita paints controls with `background-image`, which covers a
/// `background-color`, so every fill here clears the image first.
///
/// Type sizes are the shell's scale off `base-size` (caption 0.833, body
/// 1, title 1.167, heading 1.333), spacing grows with it the way the
/// shell's does, and every corner takes Hyprland's rounding, with small
/// pieces capped at 4px as Omarchy's apps do.
pub fn css(p: &Palette, ui: &UiConfig, shell: &Shell) -> String {
    let opacity = ui.opacity.clamp(0.3, 1.0);
    let base = text_px(ui, shell);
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
window.omarchly-window, window.omarchly-across {{ background: transparent; box-shadow: none; }}
.omarchly-panel {{
  background-image: none; background-color: {bg};
  color: {fg};
  border: {frame_w}px solid {accent};
  border-radius: {radius}px;
  padding: {panel_pad}px;
  font-family: monospace;
  font-size: {body}px;
}}
.omarchly-panel * {{ outline-style: none; outline-width: 0; }}
.omarchly-pill {{
  background-image: none; background-color: {bg}; color: {fg};
  border: {frame_w}px solid {accent};
  border-radius: {radius}px;
  padding: {pad_y}px;
  margin-bottom: {gap}px;
  font-family: monospace; font-size: {body}px;
}}
.omarchly-pill * {{ outline-style: none; outline-width: 0; }}
.omarchly-pill button {{
  min-height: {control_h}px; min-width: 0; padding: 0 {pad_x}px;
  border-radius: {radius}px;
  background-image: none; background-color: {n_fill}; color: {fg};
  border: {border_w}px solid {n_border};
  box-shadow: none; text-shadow: none; font-size: {body}px;
  transition: background-color 120ms ease-out, border-color 120ms ease-out;
}}
.omarchly-pill button:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-pill button:active {{ background-image: none; background-color: {p_fill}; }}
.omarchly-pill button.logo {{ padding: 0 {pad_y}px; background-color: transparent; border-color: transparent; }}
.omarchly-pill button.logo:hover {{ background-color: {h_fill}; }}
.omarchly-pill .mark {{ min-width: {heading}px; min-height: {heading}px; margin: 0; }}
.omarchly-pill button.session {{ padding: 0 {icon_pad}px; }}
.omarchly-pill button.pill-icon {{ padding: 0 {icon_pad}px; }}
.omarchly-pill button.session.live {{ color: {red}; border-color: {red}; }}
/* Undetectable: a second, glowing accent lining inside the frame, as on
   Cluely, so you can tell at a glance that nobody else sees the overlay. */
.undetectable .omarchly-panel, .undetectable .omarchly-pill {{
  box-shadow: inset 0 0 0 {lining_gap}px {bg_solid}, inset 0 0 0 {lining_w}px {accent_soft}, inset 0 0 {glow}px {accent_glow};
}}
.omarchly-pill .stealth-badge {{
  color: {accent}; font-weight: 700; font-size: {small}px;
  padding: 0 {pad_y}px; margin: 0 {pad_y}px;
  border: 1px solid {accent_soft}; border-radius: {radius}px;
}}
.omarchly-panel.drop {{ border-style: dashed; }}
.omarchly-panel selection, .omarchly-panel entry selection {{ background-image: none; background-color: {sel_fill}; color: {bright}; }}

.bar {{ min-height: {control_h}px; }}
.mark {{ min-width: {heading}px; min-height: {heading}px; margin-right: {pad_y}px; }}
.brand {{ font-weight: 700; color: {accent}; font-size: {subtitle}px; margin-right: {gap}px; }}
.status {{ color: {muted}; font-size: {small}px; margin-right: {gap}px; }}
.status.live {{ color: {red}; }}
.status.busy {{ color: {yellow}; }}

.omarchly-panel button, .omarchly-panel dropdown > button, .omarchly-panel menubutton > button {{
  min-height: {control_h}px; min-width: 0; padding: 0 {pad_x}px;
  border-radius: {radius}px;
  background-image: none; background-color: {n_fill}; color: {fg};
  border: {border_w}px solid {n_border};
  box-shadow: none; text-shadow: none; -gtk-icon-shadow: none;
  font-weight: 400; font-size: {body}px;
  transition: background-color 120ms ease-out, border-color 120ms ease-out;
}}
.omarchly-panel button:hover, .omarchly-panel dropdown > button:hover, .omarchly-panel menubutton > button:hover {{
  background-image: none; background-color: {h_fill}; border-color: {h_border};
}}
.omarchly-panel button:active, .omarchly-panel dropdown > button:active {{ background-image: none; background-color: {p_fill}; }}
.omarchly-panel button.active, .omarchly-panel button:checked {{
  background-image: none; background-color: {s_fill}; color: {accent}; font-weight: 700; border-color: transparent;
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
.chip button.icon {{ min-height: {small_h}px; padding: 0 {pad_y}px; border-color: transparent; background-image: none; background-color: transparent; }}

.notice {{ color: {yellow}; margin-top: {pad_y}px; font-size: {small}px; }}
.error {{ color: {red}; }}

.transcript, .answer, .settings {{ margin-top: {gap}px; padding-top: {gap}px; border-top: 1px solid {line}; }}
.transcript label {{ color: {muted}; font-size: {small}px; }}
.transcript label.them {{ color: {fg}; }}
.transcript label.question {{ font-size: {body}px; }}
.transcript label.answer-title {{ color: {accent}; font-size: {title}px; }}
.palette {{ margin-bottom: {gap}px; padding-bottom: {gap}px; border-bottom: 1px solid {line}; }}
.palette list.palette-list {{ background-image: none; background-color: transparent; }}
.palette list.palette-list > row {{ padding: {pad_y}px {pad_x}px; border-radius: {small_radius}px; color: {fg}; background-image: none; background-color: transparent; }}
.palette list.palette-list > row:hover {{ background-image: none; background-color: {h_fill}; }}
.palette list.palette-list > row:selected {{ background-image: none; background-color: {s_fill}; color: {accent}; }}
.palette .palette-hint {{ color: {muted}; font-size: {small}px; }}
.idle {{ margin-bottom: {gap}px; padding: {pad_x}px; border: 1px solid {yellow}; border-radius: {radius}px; }}
.idle .idle-title {{ font-weight: 700; color: {yellow}; }}
.answer-title {{ font-weight: 700; color: {accent}; font-size: {title}px; }}
.answer-meta {{ color: {muted}; font-size: {small}px; }}
.answer .turn {{ padding-bottom: {gap}px; margin-bottom: {gap}px; border-bottom: 1px solid {line}; }}
.answer .turn-question {{ font-weight: 700; color: {accent}; }}
.answer button.more {{ color: {muted}; font-size: {small}px; }}
.answer .shot picture {{ border: 1px solid {line}; }}
.answer .shot label {{ color: {muted}; font-size: {small}px; }}
.ask {{
  margin-top: {gap}px; padding: {pad_y}px;
  background-image: none; background-color: {n_fill};
  border: {border_w}px solid {n_border}; border-radius: {radius}px;
}}
.ask:focus-within {{ border-color: {accent}; }}
.ask entry.ask-entry {{ background-image: none; background-color: transparent; border: none; box-shadow: none; min-height: {control_h}px; padding: 0 {pad_y}px; }}
.omarchly-panel .actions button.action {{ background-image: none; background-color: transparent; border-color: transparent; padding: 0 {pad_y}px; }}
.omarchly-panel .actions button.action:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-panel .actions .action-icon {{ color: {accent}; }}
.omarchly-panel .actions .action-sep {{ color: {muted}; }}
.omarchly-panel button.smart {{ font-weight: 700; }}
.omarchly-panel button.smart.active {{ background-image: none; background-color: {accent}; border-color: {accent}; color: {bg_solid}; }}
.omarchly-panel button.send {{ background-image: none; background-color: {accent}; border-color: {accent}; color: {bg_solid}; padding: 0 {icon_pad}px; }}
.omarchly-panel button.send:hover {{ background-image: none; background-color: {accent}; border-color: {fg}; }}
.omarchly-pill .pill-status {{ margin: 0 {pad_y}px; }}

.md-h1 {{ font-size: {heading}px; font-weight: 700; }}
.md-h2 {{ font-size: {title}px; font-weight: 700; }}
.md-h3, .md-h4 {{ font-size: {subtitle}px; font-weight: 700; }}
.md-quote {{ border-left: 2px solid {accent}; padding-left: {pad_x}px; color: {muted}; }}
.md-code {{ background-image: none; background-color: {code_bg}; border: 1px solid {line}; border-radius: {small_radius}px; padding: {pad_y}px {pad_x}px; }}
.md-code-lang {{ color: {muted}; font-size: {caption}px; }}
.md-links button {{ padding: 0 6px; min-height: 0; }}
.md-code .code {{ color: {bright}; font-size: {small}px; }}
.md-code button {{ min-height: {small_h}px; padding: 0 {pad_y}px; font-size: {caption}px; }}
.md-table {{ border: 1px solid {line}; border-radius: {small_radius}px; padding: 2px; }}
.md-table label {{ padding: 2px {pad_y}px; }}
.md-table label.head {{ font-weight: 700; color: {accent}; }}
separator {{ background-image: none; background-color: {line}; min-height: 1px; margin: {pad_y}px 0; }}

entry {{
  background-image: none; background-color: {n_fill}; color: {bright};
  border: {border_w}px solid {n_border}; border-radius: {radius}px;
  min-height: {control_h}px; padding: 0 {pad_x}px;
  caret-color: {accent}; box-shadow: none; font-size: {body}px;
}}
entry:focus-within {{ border-color: {accent}; }}
entry > placeholder, entry placeholder {{ color: {muted}; }}
entry > image {{ color: {muted}; }}

switch {{
  min-height: {switch_h}px; min-width: {switch_w}px;
  background-image: none; background-color: {s_fill}; border: {border_w}px solid {n_border}; border-radius: 999px;
  box-shadow: none; transition: background-color 120ms ease-out;
}}
switch:checked {{ background-image: none; background-color: {accent}; border-color: {accent}; }}
switch > slider {{
  min-width: {knob}px; min-height: {knob}px; margin: 2px;
  background-image: none; background-color: {fg}; border: none; border-radius: 999px; box-shadow: none;
}}
switch:checked > slider {{ background-image: none; background-color: {bg_solid}; }}
switch > image {{ color: transparent; -gtk-icon-size: 1px; }}

.settings .section {{ font-weight: 700; color: {accent}; margin-top: {gap}px; }}
.settings .hint {{ color: {muted}; font-size: {small}px; }}

scrollbar, scrollbar > range, scrollbar > range > trough {{ background: transparent; border: none; box-shadow: none; }}
scrollbar > range > trough > slider {{ min-width: 4px; min-height: {control_h}px; margin: 0; background-image: none; background-color: {line_strong}; border: none; border-radius: 999px; }}
scrollbar > range > trough > slider:hover {{ background-image: none; background-color: {fg}; }}

popover {{ background: transparent; }}
popover > contents {{
  background-image: none; background-color: {bg_solid}; color: {fg};
  border: {frame_w}px solid {accent}; border-radius: {radius}px;
  padding: {pad_y}px; box-shadow: none;
  font-family: monospace; font-size: {body}px;
}}
popover > contents button.flat {{ background-image: none; background-color: transparent; border-color: transparent; border-radius: {small_radius}px; }}
popover > contents button.flat:hover {{ background-image: none; background-color: {h_fill}; }}
popover listview {{ background: transparent; }}
popover.menu listview > row {{ padding: {pad_y}px {pad_x}px; border-radius: {small_radius}px; color: {fg}; }}
popover.menu listview > row:hover {{ background-image: none; background-color: {h_fill}; }}
popover.menu listview > row:selected {{ background-image: none; background-color: {s_fill}; color: {accent}; font-weight: 700; }}
popover.menu listview > row:selected label {{ color: {accent}; }}
popover.menu entry {{ margin-bottom: {pad_y}px; }}
.model-picker {{ min-width: 30em; }}
.model-picker list.model-list {{ background-image: none; background-color: transparent; }}
.model-picker list.model-list > row {{ padding: {pad_y}px {pad_x}px; border-radius: {small_radius}px; color: {fg}; background-image: none; background-color: transparent; }}
.model-picker list.model-list > row:hover {{ background-image: none; background-color: {h_fill}; }}
.model-picker list.model-list > row:selected {{ background-image: none; background-color: {s_fill}; }}
.model-picker list.model-list > row:selected label {{ color: {accent}; }}
.model-picker label.current {{ font-weight: 700; }}
.model-picker label.muted {{ color: {muted}; }}
.model-picker label.small {{ font-size: {small}px; }}
.model-picker .providers button {{ padding: 0 {pad_x}px; min-height: 0; font-size: {small}px; color: {muted}; border: 1px solid transparent; }}
.model-picker .providers button.connected {{ color: {fg}; }}
.model-picker .providers button.unconfigured {{ color: {muted}; }}
.model-picker .providers button.disconnected {{ color: {red}; }}
.model-picker .providers button.active {{ color: {accent}; border-color: {accent}; font-weight: 700; }}
.model-picker list.model-list > row.setup label {{ color: {muted}; font-style: italic; }}
.model-picker list.model-list > row.setup:selected label {{ color: {accent}; }}

tooltip, tooltip.background {{
  background-image: none; background-color: {tip_bg}; color: {fg};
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
        lining_gap = sp(3.0),
        lining_w = sp(3.0) + 1,
        glow = sp(16.0),
        accent_soft = rgba(&p.accent, 0.7),
        accent_glow = rgba(&p.accent, 0.35),
        small_h = sp(20.0),
        switch_h = sp(20.0),
        switch_w = sp(36.0),
        knob = sp(14.0),
    )
}

/// The dashboard's stylesheet: the same Omarchy look as the overlay (the
/// shell's type scale off `base-size`, monospace, Hyprland's rounding, the
/// control states from `shell.toml`), laid out as a normal window. The
/// selected page reads like a selected row in Omarchy's launcher.
pub fn dashboard_css(p: &Palette, shell: &Shell) -> String {
    let base = shell.base_size.clamp(6.0, 48.0);
    let px = |mult: f64| (base * mult).round().max(1.0) as i32;
    let (caption, small, body, subtitle, title, heading, display) = (px(0.833), px(0.917), px(1.0), px(1.083), px(1.167), px(1.333), px(2.0));
    let scale = (base / 12.0).max(1.0 / 12.0);
    let sp = |n: f64| (n * scale).round().max(0.0) as i32;
    let radius = shell.radius.max(0);
    let small_radius = radius.min(4);
    let bw = shell.normal_border_width.max(0);
    format!(
        r#"
window.omarchly-dashboard {{ background-image: none; background-color: {bg}; color: {fg}; font-family: monospace; font-size: {body}px; }}
.omarchly-dashboard * {{ outline-style: none; outline-width: 0; }}

.omarchly-dashboard .sidebar {{ background-image: none; background-color: {side}; border-right: 1px solid {line}; padding: {pad_x}px {pad_y}px; }}
.omarchly-dashboard .sidebar button {{
  background-image: none; background-color: transparent; border: {bw}px solid transparent; box-shadow: none;
  border-radius: {radius}px; min-height: {control_h}px; padding: 0 {pad_x}px;
}}
.omarchly-dashboard .sidebar button:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard .sidebar button.selected {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard .sidebar button.selected label {{ color: {accent}; font-weight: 700; }}
.omarchly-dashboard .icon {{ min-width: {icon_w}px; color: {muted}; }}
.omarchly-dashboard .sidebar button.selected .icon {{ color: {accent}; }}
.omarchly-dashboard .side-title {{ color: {muted}; font-size: {caption}px; font-weight: 700; margin: {gap}px {pad_x}px {xs}px {pad_x}px; }}

.omarchly-dashboard .page {{ padding: {page_y}px {page_x}px; }}
.omarchly-dashboard .hero {{ border-bottom: 1px solid {line}; padding: {page_y}px {page_x}px; }}
.omarchly-dashboard .app-title {{ font-size: {display}px; font-weight: 700; color: {accent}; }}
.omarchly-dashboard .mark {{ min-width: {display}px; min-height: {display}px; }}
.omarchly-dashboard .page-title {{ font-size: {heading}px; font-weight: 700; color: {accent}; }}
.omarchly-dashboard .section-title {{ font-size: {subtitle}px; font-weight: 700; color: {bright}; margin-top: {gap}px; }}
.omarchly-dashboard .muted, .omarchly-dashboard label.muted {{ color: {muted}; }}
.omarchly-dashboard .small {{ font-size: {small}px; }}
.omarchly-dashboard .day {{ color: {muted}; font-weight: 700; font-size: {caption}px; margin-top: {page_y}px; margin-bottom: {xs}px; }}
.omarchly-dashboard .card, .omarchly-dashboard .setting {{
  background-image: none; background-color: {n_fill}; border: 1px solid {line}; border-radius: {radius}px; padding: {pad_y}px {pad_x}px;
}}
.omarchly-dashboard .setting {{ padding: {pad_x}px {pad_x}px; }}
.omarchly-dashboard .setting-icon {{ min-width: {icon_box}px; font-size: {title}px; color: {accent}; }}
.omarchly-dashboard .setting-title {{ font-weight: 700; color: {bright}; }}
.omarchly-dashboard .toast {{ background-image: none; background-color: {bg}; border: {frame}px solid {accent}; border-radius: {radius}px; padding: {pad_y}px {pad_x}px; }}
.omarchly-dashboard .row-title {{ font-weight: 700; color: {bright}; }}
.omarchly-dashboard .badge {{ border: 1px solid {n_border}; border-radius: {small_radius}px; padding: 0 {pad_y}px; font-weight: 700; color: {bright}; }}
.omarchly-dashboard .keycap {{ border: 1px solid {n_border}; border-radius: {small_radius}px; padding: 0 {pad_y}px; color: {bright}; }}
.omarchly-dashboard .news {{ border: 1px solid {green}; border-radius: {small_radius}px; padding: 0 {pad_y}px; color: {green}; }}
.omarchly-dashboard .live-dot {{ color: {red}; }}
.omarchly-dashboard .ok {{ color: {green}; }}
.omarchly-dashboard .warn {{ color: {yellow}; }}
.omarchly-dashboard .error {{ color: {red}; }}

.omarchly-dashboard button, .omarchly-dashboard dropdown > button, .omarchly-dashboard menubutton > button {{
  min-height: {control_h}px; min-width: 0; padding: 0 {pad_x}px; border-radius: {radius}px;
  background-image: none; background-color: {n_fill}; color: {fg}; border: {bw}px solid {n_border};
  box-shadow: none; text-shadow: none; -gtk-icon-shadow: none; font-weight: 400;
  transition: background-color 120ms ease-out, border-color 120ms ease-out;
}}
.omarchly-dashboard button:hover, .omarchly-dashboard dropdown > button:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard button:active {{ background-image: none; background-color: {p_fill}; }}
.omarchly-dashboard button:checked {{ background-image: none; background-color: {s_fill}; color: {accent}; font-weight: 700; }}
.omarchly-dashboard button.flat {{ background-image: none; background-color: transparent; border-color: transparent; }}
.omarchly-dashboard button.flat:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard button.primary {{ background-image: none; background-color: {accent}; border-color: {accent}; color: {on_accent}; font-weight: 700; padding: 0 {page_x}px; }}
.omarchly-dashboard button.primary label {{ color: {on_accent}; }}
.omarchly-dashboard button.primary:hover {{ background-image: none; background-color: {accent_hover}; border-color: {accent_hover}; }}
.omarchly-dashboard button.primary.live {{ background-image: none; background-color: {red}; border-color: {red}; }}
.omarchly-dashboard button.danger, .omarchly-dashboard button.danger label {{ color: {red}; }}
.omarchly-dashboard button.danger:hover {{ border-color: {red}; }}
.omarchly-dashboard button.session-row {{ background-image: none; background-color: transparent; border-color: transparent; padding: {pad_y}px {pad_x}px; }}
.omarchly-dashboard button.session-row:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard .meeting-card {{
  border-left: 3px solid {accent}; border-radius: 0 {small_radius}px {small_radius}px 0;
  background-image: none; background-color: {h_fill};
  padding: {pad_x}px {page_x}px; margin: {xs}px 0 {gap}px 0;
}}
.omarchly-dashboard .meeting-card:hover {{ background-image: none; background-color: {s_fill}; }}
.omarchly-dashboard .meeting-title {{ font-size: {heading}px; font-weight: 700; color: {bright}; }}
.omarchly-dashboard .meeting-title.big {{ font-size: {display}px; }}
.omarchly-dashboard .meeting-brief {{ color: {fg}; }}
.omarchly-dashboard button.join {{ color: {accent}; border-color: {accent}; }}
.omarchly-dashboard .avatar {{
  min-width: 40px; min-height: 40px; border-radius: 999px;
  background-image: none; background-color: {s_fill}; border: 1px solid {n_border};
  color: {bright}; font-weight: 700;
}}
.omarchly-dashboard .prev-title {{ margin-top: {xs}px; }}
.omarchly-dashboard .prev-meeting {{
  background-image: none; background-color: transparent;
  border: 1px solid {n_border}; border-radius: {small_radius}px; padding: {pad_y}px {pad_x}px;
}}
.omarchly-dashboard button.prev-meeting:hover {{ background-image: none; background-color: {h_fill}; border-color: {h_border}; }}
.omarchly-dashboard .account-card {{ padding: {pad_x}px; }}
.omarchly-dashboard .account-icon {{
  min-width: 40px; min-height: 40px; border-radius: {small_radius}px;
  background-image: none; background-color: {s_fill}; font-size: {heading}px;
}}
.omarchly-dashboard .account-glyph {{ color: {accent}; }}
.omarchly-dashboard dropdown arrow, .omarchly-dashboard menubutton arrow {{ color: {muted}; min-width: {small}px; min-height: {small}px; }}

.omarchly-dashboard spinbutton {{
  background-image: none; background-color: {n_fill}; color: {bright}; border: {bw}px solid {n_border}; border-radius: {radius}px;
  min-height: {control_h}px; box-shadow: none;
}}
.omarchly-dashboard spinbutton:focus-within {{ border-color: {accent}; }}
.omarchly-dashboard spinbutton > text {{ padding: 0 {pad_y}px; }}
.omarchly-dashboard spinbutton > button {{ background-image: none; background-color: transparent; border: none; border-radius: 0; min-height: 0; padding: 0 {pad_y}px; color: {muted}; }}
.omarchly-dashboard spinbutton > button:hover {{ background-image: none; background-color: {h_fill}; color: {fg}; }}
.omarchly-dashboard textview, .omarchly-dashboard textview text {{ background-image: none; background-color: transparent; color: {bright}; }}
.omarchly-dashboard .editor {{ background-image: none; background-color: {n_fill}; border: {bw}px solid {n_border}; border-radius: {radius}px; padding: {pad_y}px; }}
.omarchly-dashboard .editor:focus-within {{ border-color: {accent}; }}
.omarchly-dashboard .note-card {{ padding: {pad_y}px {pad_x}px {pad_x}px {pad_x}px; }}
.omarchly-dashboard .note-card:focus-within {{ border-color: {accent}; }}
.omarchly-dashboard entry.note-title {{ background-image: none; background-color: transparent; border: none; box-shadow: none; padding: 0; min-height: 0; font-weight: 700; color: {bright}; }}
.omarchly-dashboard textview.note-text, .omarchly-dashboard textview.note-text text {{ color: {fg}; }}
.omarchly-dashboard button.note-remove {{ min-height: 0; padding: 0 {pad_y}px; color: {muted}; }}
.omarchly-dashboard button.link {{ min-height: 0; padding: 0; color: {muted}; }}
.omarchly-dashboard button.link:hover {{ background-image: none; background-color: transparent; border-color: transparent; color: {fg}; }}
.omarchly-dashboard levelbar trough {{ background-image: none; background-color: {line}; border: none; border-radius: 0; min-height: {xs}px; }}
.omarchly-dashboard levelbar block {{ border: none; border-radius: 0; min-height: {xs}px; }}
.omarchly-dashboard levelbar block.filled {{ background-image: none; background-color: {accent}; }}
.omarchly-dashboard levelbar block.empty {{ background-image: none; background-color: transparent; }}
"#,
        bg = p.background,
        side = p.darker_background,
        fg = p.foreground,
        bright = p.bright_foreground,
        muted = p.dark_foreground,
        accent = p.accent,
        accent_hover = rgba(&p.accent, 0.85),
        on_accent = p.background,
        red = p.red,
        green = p.green,
        yellow = p.yellow,
        line = rgba(&p.foreground, 0.12),
        n_fill = rgba(&p.foreground, shell.normal_fill),
        n_border = rgba(&p.foreground, shell.normal_border),
        h_fill = rgba(&p.foreground, shell.hover_fill),
        h_border = rgba(&p.foreground, shell.hover_border),
        s_fill = rgba(&p.foreground, shell.selected_fill),
        p_fill = rgba(&p.foreground, shell.pressed_fill),
        frame = shell.popup_border_width.max(0),
        control_h = sp(28.0),
        pad_x = sp(10.0),
        pad_y = sp(6.0),
        gap = sp(14.0),
        xs = sp(4.0),
        page_x = sp(24.0),
        page_y = sp(18.0),
        icon_w = px(1.6),
        icon_box = px(2.4),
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
        let css = dashboard_css(&Palette::light(), &Shell::default());
        assert!(css.contains("window.omarchly-dashboard { background-image: none; background-color: #f6f6f9; color:"));
        assert!(!css.contains("; background-color: rgba(") || css.matches("background-image: none; background-color: ").count() == css.matches("background-color: ").count());
        assert!(css.contains("font-family: monospace; font-size: 12px"));
        // Text on the accent is the background color, so it reads on light themes too.
        assert!(css.contains(&format!("color: {}; font-weight: 700; padding", Palette::light().background)));
        let rounded = dashboard_css(&Palette::default(), &Shell { radius: 8, ..Shell::default() });
        assert!(rounded.contains("border-radius: 8px"));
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

