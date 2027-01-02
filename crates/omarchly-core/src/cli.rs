//! `omarchly <command>`: parsed in the invoking process and forwarded to the
//! running overlay.

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Show if hidden, hide if shown (the default with no arguments).
    Toggle,
    Show,
    Hide,
    /// Screen + recent conversation: "help me now".
    Assist,
    /// With text: ask it. Without: open the question box.
    Ask(Option<String>),
    Screen { region: bool, question: Option<String> },
    Listen(Switch),
    Voice(Switch),
    Notes,
    /// Quick actions: what to say next, follow-up questions, a recap.
    Say,
    FollowUps,
    Recap,
    /// Nudge the overlay across the screen.
    Move(Direction),
    /// Scroll the answer.
    Scroll(Direction),
    /// Switch between the fast model and the reasoning model.
    Reasoning(Switch),
    /// Use this model for the current Fast/Reasoning slot.
    Model(String),
    /// Print the model menu.
    Models,
    /// Attach files to the session.
    Attach(Vec<String>),
    /// Remove one attached file by name, or all of them.
    Detach(Option<String>),
    /// Save the session and start a new one.
    Clear,
    /// Stop the answer being written.
    Stop,
    Mode(String),
    /// Open the dashboard, optionally on a page: home, modes, settings,
    /// or a settings page (general, calendar, keybinds, profile, privacy,
    /// language, models).
    Dashboard(Option<String>),
    /// On: the overlay shows in screenshots, recordings and screen shares.
    /// Off: it's drawn as a black box there.
    Detectable(Switch),
    /// The mouse goes through the overlay (on) or stops at it (off).
    ClickThrough(Switch),
    /// Hide the overlay and the dashboard at once.
    Panic,
    /// Answer style: default, concise, friendly, ... or one of your own.
    Personality(String),
    /// Make answers sound like a person.
    Humanize(Switch),
    WebSearch(Switch),
    /// Pause listening without ending the session (on), or pick it up (off).
    Pause(Switch),
    /// Continue a saved session: its id, or the newest one.
    Resume(Option<String>),
    /// The overlay's full live transcript (on) or the last few lines (off).
    Transcript(Switch),
    /// What the others asked so far, in the overlay.
    Questions(Switch),
    /// Suggest a reply by itself when someone in the meeting asks something.
    Live(Switch),
    /// The command palette: search for anything Omarchly can do.
    Palette,
    /// Ask the last request again (after a failed answer).
    Retry,
    Settings,
    Reload,
    Status,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
    Toggle,
}

/// Commands handled without the GUI.
#[derive(Debug, Clone, PartialEq)]
pub enum Local {
    Help,
    Version,
    Doctor,
    ConfigPath,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    pub command: Command,
    /// Start hidden (for autostart).
    pub background: bool,
}

pub const HELP: &str = "Omarchly: an AI meeting copilot overlay for Omarchy and Hyprland

Usage: omarchly [command] [--background]

