//! Upcoming meetings from an iCalendar feed: Google Calendar's "secret
//! address in iCal format", an Outlook published calendar, Proton, Fastmail
//! or any other `.ics` link.
//!
//! Handles time zones (TZID, UTC, floating and all-day times), the
//! recurrence rules calendars use for repeating meetings (daily, weekly on
//! given days, monthly by date or by "second Tuesday", yearly; INTERVAL,
//! COUNT, UNTIL), EXDATE, moved or cancelled single occurrences
//! (RECURRENCE-ID) and meeting links (Google Meet, Zoom, Teams and others).

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use std::collections::HashMap;

/// Someone invited to a meeting.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Attendee {
    pub name: String,
    pub email: String,
    /// accepted | declined | tentative | needsAction ("" when the feed doesn't say).
    pub response: String,
    pub organizer: bool,
    /// You (Google marks it; for iCal, your signed-in address).
    pub me: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    /// The calendar's id for this occurrence (iCal: UID plus start).
    pub id: String,
    pub title: String,
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    pub location: String,
    /// The video-call link, if the event has one.
    pub link: Option<String>,
    pub description: String,
    /// Everyone invited, the organizer included (meeting rooms left out).
    pub attendees: Vec<Attendee>,
}

/// A property line: name, parameters and the raw value.
struct Prop {
    name: String,
    params: HashMap<String, String>,
    value: String,
}

fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&line[1..]);
        } else {
            out.push(line.to_string());
        }
    }
    out
}

fn parse_prop(line: &str) -> Option<Prop> {
    // The value starts at the first colon that isn't inside a quoted parameter.
    let mut in_quotes = false;
    let mut split = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let split = split?;
    let (head, value) = (&line[..split], &line[split + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    let mut params = HashMap::new();
    for p in parts {
        if let Some((k, v)) = p.split_once('=') {
            params.insert(k.trim().to_ascii_uppercase(), v.trim().trim_matches('"').to_string());
        }
    }
    Some(Prop { name, params, value: value.to_string() })
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A time as written in the feed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    /// An all-day date.
    Day(Date),
    /// A wall-clock time in a zone (the event's TZID, UTC, or local).
    At(DateTime),
}

#[derive(Debug, Clone)]
struct RawTime {
    when: When,
    zone: TimeZone,
}

impl RawTime {
    fn timestamp(&self) -> Option<Timestamp> {
        let dt = match self.when {
            When::Day(d) => d.at(0, 0, 0, 0),
            When::At(dt) => dt,
        };
        dt.to_zoned_datetime(self.zone.clone()).ok().map(|z| z.timestamp())
    }
}

fn parse_date(s: &str) -> Option<Date> {
    if s.len() < 8 {
        return None;
    }
    let y: i16 = s.get(0..4)?.parse().ok()?;
    let m: i8 = s.get(4..6)?.parse().ok()?;
    let d: i8 = s.get(6..8)?.parse().ok()?;
    Date::new(y, m, d).ok()
}

fn parse_when(s: &str) -> Option<(When, bool)> {
    let s = s.trim();
    let date = parse_date(s)?;
    match s.get(8..9) {
        None => Some((When::Day(date), false)),
        Some("T") => {
            let h: i8 = s.get(9..11)?.parse().ok()?;
            let mi: i8 = s.get(11..13)?.parse().ok()?;
            let se: i8 = s.get(13..15).and_then(|x| x.parse().ok()).unwrap_or(0);
            let utc = s.ends_with('Z');
            Some((When::At(date.at(h, mi, se.min(59), 0)), utc))
        }
        _ => None,
    }
}

fn zone_named(name: &str, local: &TimeZone) -> TimeZone {
    // Outlook writes Windows zone names ("Pacific Standard Time"); those and
    // unknown names fall back to local time, which is usually right.
    TimeZone::get(name.trim()).unwrap_or_else(|_| local.clone())
}

fn raw_time(p: &Prop, local: &TimeZone) -> Option<RawTime> {
    let (when, utc) = parse_when(&p.value)?;
    let zone = if utc {
        TimeZone::UTC
    } else if let Some(tz) = p.params.get("TZID") {
        zone_named(tz, local)
    } else {
        local.clone()
    };
    Some(RawTime { when, zone })
}

/// `P1D`, `PT1H30M`, `-PT15M`: seconds.
fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s.strip_prefix('P')?;
    let mut total = 0i64;
    let mut num = String::new();
    for c in s.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match c {
                    'W' => 7 * 86400,
                    'D' => 86400,
                    'H' => 3600,
                    'M' => 60,
                    _ => 1,
                };
            }
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    until: Option<Timestamp>,
    /// (ordinal, weekday): ordinal 0 means every such day.
    by_day: Vec<(i8, Weekday)>,
    by_month_day: Vec<i8>,
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

fn parse_rule(value: &str, zone: &TimeZone) -> Option<Rule> {
    let mut rule = Rule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: Vec::new(), by_month_day: Vec::new() };
    let mut freq = None;
    for part in value.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match v.trim() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => return None, // HOURLY and finer: not meetings
                })
            }
            "INTERVAL" => rule.interval = v.trim().parse::<i64>().ok()?.max(1),
            "COUNT" => rule.count = v.trim().parse().ok(),
            "UNTIL" => {
                let (when, utc) = parse_when(v)?;
                let zone = if utc { TimeZone::UTC } else { zone.clone() };
                rule.until = RawTime { when, zone }.timestamp();
                // An all-day UNTIL includes that whole day.
                if let (Some(t), When::Day(_)) = (rule.until, when) {
                    rule.until = Some(Timestamp::from_second(t.as_second() + 86399).ok()?);
                }
            }
            "BYDAY" => {
                for d in v.split(',') {
                    let d = d.trim();
                    let (num, code) = d.split_at(d.len().saturating_sub(2));
                    let ord: i8 = if num.is_empty() { 0 } else { num.parse().ok()? };
                    rule.by_day.push((ord, weekday(code)?));
                }
            }
            "BYMONTHDAY" => {
                for d in v.split(',') {
                    rule.by_month_day.push(d.trim().parse().ok()?);
                }
            }
            _ => {}
        }
    }
    rule.freq = freq?;
    Some(rule)
}

