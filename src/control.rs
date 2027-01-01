//! One private socket per Apus process. Only the UI thread touches window state.
use crate::{
    Events, UserEvent,
    layout::{Id, Side},
};
use apus::{config, theme::Theme};
use std::{
    env,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    sync::mpsc,
    time::Duration,
};

const HELP: &str = "Apus commands:
  apus help                          Show this help
  apus --check-config                Validate configuration and themes
  apus theme list                    List available themes
  apus theme <name>                  Apply and save a theme
  apus split <left|right|top|bottom> Open a shell beside this pane
  apus tab new                       Open a shell in a new tab

Keyboard shortcuts:
  Alt+1 ... Alt+9                    Select tab 1 through 9 from the left
  Ctrl+Tab / Ctrl+Shift+Tab          Next / previous tab
  Ctrl+Shift+T                       Open a new tab
  Ctrl+Shift+W                       Close the current pane
  Ctrl+Shift+M                       Move pane to another Apus window
  Ctrl+Shift+P                       Toggle the theme panel
  Ctrl+Shift+C / Ctrl+Shift+V        Copy / paste
  Ctrl++ or Ctrl+= / Ctrl+-          Zoom in / out
  Ctrl+0                             Reset zoom
  Shift+PageUp / Shift+PageDown      Scroll up / down one page";
const COMMANDS: &[&str] = &["help", "theme", "split", "tab"];
const SIDES: &[(&str, Side)] = &[
    ("left", Side::Left),
    ("right", Side::Right),
    ("top", Side::Top),
    ("bottom", Side::Bottom),
];

fn candidates<'a>(words: &[&str], config: &'a config::Config) -> Vec<&'a str> {
    match words {
        [] => COMMANDS.to_vec(),
        ["theme"] => std::iter::once("list")
            .chain(config.themes.iter().map(|t| t.name.as_str()))
            .collect(),
        ["split"] => SIDES.iter().map(|s| s.0).collect(),
        ["tab"] => vec!["new"],
        _ => vec![],
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Theme(Theme),
    Split(Side),
    Tab,
}

fn parse(words: &[&str]) -> Option<Action> {
    match words {
        ["theme", name] => config::get().find(name).cloned().map(Action::Theme),
        ["split", side] => SIDES
            .iter()
            .find(|s| s.0 == *side)
            .map(|s| Action::Split(s.1)),
        ["tab", "new"] => Some(Action::Tab),
        _ => None,
    }
}

// A shell completion is a new process. Ask the running terminal for its
// validated names, including last-good themes during an invalid edit.
fn list_themes() {
    if let Some(socket) = env::var_os("APUS_SOCKET")
        && let Ok(mut stream) = UnixStream::connect(socket)
        && stream
            .set_read_timeout(Some(Duration::from_millis(250)))
            .is_ok()
        && stream.write_all(b"themes").is_ok()
        && stream.shutdown(Shutdown::Write).is_ok()
    {
        let mut reply = String::new();
        if stream.take(1024 * 1024).read_to_string(&mut reply).is_ok()
            && reply.len() < 1024 * 1024
            && let Some(names) = reply.strip_prefix("themes\n")
        {
            print!("{names}");
            return;
        }
    }
    config::init();
    for theme in &config::get().themes {
        println!("{}", theme.name);
    }
}

// Keep the existing launcher syntax for arbitrary programs.
pub fn cli() -> io::Result<bool> {
    let args: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--apus-complete", "theme"] => {
            println!("list");
            list_themes();
        }
        ["--apus-complete", rest @ ..] => {
            for word in candidates(rest, &config::get()) {
                println!("{word}");
            }
        }
        ["--check-config"] => {
            config::init();
            let config = config::get();
            if !config.errors.is_empty() {
                return Err(io::Error::other(format!(
                    "{} configuration error(s)",
                    config.errors.len()
                )));
            }
            println!("Configuration OK ({} themes)", config.themes.len());
        }
        ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["theme", "list"] => list_themes(),
        [cmd, ..] if COMMANDS.contains(cmd) => {
            // The server resolves custom theme names from the live config.
            if !matches!(words.as_slice(), ["theme", _]) && parse(&words).is_none() {
                return Err(io::Error::other(format!(
                    "invalid arguments for {cmd}\n{HELP}"
                )));
            }
            let socket = env::var_os("APUS_SOCKET")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| io::Error::other("run this command inside Apus"))?;
            let id = env::var("APUS_PANE").map_err(io::Error::other)?;
            let mut stream = UnixStream::connect(socket)?;
            stream.set_read_timeout(Some(Duration::from_secs(10)))?;
            write!(stream, "{id} {}", words.join(" "))?;
            stream.shutdown(Shutdown::Write)?;
            let mut reply = String::new();
            stream.take(4096).read_to_string(&mut reply)?;
            if reply != "ok" {
                return Err(io::Error::other(if reply.is_empty() {
                    "no response from Apus".into()
                } else {
                    reply
                }));
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub struct Request {
    pub id: Id,
    pub action: Action,
    pub reply: mpsc::Sender<io::Result<()>>,
}

fn receive(stream: &UnixStream, events: &Events) -> io::Result<String> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut msg = String::new();
    stream.take(129).read_to_string(&mut msg)?;
    let invalid = || io::Error::other("invalid Apus request");
    if msg.len() > 128 {
        return Err(invalid());
    }
    if msg == "themes" {
        let mut reply = String::from("themes\n");
        for theme in &config::get().themes {
            reply.push_str(&theme.name);
            reply.push('\n');
        }
        return Ok(reply);
    }
    let (id, words) = msg.split_once(' ').ok_or_else(invalid)?;
    let id = id.parse().map_err(|_| invalid())?;
    let words = words.split(' ').collect::<Vec<_>>();
    let action = parse(&words).ok_or_else(|| match words.as_slice() {
        ["theme", name] => io::Error::other(format!("unknown theme {name}")),
        _ => invalid(),
    })?;
    let (reply, rx) = mpsc::channel();
    events
        .send_event(UserEvent::Control(Request { id, action, reply }))
        .map_err(|_| io::Error::other("Apus closed"))?;
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(io::Error::other)??;
    Ok("ok".into())
}

pub fn listen(events: Events) -> io::Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new()
        .prefix("apus-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let listener = UnixListener::bind(dir.path().join("control"))?;
    std::thread::Builder::new()
        .name("apus-control".into())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                match receive(&stream, &events) {
                    Ok(reply) => {
                        let _ = stream.write_all(reply.as_bytes());
                    }
                    Err(e) => {
                        let _ = write!(stream, "{e}");
                    }
                }
            }
        })?;
    Ok(dir)
}

#[test]
fn completion_matches_actions() {
    for cmd in ["theme", "split", "tab"] {
        for arg in candidates(&[cmd], &config::get()) {
            assert_eq!(parse(&[cmd, arg]).is_some(), arg != "list");
        }
    }
    assert_eq!(parse(&["split", "right"]), Some(Action::Split(Side::Right)));
    assert_eq!(parse(&["tab", "new", "extra"]), None);
    assert_eq!(parse(&["theme", "unknown"]), None);
}
