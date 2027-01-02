//! Markdown to display blocks whose inline text is Pango markup, ready for
//! GTK labels. Links are underlined in the text and listed in a block of
//! their own after it: GTK 4.24 crashes when a label with links in it goes
//! away while a screen reader is looking (buttons are fine).

use crate::{maths, websearch};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Block {
    Heading { level: u8, markup: String },
    Paragraph { markup: String },
    ListItem { depth: usize, marker: String, markup: String },
    Quote { markup: String },
    Code { lang: String, code: String },
    /// A Mermaid diagram, once all of it has arrived.
    Diagram { source: String },
    /// A formula on a line of its own, in LaTeX.
    Formula { tex: String },
    Table { rows: Vec<Vec<String>> },
    Rule,
    /// The links in the block before (text, address), or the sites a web
    /// search used when it has a label.
    Links { label: String, links: Vec<(String, String)> },
}

/// Escapes text for Pango markup.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

struct ListState {
    next: Option<u64>,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    inline: String,
    heading: Option<u8>,
    quote_depth: usize,
    lists: Vec<ListState>,
    item_marker: Option<String>,
    code: Option<(String, String)>,
    table: Option<Vec<Vec<String>>>,
    /// Where an open link's text starts in `inline`, and its address.
    link_stack: Vec<Option<(usize, String)>>,
    links: Vec<(String, String)>,
    /// Bold, italic and struck-through text that hasn't ended.
    open_tags: usize,
    /// The formulas taken out of the text.
    formulas: Vec<maths::Formula>,
}

impl Builder {
    fn flush_inline(&mut self) {
        let markup = self.inline.trim().to_string();
        self.inline.clear();
        if markup.is_empty() {
            return;
        }
        if let Some(label) = websearch::SOURCES.strip_suffix(": ").filter(|_| markup.starts_with(websearch::SOURCES) && !self.links.is_empty()) {
            return self.flush_links(label);
        }
        if let Some(level) = self.heading {
            self.blocks.push(Block::Heading { level, markup });
        } else if let Some(marker) = self.item_marker.take() {
            let depth = self.lists.len().saturating_sub(1);
            self.blocks.push(Block::ListItem { depth, marker, markup });
            // Later paragraphs of the same item get no new marker.
            self.item_marker = Some(String::new());
        } else if self.quote_depth > 0 {
            self.blocks.push(Block::Quote { markup });
        } else {
            self.blocks.push(Block::Paragraph { markup });
        }
        self.flush_links("");
    }

    fn flush_links(&mut self, label: &str) {
        if !self.links.is_empty() {
            self.blocks.push(Block::Links { label: label.into(), links: std::mem::take(&mut self.links) });
        }
    }

    fn open(&mut self, tag: &str) {
        self.inline.push_str(tag);
        self.open_tags += 1;
    }

    fn close(&mut self, tag: &str) {
        self.inline.push_str(tag);
        self.open_tags = self.open_tags.saturating_sub(1);
    }

    fn text(&mut self, t: &str) {
        if let Some((_, code)) = self.code.as_mut() {
            code.push_str(t);
            return;
        }
        let mut rest = t;
        while let Some((before, n, after)) = formula_at(rest) {
            self.inline.push_str(&escape(before));
            rest = after;
            if let Some(f) = self.formulas.get(n).cloned() {
                self.formula(f);
            }
        }
        self.inline.push_str(&escape(rest));
    }

    /// A short formula goes in the line; others get a line of their own,
    /// where there is room for one.
    fn formula(&mut self, f: maths::Formula) {
        let short = if f.display { None } else { maths::in_line(&f.tex) };
        // The tags that are open would end up in two different labels.
        let room = self.table.is_none() && self.heading.is_none() && self.link_stack.is_empty() && self.open_tags == 0;
        match short {
            Some(markup) => self.inline.push_str(&markup),
            None if room => {
                self.flush_inline();
                self.blocks.push(Block::Formula { tex: f.tex });
            }
            None => match maths::in_line(&f.tex) {
                Some(markup) => self.inline.push_str(&markup),
                None => self.inline.push_str(&format!("<tt>{}</tt>", escape(&f.tex))),
            },
        }
    }
}

/// The next formula's number, with the text before and after it.
fn formula_at(t: &str) -> Option<(&str, usize, &str)> {
    let (before, rest) = t.split_once(maths::OPEN)?;
    let (n, after) = rest.split_once(maths::CLOSE)?;
    Some((before, n.parse().ok()?, after))
}

/// Code that is a picture: a whole Mermaid diagram or a formula. One that is
/// still arriving stays code, so it isn't drawn anew with every word.
fn code_block(lang: String, code: String, whole: bool) -> Block {
    match lang.to_ascii_lowercase().as_str() {
        "mermaid" if whole && code.len() <= crate::picture::MAX_DIAGRAM => Block::Diagram { source: code },
        "math" | "katex" if whole && !code.trim().is_empty() => Block::Formula { tex: code },
        _ => Block::Code { lang, code },
    }
}

