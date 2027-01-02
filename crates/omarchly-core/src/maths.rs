//! Finds the formulas in an answer's Markdown, and writes short ones as
//! text: `$x_i^2$` becomes x with a subscript and a superscript in the line
//! it's in. Longer ones are drawn (see [`crate::picture`]).

use crate::markdown::escape;

/// A formula's place in the Markdown: these two around its number. They're
/// "noncharacters", which no real text has.
pub const OPEN: char = '\u{fdd0}';
pub const CLOSE: char = '\u{fdd1}';

#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    pub tex: String,
    /// On a line of its own.
    pub display: bool,
}

/// Environments that are formulas by themselves, without `$$` around them.
const ENVIRONMENTS: [&str; 7] = ["equation", "align", "gather", "aligned", "gathered", "multline", "cases"];

/// Takes the formulas out, before Markdown sees their underscores, stars and
/// backslashes. Code is left alone, and so are amounts of money.
pub fn take_out(md: &str) -> (String, Vec<Formula>) {
    let mut found = Vec::new();
    if !md.contains(['$', '\\']) || md.contains([OPEN, CLOSE]) {
        return (md.to_string(), found);
    }
    let mut out = String::with_capacity(md.len());
    let mut i = 0;
    while let Some(c) = md[i..].chars().next() {
        let rest = &md[i..];
        let line_start = i == 0 || md[..i].ends_with('\n');
        if line_start {
            if let Some(len) = fenced(rest) {
                out.push_str(&rest[..len]);
                i += len;
                continue;
            }
        }
        let formula = match c {
            '`' => {
                let len = code_span(rest);
                out.push_str(&rest[..len]);
                i += len;
                continue;
            }
            '\\' => backslash(rest),
            '$' => dollars(rest, md[..i].chars().next_back()),
            _ => None,
        };
        match formula {
            Some((formula, len)) => {
                out.push_str(&format!("{OPEN}{}{CLOSE}", found.len()));
                found.push(formula);
                i += len;
            }
            None if c == '\\' => {
                // An escaped character is that character.
                let len = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..len]);
                i += len;
            }
            None => {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    (out, found)
}

/// The length of the fenced code starting here, if there is one. It runs to
/// the end when it isn't closed yet.
fn fenced(rest: &str) -> Option<usize> {
    let first = rest.lines().next()?;
    let trimmed = first.trim_start_matches([' ', '\t', '>']);
    let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = trimmed.chars().take_while(|c| *c == mark).count();
    if run < 3 || (mark == '`' && trimmed[run..].contains('`')) {
        return None;
    }
    let mut at = first.len();
    for line in rest[first.len()..].split_inclusive('\n') {
        at += line.len();
        let t = line.trim_matches([' ', '\t', '>', '\n', '\r']);
        if t.len() >= run && t.chars().all(|c| c == mark) {
            return Some(at);
        }
    }
    Some(rest.len())
}

/// The length of the `code` starting here, or of its backticks when nothing
/// closes them.
fn code_span(rest: &str) -> usize {
    let run = rest.chars().take_while(|c| *c == '`').count();
    let mut at = run;
    while let Some(next) = rest[at..].find('`') {
        let start = at + next;
        let n = rest[start..].chars().take_while(|c| *c == '`').count();
        at = start + n;
        if n == run {
            return at;
        }
    }
    run
}

fn formula(tex: &str, display: bool) -> Option<Formula> {
    let tex = tex.trim();
    // "\[ \]" is an unticked box and "\[1\]" a footnote.
    let real = tex.chars().any(|c| !c.is_ascii_digit() && !c.is_whitespace());
    (real && !tex.contains("\n\n")).then(|| Formula { tex: tex.into(), display })
}

/// `\( … \)`, `\[ … \]` and `\begin{align} … \end{align}`.
fn backslash(rest: &str) -> Option<(Formula, usize)> {
    for (open, close, display) in [("\\(", "\\)", false), ("\\[", "\\]", true)] {
        if let Some(body) = rest.strip_prefix(open) {
            let end = body.find(close)?;
            return Some((formula(&body[..end], display)?, open.len() + end + close.len()));
        }
    }
    let name = rest.strip_prefix("\\begin{")?.split('}').next()?;
    if !ENVIRONMENTS.contains(&name.trim_end_matches('*')) {
        return None;
    }
    let close = format!("\\end{{{name}}}");
    let end = rest.find(&close)? + close.len();
    Some((formula(&rest[..end], true)?, end))
}

/// `$$ … $$` and `$ … $`.
fn dollars(rest: &str, before: Option<char>) -> Option<(Formula, usize)> {
    if let Some(body) = rest.strip_prefix("$$") {
        let end = body.find("$$")?;
        return Some((formula(&body[..end], true)?, end + 4));
    }
    // "US$5": a currency.
    if before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let body = &rest[1..];
    if body.starts_with(char::is_whitespace) {
        return None;
    }
    let mut from = 0;
    loop {
        let end = from + body[from..].find('$')?;
        let tex = &body[..end];
        if tex.contains("\n\n") {
            return None;
        }
        if tex.ends_with('\\') {
            from = end + 1;
            continue;
        }
        // "$5 and $10": the second one starts an amount too.
        if tex.ends_with(char::is_whitespace) || body[end + 1..].starts_with(|c: char| c.is_ascii_digit()) || reads_as_words(tex) {
            return None;
        }
        return Some((formula(tex, false).or_else(|| number(tex))?, end + 2));
    }
}

/// `$0$`: a number on its own is a formula between dollars.
fn number(tex: &str) -> Option<Formula> {
    (!tex.is_empty() && tex.len() <= 12).then(|| Formula { tex: tex.into(), display: false })
}

/// Ordinary words, with nothing a formula has: two amounts with a sentence
/// between them.
fn reads_as_words(tex: &str) -> bool {
    !tex.contains(['\\', '^', '_', '=', '{']) && tex.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() >= 3)
}

