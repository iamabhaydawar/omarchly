//! Finds the parts of a long text that matter for a question, when all of
//! it doesn't fit in a request. Words are matched, weighed by how rare they
//! are in the text (BM25): it works offline, at once, in any language.

use crate::attach::thousands;
use crate::history::STOPWORDS;
use std::collections::HashMap;
use std::ops::Range;

/// About how long a passage is, in bytes.
const PASSAGE: usize = 1_200;
/// Words taken from the conversation, newest first.
const MOST_TERMS: usize = 60;
/// A word of the question counts this much more than one from the talk
/// around it.
const ASKED: f64 = 3.0;

const SHORT_WORDS: &[&str] = &[
    "is", "it", "of", "to", "in", "on", "at", "by", "or", "an", "as", "be", "if", "we", "us", "so", "my", "no", "up", "he", "am", "re", "ll", "ve", "just",
    "like", "yeah", "okay", "ok", "um", "uh", "then", "than", "also", "been", "being", "more", "some", "very", "think", "know", "going", "want", "really",
    "explain", "please", "summarize", "summary", "document", "file", "files",
];

/// What the file is being read for.
#[derive(Debug, Clone, Default)]
pub struct Query {
    terms: HashMap<String, f64>,
}

impl Query {
    /// `asked` is the question; `around` what was said lately, which tells
    /// what it's about when it's short or there is none ("Assist").
    pub fn new(asked: &str, around: &str) -> Query {
        let mut terms = HashMap::new();
        let mut context = words(around);
        context.reverse();
        for w in context {
            if terms.len() >= MOST_TERMS {
                break;
            }
            terms.entry(w).or_insert(1.0);
        }
        for w in words(asked) {
            terms.insert(w, ASKED);
        }
        Query { terms }
    }
}

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    each_word(text, |w| {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    });
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xac00..=0xd7af)
}

/// Every word worth matching, lowercase and without its ending. Chinese and
/// Japanese don't separate words, so there it's each pair of characters.
fn each_word(text: &str, mut f: impl FnMut(&str)) {
    let mut word = String::new();
    let mut before: Option<char> = None;
    for c in text.chars().chain(std::iter::once(' ')) {
        if is_cjk(c) {
            end_word(&mut word, &mut f);
            if let Some(b) = before {
                f(&String::from_iter([b, c]));
            }
            before = Some(c);
            continue;
        }
        before = None;
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else {
            end_word(&mut word, &mut f);
        }
    }
}

fn end_word(word: &mut String, f: &mut impl FnMut(&str)) {
    let number = word.bytes().all(|b| b.is_ascii_digit());
    if !word.is_empty() && (number || word.len() > 1) && !SHORT_WORDS.contains(&word.as_str()) && !STOPWORDS.contains(&word.as_str()) {
        f(stem(word));
    }
    word.clear();
}

/// The word without a common English ending, so "pricing" finds "price"
/// and "invoices" finds "invoice".
fn stem(w: &str) -> &str {
    if !w.is_ascii() || w.len() < 4 || w.ends_with("ss") {
        return w;
    }
    for end in ["ing", "ies", "ied", "ed", "es", "s", "e", "y"] {
        if let Some(s) = w.strip_suffix(end) {
            if s.len() >= 3 {
                // "planned", "running"; but "selling".
                let b = s.as_bytes();
                let doubled = matches!(end, "ing" | "ed") && s.len() > 3 && b[s.len() - 1] == b[s.len() - 2] && !b"lsz".contains(&b[s.len() - 1]);
                return if doubled { &s[..s.len() - 1] } else { s };
            }
        }
    }
    w
}

