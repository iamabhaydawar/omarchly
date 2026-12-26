//! Humanize: answers that sound like a person, whichever model wrote them.
//!
//! Two layers. [`PROMPT`] asks the model to write the way people talk, which
//! does most of the work and costs no time. [`Humanizer`] then tidies the
//! answer as it streams, for the habits models keep even when told not to:
//! em dashes, "Great question!", "It's important to note that", "utilize".
//!
//! The tidying only changes wording that carries no meaning. Code, links and
//! quoted words pass through untouched, and so do ranges like 2019–2021 and
//! languages that use the dash as grammar.

/// Added to the system prompt when Humanize is on.
pub const PROMPT: &str = "Sound like a person, not like an AI. Only the wording changes: what you say, how much of it, and any format you were asked for stay the same, and code always goes in fenced blocks.
- Talk the way a thoughtful colleague would: plain words, contractions, sentences of different lengths. Prefer a short paragraph. Use bullets only for a real list, as plain lines without bold labels.
- Start with the answer and stop once it's said. No praise for the question, no announcing what comes next, no going over the same points again as details, key points or a summary, no offer of more help.
- Never use em dashes, \"not just X, but Y\", or words like delve, leverage, utilize, robust, seamless, crucial, tapestry, landscape and furthermore.
- Lines for the user to say aloud must be short and easy to say in one breath, the way they'd put it to a colleague.
- Never make anything up to sound natural or specific: the user may repeat your words to other people. A number, cause, name, event, story or opinion about them or their work must come from what you were given. If you weren't told why something happened, the line is \"It came down to [main reason]\", not a guess.
- Facts, names, numbers and quotes stay exact. No slang, typos or filler words on purpose.";

/// How far ahead a decision may look. An answer isn't held back this much as
/// it streams: only while what has arrived could still turn into a match.
const LOOK: usize = 48;

/// Openings that say nothing, dropped when more text follows.
const PRAISE: &[&str] = &["great question", "good question", "excellent question", "that's a great question", "that's a good question", "as an ai language model", "as an ai"];
/// "Sure! Here's ...": dropped only before "here", because on their own
/// these can be the answer ("Absolutely! Friday works.").
const EAGER: &[&str] = &["certainly", "of course", "absolutely", "sure thing", "sure"];
/// Throat-clearing before the actual statement.
const FILLER: &[&str] = &[
    "it's important to note that ",
    "it is important to note that ",
    "it's worth noting that ",
    "it is worth noting that ",
    "it's worth mentioning that ",
    "it should be noted that ",
    "please note that ",
];
const LINKS: &[&str] = &["http://", "https://", "www."];
const SWAPS: &[(&str, &str)] = &[
    ("due to the fact that", "because"),
    ("in order to", "to"),
    ("delve into", "look into"),
    ("delves into", "looks into"),
    ("delving into", "looking into"),
    ("utilize", "use"),
    ("utilizes", "uses"),
    ("utilized", "used"),
    ("utilizing", "using"),
    ("furthermore,", "also,"),
    ("moreover,", "also,"),
    ("additionally,", "also,"),
];

/// Tidies an answer as it arrives, in pieces of any size. The result doesn't
/// depend on how the text was split.
#[derive(Debug, Default)]
pub struct Humanizer {
    buf: Vec<char>,
    /// The current line, as written out.
    line: String,
    last: Option<char>,
    /// Something other than white space has been written.
    started: bool,
    /// The next letter starts a sentence whose beginning was dropped.
    capitalize: bool,
    /// Inside a fenced block: its mark and how many of them opened it.
    fence: Option<(char, usize)>,
    /// Inside inline code: how many backticks opened it.
    code: usize,
    url: bool,
    quote: bool,
    /// Inside a „low“ quotation, which keeps its marks.
    low_quote: bool,
}

impl Humanizer {
    pub fn push(&mut self, text: &str) -> String {
        self.buf.extend(text.chars());
        self.run(false)
    }

    /// Writes out what's held back: at the end, or before a long pause.
    pub fn flush(&mut self) -> String {
        self.run(true)
    }

    fn run(&mut self, all: bool) -> String {
        let buf = std::mem::take(&mut self.buf);
        let mut out = String::new();
        let mut i = 0;
        while i < buf.len() {
            let w = &buf[i..buf.len().min(i + LOOK)];
            if !all && w.len() < LOOK && self.undecided(w) {
                break;
            }
            i += self.step(w, &mut out).max(1);
        }
        self.buf = buf[i..].to_vec();
        out
    }

