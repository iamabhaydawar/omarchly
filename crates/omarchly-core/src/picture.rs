//! Formulas and diagrams as pictures: LaTeX laid out the way KaTeX does it,
//! and Mermaid diagrams, both drawn in the theme's colors with a clear
//! background. Nothing is fetched and no browser is involved.

use crate::theme::{parse_hex, Palette};
use resvg::{tiny_skia, usvg};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

/// Longer ones stay text: they'd be unreadable, or take too long to draw.
pub const MAX_FORMULA: usize = 4_000;
pub const MAX_DIAGRAM: usize = 12_000;
/// The largest side of a picture, in pixels.
const MAX_SIDE: f32 = 6_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Formula,
    Diagram,
}

pub struct Picture {
    /// The size to show it at.
    pub width: f32,
    pub height: f32,
    /// The pixels: RGBA, premultiplied, `columns` × `rows`.
    pub columns: u32,
    pub rows: u32,
    pub pixels: Vec<u8>,
}

/// What a picture is drawn with.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub palette: Palette,
    /// The size of the text around it, in pixels.
    pub text_px: f32,
    /// A diagram wider than this is drawn smaller, down to three fifths.
    pub width: f32,
    /// Pixels per pixel, for sharp pictures on dense screens.
    pub scale: f32,
}

/// Draws a formula or a diagram. The error says why it can't be drawn; the
/// text is shown as it is then.
pub fn draw(kind: Kind, source: &str, look: &Look) -> Result<Picture, String> {
    let limit = match kind {
        Kind::Formula => MAX_FORMULA,
        Kind::Diagram => MAX_DIAGRAM,
    };
    if source.trim().is_empty() || source.len() > limit {
        return Err("empty or too long to draw".into());
    }
    // What a model writes can be anything; a mistake in a library must not
    // take the meeting down with it.
    catch_unwind(AssertUnwindSafe(|| {
        let svg = match kind {
            Kind::Formula => formula_svg(source, look)?,
            Kind::Diagram => diagram_svg(source, look)?,
        };
        rasterize(&svg, if kind == Kind::Diagram { look.width } else { f32::INFINITY }, look.scale)
    }))
    .unwrap_or_else(|_| Err("it can't be drawn".into()))
}

fn formula_svg(tex: &str, look: &Look) -> Result<String, String> {
    let (r, g, b) = parse_hex(&look.palette.bright_foreground).unwrap_or((255, 255, 255));
    let color = ratex_types::color::Color::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let nodes = ratex_parser::parse(tex).map_err(|e| e.to_string())?;
    let boxed = ratex_layout::layout(&nodes, &ratex_layout::LayoutOptions::default().with_color(color));
    let list = ratex_layout::to_display_list(&boxed);
    let opts = ratex_svg::SvgOptions { font_size: look.text_px as f64 * 1.25, padding: 3.0, stroke_width: 1.0, embed_glyphs: true, ..Default::default() };
    Ok(ratex_svg::render_to_svg(&list, &opts))
}

