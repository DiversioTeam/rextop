//! The only place that starts a program, and the full list of what it can start. Nothing here stops or deletes.

use std::io::{BufReader, Read as _};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use look::Agent;

/// Every question and request rextop can send to Rex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rex<'a> {
    /// All sessions.
    Sessions,
    /// The tabs of a session.
    Tabs(&'a str),
    /// What the program in a terminal says it is doing.
    Status(&'a str, &'a str),
    /// How to resume it.
    Resume(&'a str, &'a str),
    /// Its title.
    Title(&'a str, &'a str),
    /// About the server.
    Server,
    /// Shows a tab.
    Show(&'a str, &'a str),
    /// Opens a tab with an agent in this folder: session, folder, agent, first message.
    Start(&'a str, &'a str, Agent, &'a str),
}

impl Rex<'_> {
    fn words(&self) -> Vec<&str> {
        match *self {
            Self::Sessions => vec!["session", "list", "--json"],
            Self::Tabs(session) => vec!["window", "ls", "-s", session, "--json"],
            Self::Status(session, block) => vec!["block", "call", "-s", session, "-b", block, "program_status"],
            Self::Resume(session, block) => vec!["block", "call", "-s", session, "-b", block, "program_resume_records"],
            Self::Title(session, block) => vec!["block", "call", "-s", session, "-b", block, "title"],
            Self::Server => vec!["api", "call", "server.status"],
            Self::Show(session, window) => vec!["window", "focus", "-s", session, window],
            Self::Start(session, folder, agent, message) => {
                let agent: &[&str] = match agent {
                    Agent::Claude => &["claude"],
                    Agent::Codex => &["codex"],
                    Agent::Antigravity => &["agy", "--prompt-interactive"],
                };
                [&["window", "new", "Clean up", "-s", session, "-c", folder, "--interactive", "--keep-open", "--"], agent, &[message]].concat()
            }
        }
    }

    /// Asks Rex and reads the answer.
    #[must_use]
    pub fn ask(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.run()?).ok()
    }

    /// Tells Rex. `None` when it isn't installed, doesn't answer or says no.
    #[must_use]
    pub fn run(&self) -> Option<Vec<u8>> {
        run("rex", &[&["--autostart=false", "--timeout", "5s"], self.words().as_slice()].concat())
    }
}

/// How macOS uses its memory, in its own words.
#[must_use]
pub fn mac_memory() -> Option<String> {
    String::from_utf8(run("/usr/bin/vm_stat", &[])?).ok()
}

fn command(program: &str, words: &[&str]) -> Command {
    // The reviewed exception. Private, so only the words in this file can be run, and never through a shell.
    #[allow(clippy::disallowed_methods)]
    let mut command = Command::new(program);
    // Inside a Rex tab, Rex would otherwise answer only for that tab's session.
    command.args(words).env_remove("REX_BLOCK").env_remove("REX_SESSION").stdin(Stdio::null()).stderr(Stdio::null());
    command
}

/// Rex has its own time limit. This one is for a `rex` that is stuck itself.
const DEADLINE: Duration = Duration::from_secs(8);

fn run(program: &str, words: &[&str]) -> Option<Vec<u8>> {
    let mut child = Listener(command(program, words).stdout(Stdio::piped()).spawn().ok()?);
    let mut output = child.0.stdout.take()?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut answer = vec![];
        if output.read_to_end(&mut answer).is_ok() {
            send.send(answer).unwrap_or_default();
        }
    });
    // Without an answer in time, dropping the child ends it.
    let answer = receive.recv_timeout(DEADLINE).ok()?;
    child.0.wait().ok()?.success().then_some(answer)
}

/// Rex telling us what changes in one session, line by line. Ends when it is dropped.
pub struct Listener(Child);

impl Listener {
    /// Starts to listen.
    #[must_use]
    pub fn start(session: &str) -> Option<(Self, BufReader<ChildStdout>)> {
        let mut child = command("rex", &["--autostart=false", "events", "-s", session, "--json"]).stdout(Stdio::piped()).spawn().ok()?;
        let lines = child.stdout.take()?;
        Some((Self(child), BufReader::new(lines)))
    }
}

impl Drop for Listener {
    /// rextop never ends a program of someone else. This one is its own, and must not be left behind.
    #[allow(clippy::disallowed_methods)]
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
