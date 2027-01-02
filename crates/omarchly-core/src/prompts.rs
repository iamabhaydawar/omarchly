//! Omarchly's prompts: the base instructions, per-mode guidance and the
//! wording of each action.

use crate::config::{CustomMode, NoteSection, Personality};
use crate::retrieve::{self, Query};

#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub name: String,
    pub label: String,
    pub prompt: String,
    pub notes: Vec<NoteSection>,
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

/// Comes last in the system prompt: models that ignore a rule in a list
/// follow it here, with an example.
const NO_GUESSES: &str = "\n\nBefore you give the user words to say, check that you were told every reason, number, result and event in them. \
They will repeat your words to real people, so a made-up detail is worse than a gap. Put a gap where you weren't told, like [main reason] or [number]. \
Right: \"Sales fell because of [main reason].\" Wrong: \"Sales fell because two deals slipped.\"";

/// The built-in answer styles. "default" adds nothing.
pub fn builtin_personalities() -> Vec<Personality> {
    let p = |name: &str, label: &str, prompt: &str| Personality { name: name.into(), label: label.into(), prompt: prompt.into() };
    vec![
        p("default", "Default", ""),
        p("concise", "Concise", "Keep every answer as short as it can be: one or two sentences or a few bullets, with no explanation unless asked."),
        p("detailed", "Detailed", "Give thorough answers: still lead with the answer, then explain the reasoning with examples and the relevant details."),
        p("friendly", "Friendly", "Sound warm, relaxed and encouraging, like a helpful colleague. Lines to say should sound natural and personable."),
        p("professional", "Professional", "Use a polished, formal business tone. Lines to say should be courteous and precise, fit for clients and executives."),
        p("technical", "Technical", "Assume an expert: use precise terms, give specifics (numbers, commands, APIs, trade-offs) and skip the basics."),
        p("confident", "Confident", "Sound decisive and assured: state answers plainly without hedging, and make lines to say persuasive."),
    ]
}

/// The built-in styles, then your own (one with a built-in's name replaces it).
pub fn all_personalities(custom: &[Personality]) -> Vec<Personality> {
    let mut all = builtin_personalities();
    for c in custom.iter().filter(|c| !c.name.trim().is_empty()) {
        let p = Personality {
            name: c.name.trim().to_string(),
            label: if c.label.trim().is_empty() { title_case(c.name.trim()) } else { c.label.trim().to_string() },
            prompt: c.prompt.trim().to_string(),
        };
        match all.iter_mut().find(|x| x.name == p.name) {
            Some(existing) => *existing = p,
            None => all.push(p),
        }
    }
    all
}

/// The style by name or label; Default when there's no such style.
pub fn find_personality(name: &str, custom: &[Personality]) -> Personality {
    let all = all_personalities(custom);
    all.iter().find(|p| p.name == name || p.label.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| all[0].clone())
}

/// The notes template every mode starts with, as on Cluely.
pub fn standard_notes() -> Vec<NoteSection> {
    let n = |t: &str, i: &str| NoteSection { title: t.into(), instructions: i.into() };
    vec![
        n("Action Items", "Everything I said I would do after the meeting, and what others agreed to do, with who and when if it was said."),
        n("Summary", "A concise overview of the conversation and any noteworthy points that came up."),
        n("Background", "Context about the conversation and the people involved, from what was said and my notes."),
        n("Questions", "The questions I was asked during the conversation, and how they were answered."),
        n("Overview", "Detailed notes of the conversation, including any deadlines, specifics and key reminders."),
    ]
}

