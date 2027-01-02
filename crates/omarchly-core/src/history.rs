//! Questions across every saved session ("what did Priya say about the
//! budget?"), the people search on the dashboard's home, and the matching
//! behind the command palette.
//!
//! Sessions are ranked by the question's words (title and people weigh most,
//! then the overview and notes, then the transcript), so the model gets the
//! sessions that matter in full and a one-line index of the rest.

use crate::session::SessionRecord;
use crate::transcript::format_clock;

/// Words too common to rank by.
pub(crate) const STOPWORDS: &[&str] = &[
    "the", "and", "for", "are", "was", "were", "what", "when", "where", "which", "who", "whom", "why", "how", "did", "does", "do", "you",
    "your", "our", "that", "this", "these", "those", "with", "about", "from", "into", "have", "has", "had", "say", "said", "tell", "me",
    "any", "all", "can", "could", "would", "should", "will", "there", "their", "they", "them", "she", "her", "his", "him", "its", "not",
    "but", "out", "get", "got", "meeting", "meetings", "session", "sessions", "call", "calls", "last", "past", "talk", "talked", "discuss",
    "discussed", "mention", "mentioned", "anything", "something", "give", "list", "show", "find",
];

/// The words of a question worth ranking by: lowercase, three letters or
/// more (or a number), common words left out.
pub fn terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in query.split(|c: char| !c.is_alphanumeric() && c != '@' && c != '.' && c != '-') {
        let w = w.trim_matches(|c: char| c == '.' || c == '-').to_lowercase();
        let numeric = !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
        if (w.chars().count() >= 3 || numeric) && !STOPWORDS.contains(&w.as_str()) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

fn count(hay: &str, term: &str) -> u32 {
    hay.to_lowercase().matches(term).count().min(20) as u32
}

/// How well a session matches the terms; 0 when it doesn't.
pub fn score(rec: &SessionRecord, terms: &[String]) -> u32 {
    let people: String = rec
        .meeting
        .iter()
        .flat_map(|m| m.attendees.iter())
        .map(|a| format!("{} {} ", a.name, a.email))
        .collect();
    let meeting_title = rec.meeting.as_ref().map(|m| m.title.as_str()).unwrap_or_default();
    let notes = format!("{}\n{}", rec.notes.as_deref().unwrap_or_default(), rec.my_notes);
    let answers: String = rec.exchanges.iter().map(|e| format!("{}\n{}\n", e.request, e.answer)).collect();
    let transcript: String = rec.transcript.iter().map(|u| format!("{}\n", u.text)).collect();
    let mut total = 0;
    for t in terms {
        let s = count(&rec.title, t) * 8
            + count(meeting_title, t) * 6
            + count(&people, t) * 6
            + count(&rec.overview, t) * 4
            + count(&notes, t) * 2
            + count(&answers, t)
            + count(&transcript, t);
        total += s;
    }
    total
}

/// Indices of the sessions that match, best first (newer first on ties).
pub fn rank(sessions: &[SessionRecord], query: &str) -> Vec<usize> {
    let terms = terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, i64, usize)> =
        sessions.iter().enumerate().map(|(i, r)| (score(r, &terms), r.started_unix, i)).filter(|(s, _, _)| *s > 0).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    scored.into_iter().map(|(_, _, i)| i).collect()
}

fn people_line(rec: &SessionRecord) -> String {
    let names: Vec<String> = rec
        .meeting
        .iter()
        .flat_map(|m| m.attendees.iter())
        .filter(|a| !a.me)
        .map(|a| if a.name.trim().is_empty() { a.email.clone() } else { a.name.trim().to_string() })
        .take(8)
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!(" · with {}", names.join(", "))
    }
}