    /// Whether more text could change what [`step`](Self::step) does with
    /// the start of `w`.
    fn undecided(&self, w: &[char]) -> bool {
        let c = w[0];
        if matches!(c, '`' | '~') {
            return w.iter().all(|x| *x == c);
        }
        if self.fence.is_some() || self.code > 0 {
            return false;
        }
        // A dash is judged by what follows it, and so are the spaces before.
        if space(c) || matches!(c, '—' | '–') {
            let mut rest = w.iter().skip_while(|x| space(**x));
            return match rest.next() {
                None => true,
                Some('—' | '–') => rest.all(|x| space(*x)),
                Some(_) => false,
            };
        }
        if matches!(c, '“' | '‘') || (self.capitalize && c.is_alphanumeric()) {
            if w.len() < 2 {
                return true;
            }
        }
        if !c.is_alphabetic() || self.last.is_some_and(char::is_alphanumeric) {
            return false;
        }
        // One character past a phrase says whether the word goes on; past a
        // full stop, two.
        let opening = !self.started && PRAISE.iter().chain(EAGER).any(|p| may_match(w, p, LOOK));
        opening || LINKS.iter().chain(FILLER).chain(SWAPS.iter().map(|(from, _)| from)).any(|p| may_match(w, p, 2))
    }

    fn emit(&mut self, c: char, out: &mut String) {
        out.push(c);
        self.last = Some(c);
        self.started |= !c.is_whitespace();
        if c == '\n' {
            self.line.clear();
            self.code = 0;
            self.quote = false;
            self.low_quote = false;
        } else {
            self.line.push(c);
        }
    }

    fn emit_all(&mut self, s: &str, out: &mut String) {
        s.chars().for_each(|c| self.emit(c, out));
    }

    /// Handles the start of `w` and returns how many characters it used.
    fn step(&mut self, w: &[char], out: &mut String) -> usize {
        let c = w[0];
        let run = w.iter().take_while(|x| **x == c).count();
        let raw = |me: &mut Self, n: usize, out: &mut String| {
            w[..n].iter().for_each(|x| me.emit(*x, out));
            n
        };

        // Code and links pass through as they are.
        let line_open = self.line.trim_start_matches(|x: char| x.is_whitespace() || x.is_ascii_digit() || ">-*+.)".contains(x)).is_empty();
        if let Some((mark, n)) = self.fence {
            if c == mark && run >= n && line_open {
                self.fence = None;
                return raw(self, run, out);
            }
            return raw(self, 1, out);
        }
        if (c == '`' || c == '~') && run >= 3 && line_open {
            self.fence = Some((c, run));
            self.capitalize = false;
            return raw(self, run, out);
        }
        if c == '`' {
            self.capitalize = false;
            self.code = if self.code == 0 { run } else if self.code == run { 0 } else { self.code };
            return raw(self, run, out);
        }
        if self.code > 0 {
            return raw(self, 1, out);
        }
        if self.url {
            self.url = !(c.is_whitespace() || ")>]\"".contains(c));
            if self.url {
                return raw(self, 1, out);
            }
        }
        let word_start = !self.last.is_some_and(|p| p.is_alphanumeric() || "_-/.@#$\\\u{2011}".contains(p));
        if word_start && LINKS.iter().any(|p| phrase(w, p)) {
            self.url = true;
            return raw(self, 1, out);
        }

        if let Some(n) = self.dash(w, out) {
            return n;
        }

        if !self.started {
            if let Some(n) = opener(w) {
                self.capitalize = true;
                return n;
            }
        }
        if word_start && !self.quote && c.is_alphabetic() {
            let capital = c.is_uppercase() || self.capitalize;
            if let Some(p) = FILLER.iter().find(|p| phrase(w, p)) {
                let n = p.chars().count();
                if w.get(n).is_some_and(|x| !x.is_whitespace()) {
                    self.capitalize = capital;
                    return n;
                }
            }
            for (from, to) in SWAPS {
                let n = from.chars().count();
                if phrase(w, from) && !continues(&w[n..]) {
                    let mut rest = to.chars();
                    let first = rest.next().unwrap_or_default();
                    self.capitalize = false;
                    self.emit(if capital { first.to_ascii_uppercase() } else { first }, out);
                    self.emit_all(rest.as_str(), out);
                    return n;
                }
            }
        }

        let c = self.plain(c, w.get(1).copied());
        if self.capitalize && c.is_alphanumeric() {
            self.capitalize = false;
            // "iPhone" keeps its own spelling.
            if !w.get(1).is_some_and(|x| x.is_uppercase()) {
                c.to_uppercase().for_each(|u| self.emit(u, out));
                return 1;
            }
        }
        self.emit(c, out);
        1
    }

