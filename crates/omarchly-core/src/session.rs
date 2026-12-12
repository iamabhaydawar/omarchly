//! A session's Markdown record: transcript, answers and notes.

use crate::transcript::{format_clock, Utterance};

#[derive(Debug, Clone, PartialEq)]
pub struct Exchange {
    pub at_ms: u64,
    pub title: String,
    pub request: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default)]
pub struct SessionLog {
    /// Local start time, e.g. "2026-12-12 14:03".
    pub started: String,
    /// File-name stem, e.g. "2026-12-12_14-03-27".
    pub file_stem: String,
    pub mode: String,
    pub exchanges: Vec<Exchange>,
    pub notes: Option<String>,
}

impl SessionLog {
    pub fn new(started: String, file_stem: String, mode: String) -> Self {
        SessionLog { started, file_stem, mode, exchanges: Vec::new(), notes: None }
    }

    pub fn has_content(&self, transcript: &[Utterance]) -> bool {
        !transcript.is_empty() || !self.exchanges.is_empty() || self.notes.is_some()
    }

    pub fn render(&self, transcript: &[Utterance]) -> String {
        let mut s = format!("# Omarchly session, {}\n\n- Mode: {}\n", self.started, self.mode);
        if let Some(last) = transcript.last() {
            s.push_str(&format!("- Length: {}\n", format_clock(last.end_ms)));
        }
        if let Some(notes) = &self.notes {
            s.push_str("\n## Notes\n\n");
            s.push_str(notes.trim());
            s.push('\n');
        }
        if !transcript.is_empty() {
            s.push_str("\n## Transcript\n\n");
            for u in transcript {
                s.push_str(&format!("**[{}] {}:** {}\n\n", format_clock(u.start_ms), u.speaker.label(), u.text));
            }
        }
        if !self.exchanges.is_empty() {
            s.push_str("\n## Assistant\n");
            for e in &self.exchanges {
                s.push_str(&format!("\n### [{}] {}\n\n> {}\n\n{}\n", format_clock(e.at_ms), e.title, e.request.replace('\n', " "), e.answer.trim()));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Speaker;

    #[test]
    fn renders_all_sections() {
        let mut log = SessionLog::new("2026-12-12 14:03".into(), "2026-12-12_14-03-00".into(), "Meeting".into());
        let t = vec![Utterance { speaker: Speaker::Them, text: "Hello there".into(), start_ms: 1000, end_ms: 2500 }];
        assert!(log.has_content(&t));
        log.exchanges.push(Exchange { at_ms: 3000, title: "Assist".into(), request: "help".into(), answer: "Say hi.".into() });
        log.notes = Some("- Summary".into());
        let md = log.render(&t);
        assert!(md.starts_with("# Omarchly session, 2026-12-12 14:03"));
        assert!(md.contains("**[00:01] Them:** Hello there"));
        assert!(md.contains("### [00:03] Assist"));
        assert!(md.find("## Notes").unwrap() < md.find("## Transcript").unwrap());
        assert!(!SessionLog::default().has_content(&[]));
    }
}
