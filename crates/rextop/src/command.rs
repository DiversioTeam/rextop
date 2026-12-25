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
    /// The Rex apps and other programs that are connected.
    Clients,
    /// The same for one session. Rex also takes the ID of a terminal in it.
    ClientsOf(&'a str),
    /// Shows a tab in one of these apps: app, session, tab.
    ShowIn(&'a str, &'a str, &'a str),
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
            Self::Clients => vec!["client", "ls", "--json"],
            Self::ClientsOf(session) => vec!["client", "ls", "-s", session, "--json"],
            Self::ShowIn(client, ..) => vec!["--client", client, "do", "session.select"],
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
                [&["window", "new", "Clean up", "-s", session, "-c", folder, "--json", "--interactive", "--keep-open", "--"], agent, &[message]].concat()
            }
        }
    }

    /// Asks Rex and reads the answer.
    #[must_use]
    pub fn ask(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.run()?).ok()
    }

    /// Asks Rex while a key waits for the answer. It comes at once or not at all: one slow answer must not hold
    /// up the keys that were typed after it.
    #[must_use]
    pub fn ask_at_once(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.run_within(&[], Some(("1s", AT_ONCE)))?).ok()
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

    /// Tells Rex on another machine.
    #[must_use]
    pub fn run_on(&self, host: &str) -> Option<Vec<u8>> {
        self.run_with(&[&server(host)])
    }

    fn run_with(&self, server: &[&str]) -> Option<Vec<u8>> {
        self.run_within(server, None)
    }

    fn run_within(&self, server: &[&str], limits: Option<(&str, Duration)>) -> Option<Vec<u8>> {
        let options = match self {
            // Closes however it ends, so nothing hidden stays behind.
            Self::Serve(session) => serde_json::json!({
                "session_id": session, "flavor": "com.superlogical.terminal.shell", "label": "rextop",
                "options": {"command": ["rextop", "--serve"], "exit": {"on_completion": true, "quick_exit_threshold_ms": 0}}
            })
            .to_string(),
            Self::ShowIn(_, session, window) => serde_json::json!({"session_id": session, "window_id": window}).to_string(),
            _ => String::new(),
        };
        let options: &[&str] = match self {
            Self::ShowIn(..) => &["--args", &options],
            _ if options.is_empty() => &[],
            _ => &[&options],
        };
        // Moving the owner's app must not happen late: they may be typing somewhere else by then.
        let usual = if matches!(self, Self::ShowIn(..)) { ("1s", PROMPT) } else { ("5s", DEADLINE) };
        let (limit, deadline) = limits.unwrap_or(usual);
        run("rex", &[server, &["--autostart=false", "--timeout", limit], self.words().as_slice(), options].concat(), deadline)
    }
}

/// The one Rex app that shows the tab rextop itself runs in. `None` from any other terminal, and when two apps show that
/// session: there is no telling which one the owner looks at, and a tab must never open in front of somebody else.
#[must_use]
pub fn app_here() -> Option<String> {
    let block = std::env::var("REX_BLOCK").ok().filter(|block| !block.is_empty())?;
    // A key waits for this answer.
    only_app(&Rex::ClientsOf(&block).ask_at_once()?)
}

/// What the keys on screen promised.
struct Promise {
    /// The app a key moves, and only while it is still the only one.
    app: Option<String>,
    /// Counts up whenever another app is meant, or none. A key carries the number its screen was drawn with, so a
    /// key from before the promise changed moves nothing.
    number: u64,
    /// A key found the promise broken. The next look promises nothing, so the keys are drawn again first.
    broken: bool,
}

static PROMISED: std::sync::Mutex<Promise> = std::sync::Mutex::new(Promise { app: None, number: 0, broken: false });