Commands:
  (none) | toggle      Show or hide the overlay (starts Omarchly if needed)
  show | hide          Show or hide the overlay
  assist               Help now, using the screen and the recent conversation
  ask [question]       Ask a question (no text: open the question box)
  screen [--region] [question]
                       Ask about the focused screen, or a region you select
  listen [on|off]      Start or stop live transcription of mic and call audio
  pause [on|off]       Pause listening without ending the session; toggles
  resume [id]          Continue a saved session (the newest without an id)
  transcript [on|off]  Show the whole live transcript in the overlay; toggles
  questions [on|off]   Show what the others asked so far; toggles
  live [on|off]        Live answers: suggest a reply when someone in the meeting
                       asks something; toggles
  palette              Search for a command, a mode, a setting or a session
  retry                Ask the last request again
  voice [start|stop]   Dictate a question (Omarchy dictation, e.g. Superwhisper)
  notes                Write meeting notes for this session
  say                  What to say next, ready to read aloud
  followups            Follow-up questions to ask now
  recap                Catch up on the conversation so far
  reasoning [on|off]   Switch between the fast and the reasoning model
  model <ref>          Use a model: anthropic:claude-opus-5-5, ollama:llama3.2,
                       openai:<id>, gemini:<id>, openrouter:<id>, lmstudio:<id>,
                       custom:<id>, or a [[models]] name
  models               List the models in the menu
  attach <file>...     Attach CSV, XLSX, PDF, DOCX, JSON, SQL, code or text files
  detach [name|all]    Remove attached files (all when no name)
  move up|down|left|right
                       Nudge the overlay
  scroll up|down       Scroll the answer
  clear                Save this session and start a new one
  stop                 Stop the answer being written
  mode <name>          Switch mode: general, meeting, sales, lecture, coding, ...
  dashboard [page]     Open the dashboard: home, modes, practice, or a settings page
                       (general, calendar, keybinds, profile, privacy,
                       language, models, experimental)
  settings             Open the dashboard's settings
  detectable [on|off]  Show the overlay in screenshots, recordings and screen
                       shares (on), or black it out there (off); toggles
  clickthrough [on|off]  Let the mouse go through the overlay; toggles
  panic                Hide the overlay and the dashboard at once
  personality <name>   Answer style: default, concise, detailed, friendly,
                       professional, technical, confident, or your own
  humanize [on|off]    Make answers sound like a person; toggles
  websearch [on|off]   Let models look things up on the web; toggles
  reload               Reload config.toml and the theme
  status               Print the overlay's state as JSON
  quit                 Save and quit
  doctor               Check dependencies, keys and setup
  config-path          Print the config file location
  help | --version
";

fn switch(arg: Option<&String>, on: &str, off: &str) -> Result<Switch, String> {
    match arg.map(|s| s.as_str()) {
        None | Some("toggle") => Ok(Switch::Toggle),
        Some(a) if a == on || a == "on" => Ok(Switch::On),
        Some(a) if a == off || a == "off" => Ok(Switch::Off),
        Some(a) => Err(format!("expected {on}, {off} or toggle, got '{a}'")),
    }
}

fn direction(arg: Option<&String>, sideways: bool) -> Result<Direction, String> {
    match arg.map(|s| s.as_str()) {
        Some("up") => Ok(Direction::Up),
        Some("down") => Ok(Direction::Down),
        Some("left") if sideways => Ok(Direction::Left),
        Some("right") if sideways => Ok(Direction::Right),
        _ if sideways => Err("expected up, down, left or right".into()),
        _ => Err("expected up or down".into()),
    }
}

fn rest_text(args: &[String]) -> Option<String> {
    let text = args.join(" ").trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Paths are resolved here, in the invoking process, because the running
/// overlay has its own working directory.
fn absolute(p: &str) -> String {
    let path = std::path::Path::new(p);
    if path.is_absolute() {
        return p.to_string();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return std::path::Path::new(&home).join(rest).to_string_lossy().into_owned();
        }
    }
    std::env::current_dir().map(|d| d.join(path).to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string())
}