/// One session in full (within `budget` characters): title, date, people,
/// overview, notes, the answers given, and the transcript.
fn session_block(rec: &SessionRecord, budget: usize) -> String {
    let mut s = format!("<session title=\"{}\" date=\"{}\">\n", rec.display_title().replace('"', "'"), rec.started);
    if let Some(m) = &rec.meeting {
        if !m.attendees.is_empty() {
            let who: Vec<String> = m.attendees.iter().map(|a| if a.name.is_empty() { a.email.clone() } else { format!("{} <{}>", a.name, a.email) }).collect();
            s.push_str(&format!("People: {}\n", who.join(", ")));
        }
    }
    if !rec.overview.trim().is_empty() {
        s.push_str(&format!("Overview: {}\n", rec.overview.trim()));
    }
    if let Some(n) = rec.notes.as_deref().filter(|n| !n.trim().is_empty()) {
        s.push_str(&format!("Notes:\n{}\n", n.trim()));
    }
    if !rec.my_notes.trim().is_empty() {
        s.push_str(&format!("My notes:\n{}\n", rec.my_notes.trim()));
    }
    for e in &rec.exchanges {
        if !e.request.starts_with('[') {
            s.push_str(&format!("Asked: {}\n", e.request.trim()));
        }
        let short: String = e.answer.trim().chars().take(600).collect();
        s.push_str(&format!("Answered: {short}\n"));
    }
    if !rec.transcript.is_empty() {
        s.push_str("Transcript:\n");
        for u in &rec.transcript {
            s.push_str(&format!("[{}] {}: {}\n", format_clock(u.start_ms), u.speaker.label(), u.text));
            if s.len() > budget {
                break;
            }
        }
    }
    let mut s: String = s.chars().take(budget).collect();
    s.push_str("\n</session>\n");
    s
}

/// What the model reads to answer a question across sessions: an index of
/// recent sessions, then the best matches in full, within `budget`
/// characters. Returns the text and the ids of the sessions given in full.
pub fn context(sessions: &[SessionRecord], query: &str, budget: usize) -> (String, Vec<String>) {
    let mut out = String::from("<session_index>\n");
    for r in sessions.iter().take(120) {
        let overview: String = r.overview.trim().chars().take(160).collect();
        out.push_str(&format!("- {} · {}{}{}\n", r.started, r.display_title(), people_line(r), if overview.is_empty() { String::new() } else { format!(" · {overview}") }));
    }
    out.push_str("</session_index>\n\n");
    let mut order = rank(sessions, query);
    // Nothing matched by word ("what did I do this week?"): the newest ones.
    if order.is_empty() {
        order = (0..sessions.len().min(6)).collect();
    }
    let mut used = Vec::new();
    for i in order.into_iter().take(12) {
        let left = budget.saturating_sub(out.len());
        if left < 2_000 {
            break;
        }
        let rec = &sessions[i];
        out.push_str(&session_block(rec, left.min(budget / 3).max(2_000)));
        used.push(rec.id.clone());
    }
    (out, used)
}

/// The question, with the sessions to answer from.
pub fn request(question: &str, context: &str) -> String {
    format!(
        "{context}\nThese are my saved meeting sessions (an index of recent ones, then the most relevant in full). \
Answer from them only. Name the session (its title and date) for each fact. If they don't say, say so plainly.\n\nQuestion: {}",
        question.trim()
    )
}

/// Someone met in a saved session.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    pub email: String,
    /// Sessions they were in.
    pub sessions: usize,
}

/// People whose name or address contains the query, most sessions first.
pub fn people(sessions: &[SessionRecord], query: &str) -> Vec<Person> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut found: Vec<Person> = Vec::new();
    for r in sessions {
        let Some(m) = &r.meeting else { continue };
        let mut seen_here: Vec<String> = Vec::new();
        for a in m.attendees.iter().filter(|a| !a.me && !a.email.is_empty()) {
            let email = a.email.to_lowercase();
            if seen_here.contains(&email) || !(a.name.to_lowercase().contains(&q) || email.contains(&q)) {
                continue;
            }
            seen_here.push(email.clone());
            match found.iter_mut().find(|p| p.email == email) {
                Some(p) => {
                    p.sessions += 1;
                    if p.name.is_empty() {
                        p.name = a.name.trim().to_string();
                    }
                }
                None => found.push(Person { name: a.name.trim().to_string(), email, sessions: 1 }),
            }
        }
    }
    found.sort_by(|a, b| b.sessions.cmp(&a.sessions).then(a.name.cmp(&b.name)));
    found
}

