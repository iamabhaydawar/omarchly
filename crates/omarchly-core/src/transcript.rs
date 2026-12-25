//! The live two-speaker transcript.
//!
//! "You" is the microphone; "Them" is whatever the speakers play (the call).
//! Without headphones the mic also hears the call, so a mic line that repeats
//! a recent "Them" line is dropped as echo. Whisper's well-known phantom
//! phrases on near-silence are dropped too.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speaker {
    You,
    Them,
}

impl Speaker {
    pub fn label(self) -> &'static str {
        match self {
            Speaker::You => "You",
            Speaker::Them => "Them",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Utterance {
    pub speaker: Speaker,
    pub text: String,
    /// Milliseconds since the session started.
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Transcript {
    items: Vec<Utterance>,
}

/// Phrases Whisper tends to invent from silence or noise.
const PHANTOMS: &[&str] = &[
    "thank you",
    "thanks for watching",
    "thank you for watching",
    "thanks for watching and see you next time",
    "please subscribe",
    "subscribe to my channel",
    "you",
    "bye",
    "okay",
    "so",
    "uh",
    "um",
    "hmm",
    "music",
    "applause",
    "silence",
    "subtitles by the amara org community",
];

const ECHO_WINDOW_MS: u64 = 8_000;
const ECHO_SIMILARITY: f32 = 0.6;

pub fn normalize(text: &str) -> String {
    let lowered: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' })
        .collect();
    lowered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True for empty text, bracketed sound tags and Whisper's phantom phrases.
pub fn is_phantom(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if (trimmed.starts_with('[') && trimmed.ends_with(']')) || (trimmed.starts_with('(') && trimmed.ends_with(')')) {
        return true;
    }
    let norm = normalize(trimmed);
    norm.is_empty() || PHANTOMS.contains(&norm.as_str())
}

/// Word-set Jaccard similarity between two lines, 0.0..=1.0.
pub fn similarity(a: &str, b: &str) -> f32 {
    let na = normalize(a);
    let nb = normalize(b);
    let wa: std::collections::HashSet<&str> = na.split(' ').filter(|w| !w.is_empty()).collect();
    let wb: std::collections::HashSet<&str> = nb.split(' ').filter(|w| !w.is_empty()).collect();
    if wa.is_empty() || wb.is_empty() {
        return 0.0;
    }
    let inter = wa.intersection(&wb).count() as f32;
    let union = wa.union(&wb).count() as f32;
    inter / union
}

const QUESTION_STARTS: &[&str] = &[
    "what", "why", "how", "when", "where", "who", "whom", "whose", "which", "can you", "could you", "would you",
    "will you", "do you", "did you", "does", "are you", "is there", "is it", "have you", "should", "tell me",
    "explain", "walk me through", "describe", "give me", "any thoughts", "thoughts on",
];

/// A light heuristic for "the other side just asked something".
pub fn looks_like_question(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.ends_with('?') {
        return true;
    }
    let norm = normalize(trimmed);
    if norm.split(' ').count() < 3 {
        return false;
    }
    QUESTION_STARTS.iter().any(|q| norm.starts_with(q) && norm[q.len()..].starts_with(' '))
}

impl Transcript {
    pub fn new() -> Self {
        Transcript::default()
    }

    pub fn items(&self) -> &[Utterance] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Puts back a saved transcript as it was (already filtered when saved).
    pub fn restore(&mut self, mut items: Vec<Utterance>) {
        items.sort_by_key(|u| u.start_ms);
        self.items = items;
    }

    /// Adds a transcribed line in time order. Returns the stored line, or
    /// `None` when it was dropped as a phantom or as echo.
    pub fn push(&mut self, utterance: Utterance) -> Option<Utterance> {
        let text = utterance.text.trim().to_string();
        if is_phantom(&text) {
            return None;
        }
        let utterance = Utterance { text, ..utterance };
        if utterance.speaker == Speaker::You && self.is_echo(&utterance) {
            return None;
        }
        let pos = self.items.partition_point(|u| u.start_ms <= utterance.start_ms);
        self.items.insert(pos, utterance.clone());
        Some(utterance)
    }

    fn is_echo(&self, mine: &Utterance) -> bool {
        self.items.iter().rev().take(12).any(|u| {
            u.speaker == Speaker::Them
                && u.end_ms + ECHO_WINDOW_MS >= mine.start_ms
                && mine.end_ms + ECHO_WINDOW_MS >= u.start_ms
                && similarity(&u.text, &mine.text) >= ECHO_SIMILARITY
        })
    }

    /// The most recent lines, oldest first, within `max_chars`.
    pub fn excerpt(&self, max_chars: usize) -> String {
        let mut lines: Vec<String> = Vec::new();
        let mut used = 0;
        for u in self.items.iter().rev() {
            let line = format!("[{}] {}: {}", format_clock(u.start_ms), u.speaker.label(), u.text);
            if used + line.len() + 1 > max_chars && !lines.is_empty() {
                break;
            }
            used += line.len() + 1;
            lines.push(line);
        }
        lines.reverse();
        lines.join("\n")
    }

    pub fn last(&self) -> Option<&Utterance> {
        self.items.last()
    }
}

/// `mm:ss`, or `h:mm:ss` past an hour.
pub fn format_clock(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(speaker: Speaker, text: &str, start: u64) -> Utterance {
        Utterance { speaker, text: text.into(), start_ms: start, end_ms: start + 2000 }
    }

    #[test]
    fn drops_phantoms() {
        let mut t = Transcript::new();
        assert!(t.push(u(Speaker::Them, " Thank you. ", 0)).is_none());
        assert!(t.push(u(Speaker::Them, "[Music]", 0)).is_none());
        assert!(t.push(u(Speaker::Them, "Thank you for joining, let's start.", 0)).is_some());
    }

    #[test]
    fn drops_mic_echo_of_the_call() {
        let mut t = Transcript::new();
        t.push(u(Speaker::Them, "Can you walk me through the quarterly numbers?", 1000));
        assert!(t.push(u(Speaker::You, "can you walk me through the quarterly numbers", 1300)).is_none());
        assert!(t.push(u(Speaker::You, "Sure, revenue grew twelve percent.", 4000)).is_some());
        // The same words much later are a real repeat, not echo.
        assert!(t.push(u(Speaker::You, "Can you walk me through the quarterly numbers?", 60_000)).is_some());
    }

    #[test]
    fn keeps_time_order() {
        let mut t = Transcript::new();
        t.push(u(Speaker::Them, "second line here", 5000));
        t.push(u(Speaker::You, "first line here", 1000));
        assert_eq!(t.items()[0].text, "first line here");
    }

    #[test]
    fn excerpt_keeps_newest_lines() {
        let mut t = Transcript::new();
        for i in 0..50 {
            t.push(u(Speaker::Them, &format!("line number {i} with some words"), i * 3000));
        }
        let ex = t.excerpt(200);
        assert!(ex.len() <= 200);
        assert!(ex.ends_with("line number 49 with some words"));
        assert!(ex.contains("Them:"));
    }

    #[test]
    fn question_heuristic() {
        assert!(looks_like_question("So what's your timeline?"));
        assert!(looks_like_question("Tell me about the migration plan"));
        assert!(looks_like_question("how would you scale this service"));
        assert!(!looks_like_question("That sounds great."));
        assert!(!looks_like_question("Whatever works"));
    }

    #[test]
    fn clock_format() {
        assert_eq!(format_clock(65_000), "01:05");
        assert_eq!(format_clock(3_725_000), "1:02:05");
    }
}