const SYMBOLS: &[(&str, &str)] = &[
    ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ϵ"), ("varepsilon", "ε"), ("zeta", "ζ"), ("eta", "η"), ("theta", "θ"),
    ("vartheta", "ϑ"), ("iota", "ι"), ("kappa", "κ"), ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"), ("pi", "π"), ("rho", "ρ"), ("sigma", "σ"),
    ("tau", "τ"), ("upsilon", "υ"), ("phi", "ϕ"), ("varphi", "φ"), ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"), ("Gamma", "Γ"), ("Delta", "Δ"),
    ("Theta", "Θ"), ("Lambda", "Λ"), ("Xi", "Ξ"), ("Pi", "Π"), ("Sigma", "Σ"), ("Phi", "Φ"), ("Psi", "Ψ"), ("Omega", "Ω"), ("infty", "∞"), ("partial", "∂"),
    ("nabla", "∇"), ("forall", "∀"), ("exists", "∃"), ("neg", "¬"), ("lnot", "¬"), ("emptyset", "∅"), ("varnothing", "∅"), ("ell", "ℓ"), ("hbar", "ℏ"),
    ("dots", "…"), ("ldots", "…"), ("cdots", "⋯"), ("sum", "∑"), ("prod", "∏"), ("int", "∫"), ("prime", "′"), ("degree", "°"), ("circ", "∘"), ("top", "⊤"),
    ("bot", "⊥"), ("angle", "∠"), ("langle", "⟨"), ("rangle", "⟩"), ("lfloor", "⌊"), ("rfloor", "⌋"), ("lceil", "⌈"), ("rceil", "⌉"), ("lvert", "|"),
    ("rvert", "|"), ("vert", "|"), ("mid", " | "), ("Vert", "‖"), ("lVert", "‖"), ("rVert", "‖"), ("{", "{"), ("}", "}"), ("%", "%"), ("$", "$"), ("#", "#"),
    ("&", "&"), ("_", "_"), ("|", "‖"), ("checkmark", "✓"), ("Re", "ℜ"), ("Im", "ℑ"), ("aleph", "ℵ"),
];

