//! Sessions: the live log the engine keeps, and the saved record the
//! dashboard lists (`<id>.json`, with a readable `<id>.md` next to it).

use crate::calendar::Attendee;
use crate::transcript::{format_clock, Utterance};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Exchange {
    pub at_ms: u64,
    pub title: String,
    pub request: String,
    pub answer: String,
}

impl Exchange {
    /// What the user asked in their own words; empty for a button such as
    /// Assist. See [`crate::prompts::Action::history_text`].
    pub fn question(&self) -> &str {
        match self.title.as_str() {
            "Answer" => &self.request,
            "Screen" => self.request.strip_prefix("[About the screen] ").unwrap_or(""),
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SessionLog {
    /// Local start time, e.g. "2026-12-12 14:03".
    pub started: String,
    /// File-name stem and id, e.g. "2026-12-12_14-03-27".
    pub file_stem: String,
    /// Start as Unix seconds.
    pub started_unix: i64,
    pub mode: String,
    pub exchanges: Vec<Exchange>,
    /// Notes that aren't saved yet: once they are, the saved session has
    /// them, where you may have changed them.
    pub notes: Option<String>,
    /// How many lines of the transcript they cover.
    pub notes_lines: usize,
    /// The calendar meeting this session belongs to, if any.
    pub meeting: Option<MeetingRef>,
}

/// The calendar meeting a session was part of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MeetingRef {
    pub id: String,
    pub title: String,
    /// When it was, as shown ("Friday 07:00").
    pub when: String,
    pub attendees: Vec<Attendee>,
    pub description: String,
    pub brief: String,
}

impl SessionLog {
    pub fn new(started: String, file_stem: String, mode: String) -> Self {
        SessionLog { started, file_stem, mode, ..Default::default() }
    }

    pub fn has_content(&self, transcript: &[Utterance]) -> bool {
        !transcript.is_empty() || !self.exchanges.is_empty() || self.notes.is_some()
    }

    /// The record to save. Title, overview and the user's own notes come from
    /// the saved file, so saving again never loses them.
    pub fn record(&self, transcript: &[Utterance]) -> SessionRecord {
        let last_line = transcript.last().map(|u| u.end_ms).unwrap_or(0);
        let last_answer = self.exchanges.last().map(|e| e.at_ms).unwrap_or(0);
        SessionRecord {
            version: 1,
            id: self.file_stem.clone(),
            started: self.started.clone(),
            started_unix: self.started_unix,
            duration_ms: last_line.max(last_answer),
            mode: self.mode.clone(),
            transcript: transcript.to_vec(),
            exchanges: self.exchanges.clone(),
            notes: self.notes.clone(),
            notes_lines: self.notes_lines,
            meeting: self.meeting.clone(),
            ..Default::default()
        }
    }

    pub fn render(&self, transcript: &[Utterance]) -> String {
        self.record(transcript).to_markdown()
    }

    /// Picks a saved session back up: same id (so saving updates its file),
    /// start, mode, answers and meeting. Its notes stay in the file.
    pub fn from_record(rec: &SessionRecord) -> SessionLog {
        SessionLog {
            started: rec.started.clone(),
            file_stem: rec.id.clone(),
            started_unix: rec.started_unix,
            mode: rec.mode.clone(),
            exchanges: rec.exchanges.clone(),
            notes: None,
            notes_lines: 0,
            meeting: rec.meeting.clone(),
        }
    }
}

/// Where a session stands with no speech and no questions for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdlePhase {
    Active,
    /// "Are you still there?": it ends in this many seconds.
    Warn(u64),
    End,
}

/// After `limit_mins` quiet minutes the session is warned about, and it ends
/// `grace_secs` later unless something happens. A limit of 0 never ends it.
pub fn idle_phase(idle_secs: u64, limit_mins: u32, grace_secs: u64) -> IdlePhase {
    if limit_mins == 0 {
        return IdlePhase::Active;
    }
    let limit = limit_mins as u64 * 60;
    if idle_secs < limit {
        IdlePhase::Active
    } else if idle_secs < limit + grace_secs {
        IdlePhase::Warn(limit + grace_secs - idle_secs)
    } else {
        IdlePhase::End
    }
}

/// A saved session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SessionRecord {
    pub version: u32,
    pub id: String,
    /// A short title written by the model after the session (or by you).
    pub title: String,
    /// One or two sentences on what it was about.
    pub overview: String,
    pub started: String,
    pub started_unix: i64,
    pub duration_ms: u64,
    pub mode: String,
    pub transcript: Vec<Utterance>,
    pub exchanges: Vec<Exchange>,
    /// Meeting notes written by the model, and edited by you.
    pub notes: Option<String>,
    /// How many lines of the transcript they were written from.
    pub notes_lines: usize,
    /// You changed them, so they're never written over by themselves.
    pub notes_edited: bool,
    /// Notes you typed yourself in the dashboard.
    pub my_notes: String,
    /// The calendar meeting it was part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting: Option<MeetingRef>,
}