/// The days a rule produces in the period that starts on `period`.
fn days_in_period(rule: &Rule, period: Date, first: Date) -> Vec<Date> {
    let mut days = Vec::new();
    match rule.freq {
        Freq::Daily => days.push(period),
        Freq::Weekly => {
            if rule.by_day.is_empty() {
                days.push(period);
            } else {
                // `period` is the week's first day (that of the first occurrence).
                for i in 0..7 {
                    if let Ok(d) = period.checked_add(Span::new().days(i)) {
                        if rule.by_day.iter().any(|(_, w)| *w == d.weekday()) {
                            days.push(d);
                        }
                    }
                }
            }
        }
        Freq::Monthly => {
            let month_first = period.first_of_month();
            if !rule.by_day.is_empty() {
                for (ord, wd) in &rule.by_day {
                    if *ord == 0 {
                        let mut d = month_first;
                        while d.month() == month_first.month() {
                            if d.weekday() == *wd {
                                days.push(d);
                            }
                            match d.tomorrow() {
                                Ok(n) => d = n,
                                Err(_) => break,
                            }
                        }
                    } else if let Ok(d) = month_first.nth_weekday_of_month(*ord, *wd) {
                        days.push(d);
                    }
                }
            } else {
                let wanted = if rule.by_month_day.is_empty() { vec![first.day()] } else { rule.by_month_day.clone() };
                for md in wanted {
                    let dim = month_first.days_in_month();
                    let day = if md < 0 { dim + 1 + md } else { md };
                    if day >= 1 && day <= dim {
                        if let Ok(d) = Date::new(month_first.year(), month_first.month(), day) {
                            days.push(d);
                        }
                    }
                }
            }
        }
        Freq::Yearly => {
            if let Ok(d) = Date::new(period.year(), first.month(), first.day()) {
                days.push(d);
            }
        }
    }
    days.sort();
    days.dedup();
    days
}