fn promises() -> std::sync::MutexGuard<'static, Promise> {
    PROMISED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Promise {
    fn turn_to(&mut self, app: Option<String>) {
        if self.app != app {
            (self.app, self.number) = (app, self.number + 1);
        }
    }

    /// The number of the promise, when there is one, for the keys to say "go to tab".
    fn reach(&self) -> Option<u64> {
        self.app.as_ref().map(|_| self.number)
    }

    /// What a look at the apps that show this tab makes of the promise. `None` for `apps` when Rex didn't answer.
    fn look(&mut self, apps: Option<&[String]>) {
        let kept = keep(self.app.clone(), apps).filter(|_| !self.broken);
        self.broken = false;
        self.turn_to(kept);
    }

    /// Takes back the promise with this number, and no other: a key from an older screen has no say about a
    /// promise a newer screen made.
    fn forget(&mut self, number: u64) {
        if self.number == number {
            self.turn_to(None);
            self.broken = true;
        }
    }

    /// The app that is promised under this number, or why none is.
    fn at(&self, number: u64) -> Result<String, Promised> {
        match &self.app {
            None => Err(Promised::Nothing),
            Some(_) if self.number != number => Err(Promised::Newer),
            Some(app) => Ok(app.clone()),
        }
    }
}

/// What became of a promise since the screen that made it was drawn.
#[derive(Debug, PartialEq, Eq)]
pub enum Promised {
    /// The app that was promised is still the one app here.
    Same(String),
    /// It is the promise that stands, and Rex did not say that its app is the one app here: another app, a second
    /// one, or no answer in time.
    NotHere,
    /// No app is promised now.
    Nothing,
    /// Another promise stands now than the one the key's screen made.
    Newer,
}

/// The number of the promise the keys may make now: "go to tab". `None` when no app can be promised.
#[must_use]
pub fn reach() -> Option<u64> {
    promises().reach()
}

/// A key found the promise of its screen broken. The keys stop making it at once, without asking Rex again, and
/// the next look promises nothing either: the keys are drawn again before any app is promised.
pub fn forget(number: u64) {
    promises().forget(number);
}

/// Looks which app is here and remembers it for the keys.
pub fn promise() {
    let block = std::env::var("REX_BLOCK").ok().filter(|block| !block.is_empty());
    let apps = block.and_then(|block| Rex::ClientsOf(&block).ask()).map(|clients| apps(&clients));
    promises().look(apps.as_deref());
}

/// The app the keys may promise after a look at the apps that show this tab. `None` for `apps` when Rex didn't
/// answer.
fn keep(promised: Option<String>, apps: Option<&[String]>) -> Option<String> {
    match apps {
        // Another app than the one that was promised. For one look nothing is promised, so the keys are drawn
        // again before a key can move it.
        Some([app]) if promised.as_ref().is_some_and(|before| before != app) => None,
        Some([app]) if !app.is_empty() => Some(app.clone()),
        // No app shows this tab right now. The one that was promised may be in the tab a key took it to, and comes
        // back. A key still moves it only when it is the one app here at that moment.
        Some([]) => promised,
        // Two apps, or no answer: there is no telling which one the owner looks at.
        _ => None,
    }
}

/// What became of the promise with this number: whether its app is still the one app here.
#[must_use]
pub fn promised(number: u64) -> Promised {
    let app = match promises().at(number) {
        Ok(app) => app,
        Err(other) => return other,
    };
    if app_here().as_ref() == Some(&app) { Promised::Same(app) } else { Promised::NotHere }
}

/// The ID of the app in this list of clients, when there is exactly one and it is connected.
#[must_use]
pub fn only_app(clients: &serde_json::Value) -> Option<String> {
    let [app] = apps(clients).try_into().ok()?;
    (!app.is_empty()).then_some(app)
}

