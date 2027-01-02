//! Meetings and the people in them, for the dashboard's meeting pages, the
//! AI brief before a meeting and the context a session gets during one.

use crate::calendar::{upcoming, Attendee, Meeting};
use jiff::{tz::TimeZone, Timestamp};

/// How early a session can start and still belong to a meeting.
pub const EARLY_SECS: i64 = 10 * 60;

/// The meeting going on now (or starting within ten minutes): the one
/// whose start is closest. All-day events don't count.
pub fn current_meeting(list: &[Meeting], now: Timestamp) -> Option<&Meeting> {
    let n = now.as_second();
    list.iter()
        .filter(|m| !m.all_day && m.start.as_second() - EARLY_SECS <= n && n < m.end.as_second())
        .min_by_key(|m| (m.start.as_second() - n).abs())
}

/// The next meeting that hasn't ended (not all-day), for the home page.
pub fn next_meeting(list: &[Meeting], now: Timestamp) -> Option<&Meeting> {
    list.iter().filter(|m| !m.all_day && m.end > now).min_by_key(|m| m.start)
}

/// Meetings in the `days_back` days before `now` from an iCal feed.
pub fn past_from_ics(ics: &str, now: Timestamp, days_back: i64, tz: &TimeZone) -> Vec<Meeting> {
    let Ok(from) = Timestamp::from_second(now.as_second() - days_back * 86400) else { return Vec::new() };
    let mut list: Vec<Meeting> = upcoming(ics, from, days_back, tz).into_iter().filter(|m| m.start < now).collect();
    list.sort_by_key(|m| std::cmp::Reverse(m.start));
    list
}

/// A person's name: the one the calendar has, else made from the address
/// ("jordan.lee@…" is Jordan Lee).
pub fn display_name(a: &Attendee) -> String {
    if !a.name.trim().is_empty() {
        return a.name.trim().to_string();
    }
    let local = a.email.split('@').next().unwrap_or_default();
    let words: Vec<String> = local
        .split(['.', '_', '-', '+'])
        .filter(|w| !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit()))
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect();
    if words.is_empty() {
        a.email.clone()
    } else {
        words.join(" ")
    }
}

/// One or two letters for an avatar.
pub fn initials(name: &str) -> String {
    let letters: String = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters.to_uppercase()
    }
}

/// The organization's domain, unless it's a personal mail service.
pub fn org_domain(email: &str) -> Option<String> {
    let domain = email.rsplit_once('@')?.1.to_ascii_lowercase();
    const PERSONAL: [&str; 18] = [
        "gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "live.com", "msn.com", "yahoo.com", "ymail.com", "icloud.com", "me.com", "mac.com",
        "proton.me", "protonmail.com", "pm.me", "aol.com", "gmx.com", "yandex.com", "fastmail.com",
    ];
    if PERSONAL.contains(&domain.as_str()) || domain.ends_with("calendar.google.com") {
        return None;
    }
    Some(domain)
}

pub fn response_label(response: &str) -> &'static str {
    match response {
        "accepted" => "Going",
        "declined" => "Declined",
        "tentative" => "Maybe",
        "needsAction" => "No reply",
        _ => "",
    }
}

/// The people in a meeting other than you. With `my_email`, an iCal feed's
/// copy of you is recognized too.
pub fn others<'a>(m: &'a Meeting, my_email: &str) -> Vec<&'a Attendee> {
    m.attendees.iter().filter(|a| !a.me && !(!my_email.is_empty() && a.email.eq_ignore_ascii_case(my_email))).collect()
}

/// The others, without an iCal feed's copy of you under your name.
pub fn guests<'a>(m: &'a Meeting, my_email: &str, my_name: &str) -> Vec<&'a Attendee> {
    let my_name = my_name.trim();
    others(m, my_email).into_iter().filter(|a| my_name.is_empty() || !a.name.trim().eq_ignore_ascii_case(my_name)).collect()
}