/// Written with a space on each side.
const RELATIONS: &[(&str, &str)] = &[
    ("le", "≤"), ("leq", "≤"), ("ge", "≥"), ("geq", "≥"), ("ne", "≠"), ("neq", "≠"), ("approx", "≈"), ("equiv", "≡"), ("sim", "∼"), ("simeq", "≃"),
    ("cong", "≅"), ("propto", "∝"), ("ll", "≪"), ("gg", "≫"), ("in", "∈"), ("notin", "∉"), ("ni", "∋"), ("subset", "⊂"), ("subseteq", "⊆"), ("supset", "⊃"),
    ("supseteq", "⊇"), ("cup", "∪"), ("cap", "∩"), ("setminus", "∖"), ("to", "→"), ("rightarrow", "→"), ("longrightarrow", "→"), ("leftarrow", "←"),
    ("gets", "←"), ("Rightarrow", "⇒"), ("implies", "⇒"), ("Leftarrow", "⇐"), ("iff", "⇔"), ("Leftrightarrow", "⇔"), ("leftrightarrow", "↔"),
    ("mapsto", "↦"), ("times", "×"), ("div", "÷"), ("cdot", "·"), ("pm", "±"), ("mp", "∓"), ("ast", "∗"), ("star", "⋆"), ("oplus", "⊕"), ("otimes", "⊗"),
    ("wedge", "∧"), ("land", "∧"), ("vee", "∨"), ("lor", "∨"), ("perp", "⊥"), ("parallel", "∥"), ("vdash", "⊢"), ("models", "⊨"), ("triangleq", "≜"),
];

const FUNCTIONS: &[&str] = &[
    "log", "ln", "lg", "exp", "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "max", "min", "sup", "inf",
    "lim", "argmax", "argmin", "det", "dim", "ker", "gcd", "Pr", "deg", "mod",
];

const ACCENTS: &[(&str, char)] =
    &[("hat", '\u{302}'), ("widehat", '\u{302}'), ("bar", '\u{304}'), ("overline", '\u{305}'), ("vec", '\u{20d7}'), ("tilde", '\u{303}'), ("widetilde", '\u{303}'), ("dot", '\u{307}'), ("ddot", '\u{308}')];

/// Only for these do letters come after the command without braces.
const SKIPPED: &[&str] = &["left", "right", "big", "Big", "bigg", "Bigg", "bigl", "bigr", "Bigl", "Bigr", "displaystyle", "textstyle", "limits", "nolimits"];

