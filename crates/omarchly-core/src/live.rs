//! Live answers: when to suggest a reply to what someone in the meeting just
//! asked. A question asked while another answer is being written waits its
//! turn; one you've started answering, or that the talk has left behind, is
//! dropped.

use crate::transcript::{asks, Speaker, Utterance};
use std::time::{Duration, Instant};

/// More may follow the question: "… Take your time."
const SETTLE: Duration = Duration::from_millis(400);
/// After this the conversation has moved on.
const TOO_LATE: Duration = Duration::from_secs(25);
/// "Good question, let me see" isn't an answer yet.
const ANSWERING_WORDS: usize = 8;

#[derive(Debug, Default)]
pub struct Live {
    waiting: Option<Waiting>,
    last: Option<Instant>,
}

#[derive(Debug)]
struct Waiting {
    question: String,
    heard: Instant,
    /// When it was said, in the session.
    start_ms: u64,
    /// What you've said since.
    words: usize,
}

impl Live {
    /// A new line of the transcript.
    pub fn heard(&mut self, line: &Utterance, now: Instant) {
        match line.speaker {
            Speaker::Them if asks(&line.text) => {
                // Lines can arrive out of order; the newest question counts.
                if self.waiting.as_ref().is_none_or(|w| line.start_ms >= w.start_ms) {
                    self.waiting = Some(Waiting { question: line.text.clone(), heard: now, start_ms: line.start_ms, words: 0 });
                }
            }
            Speaker::You => {
                if let Some(w) = self.waiting.as_mut().filter(|w| line.start_ms >= w.start_ms) {
                    w.words += line.text.split_whitespace().count();
                    if w.words >= ANSWERING_WORDS {
                        self.waiting = None;
                    }
                }
            }
            _ => {}
        }
    }

    /// The question to answer now, if any. `busy`: an answer is being
    /// written. `pause`: the least time between two answers.
    pub fn next(&mut self, now: Instant, busy: bool, pause: Duration) -> Option<String> {
        let waited = now.duration_since(self.waiting.as_ref()?.heard);
        if waited > TOO_LATE {
            self.waiting = None;
            return None;
        }
        if busy || waited < SETTLE || self.last.is_some_and(|t| now.duration_since(t) < pause) {
            return None;
        }
        self.last = Some(now);
        self.waiting.take().map(|w| w.question)
    }

    /// The session ended or paused, or live answers were turned off.
    pub fn clear(&mut self) {
        self.waiting = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Duration = Duration::from_secs(10);

    fn line(speaker: Speaker, at: u64, text: &str) -> Utterance {
        Utterance { speaker, text: text.into(), start_ms: at * 1000, end_ms: at * 1000 + 900 }
    }

    fn at(start: Instant, secs: f32) -> Instant {
        start + Duration::from_secs_f32(secs)
    }

    #[test]
    fn answers_what_the_others_ask() {
        let (t, mut l) = (Instant::now(), Live::default());
        l.heard(&line(Speaker::Them, 1, "When can the new pricing go live?"), t);
        assert_eq!(l.next(at(t, 0.1), false, PAUSE), None, "more may follow");
        assert_eq!(l.next(at(t, 0.5), false, PAUSE).as_deref(), Some("When can the new pricing go live?"));
        assert_eq!(l.next(at(t, 20.0), false, PAUSE), None, "once");
        for (who, text) in [(Speaker::Them, "Right?"), (Speaker::Them, "Can you hear me?"), (Speaker::Them, "The launch went well."), (Speaker::You, "What's the budget?")] {
            l.heard(&line(who, 30, text), at(t, 30.0));
            assert_eq!(l.next(at(t, 31.0), false, PAUSE), None, "{text}");
        }
    }

    #[test]
    fn a_question_waits_for_the_answer_before_it() {
        let (t, mut l) = (Instant::now(), Live::default());
        l.heard(&line(Speaker::Them, 1, "How many seats do you need?"), t);
        assert!(l.next(at(t, 1.0), false, PAUSE).is_some());
        l.heard(&line(Speaker::Them, 5, "And who signs the contract?"), at(t, 5.0));
        assert_eq!(l.next(at(t, 6.0), true, PAUSE), None);
        assert_eq!(l.next(at(t, 8.0), false, PAUSE), None, "too soon after the last");
        assert_eq!(l.next(at(t, 11.5), false, PAUSE).as_deref(), Some("And who signs the contract?"));
        // The newest one counts.
        l.heard(&line(Speaker::Them, 12, "Is it SOC 2 certified?"), at(t, 12.0));
        l.heard(&line(Speaker::Them, 14, "Or where is the data kept?"), at(t, 14.0));
        l.heard(&line(Speaker::Them, 13, "What about backups?"), at(t, 15.0));
        assert_eq!(l.next(at(t, 22.0), false, PAUSE).as_deref(), Some("Or where is the data kept?"));
    }

    #[test]
    fn leaves_what_you_answered_or_what_has_passed() {
        let (t, mut l) = (Instant::now(), Live::default());
        l.heard(&line(Speaker::Them, 10, "What did support say?"), t);
        l.heard(&line(Speaker::You, 8, "something from before they asked that only arrived now, late"), t);
        l.heard(&line(Speaker::You, 12, "Good question, let me see."), at(t, 2.0));
        assert!(l.next(at(t, 2.5), false, PAUSE).is_some(), "not an answer yet");
        l.heard(&line(Speaker::Them, 20, "What did support say?"), at(t, 20.0));
        l.heard(&line(Speaker::You, 22, "They said the fix ships on Tuesday for everyone."), at(t, 22.0));
        assert_eq!(l.next(at(t, 23.0), false, PAUSE), None);
        l.heard(&line(Speaker::Them, 30, "And the other bug?"), at(t, 30.0));
        assert_eq!(l.next(at(t, 56.0), false, PAUSE), None);
        l.heard(&line(Speaker::Them, 60, "And the other bug?"), at(t, 60.0));
        l.clear();
        assert_eq!(l.next(at(t, 61.0), false, PAUSE), None);
    }
}
