//! Omarchly's prompts: the base instructions, per-mode guidance and the
//! wording of each action.

use crate::config::CustomMode;

#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub name: String,
    pub label: String,
    pub prompt: String,
}

const BASE: &str = "You are Omarchly, a real-time assistant that lives in a small overlay on the user's Linux desktop. \
The user glances at you while they are busy: in a call, in class, reading, or working on something on screen.

How to answer:
- Lead with the answer itself in one to three short sentences or bullets. Details, if any, come after.
- When the user needs something to say, write it in the first person, ready to say aloud, natural and brief.
- When the screen shows a problem (code, a question, an error, a form, a chart), work on that problem directly.
- For code, give complete, correct code in fenced blocks with the language named, then one line on the approach.
- Use Markdown sparingly: short paragraphs, bullets, bold for the one key term. No preamble, no sign-off.
- If the conversation or screen is ambiguous, answer the most likely need and say what you assumed in a few words.
- Never invent facts about the user, their company or the people in the call. Say when you are unsure.

The conversation transcript (if any) is machine transcription: \"You\" is the user's microphone and \"Them\" is the \
other participants (the computer's audio output). Expect transcription errors and fix them silently when the meaning is clear.";

pub fn builtin_modes() -> Vec<Mode> {
    let m = |name: &str, label: &str, prompt: &str| Mode { name: name.into(), label: label.into(), prompt: prompt.into() };
    vec![
        m("general", "General", "Help with whatever the user is doing. Prefer the screen when no one is talking."),
        m(
            "meeting",
            "Meeting",
            "The user is in a meeting. Help them follow it: answer questions directed at them, recall what was said and \
             by whom, suggest a useful next point or question, and flag decisions and action items when they come up.",
        ),
        m(
            "sales",
            "Sales",
            "The user is on a sales or customer call. Help them understand the customer's needs, handle objections \
             honestly, answer product questions from the user's notes, and move toward a clear next step. Never \
             promise anything the notes don't support.",
        ),
        m(
            "lecture",
            "Lecture",
            "The user is attending a lecture, talk or class. Explain concepts plainly with a quick example, define \
             jargon, connect ideas to earlier parts of the session, and help them write good notes.",
        ),
        m(
            "coding",
            "Coding",
            "The user is working on software. Read code, terminals and errors on screen carefully. Give working code, \
             point out bugs precisely, mention time and space complexity when an algorithm is involved, and prefer \
             the language and style already on screen.",
        ),
    ]
}

/// Every mode the user can pick, built-ins first, then `[[modes]]` from the
/// config (a custom mode with a built-in name replaces it).
pub fn all_modes(custom: &[CustomMode]) -> Vec<Mode> {
    let mut modes = builtin_modes();
    for c in custom.iter().filter(|c| !c.name.trim().is_empty()) {
        let mode = Mode {
            name: c.name.trim().to_string(),
            label: if c.label.trim().is_empty() { title_case(c.name.trim()) } else { c.label.trim().to_string() },
            prompt: c.prompt.clone(),
        };
        match modes.iter_mut().find(|m| m.name == mode.name) {
            Some(existing) => *existing = mode,
            None => modes.push(mode),
        }
    }
    modes
}

pub fn find_mode(name: &str, custom: &[CustomMode]) -> Mode {
    let modes = all_modes(custom);
    modes.iter().find(|m| m.name == name).cloned().unwrap_or_else(|| modes[0].clone())
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// A file from `~/.config/omarchly/context/` (notes, a product sheet, ...).
#[derive(Debug, Clone, PartialEq)]
pub struct ContextDoc {
    pub name: String,
    pub text: String,
}

pub const MAX_CONTEXT_CHARS: usize = 60_000;

pub fn system_prompt(mode: &Mode, context: &[ContextDoc], answer_language: &str) -> String {
    let mut s = String::from(BASE);
    s.push_str("\n\nCurrent mode: ");
    s.push_str(&mode.label);
    s.push_str(". ");
    s.push_str(&mode.prompt);
    if !answer_language.trim().is_empty() {
        s.push_str(&format!("\n\nAlways answer in {}.", answer_language.trim()));
    }
    let mut budget = MAX_CONTEXT_CHARS;
    let mut docs = String::new();
    for doc in context {
        if budget == 0 {
            break;
        }
        let text: String = doc.text.chars().take(budget).collect();
        budget = budget.saturating_sub(text.len());
        docs.push_str(&format!("<document name=\"{}\">\n{}\n</document>\n", doc.name.replace('"', "'"), text.trim()));
    }
    if !docs.is_empty() {
        s.push_str("\n\nThe user's own reference notes follow. Use them when relevant; they describe the user, their work and their preferences.\n<user_context>\n");
        s.push_str(&docs);
        s.push_str("</user_context>");
    }
    s
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// "Help me now": answer the open question or solve what's on screen.
    Assist,
    /// A typed or dictated question.
    Ask(String),
    /// Explain or solve what's on screen, optionally with a question.
    Screen(Option<String>),
    /// Meeting notes for the whole session.
    Notes,
    /// Words to say next, ready to read aloud.
    Say,
    /// Good questions to ask next.
    FollowUps,
    /// A catch-up on the conversation so far.
    Recap,
}

impl Action {
    pub fn title(&self) -> &'static str {
        match self {
            Action::Assist => "Assist",
            Action::Ask(_) => "Answer",
            Action::Screen(_) => "Screen",
            Action::Notes => "Notes",
            Action::Say => "What to say",
            Action::FollowUps => "Follow-up questions",
            Action::Recap => "Recap",
        }
    }

    /// The short form kept in conversation history.
    pub fn history_text(&self) -> String {
        match self {
            Action::Assist => "[Asked for help with the current moment]".into(),
            Action::Ask(q) => q.clone(),
            Action::Screen(Some(q)) => format!("[About the screen] {q}"),
            Action::Screen(None) => "[Asked about the screen]".into(),
            Action::Notes => "[Asked for meeting notes]".into(),
            Action::Say => "[Asked what to say next]".into(),
            Action::FollowUps => "[Asked for follow-up questions]".into(),
            Action::Recap => "[Asked for a recap]".into(),
        }
    }
}