pub fn to_blocks(md: &str) -> Vec<Block> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let (md, formulas) = maths::take_out(md);
    let mut b = Builder { formulas, ..Builder::default() };

    for (event, range) in Parser::new_ext(&md, opts).into_offset_iter() {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => {
                    b.flush_inline();
                    b.heading = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    });
                }
                Tag::BlockQuote(_) => {
                    b.flush_inline();
                    b.quote_depth += 1;
                }
                Tag::CodeBlock(kind) => {
                    b.flush_inline();
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    b.code = Some((lang, String::new()));
                }
                Tag::List(start) => {
                    b.flush_inline();
                    b.lists.push(ListState { next: start });
                }
                Tag::Item => {
                    b.flush_inline();
                    let marker = match b.lists.last_mut() {
                        Some(ListState { next: Some(n) }) => {
                            let m = format!("{n}.");
                            *n += 1;
                            m
                        }
                        _ => "•".to_string(),
                    };
                    b.item_marker = Some(marker);
                }
                Tag::Emphasis => b.open("<i>"),
                Tag::Strong => b.open("<b>"),
                Tag::Strikethrough => b.open("<s>"),
                Tag::Link { dest_url, .. } => {
                    let url = dest_url.to_string();
                    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                        b.inline.push_str("<u>");
                        b.link_stack.push(Some((b.inline.len(), url)));
                    } else {
                        b.link_stack.push(None);
                    }
                }
                Tag::Image { .. } => b.inline.push_str("[image: "),
                Tag::Table(_) => {
                    b.flush_inline();
                    b.table = Some(Vec::new());
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(rows) = b.table.as_mut() {
                        rows.push(Vec::new());
                    }
                }
                Tag::TableCell => b.inline.clear(),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush_inline(),
                TagEnd::Heading(_) => {
                    b.flush_inline();
                    b.heading = None;
                }
                TagEnd::BlockQuote(_) => {
                    b.flush_inline();
                    b.quote_depth = b.quote_depth.saturating_sub(1);
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, code)) = b.code.take() {
                        let source = md[range].trim_end();
                        let whole = !code.is_empty() && (source.ends_with("```") || source.ends_with("~~~"));
                        b.blocks.push(code_block(lang, code.trim_end_matches('\n').to_string(), whole));
                    }
                }
                TagEnd::List(_) => {
                    b.flush_inline();
                    b.lists.pop();
                    b.item_marker = None;
                }
                TagEnd::Item => {
                    b.flush_inline();
                    b.item_marker = None;
                }
                TagEnd::Emphasis => b.close("</i>"),
                TagEnd::Strong => b.close("</b>"),
                TagEnd::Strikethrough => b.close("</s>"),
                TagEnd::Link => {
                    if let Some((start, url)) = b.link_stack.pop().flatten() {
                        // Empty when a table cell or paragraph ended inside it.
                        let text = b.inline.get(start..).unwrap_or("").to_string();
                        b.inline.push_str("</u>");
                        b.links.push((text, url));
                    }
                }
                TagEnd::Image => b.inline.push(']'),
                TagEnd::TableCell => {
                    let cell = b.inline.trim().to_string();
                    b.inline.clear();
                    if let Some(row) = b.table.as_mut().and_then(|rows| rows.last_mut()) {
                        row.push(cell);
                    }
                }
                TagEnd::Table => {
                    if let Some(rows) = b.table.take() {
                        b.blocks.push(Block::Table { rows: rows.into_iter().filter(|r| !r.is_empty()).collect() });
                        b.flush_links("");
                    }
                }
                _ => {}
            },
            Event::Text(t) => b.text(&t),
            Event::Code(t) => {
                b.inline.push_str("<tt>");
                b.inline.push_str(&escape(&t));
                b.inline.push_str("</tt>");
            }
            Event::SoftBreak => {
                if b.code.is_some() {
                    b.text("\n");
                } else {
                    b.inline.push(' ');
                }
            }
            Event::HardBreak => b.inline.push('\n'),
            Event::Rule => {
                b.flush_inline();
                b.blocks.push(Block::Rule);
            }
            Event::TaskListMarker(done) => b.inline.push_str(if done { "☑ " } else { "☐ " }),
            Event::Html(t) | Event::InlineHtml(t) => b.text(&t),
            _ => {}
        }
    }
    // A stream can stop mid-block: show what has arrived.
    if let Some((lang, code)) = b.code.take() {
        b.blocks.push(Block::Code { lang, code: code.trim_end_matches('\n').to_string() });
    }
    b.flush_inline();
    b.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_styles_become_pango() {
        let blocks = to_blocks("Use **bold**, *it* and `x<y` & [docs](https://example.com).");
        assert_eq!(
            blocks,
            vec![Block::Paragraph {
                markup: "Use <b>bold</b>, <i>it</i> and <tt>x&lt;y</tt> &amp; <u>docs</u>.".into()
            }, Block::Links { label: String::new(), links: vec![("docs".into(), "https://example.com".into())] }]
        );
    }

    #[test]
    fn sites_a_search_used_are_one_row() {
        let hit = websearch::Hit { url: "https://a.dev/x?y=1&z=2".into(), ..Default::default() };
        let blocks = to_blocks(&format!("It's 3.{}", websearch::sources_line(&[hit])));
        assert_eq!(blocks[1..], [Block::Links { label: "Searched the web".into(), links: vec![("a.dev".into(), "https://a.dev/x?y=1&z=2".into())] }]);
        let table = to_blocks("| a |\n|---|\n| [x](https://x.dev) |\n\nEnd");
        assert!(matches!((&table[0], &table[1], &table[2]), (Block::Table { .. }, Block::Links { .. }, Block::Paragraph { .. })));
    }

    #[test]
    fn unsafe_links_are_plain_text() {
        let blocks = to_blocks("[x](javascript:alert(1))");
        assert_eq!(blocks, vec![Block::Paragraph { markup: "x".into() }]);
    }

    #[test]
    fn headings_lists_code_and_quotes() {
        let md = "# Title\n\n1. one\n2. two\n   - nested\n\n```rust\nfn main() {}\n```\n\n> quoted\n\n---\n";
        let blocks = to_blocks(md);
        assert_eq!(blocks[0], Block::Heading { level: 1, markup: "Title".into() });
        assert_eq!(blocks[1], Block::ListItem { depth: 0, marker: "1.".into(), markup: "one".into() });
        assert_eq!(blocks[2], Block::ListItem { depth: 0, marker: "2.".into(), markup: "two".into() });
        assert_eq!(blocks[3], Block::ListItem { depth: 1, marker: "•".into(), markup: "nested".into() });
        assert_eq!(blocks[4], Block::Code { lang: "rust".into(), code: "fn main() {}".into() });
        assert_eq!(blocks[5], Block::Quote { markup: "quoted".into() });
        assert_eq!(blocks[6], Block::Rule);
    }

    #[test]
    fn tables() {
        let blocks = to_blocks("| a | b |\n|---|---|\n| 1 | **2** |\n");
        assert_eq!(blocks, vec![Block::Table { rows: vec![vec!["a".into(), "b".into()], vec!["1".into(), "<b>2</b>".into()]] }]);
    }

    #[test]
    fn formulas_go_in_the_line_or_on_their_own() {
        let blocks = to_blocks("The area is $\\pi r^2$, so **$x_1$** grows:\n\n$$\\frac{a}{b}$$\n\n- with $\\begin{pmatrix}1\\end{pmatrix}$ here\n\n| $a|b$ |\n|---|\n| $\\unknown{x}$ |");
        assert_eq!(
            blocks,
            vec![
                Block::Paragraph { markup: "The area is π<i>r</i><sup>2</sup>, so <b><i>x</i><sub>1</sub></b> grows:".into() },
                Block::Formula { tex: "\\frac{a}{b}".into() },
                Block::ListItem { depth: 0, marker: "•".into(), markup: "with".into() },
                Block::Formula { tex: "\\begin{pmatrix}1\\end{pmatrix}".into() },
                Block::ListItem { depth: 0, marker: "".into(), markup: "here".into() },
                Block::Table { rows: vec![vec!["<i>a</i>|<i>b</i>".into()], vec!["<tt>\\unknown{x}</tt>".into()]] },
            ]
        );
        // Never half a tag in a label.
        let bold = to_blocks("**so $\\unknown{x}$ it is**");
        assert_eq!(bold, vec![Block::Paragraph { markup: "<b>so <tt>\\unknown{x}</tt> it is</b>".into() }]);
    }

    #[test]
    fn a_diagram_is_drawn_once_all_of_it_is_there() {
        let source = "flowchart TD\n A --> B";
        let diagram = Block::Diagram { source: source.into() };
        assert_eq!(to_blocks(&format!("```mermaid\n{source}\n```")), vec![diagram.clone()]);
        assert_eq!(to_blocks("- x\n\n  ```mermaid\n  flowchart TD\n   A --> B\n  ```\n")[1], diagram);
        assert_eq!(to_blocks(&format!("```mermaid\n{source}\n")), vec![Block::Code { lang: "mermaid".into(), code: source.into() }]);
        assert_eq!(to_blocks("```math\nx^2\n```"), vec![Block::Formula { tex: "x^2".into() }]);
    }

    #[test]
    fn unfinished_stream_still_renders() {
        let blocks = to_blocks("Here:\n\n```py\nprint(1)\nprint(");
        assert_eq!(blocks.last(), Some(&Block::Code { lang: "py".into(), code: "print(1)\nprint(".into() }));
    }
}