/// The connected apps in this list of clients. One without an ID counts too, as an empty name: it is still a
/// second app.
fn apps(clients: &serde_json::Value) -> Vec<String> {
    let app = |client: &&serde_json::Value| client["info"]["kind"] == "app" && client["connection_state"] == "connected";
    clients["clients"].as_array().into_iter().flatten().filter(app).map(|client| client["client_id"].as_str().unwrap_or_default().to_owned()).collect()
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

/// Rextop's end of the connections to this machine.
#[cfg(unix)]
pub struct Door {
    /// Where viewers come in.
    pub listener: UnixListener,
    path: PathBuf,
    /// Held as long as this door exists, and let go by the system however rextop ends.
    _lock: std::fs::File,
}

#[cfg(unix)]
impl Door {
    /// Opens the only one there is, in a folder only the owner may open. `None` when another rextop already has it.
    ///
    /// # Errors
    /// When there is no place for it.
    pub fn open(path: PathBuf) -> std::io::Result<Option<Self>> {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        crate::history::make(path.parent().unwrap_or(&path))?;
        let lock = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path.with_extension("lock"))?;
        while lock.try_lock().is_err() {
            if UnixStream::connect(&path).is_ok() {
                return Ok(None);
            }
            // It is just starting or just ending.
            thread::sleep(Duration::from_millis(100));
        }
        clear(&path)?;
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Some(Self { listener, path, _lock: lock }))
    }

    /// Lets nobody else in. Whoever comes next opens a new one, once this one is gone.
    pub fn close(&self) {
        let _ = clear(&self.path);
    }
}

/// Removes rextop's own socket. Only for the one that holds the lock.
#[cfg(unix)]
fn clear(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|file| std::os::unix::fs::FileTypeExt::is_socket(&file.file_type())) {
        // The reviewed exception: it is a socket, it is ours, and nobody else answers on it.
        #[allow(clippy::disallowed_methods)]
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// How macOS uses its memory, in its own words.
#[must_use]
pub fn mac_memory() -> Option<String> {
    String::from_utf8(run("/usr/bin/vm_stat", &[], DEADLINE)?).ok()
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
/// The same for moving the owner's app, which Rex is given one second for.
const PROMPT: Duration = Duration::from_millis(1500);
/// For an answer a key waits for. A little over the half second a key has patience for, so that a slow answer is
/// told from none.
const AT_ONCE: Duration = Duration::from_millis(750);

fn run(program: &str, words: &[&str], deadline: Duration) -> Option<Vec<u8>> {
    let mut child = Listener { child: command(program, words).stdout(Stdio::piped()).spawn().ok()?, ask_first: false };
    let mut output = child.child.stdout.take()?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut answer = vec![];
        if output.read_to_end(&mut answer).is_ok() {
            send.send(answer).unwrap_or_default();
        }
    });
    // Without an answer in time, dropping the child ends it.
    let answer = receive.recv_timeout(deadline).ok()?;
    child.child.wait().ok()?.success().then_some(answer)
}

/// A `rex` that keeps running for us: it tells what changes, or carries a connection. Ends when it is dropped.
pub struct Listener {
    child: Child,
    /// It has something to clean up on the other machine.
    ask_first: bool,
}

impl Listener {
    /// Starts to listen.
    #[must_use]
    pub fn start(session: &str) -> Option<(Self, BufReader<ChildStdout>)> {
        let mut child = command("rex", &["--autostart=false", "events", "-s", session, "--json"]).stdout(Stdio::piped()).spawn().ok()?;
        let lines = child.stdout.take()?;
        Some((Self { child, ask_first: false }, BufReader::new(lines)))
    }

    /// A way to rextop on another machine, as a socket on this one.
    #[must_use]
    pub fn forward(host: &str, session: &str, here: &Path) -> Option<Self> {
        let path = format!("{}:~/{SOCKET}", here.display());
        crate::history::make(here.parent()?).ok()?;
        let child = command("rex", &[&server(host), "--autostart=false", "forward", "new", "-s", session, "-L", &path]).stdout(Stdio::null()).spawn().ok()?;
        Some(Self { child, ask_first: true })
    }
}