fn step(period: Date, rule: &Rule) -> Option<Date> {
    let n = rule.interval;
    let span = match rule.freq {
        Freq::Daily => Span::new().days(n),
        Freq::Weekly => Span::new().weeks(n),
        Freq::Monthly => Span::new().months(n),
        Freq::Yearly => Span::new().years(n),
    };
    period.checked_add(span).ok()
}

struct RawEvent {
    uid: String,
    title: String,
    start: Option<RawTime>,
    end: Option<RawTime>,
    duration: Option<i64>,
    location: String,
    description: String,
    url: String,
    conference: String,
    rule: Option<String>,
    exdates: Vec<Timestamp>,
    recurrence_id: Option<Timestamp>,
    cancelled: bool,
    attendees: Vec<Attendee>,
}

impl RawEvent {
    fn new() -> Self {
        RawEvent {
            uid: String::new(),
            title: String::new(),
            start: None,
            end: None,
            duration: None,
            location: String::new(),
            description: String::new(),
            url: String::new(),
            conference: String::new(),
            rule: None,
            exdates: Vec::new(),
            recurrence_id: None,
            cancelled: false,
            attendees: Vec::new(),
        }
    }

    fn all_day(&self) -> bool {
        matches!(self.start.as_ref().map(|s| s.when), Some(When::Day(_)))
    }

    /// Length in seconds (an hour when the feed doesn't say; a day for all-day).
    fn length(&self) -> i64 {
        if let Some(d) = self.duration {
            return d.max(0);
        }
        if let (Some(s), Some(e)) = (self.start.as_ref().and_then(|s| s.timestamp()), self.end.as_ref().and_then(|e| e.timestamp())) {
            return (e.as_second() - s.as_second()).max(0);
        }
        if self.all_day() {
            86400
        } else {
            3600
        }
    }

    fn link(&self) -> Option<String> {
        meeting_link(&self.conference, &self.location, &self.url, &self.description)
    }
}

/// The video-call link: the event's conference link, else a known meeting
/// service's link in the location, URL or description, else its URL.
pub fn meeting_link(conference: &str, location: &str, url: &str, description: &str) -> Option<String> {
    if !conference.trim().is_empty() {
        return Some(conference.trim().to_string());
    }
    let known = ["meet.google.com", "zoom.us", "teams.microsoft.com", "teams.live.com", "webex.com", "whereby.com", "meet.jit.si", "gotomeeting.com", "chime.aws"];
    let urls: Vec<String> = [location, url, description].iter().flat_map(|t| find_urls(t)).collect();
    urls.iter().find(|u| known.iter().any(|k| u.contains(k))).cloned().or_else(|| find_urls(url).into_iter().next())
}

fn find_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("https://") {
        let tail = &rest[i..];
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | ')' | ']' | ',')).unwrap_or(tail.len());
        out.push(tail[..end].trim_end_matches(['.', ';']).to_string());
        rest = &tail[end..];
    }
    out
}