/// Past meetings someone was in, newest first.
pub fn previous_with<'a>(email: &str, past: &'a [Meeting]) -> Vec<&'a Meeting> {
    let mut v: Vec<&Meeting> = past.iter().filter(|m| m.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(email))).collect();
    v.sort_by_key(|m| std::cmp::Reverse(m.start));
    v
}

fn person_line(a: &Attendee) -> String {
    let mut line = display_name(a);
    if !a.email.is_empty() && line != a.email {
        line.push_str(&format!(" <{}>", a.email));
    }
    let mut tags = Vec::new();
    if a.organizer {
        tags.push("organizer".to_string());
    }
    if a.me {
        tags.push("me".to_string());
    }
    let r = response_label(&a.response);
    if !r.is_empty() {
        tags.push(r.to_lowercase());
    }
    if !tags.is_empty() {
        line.push_str(&format!(" ({})", tags.join(", ")));
    }
    line
}

/// What the assistant is told about the meeting a session belongs to.
pub fn meeting_context(title: &str, when: &str, attendees: &[Attendee], description: &str, brief: &str) -> String {
    let mut s = format!("\n\nThis session is the meeting \"{title}\"");
    if !when.is_empty() {
        s.push_str(&format!(" ({when})"));
    }
    s.push('.');
    if !attendees.is_empty() {
        let people: Vec<String> = attendees.iter().map(person_line).collect();
        s.push_str(&format!("\nPeople invited: {}.", people.join("; ")));
    }
    let desc: String = description.trim().chars().take(3000).collect();
    if !desc.is_empty() {
        s.push_str(&format!("\n<invite_description>\n{desc}\n</invite_description>"));
    }
    if !brief.trim().is_empty() {
        s.push_str(&format!("\nBrief prepared before the meeting: {}", brief.trim()));
    }
    s
}

/// The request for a short brief before a meeting. `history` is what
/// Omarchly knows from earlier meetings with these people, `found` what web
/// pages say about them.
pub fn brief_request(m: &Meeting, when: &str, my_email: &str, history: &str, found: &str) -> String {
    let people: Vec<String> = others(m, my_email).into_iter().map(person_line).collect();
    let desc: String = m.description.trim().chars().take(6000).collect();
    let mut s = format!("Meeting: {}\nWhen: {when}\n", m.title);
    if !m.location.trim().is_empty() {
        s.push_str(&format!("Where: {}\n", m.location.trim()));
    }
    s.push_str(&format!("People invited (besides me): {}\n", if people.is_empty() { "nobody else listed".into() } else { people.join("; ") }));
    if !desc.is_empty() {
        s.push_str(&format!("<invite_description>\n{desc}\n</invite_description>\n"));
    }
    if !history.trim().is_empty() {
        s.push_str(&format!("<earlier_meetings>\n{}\n</earlier_meetings>\n", history.trim()));
    }
    if !found.trim().is_empty() {
        s.push_str(&format!("<from_the_web note=\"looked up by name and company; may be out of date\">\n{}\n</from_the_web>\n", found.trim()));
    }
    s.push_str(
        "\nWrite a brief for me before this meeting: one paragraph of 3 to 5 sentences, plain text, no heading or Markdown. \
         Say what the meeting is likely about and who is coming, with what their names, email domains, the invite, earlier meetings and the web \
         suggest about their organization and role. Point out what's worth preparing. Use only what's given here: when something \
         (like someone's exact role) isn't known, say so briefly instead of guessing.",
    );
    s
}

