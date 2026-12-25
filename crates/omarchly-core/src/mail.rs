//! Follow-up emails: splitting a draft and opening it in a mail program.

/// Longer addresses than this are refused by some browsers and by Gmail.
const MAX_URL: usize = 7000;

/// "Subject: ..." on the first line, the rest is the body.
pub fn split_email(text: &str) -> (String, String) {
    let text = text.trim();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.get(..8) {
        Some(p) if p.eq_ignore_ascii_case("subject:") => (first[8..].trim().to_string(), rest.trim().to_string()),
        _ => (String::new(), text.to_string()),
    }
}

/// Percent-encodes everything but letters, digits and "-._~".
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Opens the draft in the default mail program.
pub fn mailto(subject: &str, body: &str) -> String {
    format!("mailto:?subject={}&body={}", encode(subject), encode(&body.replace("\r\n", "\n").replace('\n', "\r\n")))
}

/// A Gmail compose page for a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmailDraft {
    pub url: String,
    /// The body was too long for the address: it has to be pasted in.
    pub paste_body: bool,
}

/// Opens a new Gmail message with the draft filled in. Nothing is sent.
pub fn gmail(subject: &str, body: &str) -> GmailDraft {
    let base = format!("https://mail.google.com/mail/?view=cm&fs=1&su={}", encode(subject));
    let url = format!("{base}&body={}", encode(&body.replace("\r\n", "\n")));
    if url.len() <= MAX_URL {
        GmailDraft { url, paste_body: false }
    } else {
        GmailDraft { url: base, paste_body: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_subject_and_body() {
        assert_eq!(split_email("Subject: Next steps\n\nHi all,\nThanks."), ("Next steps".into(), "Hi all,\nThanks.".into()));
        assert_eq!(split_email("SUBJECT:Hi"), ("Hi".into(), String::new()));
        assert_eq!(split_email("Hi all,\nThanks."), (String::new(), "Hi all,\nThanks.".into()));
        // Not a character boundary at byte 8.
        assert_eq!(split_email("caf\u{e9} \u{201c}\u{201c}").0, "");
        assert_eq!(split_email(""), (String::new(), String::new()));
    }

    #[test]
    fn drafts_survive_special_characters() {
        let d = gmail("Q3 & Q4?", "50% done\ncaf\u{e9} #1");
        assert_eq!(d.url, "https://mail.google.com/mail/?view=cm&fs=1&su=Q3%20%26%20Q4%3F&body=50%25%20done%0Acaf%C3%A9%20%231");
        assert!(!d.paste_body);
        assert_eq!(mailto("a b", "x\ny"), "mailto:?subject=a%20b&body=x%0D%0Ay");
    }

    #[test]
    fn a_long_body_is_left_to_paste() {
        let d = gmail("Notes", &"word ".repeat(3000));
        assert!(d.paste_body);
        assert_eq!(d.url, "https://mail.google.com/mail/?view=cm&fs=1&su=Notes");
    }
}
