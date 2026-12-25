//! Knows Rex's tabs. Asks once, then listens: starting `rex` for every question costs more than everything else here.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead as _;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::command::{Listener, Rex};
use crate::reading::{Agent, Tab};

/// Tabs come and go without a word that we rely on.
const LAYOUT_EVERY: Duration = Duration::from_secs(120);
/// Asking takes a moment, so even with news about the tabs it is not done more often than this.
const LAYOUT_SOONEST: Duration = Duration::from_secs(10);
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

/// One thing an agent said, about a terminal.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    /// What the agent itself is doing now, or `None` when it left.
    Agent(Option<Box<Agent>>),
    /// The state of one of its helpers, or `None` when that one left.
    Part(String, Option<String>),
}

/// What the listeners heard.
#[derive(Debug, Default)]
struct Heard {
    /// In the order it was said, with the terminal. An agent that leaves and one that starts in the same terminal are
    /// two agents, and a helper belongs to the one that was there when it spoke.
    said: Vec<(String, Said)>,
    /// Terminals that can be resumed in another way now.
    resume: BTreeSet<String>,
    /// Rex stopped talking.
    ended: bool,
}

impl Heard {
    /// Takes in one line from Rex. Says whether it was about an agent.
    fn line(&mut self, line: &str) -> bool {
        let message: Value = serde_json::from_str(line).unwrap_or_default();
        let event = &message["payload"]["event"];
        if event["type"] != "block_event" {
            return false;
        }
        let (block, body) = (text(&event["payload"], "block_id"), &event["payload"]["payload"]);
        match event["payload"]["name"].as_str() {
            Some("program_status_changed") if is_whole(&body["id"]) => self.say(block, Said::Agent(Some(Box::new(agent(&body["record"]))))),
            Some("program_status_changed") => self.say(block, Said::Part(text(body, "id"), Some(text(&body["record"], "state")))),
            Some("program_status_removed") if list(body, "ids").any(is_whole) => self.say(block, Said::Agent(None)),
            Some("program_status_removed") => {
                for id in list(body, "ids").filter_map(Value::as_str) {
                    self.say(block.clone(), Said::Part(id.to_owned(), None));
                }
            }
            Some("program_resume_changed") => _ = self.resume.insert(block),
            _ => return false,
        }
        true
    }
}

impl Heard {
    /// A working agent says something new every few seconds. Only its last word counts, so the list stays short
    /// however long nobody reads it.
    fn say(&mut self, block: String, said: Said) {
        if let (Said::Agent(Some(new)), Some((last, Said::Agent(Some(before))))) = (&said, self.said.last_mut())
            && *last == block
            && same(before, new)
        {
            // An update that leaves out the program's number says nothing new about it.
            let pid = if new.pid == 0 { before.pid } else { new.pid };
            before.clone_from(new);
            before.pid = pid;
            return;
        }
        self.said.push((block, said));
    }
}