/// `a` with this much of `b` in it.
fn mix(a: &str, b: &str, part: f32) -> String {
    let (Some(a), Some(b)) = (parse_hex(a), parse_hex(b)) else { return a.to_string() };
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * part).round() as u8;
    format!("#{:02x}{:02x}{:02x}", m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn diagram_svg(source: &str, look: &Look) -> Result<String, String> {
    let p = &look.palette;
    let own = |s: &String| s.clone();
    let mut t = if p.dark { mermaid_rs_renderer::Theme::dark() } else { mermaid_rs_renderer::Theme::modern() };
    t.font_family = "sans-serif".into();
    t.font_size = 14.0;
    t.background = "none".into();
    t.primary_color = own(&p.lighter_background);
    t.secondary_color = own(&p.selection);
    t.tertiary_color = own(&p.background);
    for c in [&mut t.primary_text_color, &mut t.text_color, &mut t.pie_title_text_color, &mut t.pie_legend_text_color] {
        *c = own(&p.bright_foreground);
    }
    for c in [&mut t.primary_border_color, &mut t.sequence_actor_border, &mut t.sequence_activation_border] {
        *c = own(&p.accent);
    }
    for c in [&mut t.line_color, &mut t.sequence_actor_line, &mut t.cluster_border] {
        *c = own(&p.foreground);
    }
    t.edge_label_background = own(&p.darker_background);
    t.cluster_background = own(&p.background);
    t.sequence_actor_fill = own(&p.lighter_background);
    t.sequence_activation_fill = own(&p.selection);
    t.sequence_note_fill = own(&p.selection);
    t.sequence_note_border = own(&p.yellow);
    // The theme's own colors, then the same ones nearer to the text's.
    let slices = [&p.accent, &p.green, &p.yellow, &p.red, &p.dark_foreground, &p.foreground];
    for (i, c) in t.pie_colors.iter_mut().enumerate() {
        *c = mix(slices[i % slices.len()], &p.bright_foreground, if i < slices.len() { 0.0 } else { 0.5 });
    }
    t.pie_opacity = 1.0;
    t.pie_title_text_size = 17.0;
    (t.pie_section_text_size, t.pie_legend_text_size) = (14.0, 14.0);
    for c in [&mut t.pie_section_text_color, &mut t.pie_stroke_color, &mut t.pie_outer_stroke_color] {
        *c = own(&p.background);
    }
    let options = mermaid_rs_renderer::RenderOptions { theme: t, layout: Default::default() };
    use mermaid_rs_renderer::{compute_layout, parse_mermaid, render_svg, render_with_options, ParseError};
    render_with_options(source, options.clone())
        .or_else(|e| match e.downcast_ref() {
            // Mermaid lets a sequence diagram use names it never declared,
            // and reads "->>+A" as A. The library draws both right, but its
            // check beforehand refuses them.
            Some(ParseError::UnknownParticipant { .. }) if source.trim_start().starts_with("sequenceDiagram") => {
                let graph = parse_mermaid(source)?.graph;
                Ok(render_svg(&compute_layout(&graph, &options.theme, &options.layout), &options.theme, &options.layout))
            }
            _ => Err(e),
        })
        .map_err(|e| e.to_string())
}

fn rasterize(svg: &str, fit: f32, scale: f32) -> Result<Picture, String> {
    // Reading the computer's fonts takes a moment, so it's done once.
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    let resolvers = usvg::Resolvers {
        // A diagram can name an image: never open files or addresses.
        image_href: usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _, _| None), resolve_string: Box::new(|_, _, _| None) },
        font: FONTS.get_or_init(usvg::FontdbResolver::system),
    };
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &resolvers).map_err(|e| e.to_string())?;
    let size = tree.size();
    let shrink = (fit / size.width()).clamp(0.6, 1.0);
    let (width, height) = (size.width() * shrink, size.height() * shrink);
    let zoom = scale.clamp(1.0, 4.0).min(MAX_SIDE / width.max(height));
    let (columns, rows) = ((width * zoom).ceil() as u32, (height * zoom).ceil() as u32);
    let mut map = tiny_skia::Pixmap::new(columns, rows).ok_or("nothing to draw")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(shrink * zoom, shrink * zoom), &mut map.as_mut());
    if map.data().iter().all(|b| *b == 0) {
        return Err("nothing to draw".into());
    }
    Ok(Picture { width, height, columns, rows, pixels: map.take() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look { palette: Palette::default(), text_px: 14.0, width: 600.0, scale: 2.0 }
    }

    fn size(kind: Kind, source: &str) -> (f32, f32) {
        let p = draw(kind, source, &look()).unwrap_or_else(|e| panic!("{source}: {e}"));
        assert_eq!(p.pixels.len() as u32, p.columns * p.rows * 4);
        (p.width, p.height)
    }

    #[test]
    fn draws_formulas() {
        let flat = size(Kind::Formula, "a + b");
        let tall = size(Kind::Formula, r"\frac{\sum_{i=1}^{n} x_i}{\sqrt{n}}");
        assert!(tall.1 > flat.1 * 1.8, "{flat:?} {tall:?}");
        size(Kind::Formula, r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        size(Kind::Formula, r"\begin{aligned} T(n) &= 2T(n/2) + O(n) \\ &= O(n \log n) \end{aligned}");
        size(Kind::Formula, r"f(x)=\begin{cases} x & \text{if } x > 0 \\ 0 & \text{otherwise}\end{cases}");
    }

    #[test]
    fn draws_the_diagrams_models_write() {
        for d in [
            "flowchart TD\n A[Request] --> B{Cached?}\n B -->|Yes| C[Reply]\n B -->|No| D[(Postgres)]\n D --> C",
            "sequenceDiagram\n participant U as User\n U->>API: POST /login\n API-->>U: 200",
            "classDiagram\n Animal <|-- Duck\n Animal : +int age",
            "stateDiagram-v2\n [*] --> Idle\n Idle --> Running: start\n Running --> [*]",
            "erDiagram\n CUSTOMER ||--o{ ORDER : places",
            "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section A\n Design :a1, 2026-01-01, 10d",
            "mindmap\n  root((Launch))\n    Docs\n    Tests",
            "pie title Time\n \"Code\" : 60\n \"Meet\" : 40",
        ] {
            size(Kind::Diagram, d);
        }
    }

    #[test]
    fn a_sequence_diagram_has_only_its_own_participants() {
        let boxes = |source: &str| {
            let svg = diagram_svg(source, &look()).unwrap();
            ["+A", "-U", "User", "API"].map(|name| svg.contains(&format!(">{name}<")))
        };
        let declared = "sequenceDiagram\n participant U as User\n participant A as API\n U->>+A: POST\n A-->>-U: 200";
        assert_eq!(boxes(declared), [false, false, true, true]);
        assert_eq!(boxes("sequenceDiagram\n User->>+API: POST\n API-->>-User: 200"), [false, false, true, true]);
        assert_eq!(boxes("sequenceDiagram\n participant User\n User->>API: POST"), [false, false, true, true]);
    }

    #[test]
    fn a_wide_diagram_is_drawn_smaller_but_stays_readable() {
        let chain: String = (0..30).map(|i| format!(" N{i}[Step number {i}] --> N{}\n", i + 1)).collect();
        let source = format!("flowchart LR\n{chain}");
        let fits = draw(Kind::Diagram, &source, &look()).unwrap();
        let full = draw(Kind::Diagram, &source, &Look { width: 1e9, ..look() }).unwrap();
        assert!((fits.width / full.width - 0.6).abs() < 0.01, "{} {}", fits.width, full.width);
        assert!(fits.columns as f32 <= MAX_SIDE + 1.0);
    }

    #[test]
    fn what_cannot_be_drawn_is_an_error() {
        for bad in ["", "  ", r"\frac{1}{", r"\nosuchcommand{x}", "}{", &"x".repeat(MAX_FORMULA + 1)] {
            assert!(draw(Kind::Formula, bad, &look()).is_err(), "{bad:.20}");
        }
        for bad in ["", "hello", "flowchart TD\n A -->"] {
            assert!(draw(Kind::Diagram, bad, &look()).is_err(), "{bad}");
        }
    }

    /// `PICTURES=dir cargo test -p omarchly-core pictures_to_look_at -- --ignored`
    #[test]
    #[ignore]
    fn pictures_to_look_at() {
        let dir = std::path::PathBuf::from(std::env::var("PICTURES").expect("PICTURES=dir"));
        for (theme, palette) in [("dark", Palette::default()), ("light", Palette::light())] {
            let look = Look { palette: palette.clone(), ..look() };
            for (i, (kind, s)) in [
                (Kind::Formula, r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}"),
                (Kind::Formula, r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}"),
                (Kind::Diagram, "flowchart TD\n A[Client request] --> B{Cached?}\n B -->|Yes| C[Return it]\n B -->|No| D[(Postgres)]\n D --> C\n subgraph Storage\n D\n end"),
                (Kind::Diagram, "sequenceDiagram\n participant U as User\n participant A as API\n U->>+A: POST /login\n Note over A: checks the password\n A-->>-U: 200 + token"),
                (Kind::Diagram, "pie title Time\n \"Code\" : 60\n \"Meet\" : 40"),
                (Kind::Diagram, "erDiagram\n CUSTOMER ||--o{ ORDER : places\n ORDER ||--|{ LINE_ITEM : contains"),
            ]
            .into_iter()
            .enumerate()
            {
                let p = draw(kind, s, &look).unwrap();
                let size = tiny_skia::IntSize::from_wh(p.columns, p.rows).unwrap();
                tiny_skia::Pixmap::from_vec(p.pixels, size).unwrap().save_png(dir.join(format!("{theme}-{i}.png"))).unwrap();
            }
        }
    }
}