/// The text in passages that end where a paragraph, line or sentence does.
fn passages(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    while text.len() - start > PASSAGE * 3 / 2 {
        let limit = floor(text, start + PASSAGE * 3 / 2);
        let from = floor(text, start + PASSAGE / 2);
        let window = &text[from..limit];
        let end = ["\n\n", "\n", ". ", "。", " "].iter().find_map(|stop| window.rfind(stop).map(|i| from + i + stop.len())).unwrap_or(limit);
        out.push(start..end);
        start = end;
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out
}

fn floor(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// How well each part answers the query; 0 for no word in common. `common`:
/// a word in more than this share of the parts says nothing.
fn scores(text: &str, parts: &[Range<usize>], query: &Query, common: f64) -> Vec<f64> {
    let ids: HashMap<&str, usize> = query.terms.keys().enumerate().map(|(i, t)| (t.as_str(), i)).collect();
    let mut weight = vec![0.0; ids.len()];
    for (t, i) in &ids {
        weight[*i] = query.terms[*t];
    }
    let mut counts: Vec<Vec<(usize, f64)>> = Vec::with_capacity(parts.len());
    let mut found_in = vec![0.0; ids.len()];
    for p in parts {
        let mut count: Vec<(usize, f64)> = Vec::new();
        each_word(&text[p.clone()], |w| {
            if let Some(i) = ids.get(w) {
                match count.iter_mut().find(|(id, _)| id == i) {
                    Some((_, n)) => *n += 1.0,
                    None => count.push((*i, 1.0)),
                }
            }
        });
        for (i, _) in &count {
            found_in[*i] += 1.0;
        }
        counts.push(count);
    }
    let n = parts.len() as f64;
    let average = (text.len() as f64 / n.max(1.0)).max(1.0);
    let (k, b) = (1.2, 0.75);
    counts
        .iter()
        .zip(parts)
        .map(|(count, p)| {
            let length = k * (1.0 - b + b * p.len() as f64 / average);
            count
                .iter()
                .filter(|(i, _)| found_in[*i] <= (n * common).max(1.0))
                .map(|(i, tf)| weight[*i] * (1.0 + (n - found_in[*i] + 0.5) / (found_in[*i] + 0.5)).ln() * tf * (k + 1.0) / (tf + length))
                .sum()
        })
        .collect()
}

/// The numbers of the parts with a score, best first.
fn ranked(scores: &[f64]) -> Vec<usize> {
    let mut best: Vec<usize> = (0..scores.len()).filter(|i| scores[*i] > 0.0).collect();
    best.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    best
}

/// The passages that matter for the query, in the order they're in, with
/// what's left out marked. At most about `budget` bytes.
pub fn excerpts(text: &str, query: &Query, budget: usize) -> String {
    let parts = passages(text);
    let best = ranked(&scores(text, &parts, query, 1.0));
    let found = !best.is_empty();
    let mut wanted: Vec<usize> = Vec::new();
    if found {
        // The start says what the text is. The best ones come with what's
        // around them, so a table keeps its heading.
        wanted.extend([best[0], 0]);
        for i in best.iter().take(3) {
            wanted.extend([*i, i + 1, i.saturating_sub(1)]);
        }
        wanted.extend(&best);
    } else {
        // Nothing to look for ("summarize this"): some of every part.
        // The end comes second, so there's always room for it.
        let fit = (budget * parts.len() / text.len().max(1)).clamp(1, parts.len());
        wanted.extend([0, parts.len() - 1]);
        wanted.extend((0..fit).map(|i| i * (parts.len() - 1) / (fit - 1).max(1)));
    }
    let mut keep = vec![false; parts.len()];
    let mut left = budget;
    for i in wanted {
        if i >= parts.len() || keep[i] || parts[i].len() > left {
            continue;
        }
        keep[i] = true;
        left -= parts[i].len();
    }
    let what = if found { "the passages closest to the question" } else { "passages from all of it" };
    let kept: usize = parts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| p.len()).sum();
    let mut out = format!("[Too long to include whole: these are {what}, {} of {} characters. Say so if the answer may be in a part that's left out.]\n", thousands(kept), thousands(text.len()));
    let mut skipped = 0;
    for (p, k) in parts.iter().zip(&keep) {
        if !k {
            skipped += p.len();
            continue;
        }
        if skipped > 0 {
            out.push_str(&format!("\n[… {} characters left out …]\n", thousands(skipped)));
            skipped = 0;
        }
        out.push_str(&text[p.clone()]);
    }
    if skipped > 0 {
        out.push_str(&format!("\n[… {} characters left out …]", thousands(skipped)));
    }
    out
}

/// The rows of a table (as CSV) that match the query, in order, each sheet's
/// under its name; empty when none do. At most about `budget` bytes.
pub fn rows(csv: &str, query: &Query, budget: usize) -> String {
    let mut lines = Vec::new();
    let mut at = 0;
    for line in csv.split_inclusive('\n') {
        lines.push(at..at + line.len());
        at += line.len();
    }
    // A word that's in a third of the rows doesn't pick any.
    let mut keep = vec![false; lines.len()];
    let mut left = budget;
    for i in ranked(&scores(csv, &lines, query, 0.3)) {
        if left < lines[i].len() {
            break;
        }
        left -= lines[i].len();
        keep[i] = true;
    }
    let mut out = String::new();
    let mut sheet = None;
    for (i, line) in lines.iter().enumerate() {
        let text = &csv[line.clone()];
        if text.starts_with("### Sheet: ") {
            sheet = Some(text);
        } else if keep[i] {
            out.push_str(sheet.take().unwrap_or(""));
            out.push_str(text);
        }
    }
    out
}

/// Splits a budget over texts of these lengths: short ones get all they
/// need, and long ones share the rest evenly.
pub fn shares(lengths: &[usize], budget: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..lengths.len()).collect();
    order.sort_by_key(|i| lengths[*i]);
    let mut out = vec![0; lengths.len()];
    let mut left = budget;
    for (done, i) in order.iter().enumerate() {
        let even = left / (lengths.len() - done);
        out[*i] = lengths[*i].min(even);
        left -= out[*i];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long handbook with one useful paragraph in chapter 70.
    fn handbook() -> String {
        (0..100)
            .map(|i| {
                let fact = if i == 70 { "Employees may carry over 12 unused vacation days until March.\n" } else { "" };
                format!("Chapter {i}\n\nThis part covers general rules for the office, the kitchen and the parking spaces. {}\n{fact}\n", "Please keep things tidy. ".repeat(30))
            })
            .collect()
    }

    #[test]
    fn finds_the_passage_that_answers() {
        let text = handbook();
        let found = excerpts(&text, &Query::new("How many vacation days carry over?", ""), 6_000);
        assert!(found.contains("carry over 12 unused vacation days"), "{found}");
        assert!(found.contains("Chapter 0\n"), "the start is always there");
        assert!(found.contains("characters left out"));
        assert!(found.len() < 7_000, "{}", found.len());
    }

    #[test]
    fn what_was_said_helps_when_nothing_is_asked() {
        let found = excerpts(&handbook(), &Query::new("", "Them: so can I move my vacation to next year?"), 6_000);
        assert!(found.contains("carry over 12 unused"));
        // The question counts for more than the talk.
        let text = format!("{}\nThe parking fee is 40 euros.\n{}\nVacation vacation vacation.\n{}", "a b c. ".repeat(300), "d e f. ".repeat(300), "g h i. ".repeat(300));
        let found = excerpts(&text, &Query::new("what's the parking fee", "vacation"), 1_900);
        assert!(found.contains("40 euros") && !found.contains("Vacation"), "{found}");
    }

    #[test]
    fn without_anything_to_look_for_every_part_is_sampled() {
        let found = excerpts(&handbook(), &Query::new("summarize this document", ""), 12_000);
        assert!(found.contains("from all of it"));
        assert!(found.contains("Chapter 0\n"));
        for tens in [3, 5, 9] {
            assert!((0..10).any(|i| found.contains(&format!("Chapter {tens}{i}\n"))), "{tens}0s");
        }
    }

    #[test]
    fn endings_and_other_languages_match() {
        for (a, b) in [("pricing", "price"), ("invoices", "invoice"), ("policies", "policy"), ("planned", "plans"), ("selling", "sells")] {
            assert_eq!(stem(a), stem(b), "{a} {b}");
        }
        assert_eq!(words("Q3 in 2026, the C"), ["q3", "2026"]);
        assert_eq!(words("返品は三十日"), ["返品", "品は", "は三", "三十", "十日"]);
        let text = format!("{}返品は三十日以内です。{}", "営業時間は九時からです。".repeat(300), "駐車場は無料です。".repeat(300));
        assert!(excerpts(&text, &Query::new("返品の期限", ""), 4_000).contains("三十日以内"));
    }

    #[test]
    fn passages_cover_all_of_any_text() {
        for text in ["".to_string(), "x".repeat(10_000), "é".repeat(5_000), handbook(), "a\n".repeat(4_000)] {
            let parts = passages(&text);
            assert_eq!(parts.iter().map(|p| &text[p.clone()]).collect::<String>(), text);
            assert!(parts.iter().all(|p| !p.is_empty() && p.len() <= PASSAGE * 3 / 2));
        }
    }

    #[test]
    fn rows_that_match_come_under_their_sheet() {
        let mut csv = String::from("### Sheet: People (500 rows)\nname,city\n");
        for i in 0..500 {
            csv.push_str(&format!("Person {i},Berlin\n"));
        }
        csv.push_str("### Sheet: Offices (2 rows)\ncity,rent\nLisbon,4000\nBerlin,9000\n");
        assert_eq!(rows(&csv, &Query::new("rent in Lisbon", ""), 1_000), "### Sheet: Offices (2 rows)\ncity,rent\nLisbon,4000\n");
        assert_eq!(rows(&csv, &Query::new("person 77", ""), 1_000), "### Sheet: People (500 rows)\nPerson 77,Berlin\n");
        assert_eq!(rows(&csv, &Query::new("total", ""), 1_000), "");
    }

    #[test]
    fn short_files_get_all_they_need() {
        assert_eq!(shares(&[100, 5_000, 9_000], 6_100), [100, 3_000, 3_000]);
        assert_eq!(shares(&[10, 20], 1_000), [10, 20]);
        assert_eq!(shares(&[], 10), Vec::<usize>::new());
    }

    /// `cargo test --release -p omarchly-core speed_on_a_huge_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed_on_a_huge_file() {
        let text = handbook().repeat(500);
        let start = std::time::Instant::now();
        excerpts(&text, &Query::new("vacation days", &"some words that were said about budget planning ".repeat(50)), 300_000);
        println!("{} MB in {:?}", text.len() >> 20, start.elapsed());
    }
}