pub fn builtin_modes() -> Vec<Mode> {
    let m = |name: &str, label: &str, prompt: &str| Mode { name: name.into(), label: label.into(), prompt: prompt.into(), notes: standard_notes() };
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
            notes: resolve_notes(c),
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

/// Starting points for new modes in the dashboard.
pub fn templates() -> Vec<CustomMode> {
    let n = |t: &str, i: &str| NoteSection { title: t.into(), instructions: i.into() };
    let t = |name: &str, label: &str, prompt: &str, notes: Vec<NoteSection>| CustomMode { name: name.into(), label: label.into(), prompt: prompt.into(), notes, free_form_notes: false };
    vec![
        t(
            "sales-call",
            "Sales call",
            "I'm selling on this call. Help me understand the prospect's situation and needs, answer product questions \
             from my notes and reference files, handle objections honestly, and steer toward a concrete next step. \
             Never promise anything my notes don't support.",
            vec![
                n("Prospect background", "Who they are, their role, company and current setup."),
                n("Needs and pain points", "What they said they need or struggle with, in their words where possible."),
                n("Objections", "Concerns they raised and how they were answered."),
                n("Outcome", "Where the deal stands and what was agreed."),
                n("Action items", "Who does what next, with dates if said."),
            ],
        ),
        t(
            "recruiting",
            "Recruiting (interviewer)",
            "I'm interviewing a candidate. Help me run a fair, structured interview: suggest follow-up questions that \
             probe the candidate's real experience, note where answers are vague, and keep track of what the role \
             needs. Judge only job-relevant skills and evidence.",
            vec![
                n("Experience and skills", "What the candidate showed, with examples they gave."),
                n("Quality of answers", "Where answers were strong, vague or unanswered."),
                n("Interest and motivation", "What they said about the role and company."),
                n("Logistics", "Notice period, location, compensation expectations if discussed."),
                n("Next steps", "What I said would happen next."),
            ],
        ),
        t(
            "team-meeting",
            "Team meeting",
            "This is a team meeting. Track decisions, owners and blockers, answer questions directed at me, and remind \
             me of anything we agreed earlier in the meeting.",
            vec![
                n("Updates", "Progress each person shared."),
                n("Decisions", "What was agreed."),
                n("Blockers", "Problems that may slow things down, and who can unblock them."),
                n("Action items", "Owner, task, due date."),
            ],
        ),
        t(
            "one-on-one",
            "1:1",
            "This is a one-on-one. Help me listen well: keep track of concerns, goals and commitments, and suggest \
             thoughtful follow-up questions.",
            vec![
                n("Topics", "What we talked about."),
                n("Concerns and feedback", "Anything either of us raised."),
                n("Goals", "Growth or project goals mentioned."),
                n("Commitments", "What each of us said we'd do."),
            ],
        ),
        t(
            "lecture-notes",
            "Lecture",
            "I'm attending a lecture. Explain concepts plainly with quick examples, define jargon, and connect ideas to \
             earlier parts of the lecture.",
            vec![
                n("Topic", "The main subject of the lecture."),
                n("Key concepts", "Core ideas and definitions, with examples."),
                n("Detailed notes", "Thorough bullet notes in lecture order."),
                n("Follow-up", "Readings, assignments or questions to look into."),
            ],
        ),
        t(
            "customer-support",
            "Customer support",
            "I'm helping a customer. Identify their problem precisely, suggest troubleshooting steps and answers from my \
             reference files, and keep a calm, clear tone.",
            vec![
                n("Problem", "What the customer reported, with details."),
                n("Steps tried", "Troubleshooting done during the call."),
                n("Resolution", "How it was solved, or why not."),
                n("Follow-up", "Anything promised to the customer."),
            ],
        ),
    ]
}

/// A name usable as a folder name: "Sales call" -> "sales-call".
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            s.extend(c.to_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "mode".into()
    } else {
        s
    }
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

/// "About the user" from the profile settings.
pub fn about_user(name: &str, about: &str) -> String {
    let mut s = String::new();
    if !name.trim().is_empty() {
        s.push_str(&format!("The user's name is {}. ", name.trim()));
    }
    if !about.trim().is_empty() {
        s.push_str(&format!("About the user: {}", about.trim()));
    }
    s.trim().to_string()
}

/// Notes longer than fit together, cut to the parts that matter for a query.
pub fn fit_docs(docs: Vec<ContextDoc>, query: &Query) -> Vec<ContextDoc> {
    let lengths: Vec<usize> = docs.iter().map(|d| d.text.len()).collect();
    // A little less, for the lines that say what's left out.
    let shares = retrieve::shares(&lengths, MAX_CONTEXT_CHARS - 4_000);
    docs.into_iter()
        .zip(shares)
        .map(|(d, share)| if d.text.len() <= share { d } else { ContextDoc { text: retrieve::excerpts(&d.text, query, share), name: d.name } })
        .collect()
}

pub fn system_prompt(mode: &Mode, personality: &Personality, context: &[ContextDoc], answer_language: &str, about: &str) -> String {
    let mut s = String::from(BASE);
    if !about.trim().is_empty() {
        s.push_str("\n\n");
        s.push_str(about.trim());
    }
    s.push_str("\n\nCurrent mode: ");
    s.push_str(&mode.label);
    s.push_str(". ");
    s.push_str(&mode.prompt);
    if !personality.prompt.trim().is_empty() {
        s.push_str(&format!("\n\nAnswer style: {}. {}", personality.label, personality.prompt.trim()));
    }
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
    s.push_str(NO_GUESSES);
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
    /// A reply to what someone in the meeting just asked, suggested by itself.
    Live(String),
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
            Action::Live(_) => "Live answer",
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
            Action::Live(q) => format!("[They asked] {q}"),
            Action::FollowUps => "[Asked for follow-up questions]".into(),
            Action::Recap => "[Asked for a recap]".into(),
        }
    }
}

