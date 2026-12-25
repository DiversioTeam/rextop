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
/// For all questions together.
const PATIENCE: Duration = Duration::from_secs(30);
/// After Rex didn't answer.
const RETRY: Duration = Duration::from_secs(15);

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

/// A list that must be there. Without it Rex speaks another version, and an empty answer would call every tab closed.
fn must<'a>(value: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    value[key].as_array()
}

fn seconds(value: &Value, key: &str) -> i64 {
    text(value, key).parse::<jiff::Timestamp>().map_or(0, jiff::Timestamp::as_second)
}

/// What the program in a terminal says about itself. Its parts say more, but only the whole matters here.
fn agent(record: &Value) -> Agent {
    let pid = record["owner"]["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()).unwrap_or(0);
    Agent {
        app: text(record, "effective_app"),
        state: text(record, "state"),
        since: seconds(record, "updated_at"),
        says: text(record, "msg"),
        pid,
        ..Agent::default()
    }
}

fn is_whole(id: &Value) -> bool {
    id.as_str().unwrap_or_default().is_empty()
}

/// What the listeners heard.
#[derive(Debug, Default)]
struct Heard {
    /// By terminal. `None` when the agent left.
    agents: BTreeMap<String, Option<Agent>>,
    /// What changed for the helpers of an agent, in order: terminal, helper, and its state or `None` when it left.
    parts: Vec<(String, String, Option<String>)>,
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
            Some("program_status_changed") => self.parts.push((block, text(body, "id"), Some(text(&body["record"], "state")))),
            Some("program_status_removed") if list(body, "ids").any(is_whole) => _ = self.agents.insert(block, None),
            Some("program_status_removed") => self.parts.extend(list(body, "ids").filter_map(Value::as_str).map(|id| (block.clone(), id.to_owned(), None))),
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
    pub(crate) fn change<T>(&self, change: impl FnOnce(&mut BTreeMap<String, Listener>) -> T) -> Option<T> {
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
    ended_at: Option<Instant>,
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

fn due(at: Option<Instant>, every: Duration) -> bool {
    at.is_none_or(|at| at.elapsed() >= every)
}

/// Asks how to resume the agent. Without an answer, no command is better than an old one.
fn resume(tab: &mut Tab, block: &str) {
    let Some(agent) = &mut tab.agent else { return };
    let answer = Rex::Resume(&tab.session, block).ask().unwrap_or_default();
    let record = list(&answer, "records").find(|record| record["chosen"] == true).cloned().unwrap_or_default();
    agent.resume = list(&record, "command").filter_map(|word| word.as_str().map(str::to_owned)).collect();
    agent.folder = text(&record, "cwd");
}

/// Asks everything about a tab that is new to us.
fn learn(tab: &mut Tab, block: &str, nameless: bool) {
    let status = Rex::Status(&tab.session, block).ask().unwrap_or_default();
    tab.agent = list(&status, "records").find(|record| is_whole(&record["id"])).map(agent);
    if let Some(agent) = &mut tab.agent {
        agent.parts = list(&status, "records").filter(|record| !is_whole(&record["id"])).map(|record| (text(record, "id"), text(record, "state"))).collect();
    }
    resume(tab, block);
    // Only of agents: a shell can put its last command there, with a password in it.
    if nameless && tab.agent.is_some() {
        tab.label = Rex::Title(&tab.session, block).ask().map(|title| text(&title, "title")).unwrap_or_default();
    }
}

/// Puts what was heard into the tabs. Returns the tabs with another agent than before, which resume differently.
fn apply(tabs: &mut BTreeMap<String, Tab>, agents: BTreeMap<String, Option<Agent>>) -> Vec<String> {
    let mut changed = vec![];
    for (block, new) in agents {
        let Some(tab) = tabs.get_mut(&block) else { continue };
        let before = tab.agent.take();
        tab.agent = match (before, new) {
            (_, None) => None,
            (Some(before), Some(new)) if before.app == new.app => Some(Agent { resume: before.resume, folder: before.folder, parts: before.parts, ..new }),
            (_, Some(new)) => {
                changed.push(block);
                Some(new)
            }
        };
    }
    changed
}

/// Puts what was heard about helpers into their agents. A helper of an agent that is gone is gone too.
fn apply_parts(tabs: &mut BTreeMap<String, Tab>, parts: Vec<(String, String, Option<String>)>) {
    for (block, id, state) in parts {
        let Some(agent) = tabs.get_mut(&block).and_then(|tab| tab.agent.as_mut()) else { continue };
        match state {
            Some(state) => _ = agent.parts.insert(id, state),
            None => _ = agent.parts.remove(&id),
        }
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
        *self = Self { failed_at, ended_at: self.ended_at, listeners: self.listeners.clone(), ..Self::default() };
    }

    /// Asks which tabs there are, and everything about the new ones.
    fn ask(&mut self) -> Option<()> {
        let start = Instant::now();
        let everything = due(self.everything_at, EVERYTHING_EVERY);
        if everything {
            self.started = seconds(&Rex::Server.ask()?, "started_at");
        }
        let (mut found, mut fresh) = (BTreeMap::new(), vec![]);
        let sessions: Vec<String> = must(&Rex::Sessions.ask()?, "sessions")?.iter().map(|session| text(session, "session_id")).collect();
        self.listeners.change(|all| all.retain(|session, _| sessions.contains(session)))?;
        for session in sessions {
            // First listen, then ask: what changes in between is heard.
            self.listen(&session)?;
            for window in must(&Rex::Tabs(&session).ask()?, "windows")? {
                if start.elapsed() > PATIENCE {
                    return None;
                }
                for block in must(window, "layers")?.iter().flat_map(|layer| list(layer, "blocks")) {
                    let (id, label) = (text(block, "block_id"), text(window, "label"));
                    // Rex names a new tab "Window 1a2b3c4d". The title says more.
                    let nameless = label.is_empty() || label.strip_prefix("Window ").is_some_and(|rest| rest.len() == 8);
                    let known = self.tabs.remove(&id).filter(|_| !everything);
                    let new = known.is_none();
                    let mut tab = known.unwrap_or_default();
                    (tab.session, tab.window) = (session.clone(), text(window, "window_id"));
                    if !nameless {
                        tab.label = label;
                    }
                    if new {
                        fresh.push((id.clone(), nameless));
                    }
                    found.insert(id, tab);
                }
            }
        }
        // Each answer takes a moment, so several are asked at once.
        let few = fresh.len().div_ceil(8).max(1);
        let asked: Vec<(String, Tab)> = thread::scope(|scope| {
            let tabs = &found;
            let learn = |(id, nameless): &(String, bool)| {
                let mut tab = tabs.get(id)?.clone();
                learn(&mut tab, id, *nameless);
                Some((id.clone(), tab))
            };
            let all: Vec<_> = fresh.chunks(few).map(|part| scope.spawn(move || part.iter().filter_map(learn).collect::<Vec<_>>())).collect();
            all.into_iter().filter_map(|one| one.join().ok()).flatten().collect()
        });
        if start.elapsed() > PATIENCE {
            return None;
        }
        found.extend(asked);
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
            // Once is a restart. Again and again is a failure, which gets a rest.
            let again = self.ended_at.is_some_and(|at| at.elapsed() < Duration::from_secs(60));
            self.forget(if again { Some(Instant::now()) } else { self.failed_at });
            self.ended_at = Some(Instant::now());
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
        let (agents, parts, resumes) = {
            let mut heard = lock(&self.heard);
            (std::mem::take(&mut heard.agents), std::mem::take(&mut heard.parts), std::mem::take(&mut heard.resume))
        };
        let changed = apply(&mut self.tabs, agents);
        apply_parts(&mut self.tabs, parts);
        for block in changed.into_iter().chain(resumes) {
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
        assert_eq!(heard.parts, [("b".to_owned(), "part".to_owned(), Some("done".to_owned())), ("b".to_owned(), "part".to_owned(), None)]);
        heard.line(&line("program_status_removed", r#"{"ids":[""]}"#));
        assert_eq!(heard.agents["b"], None);
        heard.line(&line("program_resume_changed", "{}"));
        assert!(heard.resume.contains("b"));
    }

    #[test]
    fn another_agent_never_gets_the_old_way_to_resume() {
        let agent = |app: &str, resume: &str| Agent { app: app.into(), resume: vec![resume.into()], ..Agent::default() };
        let tab = |agent| Tab { agent, ..Tab::default() };
        let mut tabs = BTreeMap::from([
            ("same".to_owned(), tab(Some(agent("claude", "old")))),
            ("other".to_owned(), tab(Some(agent("claude", "old")))),
            ("new".to_owned(), tab(None)),
        ]);
        tabs.insert("gone".to_owned(), tab(Some(agent("claude", "old"))));
        let said = |app: &str| Some(Agent { app: app.into(), state: "done".into(), ..Agent::default() });
        let heard = BTreeMap::from([
            ("same".to_owned(), said("claude")),
            ("other".to_owned(), said("codex")),
            ("new".to_owned(), said("pi")),
            ("gone".to_owned(), None),
            ("unknown".to_owned(), None),
        ]);
        assert_eq!(apply(&mut tabs, heard), ["new", "other"]);
        let resume = |tab: &str| tabs[tab].agent.as_ref().map(|agent| agent.resume.len());
        assert_eq!((resume("same"), resume("other"), resume("new"), resume("gone")), (Some(1), Some(0), Some(0), None));
        assert_eq!(tabs["same"].agent.as_ref().map(|agent| agent.state.as_str()), Some("done"));
    }

    #[test]
    fn an_agent_says_what_it_does_and_who_speaks_for_it() {
        let record = serde_json::json!({"effective_app": "codex", "state": "working", "msg": "Running tests", "owner": {"pid": 4242, "name": "codex"}});
        let said = agent(&record);
        assert_eq!((said.says.as_str(), said.pid), ("Running tests", 4242));
        assert_eq!(agent(&serde_json::json!({"state": "idle"})).pid, 0);
    }

    #[test]
    fn helpers_come_and_go_with_their_agent() {
        let tab = |agent| Tab { agent, ..Tab::default() };
        let mut tabs = BTreeMap::from([("a".to_owned(), tab(Some(Agent::default()))), ("plain".to_owned(), tab(None))]);
        let said = |block: &str, id: &str, state: Option<&str>| (block.to_owned(), id.to_owned(), state.map(str::to_owned));
        apply_parts(
            &mut tabs,
            vec![said("a", "one", Some("working")), said("a", "two", Some("blocked")), said("a", "one", None), said("plain", "x", Some("working"))],
        );
        let parts = |tabs: &BTreeMap<String, Tab>, tab: &str| tabs[tab].agent.as_ref().map(|agent| agent.parts.clone());
        assert_eq!(parts(&tabs, "a"), Some(BTreeMap::from([("two".to_owned(), "blocked".to_owned())])));
        assert_eq!(parts(&tabs, "plain"), None);
        // The same agent keeps its helpers when it says something new. Another agent starts without them.
        let heard = |app: &str| BTreeMap::from([("a".to_owned(), Some(Agent { app: app.into(), ..Agent::default() }))]);
        apply(&mut tabs, heard(""));
        assert_eq!(parts(&tabs, "a").map(|parts| parts.len()), Some(1));
        apply(&mut tabs, heard("pi"));
        assert_eq!(parts(&tabs, "a").map(|parts| parts.len()), Some(0));
    }

    #[test]
    fn a_missing_list_is_not_an_empty_one() {
        assert_eq!(must(&serde_json::json!({"windows": []}), "windows").map(Vec::len), Some(0));
        assert_eq!(must(&serde_json::json!({"tabs": []}), "windows"), None);
    }
}
