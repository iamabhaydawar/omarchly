//! Google sign-in for calendars: OAuth 2.0 for desktop apps (a loopback
//! redirect with PKCE), and turning Calendar API events into meetings.
//!
//! The OAuth client is the user's own ("Desktop app" in their Google Cloud
//! project); its id and secret, and the refresh token, live in secrets.toml.
//! Only reading calendars is asked for (`calendar.readonly`), plus the
//! account's email address to show who is signed in.

use crate::calendar::{meeting_link, Attendee, Meeting};
use base64::Engine as _;
use jiff::{civil::Date, tz::TimeZone, Timestamp};
use serde_json::Value;

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const API: &str = "https://www.googleapis.com/calendar/v3";
pub const SCOPES: &str = "openid email https://www.googleapis.com/auth/calendar.readonly";

// ----- SHA-256 (for PKCE; FIPS 180-4) -----

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A PKCE verifier (and the sign-in `state`) from random bytes.
pub fn verifier(random: &[u8]) -> String {
    b64url(random)
}

/// The S256 code challenge for a verifier.
pub fn challenge(verifier: &str) -> String {
    b64url(&sha256(verifier.as_bytes()))
}

/// Percent-encodes a query or form value.
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn dec(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A form body (`application/x-www-form-urlencoded`).
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// The address that opens Google's sign-in page.
pub fn auth_url(client_id: &str, redirect: &str, challenge: &str, state: &str) -> String {
    let q = form(&[
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", SCOPES),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        // A refresh token, so Omarchly stays signed in.
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    format!("{AUTH_URL}?{q}")
}

/// What the browser brought back to the loopback address.
#[derive(Debug, PartialEq)]
pub enum Callback {
    Code(String),
    Denied(String),
    /// Not the sign-in redirect (a favicon request, say).
    Other,
}

/// Reads the first line of the browser's request, `GET /?code=...&state=... HTTP/1.1`.
pub fn parse_callback(request_line: &str, state: &str) -> Callback {
    let Some(target) = request_line.split_whitespace().nth(1) else { return Callback::Other };
    let Some(query) = target.strip_prefix("/?") else { return Callback::Other };
    let mut code = None;
    let mut error = None;
    let mut got_state = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = Some(dec(v)),
            "error" => error = Some(dec(v)),
            "state" => got_state = Some(dec(v)),
            _ => {}
        }
    }
    if let Some(e) = error {
        return Callback::Denied(if e == "access_denied" { "Sign-in was cancelled.".into() } else { format!("Google said: {e}") });
    }
    match (code, got_state) {
        (Some(c), Some(s)) if s == state => Callback::Code(c),
        (Some(_), _) => Callback::Denied("The sign-in reply didn't match; try again.".into()),
        _ => Callback::Other,
    }
}

/// The client id and secret from the JSON Google Cloud lets you download
/// for a Desktop app client (`{"installed": {...}}`).
pub fn parse_client_json(text: &str) -> Result<(String, String), String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "That isn't the client file from Google Cloud (a .json file).".to_string())?;
    let c = v.get("installed").or_else(|| v.get("web")).ok_or("That file has no OAuth client in it. Create a \"Desktop app\" client and download its JSON.")?;
    let id = c.get("client_id").and_then(Value::as_str).unwrap_or_default().to_string();
    let secret = c.get("client_secret").and_then(Value::as_str).unwrap_or_default().to_string();
    if id.is_empty() || secret.is_empty() {
        return Err("That file is missing the client id or secret.".into());
    }
    if v.get("installed").is_none() {
        return Err("That's a \"Web application\" client. Create a \"Desktop app\" client instead.".into());
    }
    Ok((id, secret))
}

/// The email address in an OpenID id_token (unverified: it comes straight
/// from Google's token endpoint over HTTPS, and is only shown).
pub fn email_from_id_token(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.get("email").and_then(Value::as_str).map(str::to_string)
}

/// A readable message for a failed token request.
pub fn token_error(status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
    match code {
        "invalid_grant" => "Your Google sign-in expired or was revoked. Sign in again in Settings > Calendar (and set the app to \"In production\" so it lasts).".into(),
        "invalid_client" | "unauthorized_client" => "Google didn't accept the client id or secret. Check them in Settings > Calendar.".into(),
        "" => format!("Google sign-in failed ({status})."),
        other => format!("Google sign-in failed: {other}."),
    }
}