fn look_up(list: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    list.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// A short formula as Pango markup for the middle of a line; `None` when it
/// needs to be drawn (a matrix, a command this doesn't know).
pub fn in_line(tex: &str) -> Option<String> {
    if tex.len() > 160 {
        return None;
    }
    let mut w = Writer { chars: tex.chars().collect(), at: 0, depth: 0 };
    let out = w.run(false, false)?;
    (w.at == w.chars.len()).then(|| out.trim().to_string())
}

struct Writer {
    chars: Vec<char>,
    at: usize,
    depth: usize,
}

impl Writer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    /// Up to the closing brace (`braced`) or the end. `tight`: no spaces
    /// around operators, for exponents.
    fn run(&mut self, braced: bool, tight: bool) -> Option<String> {
        self.depth += 1;
        if self.depth > 12 {
            return None;
        }
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if c == '}' {
                if !braced {
                    return None;
                }
                break;
            }
            self.piece(&mut out, tight)?;
        }
        self.depth -= 1;
        Some(out)
    }

    /// The argument of a command: `{…}`, one character or one command.
    fn argument(&mut self, tight: bool) -> Option<String> {
        self.skip_spaces();
        let mut out = String::new();
        if self.peek()? == '{' {
            self.at += 1;
            out = self.run(true, tight)?;
            if self.peek()? != '}' {
                return None;
            }
            self.at += 1;
        } else {
            self.piece(&mut out, tight)?;
        }
        Some(out.trim().to_string())
    }

    /// The words in `\text{…}`, as they are.
    fn words(&mut self) -> Option<String> {
        self.skip_spaces();
        if self.peek()? != '{' {
            return None;
        }
        let end = self.at + self.chars[self.at..].iter().position(|c| *c == '}')?;
        let words: String = self.chars[self.at + 1..end].iter().collect();
        if words.contains(['{', '\\', '$']) {
            return None;
        }
        self.at = end + 1;
        Some(escape(&words))
    }

    fn piece(&mut self, out: &mut String, tight: bool) -> Option<()> {
        let c = self.peek()?;
        self.at += 1;
        match c {
            c if c.is_whitespace() => {}
            '~' => out.push(' '),
            '{' => {
                self.at -= 1;
                out.push_str(&self.argument(tight)?);
            }
            '^' | '_' => {
                let tag = if c == '^' { "sup" } else { "sub" };
                let arg = self.argument(true)?;
                out.push_str(&format!("<{tag}>{arg}</{tag}>"));
            }
            '\\' => return self.command(out, tight),
            '&' | '#' | '%' => return None,
            '\'' => out.push('′'),
            '*' => operator(out, "∗", tight),
            '-' => operator(out, "−", tight),
            '+' | '=' | '<' | '>' => operator(out, &escape(&c.to_string()), tight),
            ',' | ';' if !tight => {
                out.push(c);
                out.push(' ');
            }
            c if c.is_alphabetic() => {
                let mut word = c.to_string();
                while let Some(n) = self.peek().filter(|n| n.is_alphabetic()) {
                    word.push(n);
                    self.at += 1;
                }
                out.push_str(&format!("<i>{}</i>", escape(&word)));
            }
            c => out.push_str(&escape(&c.to_string())),
        }
        Some(())
    }

    fn command(&mut self, out: &mut String, tight: bool) -> Option<()> {
        let first = self.peek()?;
        let mut name = first.to_string();
        self.at += 1;
        if first.is_ascii_alphabetic() {
            while let Some(n) = self.peek().filter(char::is_ascii_alphabetic) {
                name.push(n);
                self.at += 1;
            }
        }
        let name = name.as_str();
        if let Some(s) = look_up(SYMBOLS, name) {
            out.push_str(&escape(s));
            return Some(());
        }
        if let Some(s) = look_up(RELATIONS, name) {
            operator(out, s, tight);
            return Some(());
        }
        if FUNCTIONS.contains(&name) {
            if out.ends_with(|c: char| c.is_alphanumeric() || c == '>' || c == ')') {
                out.push(' ');
            }
            out.push_str(name);
            self.skip_spaces();
            if self.peek().is_some_and(|c| c.is_alphanumeric() || c == '\\') {
                out.push(' ');
            }
            return Some(());
        }
        if let Some((_, mark)) = ACCENTS.iter().find(|(n, _)| *n == name) {
            let arg = self.argument(tight)?;
            // Over one letter; more need a drawn line.
            let letter = arg.strip_prefix("<i>").and_then(|a| a.strip_suffix("</i>")).unwrap_or(&arg);
            if letter.chars().count() != 1 {
                return None;
            }
            out.push_str(&format!("<i>{letter}{mark}</i>"));
            return Some(());
        }
        match name {
            "," | ":" | ";" | " " | ">" => out.push(' '),
            "!" => {}
            "quad" | "qquad" => out.push_str("  "),
            "frac" | "tfrac" | "dfrac" => {
                let (a, b) = (self.argument(tight)?, self.argument(tight)?);
                out.push_str(&format!("{}/{}", grouped(&a), grouped(&b)));
            }
            "sqrt" => {
                self.skip_spaces();
                let mut root = "√".to_string();
                if self.peek() == Some('[') {
                    let end = self.at + self.chars[self.at..].iter().position(|c| *c == ']')?;
                    let n: String = self.chars[self.at + 1..end].iter().collect();
                    root = format!("<sup>{}</sup>√", escape(&n));
                    self.at = end + 1;
                }
                out.push_str(&root);
                out.push_str(&grouped(&self.argument(tight)?));
            }
            "text" | "mathrm" | "operatorname" | "textrm" | "mathsf" | "texttt" | "mathtt" => out.push_str(&self.words()?),
            "textbf" => out.push_str(&format!("<b>{}</b>", self.words()?)),
            "mathbf" | "boldsymbol" | "bm" => out.push_str(&format!("<b>{}</b>", self.argument(tight)?)),
            "mathcal" | "mathit" | "mathscr" => out.push_str(&self.argument(tight)?),
            "mathbb" => {
                let letter = self.words()?;
                out.push_str(match letter.as_str() {
                    "R" => "ℝ",
                    "N" => "ℕ",
                    "Z" => "ℤ",
                    "Q" => "ℚ",
                    "C" => "ℂ",
                    "P" => "ℙ",
                    "E" => "𝔼",
                    "F" => "𝔽",
                    _ => return None,
                });
            }
            "bmod" | "pmod" => {
                out.push_str(" mod ");
                out.push_str(&self.argument(tight)?);
            }
            name if SKIPPED.contains(&name) => {
                // "\right." closes nothing.
                if self.peek() == Some('.') {
                    self.at += 1;
                }
            }
            _ => return None,
        }
        Some(())
    }
}