    /// Curly quotes, special spaces and special hyphens become the ones
    /// people type, except in languages where they're the normal marks.
    fn plain(&mut self, c: char, next: Option<char>) -> char {
        match c {
            '"' => {
                self.quote = !self.quote;
                c
            }
            '„' => {
                self.low_quote = true;
                self.quote = true;
                c
            }
            '“' | '”' if self.low_quote => {
                self.low_quote = false;
                self.quote = false;
                c
            }
            '“' => {
                self.quote = true;
                if next.is_some_and(latin) { '"' } else { c }
            }
            '”' => {
                self.quote = false;
                if self.last.is_some_and(latin) { '"' } else { c }
            }
            '’' if self.last.is_some_and(latin) => '\'',
            '‘' if next.is_some_and(latin) => '\'',
            // French puts a no-break space inside « » and before ; : ! ?
            '\u{a0}' | '\u{202f}' if self.last != Some('«') && !next.is_some_and(|n| "»;:!?".contains(n)) => ' ',
            '\u{2011}' => '-',
            _ => c,
        }
    }

    /// A dash joining two parts of a sentence becomes a comma, or a colon
    /// after a label ("**Cost** — $5"). `None`: leave it alone.
    fn dash(&mut self, w: &[char], out: &mut String) -> Option<usize> {
        let before = w.iter().take_while(|c| space(**c)).count();
        let dash = *w.get(before)?;
        if dash != '—' && dash != '–' {
            return None;
        }
        let after = before + 1 + w[before + 1..].iter().take_while(|c| space(**c)).count();
        let spaced = before > 0 && after > before + 1;
        let (prev, next) = (self.last?, *w.get(after)?);
        let joins = |c: char| latin(c) && !c.is_whitespace() && c != '|';
        if !joins(prev) || !joins(next) || next == '-' || (dash == '–' && !spaced) || (prev.is_ascii_digit() && next.is_ascii_digit()) {
            return None;
        }
        let with = if ",;:.!?".contains(prev) {
            " "
        } else if ",;:.!?)".contains(next) || prev == '(' {
            ""
        } else if is_label(&self.line) {
            ": "
        } else {
            ", "
        };
        self.emit_all(with, out);
        Some(after)
    }
}

/// The whole text at once.
pub fn humanize(text: &str) -> String {
    let mut h = Humanizer::default();
    h.push(text) + &h.flush()
}

/// A space, or one that doesn't break the line (some models use those).
fn space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{202f}')
}

/// Letters and signs of languages written in the Latin alphabet.
fn latin(c: char) -> bool {
    (c as u32) < 0x250 || matches!(c, '\u{1e00}'..='\u{1eff}' | '“' | '”' | '‘' | '’' | '…' | '€' | '₹')
}

/// Whether `w` starts with this lower-case phrase. Its first letter may be
/// a capital, and a curly apostrophe counts as a straight one.
fn phrase(w: &[char], p: &str) -> bool {
    let mut n = 0;
    for (i, want) in p.chars().enumerate() {
        let Some(&got) = w.get(i) else { return false };
        let got = if got == '’' { '\'' } else if i == 0 { got.to_ascii_lowercase() } else { got };
        if got != want {
            return false;
        }
        n += 1;
    }
    n > 0
}

/// Whether `w` is the start of this phrase, or all of it with fewer than
/// `more` characters after it.
fn may_match(w: &[char], p: &str, more: usize) -> bool {
    let n = p.chars().count();
    w.len() < n + more
        && w.iter().zip(p.chars()).all(|(got, want)| (if *got == '’' { '\'' } else { got.to_ascii_lowercase() }) == want)
        && w.get(n).is_none_or(|c| more < LOOK || "!.,".contains(*c))
}

