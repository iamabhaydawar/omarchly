//! Colors for the code in answers, as Pango markup in the theme's colors.

use crate::markdown::escape;
use crate::theme::{parse_hex, Palette};
use std::str::FromStr;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Longer code keeps one color: it would hold the answer up.
const MAX_CODE: usize = 40_000;
/// A line this long is data, not code.
const MAX_LINE: usize = 2_000;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

fn find(lang: &str) -> Option<&'static SyntaxReference> {
    let lang = lang.trim().to_ascii_lowercase();
    let name = match lang.as_str() {
        "" | "text" | "txt" | "plaintext" | "plain" | "output" | "code" => return None,
        "jsx" => "js",
        "shell" | "console" | "terminal" | "shellsession" | "zsh" => "bash",
        "csharp" => "cs",
        "golang" => "go",
        "postgresql" | "postgres" | "mysql" | "sqlite" | "plsql" | "tsql" => "sql",
        "python3" => "python",
        "objective-c" | "objc" => "m",
        other => other,
    };
    syntaxes().find_syntax_by_token(name)
}

fn color(hex: &str) -> Color {
    let (r, g, b) = parse_hex(hex).unwrap_or((200, 200, 200));
    Color { r, g, b, a: 255 }
}

fn theme(p: &Palette) -> Theme {
    let item = |scopes: &str, hex: &str| ThemeItem {
        scope: ScopeSelectors::from_str(scopes).unwrap_or_default(),
        style: StyleModifier { foreground: Some(color(hex)), ..Default::default() },
    };
    Theme {
        settings: ThemeSettings { foreground: Some(color(&p.bright_foreground)), ..Default::default() },
        scopes: vec![
            item("keyword, storage, entity.name.tag, support.type.property-name", &p.accent),
            item("keyword.operator, punctuation", &p.foreground),
            item("string, markup.inserted", &p.green),
            item("constant.numeric, constant.language, constant.character, constant.other, variable.language", &p.yellow),
            item("entity.name.function, support.function, variable.function, entity.name.type, entity.name.class, support.type, support.class", &p.red),
            item("markup.deleted, invalid", &p.red),
            item("comment", &p.dark_foreground),
        ],
        ..Default::default()
    }
}

/// The code with its colors, or `None` when the language isn't known.
pub fn markup(lang: &str, code: &str, palette: &Palette) -> Option<String> {
    if code.len() > MAX_CODE || code.lines().any(|l| l.len() > MAX_LINE) {
        return None;
    }
    let syntax = find(lang)?;
    let theme = theme(palette);
    let mut lines = HighlightLines::new(syntax, &theme);
    let mut out = String::with_capacity(code.len() * 2);
    let plain = color(&palette.bright_foreground);
    for line in code.split_inclusive('\n') {
        for (style, text) in lines.highlight_line(line, syntaxes()).ok()? {
            let c = style.foreground;
            if c == plain || text.trim().is_empty() {
                out.push_str(&escape(text));
            } else {
                out.push_str(&format!("<span foreground=\"#{:02x}{:02x}{:02x}\">{}</span>", c.r, c.g, c.b, escape(text)));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(hex: &str, text: &str) -> String {
        format!("<span foreground=\"{hex}\">{text}</span>")
    }

    /// The text of the markup, without the tags.
    fn plain(markup: &str) -> String {
        let mut out = String::new();
        let mut tag = false;
        for c in markup.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                c if !tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
    }

    #[test]
    fn colors_code_and_changes_nothing_else() {
        let p = Palette::default();
        let code = "def add(a, b):\n    # sum & <tag>\n    return \"x\" + str(42)\n\nprint('é')";
        let m = markup("python", code, &p).unwrap();
        assert_eq!(plain(&m), code);
        assert!(m.contains(&span(&p.accent, "return")), "{m}");
        assert!(m.contains(&span(&p.yellow, "42")), "{m}");
        assert!(m.contains(&p.green) && m.contains(&p.dark_foreground));
        assert!(m.contains("&lt;tag&gt;"));
    }

    #[test]
    fn knows_the_names_models_use() {
        for lang in [
            "rust", "py", "python", "ts", "typescript", "tsx", "js", "jsx", "sql", "postgresql", "bash", "sh", "shell", "console", "c++", "cpp", "c", "c#",
            "csharp", "kotlin", "swift", "toml", "yaml", "dockerfile", "json", "html", "css", "java", "go", "golang", "rb", "php", "lua", "Rust",
        ] {
            assert!(markup(lang, "x = 1\n", &Palette::default()).is_some(), "{lang}");
        }
        for lang in ["", "text", "no-such-language"] {
            assert_eq!(markup(lang, "x", &Palette::default()), None);
        }
    }

    #[test]
    fn huge_code_keeps_one_color() {
        assert_eq!(markup("json", &"1,".repeat(MAX_CODE), &Palette::default()), None);
        assert_eq!(markup("json", &"1,\n".repeat(MAX_CODE), &Palette::default()), None);
    }
}