/// Parses arguments after the program name.
pub fn parse(args: &[String]) -> Result<Result<Invocation, Local>, String> {
    let background = args.iter().any(|a| a == "--background");
    let args: Vec<String> = args.iter().filter(|a| *a != "--background").cloned().collect();
    let (cmd, rest) = match args.split_first() {
        Some((c, r)) => (c.as_str(), r),
        None => ("toggle", &[][..]),
    };
    let command = match cmd {
        "toggle" => Command::Toggle,
        "show" => Command::Show,
        "hide" => Command::Hide,
        "assist" => Command::Assist,
        "ask" => Command::Ask(rest_text(rest)),
        "screen" => {
            let region = rest.iter().any(|a| a == "--region" || a == "-r");
            let words: Vec<String> = rest.iter().filter(|a| *a != "--region" && *a != "-r").cloned().collect();
            Command::Screen { region, question: rest_text(&words) }
        }
        "listen" => Command::Listen(switch(rest.first(), "start", "stop")?),
        "voice" => Command::Voice(switch(rest.first(), "start", "stop")?),
        "notes" => Command::Notes,
        "pause" => Command::Pause(switch(rest.first(), "on", "off")?),
        "unpause" => Command::Pause(Switch::Off),
        "resume" => Command::Resume(rest.first().cloned().filter(|a| a != "last")),
        "transcript" => Command::Transcript(switch(rest.first(), "on", "off")?),
        "questions" => Command::Questions(switch(rest.first(), "on", "off")?),
        "live" | "live-answers" => Command::Live(switch(rest.first(), "on", "off")?),
        "palette" | "commands" => Command::Palette,
        "retry" => Command::Retry,
        "say" => Command::Say,
        "followups" | "follow-ups" => Command::FollowUps,
        "recap" => Command::Recap,
        "reasoning" | "smart" => Command::Reasoning(switch(rest.first(), "on", "off")?),
        "model" => Command::Model(rest_text(rest).ok_or("model needs a reference, e.g. `omarchly model ollama:llama3.2`")?),
        "models" => Command::Models,
        "attach" => {
            if rest.is_empty() {
                return Err("attach needs one or more files".into());
            }
            Command::Attach(rest.iter().map(|p| absolute(p)).collect())
        }
        "detach" => Command::Detach(rest_text(rest).filter(|t| t != "all")),
        "move" => Command::Move(direction(rest.first(), true)?),
        "scroll" => Command::Scroll(direction(rest.first(), false)?),
        "clear" | "new" => Command::Clear,
        "stop" => Command::Stop,
        "mode" => Command::Mode(rest.first().cloned().ok_or("mode needs a name, e.g. `omarchly mode coding`")?),
        "settings" => Command::Settings,
        "detectable" | "visible" => Command::Detectable(switch(rest.first(), "visible", "hidden")?),
        "undetectable" | "invisible" => Command::Detectable(Switch::Off),
        "clickthrough" | "click-through" => Command::ClickThrough(switch(rest.first(), "on", "off")?),
        "panic" => Command::Panic,
        "personality" | "style" => Command::Personality(rest_text(rest).ok_or("personality needs a name, e.g. `omarchly personality concise`")?),
        "websearch" | "web-search" | "web" => Command::WebSearch(switch(rest.first(), "on", "off")?),
        "humanize" | "humanizer" => Command::Humanize(switch(rest.first(), "on", "off")?),
        "dashboard" | "home" => Command::Dashboard(rest.first().cloned()),
        "reload" => Command::Reload,
        "status" => Command::Status,
        "quit" => Command::Quit,
        "help" | "--help" | "-h" => return Ok(Err(Local::Help)),
        "--version" | "-V" | "version" => return Ok(Err(Local::Version)),
        "doctor" => return Ok(Err(Local::Doctor)),
        "config-path" => return Ok(Err(Local::ConfigPath)),
        other => return Err(format!("unknown command '{other}'. Run `omarchly help`.")),
    };
    Ok(Ok(Invocation { command, background }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Result<Invocation, Local>, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn parses_commands() {
        assert_eq!(p(&[]).unwrap().unwrap().command, Command::Toggle);
        let bg = p(&["--background"]).unwrap().unwrap();
        assert!(bg.background);
        assert_eq!(p(&["ask", "what", "is", "CAP?"]).unwrap().unwrap().command, Command::Ask(Some("what is CAP?".into())));
        assert_eq!(p(&["ask"]).unwrap().unwrap().command, Command::Ask(None));
        assert_eq!(
            p(&["screen", "--region", "explain", "this"]).unwrap().unwrap().command,
            Command::Screen { region: true, question: Some("explain this".into()) }
        );
        assert_eq!(p(&["listen", "on"]).unwrap().unwrap().command, Command::Listen(Switch::On));
        assert_eq!(p(&["voice", "stop"]).unwrap().unwrap().command, Command::Voice(Switch::Off));
        assert_eq!(p(&["mode", "coding"]).unwrap().unwrap().command, Command::Mode("coding".into()));
        assert_eq!(p(&["doctor"]).unwrap(), Err(Local::Doctor));
        assert!(p(&["mode"]).is_err());
        assert!(p(&["listen", "maybe"]).is_err());
        assert_eq!(p(&["move", "left"]).unwrap().unwrap().command, Command::Move(Direction::Left));
        assert_eq!(p(&["scroll", "down"]).unwrap().unwrap().command, Command::Scroll(Direction::Down));
        assert!(p(&["scroll", "left"]).is_err());
        assert_eq!(p(&["smart"]).unwrap().unwrap().command, Command::Reasoning(Switch::Toggle));
        assert_eq!(p(&["reasoning", "on"]).unwrap().unwrap().command, Command::Reasoning(Switch::On));
        assert_eq!(p(&["detectable"]).unwrap().unwrap().command, Command::Detectable(Switch::Toggle));
        assert_eq!(p(&["detectable", "off"]).unwrap().unwrap().command, Command::Detectable(Switch::Off));
        assert_eq!(p(&["clickthrough"]).unwrap().unwrap().command, Command::ClickThrough(Switch::Toggle));
        assert_eq!(p(&["click-through", "on"]).unwrap().unwrap().command, Command::ClickThrough(Switch::On));
        assert_eq!(p(&["panic"]).unwrap().unwrap().command, Command::Panic);
        assert_eq!(p(&["style", "concise"]).unwrap().unwrap().command, Command::Personality("concise".into()));
        assert!(p(&["personality"]).is_err());
        assert_eq!(p(&["humanize"]).unwrap().unwrap().command, Command::Humanize(Switch::Toggle));
        assert_eq!(p(&["websearch", "off"]).unwrap().unwrap().command, Command::WebSearch(Switch::Off));
        assert_eq!(p(&["humanize", "off"]).unwrap().unwrap().command, Command::Humanize(Switch::Off));
        assert_eq!(p(&["undetectable"]).unwrap().unwrap().command, Command::Detectable(Switch::Off));
        assert_eq!(p(&["model", "ollama:llama3.2:3b"]).unwrap().unwrap().command, Command::Model("ollama:llama3.2:3b".into()));
        assert_eq!(p(&["model", "Work", "GPU"]).unwrap().unwrap().command, Command::Model("Work GPU".into()));
        assert!(p(&["model"]).is_err());
        match p(&["attach", "data.csv"]).unwrap().unwrap().command {
            Command::Attach(v) => assert!(std::path::Path::new(&v[0]).is_absolute() && v[0].ends_with("data.csv")),
            other => panic!("{other:?}"),
        }
        assert!(p(&["attach"]).is_err());
        assert_eq!(p(&["detach"]).unwrap().unwrap().command, Command::Detach(None));
        assert_eq!(p(&["detach", "all"]).unwrap().unwrap().command, Command::Detach(None));
        assert_eq!(p(&["detach", "q.sql"]).unwrap().unwrap().command, Command::Detach(Some("q.sql".into())));
        assert_eq!(p(&["recap"]).unwrap().unwrap().command, Command::Recap);
        assert_eq!(p(&["pause"]).unwrap().unwrap().command, Command::Pause(Switch::Toggle));
        assert_eq!(p(&["pause", "off"]).unwrap().unwrap().command, Command::Pause(Switch::Off));
        assert_eq!(p(&["resume"]).unwrap().unwrap().command, Command::Resume(None));
        assert_eq!(p(&["resume", "last"]).unwrap().unwrap().command, Command::Resume(None));
        assert_eq!(p(&["resume", "2026-12-01_10-00-00"]).unwrap().unwrap().command, Command::Resume(Some("2026-12-01_10-00-00".into())));
        assert_eq!(p(&["transcript", "on"]).unwrap().unwrap().command, Command::Transcript(Switch::On));
        assert_eq!(p(&["live", "on"]).unwrap().unwrap().command, Command::Live(Switch::On));
        assert_eq!(p(&["questions"]).unwrap().unwrap().command, Command::Questions(Switch::Toggle));
        assert_eq!(p(&["palette"]).unwrap().unwrap().command, Command::Palette);
        assert_eq!(p(&["retry"]).unwrap().unwrap().command, Command::Retry);
        assert!(p(&["fly"]).is_err());
    }
}