fn parse_events(text: &str, local: &TimeZone) -> Vec<RawEvent> {
    let mut events = Vec::new();
    let mut cur: Option<RawEvent> = None;
    let mut depth = 0; // nested components inside VEVENT (VALARM)
    for line in unfold(text) {
        let Some(p) = parse_prop(&line) else { continue };
        match (p.name.as_str(), p.value.trim().to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => {
                cur = Some(RawEvent::new());
                depth = 0;
                continue;
            }
            ("BEGIN", _) if cur.is_some() => {
                depth += 1;
                continue;
            }
            ("END", "VEVENT") => {
                if let Some(e) = cur.take() {
                    events.push(e);
                }
                continue;
            }
            ("END", _) if cur.is_some() => {
                depth -= 1;
                continue;
            }
            _ => {}
        }
        let Some(e) = cur.as_mut() else { continue };
        if depth > 0 {
            continue;
        }
        match p.name.as_str() {
            "UID" => e.uid = p.value.trim().to_string(),
            "SUMMARY" => e.title = unescape(&p.value).trim().to_string(),
            "DTSTART" => e.start = raw_time(&p, local),
            "DTEND" => e.end = raw_time(&p, local),
            "DURATION" => e.duration = parse_duration(&p.value),
            "LOCATION" => e.location = unescape(&p.value),
            "DESCRIPTION" => e.description = unescape(&p.value),
            "URL" => e.url = p.value.trim().to_string(),
            "X-GOOGLE-CONFERENCE" => e.conference = p.value.trim().to_string(),
            "RRULE" => e.rule = Some(p.value.trim().to_string()),
            "STATUS" => e.cancelled = p.value.trim().eq_ignore_ascii_case("CANCELLED"),
            "EXDATE" => {
                for v in p.value.split(',') {
                    let one = Prop { name: p.name.clone(), params: p.params.clone(), value: v.to_string() };
                    if let Some(t) = raw_time(&one, local).and_then(|r| r.timestamp()) {
                        e.exdates.push(t);
                    }
                }
            }
            "RECURRENCE-ID" => e.recurrence_id = raw_time(&p, local).and_then(|r| r.timestamp()),
            "ATTENDEE" | "ORGANIZER" => {
                let email = p.value.trim();
                let email = email.strip_prefix("mailto:").or_else(|| email.strip_prefix("MAILTO:")).unwrap_or(email).trim().to_string();
                let param = |k: &str| p.params.get(k).map(|v| v.trim_matches('"').to_string()).unwrap_or_default();
                // Rooms and other resources aren't people.
                if email.is_empty() || matches!(param("CUTYPE").to_ascii_uppercase().as_str(), "ROOM" | "RESOURCE") {
                    continue;
                }
                let organizer = p.name == "ORGANIZER";
                let response = match param("PARTSTAT").to_ascii_uppercase().as_str() {
                    "ACCEPTED" => "accepted",
                    "DECLINED" => "declined",
                    "TENTATIVE" => "tentative",
                    "NEEDS-ACTION" => "needsAction",
                    _ => "",
                };
                match e.attendees.iter_mut().find(|a| a.email.eq_ignore_ascii_case(&email)) {
                    Some(a) => {
                        a.organizer |= organizer;
                        if a.name.is_empty() {
                            a.name = param("CN");
                        }
                        if a.response.is_empty() {
                            a.response = response.into();
                        }
                    }
                    None => e.attendees.push(Attendee { name: param("CN"), email, response: response.into(), organizer, me: false }),
                }
            }
            _ => {}
        }
    }
    events
}

/// Starts of a repeating event, in order, up to `limit`.
fn occurrences(e: &RawEvent, rule: &Rule, limit: Timestamp) -> Vec<Timestamp> {
    let Some(start) = &e.start else { return Vec::new() };
    let (first_day, time) = match start.when {
        When::Day(d) => (d, None),
        When::At(dt) => (dt.date(), Some(dt.time())),
    };
    // Weekly periods begin on the first occurrence's weekday.
    let mut period = first_day;
    let mut out = Vec::new();
    let mut produced = 0usize;
    let first_ts = start.timestamp();
    for _ in 0..5000 {
        for day in days_in_period(rule, period, first_day) {
            if day < first_day {
                continue;
            }
            let dt = match time {
                Some(t) => day.to_datetime(t),
                None => day.at(0, 0, 0, 0),
            };
            let Ok(z) = dt.to_zoned_datetime(start.zone.clone()) else { continue };
            let ts = z.timestamp();
            if first_ts.map(|f| ts < f).unwrap_or(false) {
                continue;
            }
            if rule.until.map(|u| ts > u).unwrap_or(false) || ts > limit {
                return out;
            }
            produced += 1;
            if rule.count.map(|c| produced > c).unwrap_or(false) {
                return out;
            }
            out.push(ts);
        }
        match step(period, rule) {
            Some(n) => period = n,
            None => break,
        }
    }
    out
}