/// An operator with a space on each side, except in exponents and when
/// there's nothing before it (a minus sign).
fn operator(out: &mut String, s: &str, tight: bool) {
    let sign = out.trim_end().is_empty() || out.ends_with(['(', '[', '{', '|', ' ']);
    if tight || sign {
        out.push_str(s);
        return;
    }
    out.push_str(&format!(" {s} "));
}

/// In parentheses when it has more than one part: (a + b)/2.
fn grouped(s: &str) -> String {
    let simple = !s.replace("</", "").contains([' ', '/', '+', '−', '(']);
    if simple {
        s.to_string()
    } else {
        format!("({s})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(md: &str) -> Vec<(String, bool)> {
        take_out(md).1.into_iter().map(|f| (f.tex, f.display)).collect()
    }

    #[test]
    fn finds_every_way_of_writing_a_formula() {
        let (text, all) = take_out("So $x_i$ and \\(y^2\\), then\n\n$$\na = b\n$$\n\nand \\[ c_1 \\] or\n\\begin{align}\na &= b\n\\end{align}\nend");
        let all: Vec<(&str, bool)> = all.iter().map(|f| (f.tex.as_str(), f.display)).collect();
        assert_eq!(all, [("x_i", false), ("y^2", false), ("a = b", true), ("c_1", true), ("\\begin{align}\na &= b\n\\end{align}", true)]);
        assert_eq!(text, format!("So {OPEN}0{CLOSE} and {OPEN}1{CLOSE}, then\n\n{OPEN}2{CLOSE}\n\nand {OPEN}3{CLOSE} or\n{OPEN}4{CLOSE}\nend"));
        assert_eq!(found("$0$ or $n$-gram, ($k$)").len(), 3);
    }

    #[test]
    fn money_code_and_escapes_are_not_formulas() {
        for s in [
            "It costs $5 and $10.",
            "From $5/mo to $10/mo",
            "$5, maybe more, or 5$ more",
            "US$5 or US$6",
            "between $20k-$30k a year",
            "`$x$` and ``a `$y$` b``",
            "```sh\necho $HOME $PATH\n```\n",
            "```sh\necho $HOME$ and it isn't closed",
            "> ```\n> $a$\n> ```",
            "\\$x\\$",
            "- \\[ \\] to do",
            "see \\[1\\]",
            "C:\\Users\\me",
            "only one $x here",
            "$ x $",
            "$a\n\nb$",
        ] {
            assert_eq!(take_out(s), (s.to_string(), vec![]), "{s}");
        }
        assert_eq!(found("```\n$a$\n```\nthen $b$"), [("b".to_string(), false)]);
    }

    #[test]
    fn short_formulas_become_text() {
        for (tex, want) in [
            ("x_i^2", "<i>x</i><sub><i>i</i></sub><sup>2</sup>"),
            ("O(n\\log n)", "<i>O</i>(<i>n</i> log <i>n</i>)"),
            ("a+b=-1", "<i>a</i> + <i>b</i> = −1"),
            ("2^{n-1}", "2<sup><i>n</i>−1</sup>"),
            ("\\frac{a+b}{2}", "(<i>a</i> + <i>b</i>)/2"),
            ("\\sqrt{x}", "√<i>x</i>"),
            ("\\alpha \\le 0.05", "α ≤ 0.05"),
            ("a < b", "<i>a</i> &lt; <i>b</i>"),
            ("x \\in \\mathbb{R}", "<i>x</i> ∈ ℝ"),
            ("\\hat{y}", "<i>y\u{302}</i>"),
            ("\\text{if } x", "if <i>x</i>"),
            ("\\left(\\pi r^2\\right)", "(π<i>r</i><sup>2</sup>)"),
            ("f(x, y)", "<i>f</i>(<i>x</i>, <i>y</i>)"),
        ] {
            assert_eq!(in_line(tex).as_deref(), Some(want), "{tex}");
        }
    }

    #[test]
    fn the_rest_is_drawn() {
        for tex in ["\\begin{pmatrix}a&b\\end{pmatrix}", "\\unknown{x}", "a \\\\ b", "}", "{a", "\\overline{abc}", "x^", "\\", &"{".repeat(50), &"x+".repeat(200)] {
            assert_eq!(in_line(tex), None, "{tex}");
        }
    }
}