/// The notes request: the mode's own sections, or the standard ones.
/// A mode's notes sections: its own, the standard ones if it has none, or
/// none at all when its template was removed.
pub fn resolve_notes(c: &CustomMode) -> Vec<NoteSection> {
    let own: Vec<NoteSection> = c.notes.iter().filter(|n| !n.title.trim().is_empty()).cloned().collect();
    if own.is_empty() && !c.free_form_notes {
        standard_notes()
    } else {
        own
    }
}

/// How a mode's edited sections are stored: the standard template is kept
/// as "use the standard one" so it follows later changes to it, and no
/// sections at all means the template was removed.
pub fn store_notes(sections: Vec<NoteSection>) -> (Vec<NoteSection>, bool) {
    if sections.is_empty() {
        (Vec::new(), true)
    } else if sections == standard_notes() {
        (Vec::new(), false)
    } else {
        (sections, false)
    }
}

/// No sections: the template was removed, so the notes take whatever
/// shape suits the conversation.
pub fn notes_request(sections: &[NoteSection]) -> String {
    if sections.is_empty() {
        return "Write notes from the transcript in Markdown, organized however suits this conversation: the key \
             points, anything decided, what I or others agreed to do, and anything to follow up on. Don't invent anything."
            .to_string();
    }
    let mut s = String::from("Write meeting notes from the transcript in Markdown, with one bold heading per section below, in this order. Follow each section's instructions. Skip a section if there's nothing for it. Don't invent anything.\n");
    for n in sections {
        s.push_str(&format!("\n**{}**: {}", n.title.trim(), n.instructions.trim()));
    }
    s
}