/// Meetings that haven't ended yet and start within `days` days, soonest
/// first. `local` is the zone for times written without one.
pub fn upcoming(ics: &str, now: Timestamp, days: i64, local: &TimeZone) -> Vec<Meeting> {
    let Ok(limit) = Timestamp::from_second(now.as_second() + days.max(1) * 86400) else { return Vec::new() };
    let events = parse_events(ics, local);
    // Single occurrences that were moved or cancelled: (uid, original start).
    let overridden: Vec<(String, Timestamp)> =
        events.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), r))).collect();
    let mut out = Vec::new();
    for e in &events {
        let Some(start) = e.start.as_ref().and_then(|s| s.timestamp()) else { continue };
        let length = e.length();
        let starts: Vec<Timestamp> = match (&e.rule, e.recurrence_id) {
            (Some(r), None) => match parse_rule(r, &e.start.as_ref().unwrap().zone) {
                Some(rule) => occurrences(e, &rule, limit)
                    .into_iter()
                    .filter(|t| !e.exdates.contains(t))
                    .filter(|t| !overridden.iter().any(|(u, o)| *u == e.uid && o == t))
                    .collect(),
                None => vec![start],
            },
            _ => vec![start],
        };
        if e.cancelled {
            continue;
        }
        for s in starts {
            let Ok(end) = Timestamp::from_second(s.as_second() + length) else { continue };
            if end <= now || s > limit {
                continue;
            }
            out.push(Meeting {
                id: format!("{}@{}", e.uid, s.as_second()),
                title: if e.title.is_empty() { "Untitled meeting".into() } else { e.title.clone() },
                start: s,
                end,
                all_day: e.all_day(),
                location: e.location.trim().to_string(),
                link: e.link(),
                description: e.description.trim().to_string(),
                attendees: e.attendees.clone(),
            });
        }
    }
    out.sort_by_key(|m| (m.start, m.title.clone()));
    out
}

/// "Now", "Today 14:00", "Tomorrow 09:30", "Mon 15 Dec 10:00".
pub fn when_label(m: &Meeting, now: Timestamp, tz: &TimeZone) -> String {
    let today = now.to_zoned_datetime(tz.clone()).date();
    let z = m.start.to_zoned_datetime(tz.clone());
    let day = z.date();
    if m.start <= now && m.end > now {
        return if m.all_day { "Today, all day".into() } else { format!("Now, until {}", m.end.to_zoned_datetime(tz.clone()).strftime("%H:%M")) };
    }
    let day_word = if day == today {
        "Today".to_string()
    } else if today.tomorrow().map(|t| t == day).unwrap_or(false) {
        "Tomorrow".to_string()
    } else {
        z.strftime("%a %-d %b").to_string()
    };
    if m.all_day {
        format!("{day_word}, all day")
    } else {
        format!("{day_word} {}", z.strftime("%H:%M"))
    }
}