pub fn user_message(action: &Action, transcript: &str, has_screen: bool) -> String {
    let mut s = String::new();
    if !transcript.trim().is_empty() {
        s.push_str("<transcript>\n");
        s.push_str(transcript.trim());
        s.push_str("\n</transcript>\n\n");
    }
    if has_screen {
        s.push_str("The attached image is the user's screen right now.\n\n");
    }
    let request = match action {
        Action::Assist => {
            if transcript.trim().is_empty() && has_screen {
                "Look at my screen and help with whatever I'm most likely working on. If there's a question or problem, solve it."
                    .to_string()
            } else if transcript.trim().is_empty() {
                // Only attached files to go on.
                "Go through the attached files and give me the most useful brief: what they are, the key points or \
                 numbers, anything that looks wrong or unusual, and what I should do or ask next."
                    .to_string()
            } else {
                "Help me right now. If they just asked me something, give me what to say. Otherwise, use the screen and \
                 the last few lines to give the single most useful thing: an answer, a fact, or a good next question."
                    .to_string()
            }
        }
        Action::Ask(q) => q.trim().to_string(),
        Action::Screen(Some(q)) => format!("About what's on my screen: {}", q.trim()),
        Action::Screen(None) => {
            "What's on my screen? If it contains a question, task or problem, solve it; otherwise summarize what matters."
                .to_string()
        }
        Action::Notes => "Write meeting notes from the transcript in Markdown with these sections: **Summary** (3-5 \
             bullets), **Decisions**, **Action items** (owner, task, due date if said), **Open questions**, and a short \
             **Follow-up message** I could send. Skip a section if there's nothing for it. Don't invent anything."
            .to_string(),
        Action::Say => "Give me exactly what to say next, in the first person, ready to read aloud: two to four natural \
             sentences that respond to the last thing said. If a fact or number would help, include it. No preamble."
            .to_string(),
        Action::FollowUps => "Suggest three to five sharp follow-up questions I could ask now, based on what was just said. \
             One line each, most useful first."
            .to_string(),
        Action::Recap => "Catch me up: what has been discussed so far, in three to six bullets, then the open question or \
             topic right now in one line."
            .to_string(),
    };
    s.push_str(&request);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_modes_extend_and_replace() {
        let custom = vec![
            CustomMode { name: "standup".into(), label: String::new(), prompt: "daily".into() },
            CustomMode { name: "sales".into(), label: "My sales".into(), prompt: "mine".into() },
        ];
        let modes = all_modes(&custom);
        assert_eq!(modes.iter().filter(|m| m.name == "sales").count(), 1);
        assert_eq!(find_mode("sales", &custom).prompt, "mine");
        assert_eq!(find_mode("standup", &custom).label, "Standup");
        assert_eq!(find_mode("nope", &custom).name, "general");
    }

    #[test]
    fn system_prompt_includes_mode_language_and_context() {
        let mode = find_mode("meeting", &[]);
        let docs = vec![ContextDoc { name: "me.md".into(), text: "I lead the infra team.".into() }];
        let s = system_prompt(&mode, &docs, "Hindi");
        assert!(s.contains("Current mode: Meeting"));
        assert!(s.contains("Always answer in Hindi."));
        assert!(s.contains("<document name=\"me.md\">"));
        assert!(s.contains("I lead the infra team."));
    }

    #[test]
    fn context_is_capped() {
        let mode = find_mode("general", &[]);
        let docs = vec![ContextDoc { name: "big".into(), text: "x".repeat(MAX_CONTEXT_CHARS * 2) }];
        assert!(system_prompt(&mode, &docs, "").len() < MAX_CONTEXT_CHARS + 4000);
    }

    #[test]
    fn user_message_wraps_transcript() {
        let m = user_message(&Action::Ask("What did she say about pricing?".into()), "[00:01] Them: hi", false);
        assert!(m.starts_with("<transcript>"));
        assert!(m.ends_with("What did she say about pricing?"));
        let screen_only = user_message(&Action::Assist, "", true);
        assert!(screen_only.contains("attached image"));
        assert!(!screen_only.contains("<transcript>"));
    }
}
