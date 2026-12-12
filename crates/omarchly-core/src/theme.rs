//! Omarchy theme colors (`colors.toml`) and the overlay's GTK CSS.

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

/// The overlay stylesheet for a palette.
pub fn css(p: &Palette, ui: &UiConfig) -> String {
    let opacity = ui.opacity.clamp(0.3, 1.0);
    let font_size = ui.font_size.clamp(7.0, 24.0);
    format!(
        r#"
window.omarchly-window {{ background: transparent; box-shadow: none; }}
.omarchly-panel {{
  background-color: {bg};
  color: {fg};
  border: 1px solid {border};
  border-radius: 14px;
  padding: 8px 10px;
  font-size: {font_size}pt;
}}
.omarchly-panel label {{ color: {fg}; }}
.bar {{ min-height: 30px; }}
.brand {{ font-weight: 800; color: {accent}; margin-right: 6px; }}
.status {{ font-family: monospace; color: {muted}; margin-right: 4px; }}
.status.live {{ color: {red}; }}
.status.busy {{ color: {yellow}; }}
.bar button, .models button, .answer-header button, .settings button, .ask button, .chip button {{
  min-height: 24px; padding: 1px 9px; border-radius: 8px;
  background: {btn}; color: {fg}; border: none; box-shadow: none; text-shadow: none;
}}
.bar button:hover, .models button:hover, .answer-header button:hover, .settings button:hover, .ask button:hover, .chip button:hover {{ background: {btn_hover}; }}
.bar button.active, .models button.active {{ background: {active}; color: {bright}; }}
.models {{ margin-top: 3px; }}
.models .slot {{ color: {muted}; font-size: 0.9em; }}
.chip {{ background: {btn}; border-radius: 4px; padding: 1px 2px 1px 6px; }}
.chip .uploaded {{ color: {accent}; }}
.chips {{ margin-top: 4px; }}
.omarchly-panel.drop {{ border-color: {accent}; box-shadow: inset 0 0 0 2px {accent}; }}
.bar button.icon {{ padding: 1px 7px; }}
dropdown button {{ min-height: 24px; padding: 1px 6px; }}
.transcript {{ margin-top: 6px; padding-top: 4px; border-top: 1px solid {line}; }}
.transcript label {{ color: {muted}; }}
.transcript label.them {{ color: {fg}; }}
.transcript .speaker {{ font-weight: 700; }}
.answer {{ margin-top: 6px; padding-top: 6px; border-top: 1px solid {line}; }}
.answer-title {{ font-weight: 700; color: {accent}; }}
.answer-meta {{ color: {muted}; font-size: 0.9em; }}
.md-h1 {{ font-size: 1.35em; font-weight: 800; }}
.md-h2 {{ font-size: 1.2em; font-weight: 800; }}
.md-h3, .md-h4 {{ font-size: 1.05em; font-weight: 700; }}
.md-quote {{ border-left: 3px solid {accent}; padding-left: 8px; color: {muted}; }}
.md-code {{ background-color: {code_bg}; border-radius: 8px; padding: 4px 8px 6px 8px; }}
.md-code-lang {{ color: {muted}; font-size: 0.85em; }}
.md-code .code {{ font-family: monospace; color: {bright}; }}
.md-code button {{ min-height: 18px; padding: 0 6px; font-size: 0.85em; background: {btn}; border: none; box-shadow: none; }}
.md-table {{ border: 1px solid {line}; border-radius: 6px; padding: 4px; }}
.md-table label {{ padding: 2px 6px; }}
.md-table label.head {{ font-weight: 700; }}
.notice {{ color: {yellow}; font-style: italic; }}
.error {{ color: {red}; }}
entry {{ background: {btn}; color: {bright}; border: 1px solid {line}; border-radius: 8px; min-height: 28px; box-shadow: none; }}
entry:focus-within {{ border-color: {accent}; }}
.settings {{ margin-top: 6px; padding-top: 6px; border-top: 1px solid {line}; }}
.settings .section {{ font-weight: 700; color: {accent}; margin-top: 4px; }}
.settings .hint {{ color: {muted}; font-size: 0.9em; }}
scrollbar slider {{ background-color: {line_strong}; min-width: 4px; border-radius: 4px; }}
"#,
        bg = rgba(&p.background, opacity),
        fg = p.foreground,
        bright = p.bright_foreground,
        muted = p.dark_foreground,
        accent = p.accent,
        red = p.red,
        yellow = p.yellow,
        border = rgba(&p.accent, 0.35),
        btn = rgba(&p.foreground, 0.08),
        btn_hover = rgba(&p.accent, 0.25),
        active = rgba(&p.red, 0.35),
        line = rgba(&p.foreground, 0.12),
        line_strong = rgba(&p.foreground, 0.35),
        code_bg = rgba(&p.darker_background, 0.85),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn css_uses_palette_and_opacity() {
        let css = css(&Palette::default(), &UiConfig::default());
        assert!(css.contains("rgba(26, 27, 38, 0.860)"));
        assert!(css.contains("window.omarchly-window"));
    }
}