pub fn user_message(action: &Action, transcript: &str, has_screen: bool, notes: &[NoteSection]) -> String {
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
        Action::Notes => notes_request(notes),
        Action::Say => "Give me exactly what to say next, in the first person, ready to read aloud: two to four natural \
             sentences that respond to the last thing said. If a fact or number would help, include it. No preamble."
            .to_string(),
        Action::Live(q) => format!(
            "Someone in my meeting just asked: \"{}\"\nGive me a reply I can say now: one to three natural sentences in the first person, \
             the answer first. Take facts from my notes, my files and what was said earlier. If none of them has the answer, give me an honest \
             line for now, such as who will check and by when, instead of a guess. If it was asked to someone else, give me only the one fact that would help, in a few words. \
             This is for meetings: if I'm plainly being assessed myself (a job interview I'm the candidate in, an exam, a test), \
             reply only \"Live answers are for meetings, so this one is yours.\" No preamble.",
            q.trim().replace('"', "'")
        ),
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
            CustomMode { name: "standup".into(), label: String::new(), prompt: "daily".into(), ..Default::default() },
            CustomMode { name: "sales".into(), label: "My sales".into(), prompt: "mine".into(), ..Default::default() },
        ];
        let modes = all_modes(&custom);
        assert_eq!(modes.iter().filter(|m| m.name == "sales").count(), 1);
        assert_eq!(find_mode("sales", &custom).prompt, "mine");
        assert_eq!(find_mode("standup", &custom).label, "Standup");
        assert_eq!(find_mode("nope", &custom).name, "general");
    }

    #[test]
    fn live_answers_are_for_meetings() {
        let live = Action::Live("When does the \"new\" pricing start?".into());
        let m = user_message(&live, "[00:01] Them: When does the new pricing start?", false, &[]);
        assert!(m.contains("just asked: \"When does the 'new' pricing start?\""));
        assert!(m.contains("instead of a guess") && m.contains("I'm the candidate in"));
        assert_eq!(live.history_text(), "[They asked] When does the \"new\" pricing start?");
    }

    #[test]
    fn long_notes_keep_what_the_question_needs() {
        let filler = "Nothing of note is on this line.\n".repeat(4_000);
        let docs = vec![
            ContextDoc { name: "me.md".into(), text: "I lead the infra team.".into() },
            ContextDoc { name: "all.md".into(), text: format!("{filler}The Hermes project ended in May.\n{filler}") },
        ];
        let fit = fit_docs(docs, &Query::new("When did Hermes end?", ""));
        assert_eq!(fit[0].text, "I lead the infra team.");
        assert!(fit[1].text.contains("The Hermes project ended in May."));
        assert!(fit.iter().map(|d| d.text.len()).sum::<usize>() < MAX_CONTEXT_CHARS);
    }

    #[test]
    fn system_prompt_includes_mode_language_and_context() {
        let mode = find_mode("meeting", &[]);
        let docs = vec![ContextDoc { name: "me.md".into(), text: "I lead the infra team.".into() }];
        let s = system_prompt(&mode, &find_personality("default", &[]), &docs, "Hindi", &about_user("Sam", "I run sales at a startup."));
        assert!(s.contains("The user's name is Sam. About the user: I run sales at a startup."));
        assert!(s.contains("Current mode: Meeting"));
        assert!(s.contains("Always answer in Hindi."));
        assert!(s.contains("<document name=\"me.md\">"));
        assert!(s.contains("I lead the infra team."));
    }

    #[test]
    fn context_is_capped() {
        let mode = find_mode("general", &[]);
        let docs = vec![ContextDoc { name: "big".into(), text: "x".repeat(MAX_CONTEXT_CHARS * 2) }];
        assert!(system_prompt(&mode, &find_personality("default", &[]), &docs, "", "").len() < MAX_CONTEXT_CHARS + 4000);
    }

    #[test]
    fn user_message_wraps_transcript() {
        let m = user_message(&Action::Ask("What did she say about pricing?".into()), "[00:01] Them: hi", false, &[]);
        assert!(m.starts_with("<transcript>"));
        assert!(m.ends_with("What did she say about pricing?"));
        let screen_only = user_message(&Action::Assist, "", true, &[]);
        assert!(screen_only.contains("attached image"));
        assert!(!screen_only.contains("<transcript>"));
    }

    #[test]
    fn personalities_shape_the_answer_style() {
        let mode = find_mode("meeting", &[]);
        let plain = system_prompt(&mode, &find_personality("default", &[]), &[], "", "");
        assert!(!plain.contains("Answer style"));
        let friendly = system_prompt(&mode, &find_personality("Friendly", &[]), &[], "", "");
        assert!(friendly.contains("Answer style: Friendly. Sound warm"));
        // Unknown names fall back to Default; your own come after the built-ins.
        assert_eq!(find_personality("nope", &[]).name, "default");
        let mine = Personality { name: "pirate".into(), label: String::new(), prompt: "Talk like a pirate.".into() };
        let all = all_personalities(std::slice::from_ref(&mine));
        assert_eq!(all.len(), builtin_personalities().len() + 1);
        assert_eq!(all.last().unwrap().label, "Pirate");
        assert!(system_prompt(&mode, &find_personality("pirate", &[mine]), &[], "", "").contains("Answer style: Pirate. Talk like a pirate."));
    }

    #[test]
    fn notes_follow_the_mode_template() {
        let sales = templates().into_iter().find(|t| t.name == "sales-call").unwrap();
        let mode = find_mode("sales-call", &[sales]);
        assert_eq!(mode.notes.len(), 5);
        let req = user_message(&Action::Notes, "[00:01] Them: we use Postgres", false, &mode.notes);
        assert!(req.contains("**Prospect background**: Who they are"));
        // Without a template of its own a mode uses the standard one...
        let meeting = find_mode("meeting", &[]);
        assert_eq!(meeting.notes, standard_notes());
        let req = user_message(&Action::Notes, "x", false, &meeting.notes);
        assert!(req.contains("**Action Items**") && req.contains("**Overview**"));
        // ...and with its template removed, free-form notes.
        let removed = CustomMode { name: "meeting".into(), free_form_notes: true, ..Default::default() };
        assert!(find_mode("meeting", &[removed]).notes.is_empty());
        assert!(!user_message(&Action::Notes, "x", false, &[]).contains("**Summary**"));
        // Saving: the standard template is stored as "standard", none as removed.
        assert_eq!(store_notes(standard_notes()), (Vec::new(), false));
        assert_eq!(store_notes(Vec::new()), (Vec::new(), true));
        let custom = vec![NoteSection { title: "Risks".into(), instructions: "x".into() }];
        assert_eq!(store_notes(custom.clone()), (custom, false));
        // A saved mode file says nothing about free-form notes unless removed.
        let saved = toml::to_string(&CustomMode { name: "a".into(), ..Default::default() }).unwrap();
        assert!(!saved.contains("free_form_notes"));
        assert_eq!(slug("Sales call / EMEA"), "sales-call-emea");
        assert_eq!(slug("  "), "mode");
        assert!(templates().iter().all(|t| !t.notes.is_empty() && t.name == slug(&t.name)));
    }
}