/// A meeting reminder notification: (app name, summary, body).
///
/// Private (undetectable mode): the preview names neither the meeting nor
/// Omarchly, since notifications show on screen, in shares and on the lock
/// screen; the caller also keeps it out of the notification history.
///
/// `who` is a line about the people, when they were looked up.
pub fn reminder_text(title: &str, mins: i64, who: &str, private: bool) -> (&'static str, &'static str, String) {
    let when = if mins <= 0 { "is starting now".to_string() } else { format!("starts in {mins} min") };
    if private {
        ("Reminder", "Reminder", format!("Your next meeting {when}."))
    } else {
        let who = if who.is_empty() { String::new() } else { format!("\n{who}") };
        ("Omarchly", "Meeting soon", format!("{title} {when}.{who}"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn private_reminders_hide_the_meeting_and_the_app() {
        assert_eq!(reminder_text("Q4 acquisition review", 5, "", false), ("Omarchly", "Meeting soon", "Q4 acquisition review starts in 5 min.".to_string()));
        assert_eq!(reminder_text("Q4 acquisition review", 0, "With Jordan Lee", false).2, "Q4 acquisition review is starting now.\nWith Jordan Lee");
        let (app, summary, body) = reminder_text("Q4 acquisition review", 5, "With Jordan Lee", true);
        assert_eq!((app, summary, body.as_str()), ("Reminder", "Reminder", "Your next meeting starts in 5 min."));
        for part in [app, summary, &body] {
            assert!(!part.contains("Q4") && !part.contains("Jordan") && !part.contains("Omarchly"));
        }
    }

    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    const FEED: &str = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:once@x\r\n\
SUMMARY:Design review\r\n\
DTSTART:20261215T150000Z\r\n\
DTEND:20261215T160000Z\r\n\
DESCRIPTION:Join with Google Meet: https://meet.google.com/abc-defg-hij\\nMore phone numbers\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
DESCRIPTION:This is an event reminder\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:standup@x\r\n\
SUMMARY:Standup\r\n\
DTSTART;TZID=America/New_York:20261201T093000\r\n\
DTEND;TZID=America/New_York:20261201T094500\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\r\n\
EXDATE;TZID=America/New_York:20261216T093000\r\n\
LOCATION:https://us02web.zoom.us/j/123456\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:standup@x\r\n\
RECURRENCE-ID;TZID=America/New_York:20261218T093000\r\n\
SUMMARY:Standup (moved)\r\n\
DTSTART;TZID=America/New_York:20261218T110000\r\n\
DTEND;TZID=America/New_York:20261218T111500\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:past@x\r\n\
SUMMARY:Old meeting\r\n\
DTSTART:20261101T100000Z\r\n\
DTEND:20261101T110000Z\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:holiday@x\r\n\
SUMMARY:Holiday\r\n\
DTSTART;VALUE=DATE:20261217\r\n\
DTEND;VALUE=DATE:20261218\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:cancelled@x\r\n\
SUMMARY:Cancelled thing\r\n\
STATUS:CANCELLED\r\n\
DTSTART:20261215T170000Z\r\n\
DURATION:PT30M\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn expands_recurrence_overrides_and_links() {
        let now = ts("2026-12-14T00:00:00Z");
        let utc = TimeZone::UTC;
        let m = upcoming(FEED, now, 7, &utc);
        let titles: Vec<String> = m.iter().map(|x| format!("{} {}", x.title, x.start)).collect();
        // Mon 14, (Wed 16 excluded), Fri 18 moved to 11:00 EST = 16:00Z, Mon 21 beyond 7 days? (21 is day 7: 14:30Z < limit)
        assert_eq!(
            titles,
            vec![
                "Standup 2026-12-14T14:30:00Z",
                "Design review 2026-12-15T15:00:00Z",
                "Holiday 2026-12-17T00:00:00Z",
                "Standup (moved) 2026-12-18T16:00:00Z",
            ]
        );
        assert_eq!(m[0].link.as_deref(), Some("https://us02web.zoom.us/j/123456"));
        assert_eq!(m[1].link.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(m[1].end, ts("2026-12-15T16:00:00Z"));
        assert!(m[2].all_day);
        assert!(m[1].description.contains("More phone numbers"));
    }

    #[test]
    fn ongoing_meetings_count_and_labels() {
        let now = ts("2026-12-15T15:30:00Z");
        let m = upcoming(FEED, now, 1, &TimeZone::UTC);
        assert_eq!(m[0].title, "Design review");
        assert_eq!(when_label(&m[0], now, &TimeZone::UTC), "Now, until 16:00");
        let later = upcoming(FEED, ts("2026-12-14T10:00:00Z"), 2, &TimeZone::UTC);
        assert_eq!(when_label(&later[0], ts("2026-12-14T10:00:00Z"), &TimeZone::UTC), "Today 14:30");
        assert_eq!(when_label(&later[1], ts("2026-12-14T10:00:00Z"), &TimeZone::UTC), "Tomorrow 15:00");
    }

    #[test]
    fn monthly_count_until_and_interval() {
        let feed = "BEGIN:VEVENT\nUID:a\nSUMMARY:Board\nDTSTART:20260113T170000Z\nDURATION:PT1H\nRRULE:FREQ=MONTHLY;BYDAY=2TU;COUNT=12\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:b\nSUMMARY:Biweekly\nDTSTART:20261202T120000Z\nDTEND:20261202T123000Z\nRRULE:FREQ=WEEKLY;INTERVAL=2;UNTIL=20261231T000000Z\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:c\nSUMMARY:Last day\nDTSTART:20261031T090000Z\nDTEND:20261031T100000Z\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1\nEND:VEVENT\n";
        let m = upcoming(feed, ts("2026-12-01T00:00:00Z"), 62, &TimeZone::UTC);
        let got: Vec<String> = m.iter().map(|x| format!("{} {}", x.title, x.start)).collect();
        assert_eq!(
            got,
            vec![
                "Biweekly 2026-12-02T12:00:00Z",
                "Board 2026-12-08T17:00:00Z",
                "Biweekly 2026-12-16T12:00:00Z",
                "Biweekly 2026-12-30T12:00:00Z",
                "Last day 2026-12-31T09:00:00Z",
                "Last day 2027-01-31T09:00:00Z",
            ]
        );
        // COUNT=12 from January ends in December: nothing in January 2027.
        assert!(!got.iter().any(|g| g.starts_with("Board 2027")));
    }

    #[test]
    fn durations_and_folding() {
        assert_eq!(parse_duration("PT1H30M"), Some(5400));
        assert_eq!(parse_duration("P1D"), Some(86400));
        assert_eq!(parse_duration("-PT15M"), Some(-900));
        let lines = unfold("SUMMARY:Long\r\n  title\r\nUID:x");
        assert_eq!(lines[0], "SUMMARY:Long title");
        let p = parse_prop("DTSTART;TZID=\"Europe/London\":20261201T090000").unwrap();
        assert_eq!(p.params["TZID"], "Europe/London");
        assert_eq!(p.value, "20261201T090000");
        assert_eq!(unescape("a\\, b\\; c\\nd"), "a, b; c\nd");
    }

    #[test]
    fn attendees_from_ical() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:iv1\r\nSUMMARY:Data Analyst Interview\r\nDTSTART:20261225T070000Z\r\nDTEND:20261225T074500Z\r\n\
ORGANIZER;CN=Jordan Lee:mailto:jordan.lee@example.com\r\n\
ATTENDEE;CN=Jordan Lee;PARTSTAT=ACCEPTED:mailto:jordan.lee@example.com\r\n\
ATTENDEE;CN=\"Rivera, Sam\";PARTSTAT=TENTATIVE:mailto:sam.rivera@example.com\r\n\
ATTENDEE;CUTYPE=ROOM;CN=Room 4:mailto:room4@resource.example.com\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let now: Timestamp = "2026-12-22T00:00:00Z".parse().unwrap();
        let m = &upcoming(ics, now, 7, &TimeZone::UTC)[0];
        assert_eq!(m.attendees.len(), 2);
        assert!(m.attendees[0].organizer && m.attendees[0].response == "accepted");
        assert_eq!(m.attendees[1].name, "Rivera, Sam");
        assert_eq!(m.attendees[1].response, "tentative");
        assert!(m.id.starts_with("iv1@"));
    }
}