/// How well a command palette entry matches what was typed: every word must
/// be found in the label or its keywords (at a word start scores best, then
/// anywhere, then as letters in order). None when a word isn't found.
pub fn palette_score(query: &str, label: &str, keywords: &str) -> Option<i32> {
    let hay = format!("{} {}", label, keywords).to_lowercase();
    let label_l = label.to_lowercase();
    let mut total = 0;
    for w in query.to_lowercase().split_whitespace() {
        let starts_word = hay.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(w));
        let s = if label_l.starts_with(w) {
            12
        } else if starts_word {
            8
        } else if hay.contains(w) {
            4
        } else if is_subsequence(w, &label_l) {
            1
        } else {
            return None;
        };
        total += s;
    }
    Some(total - (label.chars().count() as i32 / 12))
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Attendee;
    use crate::session::{Exchange, MeetingRef};
    use crate::transcript::{Speaker, Utterance};

    fn rec(id: &str, title: &str, unix: i64, said: &str, people: &[(&str, &str)]) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            title: title.into(),
            started: format!("2026-12-{id} 10:00"),
            started_unix: unix,
            transcript: vec![Utterance { speaker: Speaker::Them, text: said.into(), start_ms: 0, end_ms: 1000 }],
            meeting: (!people.is_empty()).then(|| MeetingRef {
                title: title.into(),
                attendees: people.iter().map(|(n, e)| Attendee { name: n.to_string(), email: e.to_string(), ..Default::default() }).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn terms_drop_common_words() {
        assert_eq!(terms("What did Priya say about the Q3 budget?"), vec!["priya", "budget"]);
        assert_eq!(terms("meetings with ana@acme.io in 2026"), vec!["ana@acme.io", "2026"]);
    }

    #[test]
    fn ranks_by_title_people_and_transcript() {
        let list = vec![
            rec("01", "Standup", 100, "the budget is fine", &[]),
            rec("02", "Budget review", 50, "numbers", &[("Priya Rao", "priya@acme.io")]),
            rec("03", "Hiring", 200, "nothing here", &[]),
        ];
        assert_eq!(rank(&list, "budget"), vec![1, 0]);
        assert_eq!(rank(&list, "what did Priya say?"), vec![1]);
        assert!(rank(&list, "the and what").is_empty());
    }

    #[test]
    fn context_lists_everything_and_gives_matches_in_full() {
        let mut a = rec("01", "Standup", 100, "the budget is fine", &[]);
        a.exchanges.push(Exchange { title: "Ask".into(), request: "how much?".into(), answer: "40k".into(), at_ms: 0 });
        let list = vec![a, rec("02", "Hiring", 50, "two offers out", &[("Sam", "sam@x.io")])];
        let (text, used) = context(&list, "budget", 50_000);
        assert!(text.contains("- 2026-12-01 10:00 · Standup"));
        assert!(text.contains("- 2026-12-02 10:00 · Hiring · with Sam"));
        assert!(text.contains("the budget is fine") && text.contains("Answered: 40k"));
        assert!(!text.contains("two offers out"));
        assert_eq!(used, vec!["01".to_string()]);
        // No word matches: the newest sessions instead.
        let (_, used) = context(&list, "what happened?", 50_000);
        assert_eq!(used, vec!["01".to_string(), "02".to_string()]);
        assert!(request("Q?", &text).ends_with("Question: Q?"));
    }

    #[test]
    fn finds_people_across_sessions() {
        let list = vec![
            rec("01", "A", 1, "", &[("Priya Rao", "Priya@acme.io"), ("Sam", "sam@x.io")]),
            rec("02", "B", 2, "", &[("", "priya@acme.io")]),
            rec("03", "C", 3, "", &[("Prakash", "pk@y.io")]),
        ];
        let found = people(&list, "pri");
        assert_eq!(found, vec![Person { name: "Priya Rao".into(), email: "priya@acme.io".into(), sessions: 2 }]);
        assert_eq!(people(&list, "pr").len(), 2);
        assert!(people(&list, "p").is_empty());
    }

    #[test]
    fn palette_matching() {
        assert!(palette_score("start", "Start session", "listen record").unwrap() > palette_score("start", "Restart transcript", "").unwrap_or(-99));
        assert!(palette_score("rec", "Start session", "listen record").is_some());
        assert!(palette_score("stse", "Start session", "").is_some());
        assert!(palette_score("zoom", "Start session", "listen").is_none());
        assert!(palette_score("set gen", "Settings: General", "").is_some());
    }
}