/// Changes when the meeting's title, time, invite text or people change,
/// so a cached brief is rewritten only then.
pub fn brief_key(m: &Meeting) -> String {
    let mut emails: Vec<String> = m.attendees.iter().map(|a| a.email.to_ascii_lowercase()).collect();
    emails.sort();
    let text = format!("{}\n{}\n{}\n{}", m.title, m.start.as_second(), m.description, emails.join(","));
    crate::google::sha256(text.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(name: &str, email: &str) -> Attendee {
        Attendee { name: name.into(), email: email.into(), ..Default::default() }
    }

    fn meeting(title: &str, start: &str, mins: i64, people: Vec<Attendee>) -> Meeting {
        let start: Timestamp = start.parse().unwrap();
        Meeting {
            id: title.into(),
            title: title.into(),
            start,
            end: Timestamp::from_second(start.as_second() + mins * 60).unwrap(),
            all_day: false,
            location: String::new(),
            link: None,
            description: String::new(),
            attendees: people,
        }
    }

    #[test]
    fn current_and_next_meeting() {
        let list = vec![meeting("Standup", "2026-12-22T10:00:00Z", 15, vec![]), meeting("Interview", "2026-12-22T12:10:00Z", 45, vec![])];
        let at = |t: &str| t.parse::<Timestamp>().unwrap();
        assert_eq!(current_meeting(&list, at("2026-12-22T09:55:00Z")).map(|m| m.title.as_str()), Some("Standup"));
        assert_eq!(current_meeting(&list, at("2026-12-22T11:00:00Z")), None);
        assert_eq!(current_meeting(&list, at("2026-12-22T12:02:00Z")).map(|m| m.title.as_str()), Some("Interview"));
        assert_eq!(next_meeting(&list, at("2026-12-22T10:20:00Z")).map(|m| m.title.as_str()), Some("Interview"));
    }

    #[test]
    fn people() {
        assert_eq!(display_name(&att("", "jordan.lee@example.com")), "Jordan Lee");
        assert_eq!(display_name(&att("Sam Rivera", "m@x.ca")), "Sam Rivera");
        assert_eq!(initials("Sam Rivera"), "SR");
        assert_eq!(initials(""), "?");
        assert_eq!(org_domain("jordan.lee@example.com").as_deref(), Some("example.com"));
        assert_eq!(org_domain("me@gmail.com"), None);
        let mut me = att("Me", "me@gmail.com");
        me.me = true;
        let m = meeting("Interview", "2026-12-22T12:10:00Z", 45, vec![me, att("Jordan", "jordan@example.org"), att("", "me@example.net")]);
        assert_eq!(others(&m, "").len(), 2);
        assert_eq!(others(&m, "ME@example.net").len(), 1);
        let past = vec![m.clone(), meeting("Other", "2026-12-01T10:00:00Z", 30, vec![att("", "z@z.com")])];
        assert_eq!(previous_with("JORDAN@example.org", &past).len(), 1);
    }

    #[test]
    fn prompts_and_cache_key() {
        let mut jordan = att("Jordan Lee", "jordan.lee@example.com");
        jordan.organizer = true;
        jordan.response = "accepted".into();
        let mut m = meeting("Data Analyst Interview", "2026-12-25T07:00:00Z", 45, vec![jordan.clone()]);
        m.description = "Interview for the Data Analyst role.".into();
        let req = brief_request(&m, "Friday 07:00", "", "Met Jordan on Dec 1: intro call.", "- Jordan Lee: Head of Data");
        assert!(req.contains("Jordan Lee <jordan.lee@example.com> (organizer, going)"));
        assert!(req.contains("<from_the_web") && req.contains("Head of Data"));
        assert_eq!(guests(&m, "", "jordan lee").len(), 0);
        assert!(req.contains("<earlier_meetings>") && req.contains("isn't known"));
        let ctx = meeting_context(&m.title, "Friday 07:00", &m.attendees, &m.description, "Be ready for SQL.");
        assert!(ctx.contains("\"Data Analyst Interview\"") && ctx.contains("Be ready for SQL."));
        let k = brief_key(&m);
        assert_eq!(k.len(), 24);
        m.attendees.push(att("", "sam.rivera@example.com"));
        assert_ne!(brief_key(&m), k);
    }
}