impl SessionRecord {
    pub fn from_json(text: &str) -> Result<SessionRecord, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Keeps what only exists in the saved copy: the title and overview, your
    /// notes, and model notes when this copy has none.
    pub fn merge_saved(&mut self, saved: &SessionRecord) {
        if self.title.is_empty() {
            self.title = saved.title.clone();
        }
        if self.overview.is_empty() {
            self.overview = saved.overview.clone();
        }
        if self.my_notes.is_empty() {
            self.my_notes = saved.my_notes.clone();
        }
        if self.notes.is_none() {
            self.notes = saved.notes.clone();
            self.notes_lines = saved.notes_lines;
            self.notes_edited = saved.notes_edited;
        }
        if self.meeting.is_none() {
            self.meeting = saved.meeting.clone();
        }
    }

    /// Whether someone (by email) was invited to this session's meeting.
    pub fn with_person(&self, email: &str) -> bool {
        self.meeting.as_ref().is_some_and(|m| m.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(email)))
    }

    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.trim().to_string();
        }
        if let Some(m) = self.meeting.as_ref().filter(|m| !m.title.trim().is_empty()) {
            return m.title.trim().to_string();
        }
        self.exchanges
            .iter()
            .map(|e| e.request.trim())
            .find(|r| !r.is_empty() && !r.starts_with('['))
            .map(|r| {
                let short: String = r.chars().take(48).collect();
                if short.len() < r.len() {
                    format!("{short}…")
                } else {
                    short
                }
            })
            .unwrap_or_else(|| "Untitled session".into())
    }

    /// The transcript as plain lines, for copying and for prompts.
    pub fn transcript_text(&self) -> String {
        self.transcript.iter().map(|u| format!("[{}] {}: {}", format_clock(u.start_ms), u.speaker.label(), u.text)).collect::<Vec<_>>().join("\n")
    }

    fn words_said(&self) -> usize {
        self.transcript.iter().map(|u| u.text.split_whitespace().count()).sum()
    }

    /// Whether there's enough to give it a title.
    pub fn worth_titling(&self) -> bool {
        self.words_said() >= 25 || !self.exchanges.is_empty()
    }

    /// Whether notes should be written when it ends: enough was said, more
    /// than the notes it has cover, and you haven't edited those.
    pub fn wants_notes(&self) -> bool {
        let covered = self.notes.as_ref().is_some_and(|n| !n.trim().is_empty()) && self.transcript.len() <= self.notes_lines;
        self.words_said() >= 40 && !covered && !self.notes_edited
    }

    /// Puts in notes the model wrote from the first `lines` lines.
    pub fn set_notes(&mut self, text: &str, lines: usize) {
        self.notes = Some(text.trim().to_string());
        self.notes_lines = lines;
        self.notes_edited = false;
    }

    /// Puts in the notes as you changed them.
    pub fn edit_notes(&mut self, text: &str) {
        self.notes = Some(text.trim().to_string()).filter(|t| !t.is_empty());
        self.notes_edited = true;
    }

    /// Lowercase text searched by the dashboard.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        let people: String = self.meeting.iter().flat_map(|m| m.attendees.iter()).map(|a| format!("{} {} ", a.name, a.email)).collect();
        let hay = [self.display_title(), self.overview.clone(), self.mode.clone(), self.my_notes.clone(), self.notes.clone().unwrap_or_default(), people];
        hay.iter().any(|h| h.to_lowercase().contains(&q))
            || self.transcript.iter().any(|u| u.text.to_lowercase().contains(&q))
            || self.exchanges.iter().any(|e| e.request.to_lowercase().contains(&q) || e.answer.to_lowercase().contains(&q))
    }

    pub fn to_markdown(&self) -> String {
        let heading = if self.title.trim().is_empty() {
            format!("Omarchly session, {}", self.started)
        } else {
            format!("{} ({})", self.title.trim(), self.started)
        };
        let mut s = format!("# {heading}\n\n- Mode: {}\n", self.mode);
        if self.duration_ms > 0 {
            s.push_str(&format!("- Length: {}\n", format_clock(self.duration_ms)));
        }
        if !self.overview.trim().is_empty() {
            s.push_str(&format!("\n{}\n", self.overview.trim()));
        }
        if let Some(notes) = &self.notes {
            s.push_str("\n## Notes\n\n");
            s.push_str(notes.trim());
            s.push('\n');
        }
        if !self.my_notes.trim().is_empty() {
            s.push_str("\n## My notes\n\n");
            s.push_str(self.my_notes.trim());
            s.push('\n');
        }
        if !self.transcript.is_empty() {
            s.push_str("\n## Transcript\n\n");
            for u in &self.transcript {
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

/// "4:11:52" or "18:36": the badge on each row.
pub fn duration_badge(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Parses the model's reply to the title prompt: the first line is the
/// title, the rest the overview.
pub fn parse_title_reply(reply: &str) -> (String, String) {
    let mut lines = reply.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
    let clean = |s: &str| {
        s.trim_start_matches('#')
            .trim()
            .trim_start_matches("Title:")
            .trim_start_matches("**Title:**")
            .trim()
            .trim_matches(|c| c == '*' || c == '"' || c == '\'')
            .trim()
            .to_string()
    };
    let title: String = lines.next().map(clean).unwrap_or_default().chars().take(70).collect();
    let overview = lines.map(|l| l.trim_start_matches("Overview:").trim()).collect::<Vec<_>>().join(" ");
    (title, overview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Speaker;

    #[test]
    fn a_saved_question_reads_as_it_was_asked() {
        use crate::prompts::Action;
        let saved = |a: Action| Exchange { title: a.title().into(), request: a.history_text(), ..Exchange::default() }.question().to_string();
        assert_eq!(saved(Action::Ask("[1, 2] sorted?".into())), "[1, 2] sorted?");
        assert_eq!(saved(Action::Screen(Some("what is this".into()))), "what is this");
        for button in [Action::Assist, Action::Screen(None), Action::Notes, Action::Say, Action::FollowUps, Action::Recap] {
            assert_eq!(saved(button), "");
        }
    }

    #[test]
    fn resumes_a_saved_session_and_counts_down_when_idle() {
        let rec = SessionRecord {
            id: "2026-12-01_10-00-00".into(),
            started: "2026-12-01 10:00".into(),
            started_unix: 5,
            mode: "Sales".into(),
            notes: Some("n".into()),
            exchanges: vec![Exchange { at_ms: 9, title: "Ask".into(), request: "q".into(), answer: "a".into() }],
            ..Default::default()
        };
        let log = SessionLog::from_record(&rec);
        assert_eq!((log.file_stem.as_str(), log.started_unix, log.mode.as_str()), ("2026-12-01_10-00-00", 5, "Sales"));
        let again = log.record(&[]);
        assert_eq!((again.id, again.exchanges), (rec.id, rec.exchanges));
        // They stay in the saved session, where you may have edited them.
        assert_eq!(again.notes, None);
        assert_eq!(idle_phase(299, 5, 60), IdlePhase::Active);
        assert_eq!(idle_phase(300, 5, 60), IdlePhase::Warn(60));
        assert_eq!(idle_phase(345, 5, 60), IdlePhase::Warn(15));
        assert_eq!(idle_phase(360, 5, 60), IdlePhase::End);
        assert_eq!(idle_phase(99_999, 0, 60), IdlePhase::Active);
    }

    fn line(t: &str, at: u64) -> Utterance {
        Utterance { speaker: Speaker::Them, text: t.into(), start_ms: at, end_ms: at + 1500 }
    }

    #[test]
    fn renders_all_sections() {
        let mut log = SessionLog::new("2026-12-12 14:03".into(), "2026-12-12_14-03-00".into(), "Meeting".into());
        let t = vec![line("Hello there", 1000)];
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

    #[test]
    fn record_round_trips_and_merges() {
        let mut log = SessionLog::new("2026-12-12 14:03".into(), "id1".into(), "Sales".into());
        log.exchanges.push(Exchange { at_ms: 9000, title: "Answer".into(), request: "What is our churn rate this quarter?".into(), answer: "4%".into() });
        let rec = log.record(&[line("hi", 2000)]);
        assert_eq!(rec.duration_ms, 9000);
        assert_eq!(rec.display_title(), "What is our churn rate this quarter?");
        let back = SessionRecord::from_json(&rec.to_json()).unwrap();
        assert_eq!(back, rec);

        let saved = SessionRecord { title: "Churn review".into(), my_notes: "call Sam".into(), ..Default::default() };
        let mut again = log.record(&[line("hi", 2000)]);
        again.merge_saved(&saved);
        assert_eq!(again.display_title(), "Churn review");
        assert!(again.to_markdown().starts_with("# Churn review (2026-12-12 14:03)"));
        assert!(again.to_markdown().contains("## My notes\n\ncall Sam"));
        assert!(again.matches("CHURN"));
        assert!(again.matches("sam"));
        assert!(!again.matches("pricing"));
    }

    #[test]
    fn notes_are_written_once_and_edits_stay() {
        let talk = |n: u64| (0..n).map(|i| line("one two three four five six seven eight nine ten", i * 1000)).collect::<Vec<_>>();
        let mut log = SessionLog::new("s".into(), "id".into(), "Meeting".into());
        assert!(!log.record(&talk(3)).wants_notes(), "too short");
        let mut saved = log.record(&talk(5));
        assert!(saved.wants_notes());
        saved.set_notes("\n- Ship it\n", 5);
        assert!(!saved.wants_notes());

        // Saved again while it goes on: the notes stay, and more talk makes
        // them out of date.
        let mut again = log.record(&talk(7));
        again.merge_saved(&saved);
        assert_eq!((again.notes.as_deref(), again.notes_lines), (Some("- Ship it"), 5));
        assert!(again.wants_notes());

        // Edited ones are never written over, even by a resumed session.
        again.edit_notes("- Ship it on Friday\n");
        assert!(!again.wants_notes());
        log = SessionLog::from_record(&again);
        let mut resumed = log.record(&talk(20));
        resumed.merge_saved(&again);
        assert_eq!(resumed.notes.as_deref(), Some("- Ship it on Friday"));
        assert!(resumed.notes_edited && !resumed.wants_notes());

        // Asked for by hand, new ones do replace them.
        log.notes = Some("- New".into());
        log.notes_lines = 20;
        let mut fresh = log.record(&talk(20));
        fresh.merge_saved(&resumed);
        assert_eq!((fresh.notes.as_deref(), fresh.notes_edited, fresh.wants_notes()), (Some("- New"), false, false));
        fresh.edit_notes("  ");
        assert_eq!(fresh.notes, None);
    }

    #[test]
    fn badges_titles_and_worth() {
        assert_eq!(duration_badge(15_112_000), "4:11:52");
        assert_eq!(duration_badge(1_116_000), "18:36");
        assert_eq!(duration_badge(422_000), "7:02");
        assert_eq!(parse_title_reply("**Title:** SQL Payroll Query Practice\nWorked through payroll joins.\n"), ("SQL Payroll Query Practice".into(), "Worked through payroll joins.".into()));
        assert_eq!(parse_title_reply("\"Weekly sync\"").0, "Weekly sync");
        let short = SessionRecord { transcript: vec![line("hello", 0)], ..Default::default() };
        assert!(!short.worth_titling());
        assert_eq!(short.display_title(), "Untitled session");
    }
}