/// The same agent as before, still running. The same kind of agent started again is another one: it has other
/// helpers, and another conversation to resume.
fn same(before: &Agent, new: &Agent) -> bool {
    before.app == new.app && (before.pid == new.pid || before.pid == 0 || new.pid == 0)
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
    /// Rung when an agent says something, for whoever wants to know at once.
    pub bell: Option<Sender<()>>,
    /// Something was heard that the list of tabs doesn't explain.
    moved: bool,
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

/// Puts what was heard into the tabs, in the order it was said. Returns the tabs with another agent than before, which
/// resume differently. A helper of an agent that is gone is gone too.
fn apply(tabs: &mut BTreeMap<String, Tab>, said: Vec<(String, Said)>) -> Vec<String> {
    let mut changed = BTreeSet::new();
    for (block, said) in said {
        let Some(tab) = tabs.get_mut(&block) else { continue };
        match said {
            Said::Agent(None) => tab.agent = None,
            Said::Agent(Some(new)) => {
                tab.agent = Some(match tab.agent.take() {
                    Some(before) if same(&before, &new) => {
                        let pid = if new.pid == 0 { before.pid } else { new.pid };
                        Agent { pid, resume: before.resume, folder: before.folder, parts: before.parts, ..*new }
                    }
                    _ => {
                        changed.insert(block);
                        *new
                    }
                });
            }
            Said::Part(id, state) => {
                let Some(agent) = &mut tab.agent else { continue };
                match state {
                    Some(state) => _ = agent.parts.insert(id, state),
                    None => _ = agent.parts.remove(&id),
                }
            }
        }
    }
    changed.into_iter().collect()
}

impl Tabs {
    fn listen(&mut self, session: &str) -> Option<()> {
        if self.listeners.change(|all| all.contains_key(session))? {
            return Some(());
        }
        let (listener, lines) = Listener::start(session)?;
        let (heard, bell) = (Arc::clone(&self.heard), self.bell.clone());
        // Nobody may be listening for the bell any more. What was heard is still kept.
        let ring = move || _ = bell.as_ref().map(|bell| bell.send(()));
        thread::spawn(move || {
            for line in lines.lines().map_while(Result::ok) {
                if lock(&heard).line(&line) {
                    ring();
                }
            }
            lock(&heard).ended = true;
            ring();
        });
        self.listeners.change(|all| _ = all.insert(session.to_owned(), listener))
    }

    fn forget(&mut self, failed_at: Option<Instant>) {
        self.listeners.change(BTreeMap::clear);
        *self = Self { failed_at, ended_at: self.ended_at, listeners: self.listeners.clone(), bell: self.bell.take(), ..Self::default() };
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
        // An agent in a tab we don't know, or one that left: the tabs themselves have likely changed.
        self.moved |= lock(&self.heard).said.iter().any(|(block, said)| match said {
            Said::Agent(agent) => agent.is_none() || !self.tabs.contains_key(block),
            Said::Part(..) => false,
        });
        if due(self.layout_at, if self.moved { LAYOUT_SOONEST } else { LAYOUT_EVERY }) {
            if self.failed_at.is_some_and(|at| at.elapsed() < RETRY) {
                return (0, None);
            }
            if self.ask().is_none() {
                self.forget(Some(Instant::now()));
                return (0, None);
            }
            (self.failed_at, self.moved) = (None, false);
        }
        let (said, resumes) = {
            let mut heard = lock(&self.heard);
            (std::mem::take(&mut heard.said), std::mem::take(&mut heard.resume))
        };
        let changed = apply(&mut self.tabs, said);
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
        let part = |state: Option<&str>| ("b".to_owned(), Said::Part("part".to_owned(), state.map(str::to_owned)));
        assert_eq!(heard.said, [("b".to_owned(), Said::Agent(Some(Box::new(working)))), part(Some("done"))], "a part doesn't speak for the whole");
        heard.line(&line("program_status_removed", r#"{"ids":["part"]}"#));
        assert_eq!(heard.said.last(), Some(&part(None)));
        heard.line(&line("program_status_removed", r#"{"ids":[""]}"#));
        assert_eq!(heard.said.last(), Some(&("b".to_owned(), Said::Agent(None))));
        heard.line(&line("program_resume_changed", "{}"));
        assert!(heard.resume.contains("b"));
        // An agent that says the same kind of thing again and again fills nothing up.
        let before = heard.said.len();
        for _ in 0..1000 {
            heard.line(&changed("", "working"));
        }
        assert_eq!(heard.said.len(), before + 1);
    }

    fn said(block: &str, app: &str, pid: u32) -> (String, Said) {
        (block.to_owned(), Said::Agent(Some(Box::new(Agent { app: app.into(), state: "done".into(), pid, ..Agent::default() }))))
    }

    fn left(block: &str) -> (String, Said) {
        (block.to_owned(), Said::Agent(None))
    }

    #[test]
    fn another_agent_never_gets_the_old_way_to_resume() {
        let agent = |app: &str, resume: &str| Agent { app: app.into(), resume: vec![resume.into()], pid: 1, ..Agent::default() };
        let tab = |agent| Tab { agent, ..Tab::default() };
        let mut tabs = BTreeMap::from([
            ("same".to_owned(), tab(Some(agent("claude", "old")))),
            ("other".to_owned(), tab(Some(agent("claude", "old")))),
            ("new".to_owned(), tab(None)),
        ]);
        tabs.insert("gone".to_owned(), tab(Some(agent("claude", "old"))));
        let heard = vec![said("same", "claude", 1), said("other", "codex", 2), said("new", "pi", 3), left("gone"), left("unknown")];
        assert_eq!(apply(&mut tabs, heard), ["new", "other"]);
        let resume = |tab: &str| tabs[tab].agent.as_ref().map(|agent| agent.resume.len());
        assert_eq!((resume("same"), resume("other"), resume("new"), resume("gone")), (Some(1), Some(0), Some(0), None));
        assert_eq!(tabs["same"].agent.as_ref().map(|agent| agent.state.as_str()), Some("done"));
    }

    #[test]
    fn the_same_agent_started_again_is_another_agent() {
        let old = Agent { app: "claude".into(), pid: 1, resume: vec!["old".into()], folder: "/work/old".into(), ..Agent::default() };
        let asks = |id: &str| ("a".to_owned(), Said::Part(id.to_owned(), Some("blocked".to_owned())));
        let tab = |agent: &Agent| BTreeMap::from([("a".to_owned(), Tab { agent: Some(agent.clone()), ..Tab::default() })]);
        let agent = |tabs: &BTreeMap<String, Tab>| tabs["a"].agent.clone().expect("an agent");
        // Quit and started again between two readings: the number of its program is another one.
        let mut tabs = tab(&Agent { parts: [("helper".to_owned(), "blocked".to_owned())].into(), ..old.clone() });
        assert_eq!(apply(&mut tabs, vec![said("a", "claude", 2)]), ["a"], "it resumes differently, so that is asked again");
        let new = agent(&tabs);
        assert_eq!((new.parts.len(), new.resume.len(), new.folder.as_str()), (0, 0, ""), "nothing of the old one is left");
        // A helper that asked before its agent left does not ask for the next one.
        let mut tabs = tab(&old);
        apply(&mut tabs, vec![asks("early"), left("a"), said("a", "claude", 2), asks("late")]);
        assert_eq!(agent(&tabs).parts.keys().collect::<Vec<_>>(), ["late"]);
        // And one that left and came back with the same number is still new.
        let mut tabs = tab(&old);
        assert_eq!(apply(&mut tabs, vec![left("a"), said("a", "claude", 1)]), ["a"]);
        assert_eq!(agent(&tabs).resume.len(), 0);
        // Rex doesn't always say which program speaks. Then the kind of agent is all there is to go by.
        let mut tabs = tab(&old);
        assert_eq!(apply(&mut tabs, vec![said("a", "claude", 0)]), Vec::<String>::new());
        assert_eq!(agent(&tabs).resume, ["old"]);
        assert_eq!(agent(&tabs).pid, 1, "and the number it had is still the one it has");
        // So the next agent in that block, with another number, is not taken for it.
        assert_eq!(apply(&mut tabs, vec![said("a", "claude", 2)]), ["a"]);
        let mut heard = Heard::default();
        heard.say("a".to_owned(), Said::Agent(Some(Box::new(Agent { app: "claude".into(), pid: 7, ..Agent::default() }))));
        heard.say("a".to_owned(), Said::Agent(Some(Box::new(Agent { app: "claude".into(), pid: 0, ..Agent::default() }))));
        let [(_, Said::Agent(Some(kept)))] = heard.said.as_slice() else { panic!("one update") };
        assert_eq!(kept.pid, 7);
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
        let part = |block: &str, id: &str, state: Option<&str>| (block.to_owned(), Said::Part(id.to_owned(), state.map(str::to_owned)));
        apply(
            &mut tabs,
            vec![part("a", "one", Some("working")), part("a", "two", Some("blocked")), part("a", "one", None), part("plain", "x", Some("working"))],
        );
        let parts = |tabs: &BTreeMap<String, Tab>, tab: &str| tabs[tab].agent.as_ref().map(|agent| agent.parts.clone());
        assert_eq!(parts(&tabs, "a"), Some(BTreeMap::from([("two".to_owned(), "blocked".to_owned())])));
        assert_eq!(parts(&tabs, "plain"), None);
        // The same agent keeps its helpers when it says something new. Another agent starts without them.
        apply(&mut tabs, vec![said("a", "", 0)]);
        assert_eq!(parts(&tabs, "a").map(|parts| parts.len()), Some(1));
        apply(&mut tabs, vec![said("a", "pi", 0)]);
        assert_eq!(parts(&tabs, "a").map(|parts| parts.len()), Some(0));
    }

    #[test]
    fn a_missing_list_is_not_an_empty_one() {
        assert_eq!(must(&serde_json::json!({"windows": []}), "windows").map(Vec::len), Some(0));
        assert_eq!(must(&serde_json::json!({"tabs": []}), "windows"), None);
    }
}