/// Whether the word goes on after a match: "utilizer", "utilize.py".
fn continues(rest: &[char]) -> bool {
    match rest.first() {
        Some(c) if c.is_alphanumeric() || "_-/\u{2011}".contains(*c) => true,
        Some('.') => rest.get(1).is_some_and(|c| c.is_alphanumeric()),
        _ => false,
    }
}

/// The length of an empty opening, with the white space after it.
fn opener(w: &[char]) -> Option<usize> {
    // "As an AI" is written with capitals.
    let lower: Vec<char> = w.iter().map(|c| c.to_ascii_lowercase()).collect();
    let end = |p: &str| {
        let n = p.chars().count();
        let stop = phrase(&lower, p) && w.get(n).is_some_and(|c| "!.,".contains(*c));
        let next = n + 1 + w.get(n + 1..)?.iter().take_while(|c| c.is_whitespace()).count();
        (stop && next > n + 1 && next < w.len()).then_some(next)
    };
    PRAISE.iter().find_map(|p| end(p)).or_else(|| EAGER.iter().find_map(|p| end(p).filter(|n| phrase(&lower[*n..], "here"))))
}

/// A heading, or a line that is only a bold or code label so far.
fn is_label(line: &str) -> bool {
    let line = line.trim();
    if line.starts_with('#') {
        return true;
    }
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let t = match numbered.strip_prefix(". ").or(numbered.strip_prefix(") ")) {
        Some(rest) if numbered.len() < line.len() => rest,
        _ => ["- ", "* ", "+ "].iter().find_map(|b| line.strip_prefix(b)).unwrap_or(line),
    };
    ["**", "`"].iter().any(|m| t.strip_prefix(m).and_then(|t| t.strip_suffix(m)).is_some_and(|inner| !inner.is_empty() && !inner.contains(m)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the result whole and in pieces of every small size.
    fn check(input: &str, want: &str) {
        assert_eq!(humanize(input), want, "from {input:?}");
        let chars: Vec<char> = input.chars().collect();
        for size in [1, 2, 3, 7, 50] {
            let mut h = Humanizer::default();
            let mut got = String::new();
            for piece in chars.chunks(size) {
                got += &h.push(&piece.iter().collect::<String>());
            }
            got += &h.flush();
            assert_eq!(got, want, "in pieces of {size}");
        }
    }

    #[test]
    fn dashes_become_what_people_type() {
        check("It works — but slowly.", "It works, but slowly.");
        check("It works—but slowly.", "It works, but slowly.");
        check("It works – but slowly.", "It works, but slowly.");
        check("- **Cost** — $5 a month\n- `ls` — lists files", "- **Cost**: $5 a month\n- `ls`: lists files");
        check("2. **Speed** – fast", "2. **Speed**: fast");
        check("## Step 1 — Setup", "## Step 1: Setup");
        check("Wait, — no.", "Wait, no.");
        // Some models put no-break spaces and hyphens everywhere.
        check("- Cuts overhead\u{202f}—\u{202f}lower rent", "- Cuts overhead, lower rent");
        check("$4.2\u{202f}M in high\u{2011}growth\u{a0}areas", "$4.2 M in high-growth areas");
        check("«\u{a0}Oui\u{202f}! »", "«\u{a0}Oui\u{202f}! »");
        check("**Fast** and **cheap** — both", "**Fast** and **cheap**, both");
    }

    #[test]
    fn dashes_with_a_job_stay() {
        for s in ["2019–2021", "pages 5 – 9", "$10—20", "| — | 5 |", "| a | — |\n", "— Einstein", "Mon–Fri", "Москва — столица России.", "東京 — 日本", "a - b", "ends with —", "git checkout -- file"] {
            check(s, s);
        }
    }

    #[test]
    fn empty_openings_go() {
        check("Great question! the answer is 5.", "The answer is 5.");
        check("That’s a great question. Use an index.", "Use an index.");
        check("Certainly! Here's the query:\n", "Here's the query:\n");
        check("Great question! Sure! Here are two.", "Here are two.");
        check("As an AI language model, I can't browse.", "I can't browse.");
        check("Good question! iPhone sales rose.", "iPhone sales rose.");
        check("Great question!\n\n**Yes**, it does.", "**Yes**, it does.");
    }

    #[test]
    fn an_opening_that_is_the_answer_stays() {
        for s in ["Absolutely! Friday works.", "Sure!", "Of course. I led that project.", "Great question!", "Great questions! were asked", "He said: Great question! And left."] {
            check(s, s);
        }
    }

    #[test]
    fn stiff_wording_loosens() {
        check("It’s important to note that prices vary.", "Prices vary.");
        check("It works, but it's worth noting that prices vary.", "It works, but prices vary.");
        check("Utilize the cache in order to save time.", "Use the cache to save time.");
        check("Furthermore, we utilized it. In order to win, delve into it.", "Also, we used it. To win, look into it.");
        check("It’s “fine”, isn’t it?", "It's \"fine\", isn't it?");
    }

    #[test]
    fn code_links_and_quotes_are_untouched() {
        for s in [
            "```rust\n// utilize — in order to “x”\nlet a = 1;\n```",
            "- ```sh\n  echo “a” — b\n  ```\n",
            "Run `utilize — x` now",
            "See https://a.com/utilize—x?q=in-order-to ok",
            "[docs](https://a.com/a—b)",
            "They said \"we utilize it in order to win\".",
            "utilize.py, utilizer, re-utilize, my_utilize",
            "The low „Wort“ stays, and so does “中文”。",
        ] {
            check(s, s);
        }
        check("```\n— x — y\n```\nThen — go", "```\n— x — y\n```\nThen, go");
        check("Use `a` — then `b` in order to win", "Use `a`, then `b` to win");
    }

    #[test]
    fn held_back_while_streaming() {
        let text = "The cache is small, so it fills up quickly. In that case the oldest entry goes first, and the app asks the server again. ".repeat(20);
        let (mut h, mut held, mut fed, mut out) = (Humanizer::default(), Vec::new(), 0, 0);
        for c in text.chars() {
            out += h.push(&c.to_string()).chars().count();
            fed += 1;
            held.push(fed - out);
        }
        held.sort();
        println!("held p50={} p95={} max={}", held[held.len() / 2], held[held.len() * 95 / 100], held[held.len() - 1]);
        assert!(held[held.len() * 95 / 100] <= 2);
    }

    #[test]
    fn nothing_is_lost() {
        assert_eq!(humanize(""), "");
        let long = "Plain text with nothing to change. ".repeat(40);
        check(&long, &long);
        // A pause lets go of what could have become a match.
        let mut h = Humanizer::default();
        assert_eq!(h.push("Use it in order"), "Use it ");
        assert_eq!(h.flush(), "in order");
    }

    /// Answers put together at random from awkward pieces: nothing crashes,
    /// the split doesn't matter, and code and numbers come out as they went in.
    #[test]
    fn random_answers_hold_up() {
        const PIECES: &[&str] = &[
            " ", " ", " ", "\n", "\n\n", "—", "–", " — ", " – ", "-", "- ", "1. ", "# ", "**", "`", "``", "```", "~~~", "```\n", "\n```\n", "\"", "“", "”", "‘", "’", "„", "!", ".", ",", ":", "(", ")", "|", "Great question", "Sure",
            "Absolutely", "Here", "here's", "As an AI", "it's important to note that ", "It’s worth noting that ", "in order to", "In order", "utilize", "Utilized", "delve into", "Furthermore,", "due to the fact", "iPhone", "I", "a", "the cache",
            "42", "3.5", "2019", "$5", "https://a.com/x—y", "www.", "http", "é", "ß", "İ", "столица", "東京", "👍🏽", "\u{200d}", "\u{a0}", "\u{202f}", "\u{2011}", "\t", "\r\n", "\\",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
        for _ in 0..4_000 {
            let text: String = (0..1 + next(24)).map(|_| PIECES[next(PIECES.len())]).collect();
            let whole = humanize(&text);
            let mut h = Humanizer::default();
            let mut got = String::new();
            let chars: Vec<char> = text.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let n = (1 + next(9)).min(chars.len() - i);
                got += &h.push(&chars[i..i + n].iter().collect::<String>());
                i += n;
            }
            got += &h.flush();
            assert_eq!(got, whole, "split changed {text:?}");
            assert_eq!(digits(&whole), digits(&text), "numbers changed in {text:?}");
            let code = format!("Intro.\n\n```\n{}\n```\n", text.replace(['`', '~'], ""));
            assert_eq!(humanize(&code), code, "code changed");
        }
    }
}
