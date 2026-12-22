//! Knows Rex's tabs. Asks once, then listens: starting `rex` for every question costs more than everything else here.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::command::{Listener, Rex};
use crate::reading::{Agent, Tab};

/// Tabs come and go without a word that we rely on.
const LAYOUT_EVERY: Duration = Duration::from_secs(120);
/// In case a message was missed.
const EVERYTHING_EVERY: Duration = Duration::from_secs(1800);
/// After Rex didn't answer.
const RETRY: Duration = Duration::from_secs(15);

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn seconds(value: &Value, key: &str) -> i64 {
    text(value, key).parse::<jiff::Timestamp>().map_or(0, jiff::Timestamp::as_second)
}

/// What the program in a terminal says about itself. Its parts say more, but only the whole matters here.
fn agent(record: &Value) -> Agent {
    Agent { app: text(record, "effective_app"), state: text(record, "state"), since: seconds(record, "updated_at"), ..Agent::default() }
}

fn is_whole(id: &Value) -> bool {
    id.as_str().unwrap_or_default().is_empty()
}

/// What the listeners heard.
#[derive(Debug, Default)]
struct Heard {
    /// By terminal. `None` when the agent left.
    agents: BTreeMap<String, Option<Agent>>,
    /// Terminals that can be resumed in another way now.
    resume: BTreeSet<String>,
    /// Rex stopped talking.
    ended: bool,
}

impl Heard {
    fn line(&mut self, line: &str) {
        let message: Value = serde_json::from_str(line).unwrap_or_default();
        let event = &message["payload"]["event"];
        if event["type"] != "block_event" {
            return;
        }
        let (block, body) = (text(&event["payload"], "block_id"), &event["payload"]["payload"]);
        match event["payload"]["name"].as_str() {
            Some("program_status_changed") if is_whole(&body["id"]) => _ = self.agents.insert(block, Some(agent(&body["record"]))),
            Some("program_status_removed") if list(body, "ids").any(is_whole) => _ = self.agents.insert(block, None),
            Some("program_resume_changed") => _ = self.resume.insert(block),
            _ => {}
        }
    }
}

/// The programs that listen for us, by session. Gone for good once rextop quits.
#[derive(Clone)]
pub struct Listeners(Arc<Mutex<Option<BTreeMap<String, Listener>>>>);

impl Default for Listeners {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Some(BTreeMap::new()))))
    }
}