impl Drop for Listener {
    /// rextop never ends a program of someone else. This one is its own, and must not be left behind.
    #[allow(clippy::disallowed_methods)]
    fn drop(&mut self) {
        if self.ask_first {
            let pid = sysinfo::Pid::from_u32(self.child.id());
            if let Ok(mut system) = sysinfo::System::new() {
                system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
                system.process(pid).and_then(|process| process.kill_with(sysinfo::Signal::Term));
            }
            for _ in 0..40 {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::{keep, only_app};

    #[test]
    fn the_promise_outlasts_a_trip_to_another_tab_and_no_second_app() {
        let (one, two) = ("client:1".to_owned(), "client:2".to_owned());
        assert_eq!(keep(None, Some(std::slice::from_ref(&one))), Some(one.clone()));
        // A key took the app to a tab in another session. It is still the app that was promised.
        assert_eq!(keep(Some(one.clone()), Some(&[])), Some(one.clone()));
        assert_eq!(keep(None, Some(&[])), None);
        // A second app joined, or another app took its place, or Rex gave no answer.
        assert_eq!(keep(Some(one.clone()), Some(&[one.clone(), two.clone()])), None);
        assert_eq!(keep(Some(one.clone()), Some(std::slice::from_ref(&two))), None, "never straight from one app to another");
        assert_eq!(keep(None, Some(std::slice::from_ref(&two))), Some(two));
        assert_eq!(keep(Some(one), None), None);
    }

    #[test]
    fn a_broken_promise_is_dropped_at_once_and_not_given_to_the_next_app() {
        let (one, two) = ("client:1".to_owned(), "client:2".to_owned());
        let mut promise = super::Promise { app: None, number: 0, broken: false };
        promise.look(Some(std::slice::from_ref(&one)));
        let first = promise.reach().expect("an app is promised");
        // The same app at the next look: the same promise, so keys on screen stay good.
        promise.look(Some(std::slice::from_ref(&one)));
        assert_eq!(promise.reach(), Some(first));
        // A key from an older screen has no say about this promise.
        promise.forget(first + 7);
        assert_eq!(promise.reach(), Some(first));
        assert_eq!(promise.at(first + 7), Err(super::Promised::Newer));
        assert_eq!(promise.at(first), Ok(one.clone()));
        // A key finds another app here. Nothing is promised from that moment on.
        promise.forget(first);
        assert_eq!(promise.reach(), None);
        assert_eq!(promise.at(first), Err(super::Promised::Nothing));
        // The next look sees the other app. It is not promised yet: the screen still says what it said before.
        promise.look(Some(std::slice::from_ref(&two)));
        assert_eq!(promise.reach(), None, "a second key from the old screen must not move the new app");
        // One look later it is, under a number no key on an old screen carries.
        promise.look(Some(std::slice::from_ref(&two)));
        let second = promise.reach().expect("the other app is promised now");
        assert_ne!(first, second);
        // Back to the first app: a new number again, never one that was used before.
        promise.look(Some(std::slice::from_ref(&one)));
        assert_eq!(promise.reach(), None);
        promise.look(Some(std::slice::from_ref(&one)));
        assert!(promise.reach().is_some_and(|third| third != first && third != second));
    }
    use serde_json::json;

    #[test]
    fn the_app_is_only_known_when_there_is_exactly_one() {
        let app = |id: &str, state: &str| json!({"client_id": id, "info": {"kind": "app"}, "connection_state": state});
        let cli = json!({"client_id": "client:9", "info": {"kind": "cli"}, "connection_state": "connected"});
        assert_eq!(only_app(&json!({"clients": [app("client:1", "connected"), cli]})), Some("client:1".to_owned()));
        // Two apps show the session. Nobody can tell which one the owner looks at.
        assert_eq!(only_app(&json!({"clients": [app("client:1", "connected"), app("client:2", "connected")]})), None);
        // One that left doesn't count, and neither does a command line.
        assert_eq!(only_app(&json!({"clients": [app("client:1", "disconnected"), app("client:2", "connected")]})), Some("client:2".to_owned()));
        assert_eq!(only_app(&json!({"clients": [cli]})), None);
        assert_eq!(only_app(&json!({})), None);
    }
}