/// The calendars to read: the ones ticked in Google Calendar, without
/// the holiday, birthday and other generated calendars.
pub fn calendars_to_read(list: &Value) -> Vec<String> {
    let items = list.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter(|c| c.get("primary").and_then(Value::as_bool).unwrap_or(false) || c.get("selected").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|c| c.get("id").and_then(Value::as_str))
        .filter(|id| !id.ends_with("group.v.calendar.google.com"))
        .map(str::to_string)
        .collect()
}

fn when(v: &Value, tz: &TimeZone) -> Option<(Timestamp, bool)> {
    if let Some(dt) = v.get("dateTime").and_then(Value::as_str) {
        return dt.parse::<Timestamp>().ok().map(|t| (t, false));
    }
    let d: Date = v.get("date").and_then(Value::as_str)?.parse().ok()?;
    d.to_datetime(jiff::civil::Time::midnight()).to_zoned_datetime(tz.clone()).ok().map(|z| (z.timestamp(), true))
}

/// Meetings from a Calendar API `events.list` reply (single events). Skips
/// cancelled events, ones you declined, and working-location and out of
/// office entries.
pub fn meetings_from_events(reply: &Value, now: Timestamp, tz: &TimeZone) -> Vec<Meeting> {
    let items = reply.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = Vec::new();
    for e in &items {
        let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        if s("status") == "cancelled" || matches!(s("eventType").as_str(), "workingLocation" | "outOfOffice" | "birthday") {
            continue;
        }
        let declined = e
            .get("attendees")
            .and_then(Value::as_array)
            .map(|a| a.iter().any(|p| p.get("self").and_then(Value::as_bool) == Some(true) && p.get("responseStatus").and_then(Value::as_str) == Some("declined")))
            .unwrap_or(false);
        if declined {
            continue;
        }
        let (Some((start, all_day)), Some((end, _))) = (e.get("start").and_then(|v| when(v, tz)), e.get("end").and_then(|v| when(v, tz))) else { continue };
        if end <= now {
            continue;
        }
        let video = e
            .get("conferenceData")
            .and_then(|c| c.get("entryPoints"))
            .and_then(Value::as_array)
            .and_then(|eps| eps.iter().find(|p| p.get("entryPointType").and_then(Value::as_str) == Some("video")))
            .and_then(|p| p.get("uri").and_then(Value::as_str))
            .map(str::to_string)
            .unwrap_or_else(|| s("hangoutLink"));
        let title = s("summary");
        let organizer = e.pointer("/organizer/email").and_then(Value::as_str).unwrap_or_default().to_string();
        let mut attendees: Vec<Attendee> = e
            .get("attendees")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter(|p| p.get("resource").and_then(Value::as_bool) != Some(true))
                    .map(|p| {
                        let g = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                        let email = g("email");
                        Attendee {
                            name: g("displayName"),
                            organizer: p.get("organizer").and_then(Value::as_bool) == Some(true) || (!organizer.is_empty() && email.eq_ignore_ascii_case(&organizer)),
                            me: p.get("self").and_then(Value::as_bool) == Some(true),
                            response: g("responseStatus"),
                            email,
                        }
                    })
                    .filter(|a| !a.email.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        // An event you made alone has no attendee list; the organizer is still someone.
        if attendees.is_empty() && !organizer.is_empty() {
            let me = e.pointer("/organizer/self").and_then(Value::as_bool) == Some(true);
            let name = e.pointer("/organizer/displayName").and_then(Value::as_str).unwrap_or_default().to_string();
            attendees.push(Attendee { name, email: organizer.clone(), response: "accepted".into(), organizer: true, me });
        }
        out.push(Meeting {
            id: s("id"),
            title: if title.trim().is_empty() { "Untitled meeting".into() } else { title.trim().to_string() },
            start,
            end,
            all_day,
            location: s("location").trim().to_string(),
            link: meeting_link(&video, &s("location"), "", &s("description")),
            description: s("description").trim().to_string(),
            attendees,
        });
    }
    out
}

/// Both lists together, soonest first, without the same meeting twice
/// (a calendar linked both ways).
pub fn merge(mut a: Vec<Meeting>, b: Vec<Meeting>) -> Vec<Meeting> {
    for m in b {
        if !a.iter().any(|x| x.start == m.start && x.title == m.title) {
            a.push(m);
        }
    }
    a.sort_by_key(|m| (m.start, m.title.clone()));
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn sha256_and_pkce_match_the_standards() {
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let long = "a".repeat(1000);
        assert_eq!(hex(&sha256(long.as_bytes())), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
        // RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn sign_in_url_and_callback() {
        let url = auth_url("id.apps.googleusercontent.com", "http://127.0.0.1:4567", "ch", "st");
        assert!(url.starts_with(AUTH_URL));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A4567"));
        assert!(url.contains("calendar.readonly") && url.contains("access_type=offline") && url.contains("code_challenge_method=S256"));
        assert_eq!(parse_callback("GET /?state=st&code=4%2F0Ab_x&scope=email HTTP/1.1", "st"), Callback::Code("4/0Ab_x".into()));
        assert!(matches!(parse_callback("GET /?state=other&code=x HTTP/1.1", "st"), Callback::Denied(_)));
        assert_eq!(parse_callback("GET /?error=access_denied&state=st HTTP/1.1", "st"), Callback::Denied("Sign-in was cancelled.".into()));
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1", "st"), Callback::Other);
        assert_eq!(form(&[("a b", "c&d")]), "a%20b=c%26d");
    }

    #[test]
    fn client_file_and_id_token() {
        let ok = r#"{"installed":{"client_id":"123.apps.googleusercontent.com","client_secret":"GOCSPX-x","redirect_uris":["http://localhost"]}}"#;
        assert_eq!(parse_client_json(ok).unwrap(), ("123.apps.googleusercontent.com".into(), "GOCSPX-x".into()));
        assert!(parse_client_json(r#"{"web":{"client_id":"a","client_secret":"b"}}"#).unwrap_err().contains("Desktop app"));
        assert!(parse_client_json("nope").is_err());
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"email":"me@example.com"}"#);
        assert_eq!(email_from_id_token(&format!("h.{payload}.s")), Some("me@example.com".into()));
        assert!(token_error(400, r#"{"error":"invalid_grant"}"#).contains("Sign in again"));
    }

    #[test]
    fn events_become_meetings() {
        let tz = TimeZone::UTC;
        let now: Timestamp = "2026-12-22T09:00:00Z".parse().unwrap();
        let list = serde_json::json!({"items": [
            {"id": "me@gmail.com", "primary": true},
            {"id": "team@group.calendar.google.com", "selected": true},
            {"id": "hidden@group.calendar.google.com", "selected": false},
            {"id": "en.indian#holiday@group.v.calendar.google.com", "selected": true}
        ]});
        assert_eq!(calendars_to_read(&list), vec!["me@gmail.com", "team@group.calendar.google.com"]);
        let reply = serde_json::json!({"items": [
            {"summary": "Standup", "start": {"dateTime": "2026-12-22T10:00:00+05:30"}, "end": {"dateTime": "2026-12-22T10:15:00+05:30"},
             "conferenceData": {"entryPoints": [{"entryPointType": "phone", "uri": "tel:+1"}, {"entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij"}]}},
            {"summary": "Design review", "start": {"dateTime": "2026-12-22T11:00:00Z"}, "end": {"dateTime": "2026-12-22T12:00:00Z"},
             "description": "Join https://zoom.us/j/123 please", "id": "dr1",
             "organizer": {"email": "lead@acme.com"},
             "attendees": [{"email": "me@gmail.com", "self": true, "responseStatus": "accepted"},
                           {"email": "lead@acme.com", "displayName": "Lead", "responseStatus": "accepted"},
                           {"email": "room@resource.calendar.google.com", "resource": true}]},
            {"summary": "Declined", "start": {"dateTime": "2026-12-22T13:00:00Z"}, "end": {"dateTime": "2026-12-22T14:00:00Z"},
             "attendees": [{"email": "me@gmail.com", "self": true, "responseStatus": "declined"}]},
            {"summary": "Office", "eventType": "workingLocation", "start": {"date": "2026-12-22"}, "end": {"date": "2026-12-23"}},
            {"summary": "Offsite", "start": {"date": "2026-12-23"}, "end": {"date": "2026-12-24"}},
            {"status": "cancelled", "id": "x"}
        ]});
        let m = meetings_from_events(&reply, now, &tz);
        let titles: Vec<&str> = m.iter().map(|x| x.title.as_str()).collect();
        // Standup was at 04:30 UTC, so it's over.
        assert_eq!(titles, vec!["Design review", "Offsite"]);
        assert_eq!(m[0].link.as_deref(), Some("https://zoom.us/j/123"));
        assert_eq!(m[0].id, "dr1");
        assert_eq!(m[0].attendees.len(), 2);
        assert!(m[0].attendees[0].me && m[0].attendees[1].organizer);
        assert!(m[1].all_day);
        let early = meetings_from_events(&reply, "2026-12-22T04:00:00Z".parse().unwrap(), &tz);
        assert_eq!(early[0].link.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        let both = merge(m.clone(), early.clone());
        assert_eq!(both.len(), 3);
        assert_eq!(both[0].title, "Standup");
    }
}