impl Listeners {
    fn change<T>(&self, change: impl FnOnce(&mut BTreeMap<String, Listener>) -> T) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).as_mut().map(change)
    }

    /// Ends all of them, and starts no more.
    pub fn end(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Rex's tabs, kept up to date.
#[derive(Default)]
pub struct Tabs {
    tabs: BTreeMap<String, Tab>,
    started: i64,
    /// Shared, so they can be ended when rextop quits.
    pub listeners: Listeners,
    heard: Arc<Mutex<Heard>>,
    layout_at: Option<Instant>,
    everything_at: Option<Instant>,
    failed_at: Option<Instant>,
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

fn due(at: Option<Instant>, every: Duration) -> bool {
    at.is_none_or(|at| at.elapsed() >= every)
}

fn resume(tab: &mut Tab, block: &str) {
    let Some(agent) = &mut tab.agent else { return };
    let answer = Rex::Resume(&tab.session, block).ask().unwrap_or_default();
    if let Some(record) = list(&answer, "records").find(|record| record["chosen"] == true) {
        agent.resume = list(record, "command").filter_map(|word| word.as_str().map(str::to_owned)).collect();
        agent.folder = text(record, "cwd");
    }
}

impl Tabs {
    fn listen(&mut self, session: &str) -> Option<()> {
        if self.listeners.change(|all| all.contains_key(session))? {
            return Some(());
        }
        let (listener, lines) = Listener::start(session)?;
        let heard = Arc::clone(&self.heard);
        thread::spawn(move || {
            for line in lines.lines().map_while(Result::ok) {
                lock(&heard).line(&line);
            }
            lock(&heard).ended = true;
        });
        self.listeners.change(|all| _ = all.insert(session.to_owned(), listener))
    }

    fn forget(&mut self, failed_at: Option<Instant>) {
        self.listeners.change(BTreeMap::clear);
        *self = Self { failed_at, listeners: self.listeners.clone(), ..Self::default() };
    }

    /// Asks which tabs there are, and everything about the new ones.
    fn ask(&mut self) -> Option<()> {
        let everything = due(self.everything_at, EVERYTHING_EVERY);
        if everything {
            self.started = seconds(&Rex::Server.ask()?, "started_at");
        }
        let mut found = BTreeMap::new();
        let sessions: Vec<String> = list(&Rex::Sessions.ask()?, "sessions").map(|session| text(session, "session_id")).collect();
        self.listeners.change(|all| all.retain(|session, _| sessions.contains(session)))?;
        for session in sessions {
            // First listen, then ask: what changes in between is heard.
            self.listen(&session)?;
            for window in list(&Rex::Tabs(&session).ask()?, "windows") {
                for block in list(window, "layers").flat_map(|layer| list(layer, "blocks")) {
                    let (id, label) = (text(block, "block_id"), text(window, "label"));
                    // Rex names a new tab "Window 1a2b3c4d". The title says more.
                    let nameless = label.is_empty() || label.strip_prefix("Window ").is_some_and(|rest| rest.len() == 8);
                    let known = self.tabs.remove(&id).filter(|_| !everything);
                    let new = known.is_none();
                    let mut tab = known.unwrap_or_default();
                    (tab.session, tab.window) = (session.clone(), text(window, "window_id"));
                    if !nameless {
                        tab.label = label;
                    } else if new {
                        tab.label = Rex::Title(&session, &id).ask().map(|title| text(&title, "title")).unwrap_or_default();
                    }
                    if new {
                        let status = Rex::Status(&session, &id).ask().unwrap_or_default();
                        tab.agent = list(&status, "records").find(|record| is_whole(&record["id"])).map(agent);
                        resume(&mut tab, &id);
                    }
                    found.insert(id, tab);
                }
            }
        }
        self.tabs = found;
        self.layout_at = Some(Instant::now());
        if everything {
            self.everything_at = self.layout_at;
        }
        Some(())
    }

    /// When Rex started and every open terminal by ID, or `None` when Rex didn't answer all of it.
    pub fn read(&mut self) -> (i64, Option<BTreeMap<String, Tab>>) {
        if lock(&self.heard).ended {
            // Rex restarted or a session closed: forget everything and ask again.
            self.forget(self.failed_at);
        }
        if due(self.layout_at, LAYOUT_EVERY) {
            if self.failed_at.is_some_and(|at| at.elapsed() < RETRY) {
                return (0, None);
            }
            if self.ask().is_none() {
                self.forget(Some(Instant::now()));
                return (0, None);
            }
            self.failed_at = None;
        }
        let (agents, resumes) = {
            let mut heard = lock(&self.heard);
            (std::mem::take(&mut heard.agents), std::mem::take(&mut heard.resume))
        };
        for (block, new) in agents {
            if let Some(tab) = self.tabs.get_mut(&block) {
                let before = tab.agent.take();
                let appeared = before.is_none() && new.is_some();
                tab.agent = new.map(|new| before.map_or_else(|| new.clone(), |before| Agent { resume: before.resume, folder: before.folder, ..new.clone() }));
                if appeared {
                    resume(tab, &block);
                }
            }
        }
        for block in resumes {
            if let Some(tab) = self.tabs.get_mut(&block) {
                resume(tab, &block);
            }
        }
        (self.started, Some(self.tabs.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_what_agents_do() {
        let line = |name: &str, body: &str| {
            format!(
                r#"{{"type":"session_event","payload":{{"session_id":"s","event":{{"type":"block_event","payload":{{"block_id":"b","name":"{name}","payload":{body}}}}}}}}}"#
            )
        };
        let mut heard = Heard::default();
        let changed = |id: &str, state: &str| {
            line(
                "program_status_changed",
                &format!(r#"{{"id":"{id}","record":{{"state":"{state}","effective_app":"codex","updated_at":"1970-01-01T00:01:00Z"}}}}"#),
            )
        };
        heard.line(&changed("", "working"));
        heard.line(&changed("part", "done"));
        heard.line("not json");
        heard.line(&line("bell", "{}"));
        let working = Agent { app: "codex".into(), state: "working".into(), since: 60, ..Agent::default() };
        assert_eq!(heard.agents.get("b"), Some(&Some(working)), "a part doesn't speak for the whole");
        heard.line(&line("program_status_removed", r#"{"ids":["part"]}"#));
        assert!(heard.agents["b"].is_some());
        heard.line(&line("program_status_removed", r#"{"ids":[""]}"#));
        assert_eq!(heard.agents["b"], None);
        heard.line(&line("program_resume_changed", "{}"));
        assert!(heard.resume.contains("b"));
    }
}
