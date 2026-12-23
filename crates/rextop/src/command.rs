//! The only place that starts a program, and the full list of what it can start. Nothing here stops or deletes.

use std::io::{BufReader, Read as _};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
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
    /// The other machines.
    Hosts,
    /// Starts rextop for a viewer on another machine, in a terminal without a tab. It ends by itself.
    Serve(&'a str),
    /// The connections through a session.
    Forwards(&'a str),
    /// Ends one of them. Only for those that lead to rextop.
    EndForward(&'a str, &'a str),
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
            Self::Hosts => vec!["hosts", "--json"],
            Self::Serve(_) => vec!["api", "call", "session.new_block"],
            Self::Forwards(session) => vec!["forward", "ls", "-s", session, "--json"],
            Self::EndForward(session, block) => vec!["forward", "close", "-s", session, block],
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
        self.run_with(&[])
    }

    /// Asks Rex on another machine.
    #[must_use]
    pub fn ask_on(&self, host: &str) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.run_with(&[&server(host)])?).ok()
    }

    fn run_with(&self, server: &[&str]) -> Option<Vec<u8>> {
        let options = match self {
            // Closes however it ends, so nothing hidden stays behind.
            Self::Serve(session) => serde_json::json!({
                "session_id": session, "flavor": "com.superlogical.terminal.shell", "label": "rextop",
                "options": {"command": ["rextop", "--serve"], "exit": {"on_completion": true, "quick_exit_threshold_ms": 0}}
            })
            .to_string(),
            _ => String::new(),
        };
        let options: &[&str] = if options.is_empty() { &[] } else { &[&options] };
        run("rex", &[server, &["--autostart=false", "--timeout", "5s"], self.words().as_slice(), options].concat())
    }
}

/// One word, so a name can't be taken for an option.
fn server(host: &str) -> String {
    format!("--server={host}")
}

/// Where rextop listens for rextop on other machines, seen from the home folder.
pub const SOCKET: &str = ".local/state/rextop/serve.sock";

/// The same in full. Not in `XDG_STATE_HOME`: the other machine can't know that.
#[must_use]
pub fn socket() -> Option<PathBuf> {
    Some(crate::history::home()?.join(SOCKET))
}

/// Starts to listen there, in a folder only the owner may open. `None` when another rextop already does.
///
/// # Errors
/// When there is no place for it.
#[cfg(unix)]
pub fn listen() -> std::io::Result<Option<UnixListener>> {
    use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, OpenOptionsExt as _, PermissionsExt as _};
    let path = socket().ok_or(std::io::ErrorKind::NotFound)?;
    let folder = path.parent().unwrap_or(&path);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    // Two that start at once would take the socket from each other. Held until this function ends.
    let lock = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path.with_extension("lock"))?;
    lock.lock()?;
    if UnixStream::connect(&path).is_ok() {
        return Ok(None);
    }
    if std::fs::symlink_metadata(&path).is_ok_and(|file| file.file_type().is_socket()) {
        // The reviewed exception: rextop's own socket, and nobody answers on it.
        #[allow(clippy::disallowed_methods)]
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(Some(listener))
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

/// A `rex` that keeps running for us: it tells what changes, or carries a connection. Ends when it is dropped.
pub struct Listener(Child);

impl Listener {
    /// Starts to listen.
    #[must_use]
    pub fn start(session: &str) -> Option<(Self, BufReader<ChildStdout>)> {
        let mut child = command("rex", &["--autostart=false", "events", "-s", session, "--json"]).stdout(Stdio::piped()).spawn().ok()?;
        let lines = child.stdout.take()?;
        Some((Self(child), BufReader::new(lines)))
    }

    /// A way to rextop on another machine, as a socket on this one.
    #[must_use]
    pub fn forward(host: &str, session: &str, here: &Path) -> Option<Self> {
        let path = format!("{}:~/{SOCKET}", here.display());
        command("rex", &[&server(host), "--autostart=false", "forward", "new", "-s", session, "-L", &path]).stdout(Stdio::null()).spawn().ok().map(Self)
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
