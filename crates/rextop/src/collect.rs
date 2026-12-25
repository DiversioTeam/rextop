//! Puts one reading together, and answers what the owner asks for.

use std::io::Write as _;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use look::{Ask, Facts, Reply, Scope, words};
use serde_json::{Value, json};

use crate::accounts::Accounts;
use crate::brief::{brief, report};
use crate::command::{Promised, Rex};
use crate::history::{Past, folder, open};
use crate::judge::{Judged, Source, UNTOUCHED, judge};
use crate::models::Models;
use crate::processes::Processes;
use crate::reading::{Process, Reading, Tab, Temp};
use crate::rex::{Listeners, Tabs};
use crate::status::status;
use crate::{sessions, tabs, temp};

/// Reading thousands of files is the slowest part, and they change little.
const TEMP_EVERY: Duration = Duration::from_secs(300);
/// Programs and their use of the processor.
const PROGRAMS_EVERY: Duration = Duration::from_secs(15);
/// Free memory, the cheapest and the first to change.
pub const MEMORY_EVERY: Duration = Duration::from_secs(2);

/// The program that speaks for an agent. A program number is used again, but not while Rex still says this one does.
fn speaks_for<'a>(agent: &crate::reading::Agent, processes: &'a [Process]) -> Option<&'a Process> {
    processes.iter().find(|process| process.pid == agent.pid && agent.pid != 0)
}

/// Reads the machine again and again.
pub struct Collector {
    processes: Processes,
    past: Past,
    programs: Option<Instant>,
    tabs: Tabs,
    accounts: Accounts,
    models: Models,
    temp: Option<(Instant, Vec<Temp>)>,
    scan: Option<mpsc::Receiver<(Vec<Temp>, Duration)>>,
    /// Only the tabs are asked for, so the temporary files are left alone and nothing goes into the history.
    tabs_only: bool,
    latest: Latest,
}

/// The last reading, shared with whoever answers the keys.
#[derive(Clone, Default)]
pub struct Latest(Arc<Mutex<Option<(Reading, Judged)>>>);

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// How the owner got to a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    /// The app they are looking at went there.
    There,
    /// Rex put the tab in front in its session. From another terminal that is all it can do.
    InFront,
    /// The same inside Rex, where more than one app is connected and none can be told to be theirs.
    Unsure,
}

/// Why a key did not take the owner to a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Missed {
    /// The app the keys promised is gone or no longer the only one.
    NoApp,
    /// Rex took so long to say which app is here that the owner may be somewhere else by now.
    Slow,
    /// Rex refused.
    Failed,
    /// The key came from a screen whose promise another screen has replaced since.
    Stale,
}

/// How long Rex may take to say which app is here. After that the owner may have gone on by hand, and a tab
/// that opens under their fingers takes what they type. A key is at most half a second old before this, counted
/// from when it was typed, so Rex is asked to move the app within a second of its key or not at all, and has one
/// second to do it.
const PATIENCE: Duration = Duration::from_millis(500);

/// Takes the owner to a tab, the way the key on screen said it would. "Go to tab" moves the app the keys promised,
/// also into another session, and nothing else: when that app is gone or no longer the only one, putting the tab in
/// front for everybody in that session is not what the key said. "Show in Rex" puts the tab in front in its session.
fn go(keys: Keys, session: &str, window: &str) -> Result<Went, Missed> {
    let asked = Instant::now();
    let number = if let Keys::GoIn(number) = keys { Some(number) } else { None };
    let promised = number.map(crate::command::promised);
    // Rex said in so many words that the promised app is not the one app here.
    let broken = promised == Some(Promised::NotHere);
    let inside = std::env::var("REX_BLOCK").is_ok_and(|block| !block.is_empty());
    let ran = |done: Option<Vec<u8>>, went| done.map(|_| went).ok_or(Missed::Failed);
    match route(keys, promised, inside, asked.elapsed()) {
        Route::App(app) => ran(Rex::ShowIn(&app, session, window).run(), Went::There),
        Route::Nothing(missed) => {
            // The keys on screen promised too much. They stop at once, and Rex is not asked again on the way: the
            // owner is told first. Only the promise this key's screen made is taken back, and only when Rex
            // answered in time: a slow answer breaks nothing, and a newer promise is none of this key's business.
            if let (Missed::NoApp, true, Some(number)) = (missed, broken, number) {
                crate::command::forget(number);
            }
            Err(missed)
        }
        Route::Front(went) => ran(Rex::Show(session, window).run(), went),
    }
}

/// What the key on screen said it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keys {
    /// "Go to tab": the app the owner looks at goes there. With the number of the promise its screen made.
    GoIn(u64),
    /// "Show in Rex": the tab comes to the front in its session.
    Show,
}

impl Keys {
    /// Only "go to tab" ever moves an app.
    const fn of(ask: &Ask) -> Self {
        match ask {
            Ask::GoIn(_, number) => Self::GoIn(*number),
            _ => Self::Show,
        }
    }
}

/// What a key on the tiles may ask Rex for.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// This app goes to the tab.
    App(String),
    /// Nothing is moved, and why.
    Nothing(Missed),
    /// The tab is put in front in its session.
    Front(Went),
}

/// `took` is how long Rex needed to say which app is here.
fn route(keys: Keys, promised: Option<Promised>, inside: bool, took: Duration) -> Route {
    match (keys, promised) {
        (Keys::Show, _) => Route::Front(if inside { Went::Unsure } else { Went::InFront }),
        // Another screen has made another promise since. Nothing was slow and nothing broke.
        (Keys::GoIn(_), Some(Promised::Newer)) => Route::Nothing(Missed::Stale),
        // Rex was asked and took too long, whatever it said or didn't say in the end.
        (Keys::GoIn(_), Some(Promised::Same(_) | Promised::NotHere)) if took > PATIENCE => Route::Nothing(Missed::Slow),
        (Keys::GoIn(_), Some(Promised::Same(app))) => Route::App(app),
        (Keys::GoIn(_), _) => Route::Nothing(Missed::NoApp),
    }
}

/// What this machine is called.
#[must_use]
pub fn machine_name() -> String {
    // Read once. A laptop's name can change with the network, and the screen keeps its place by this name.
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let read = || sysinfo::System::host_name().unwrap_or_default().split('.').next().unwrap_or_default().to_owned();
    NAME.get_or_init(read).clone()
}

impl Collector {
    /// Gets ready.
    ///
    /// # Errors
    /// When this system can't be read at all.
    pub fn new() -> std::io::Result<Self> {
        let mut processes = Processes::new()?;
        // CPU use needs two readings.
        processes.read();
        Ok(Self {
            processes,
            past: Past::load(now()),
            programs: None,
            tabs: Tabs::default(),
            accounts: Accounts::default(),
            models: Models::default(),
            temp: None,
            scan: None,
            tabs_only: false,
            latest: Latest::default(),
        })
    }

    /// Where the last reading is kept.
    #[must_use]
    pub fn latest(&self) -> Latest {
        self.latest.clone()
    }

    /// The programs that listen for us.
    #[must_use]
    pub fn listeners(&self) -> Listeners {
        self.tabs.listeners.clone()
    }

    /// One reading. Only what is due is read again.
    pub fn collect(&mut self) -> Facts {
        let latest =
            self.latest.0.lock().unwrap_or_else(PoisonError::into_inner).clone().filter(|_| self.programs.is_some_and(|when| when.elapsed() < PROGRAMS_EVERY));
        let reading = match latest {
            // The temporary files are read on the side, so a reading without them is asked for again. For the tabs alone
            // they are never read, and there is nothing to wait for.
            Some((last, _)) if last.temp.is_some() || self.tabs_only => {
                let (memory, swap_kb) = self.processes.memory();
                Reading { memory, swap_kb, now: now(), ..last }
            }
            _ => self.read(),
        };
        let judged = judge(&reading, self.past.shown(reading.now));
        // Without a place to save it, the history still works until rextop closes. A reading for the tabs alone knows
        // nothing of the temporary files, and would say they are gone.
        if !self.tabs_only {
            let _ = self.past.note(reading.now, reading.memory.free_mb, &judged.facts);
        }
        let facts = judged.facts.clone();
        *self.latest.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((reading, judged));
        facts
    }

    /// What is known about temporary files. Looking takes seconds with a lot of them, so that happens on the side.
    fn temp(&mut self, processes: &[Process]) -> Option<Vec<Temp>> {
        if !temp::in_memory() {
            return Some(vec![]);
        }
        if let Some(Ok((found, took))) = self.scan.as_ref().map(mpsc::Receiver::try_recv) {
            // The more there is to read, the longer the rest, so this never uses more than a quarter percent of a core.
            (self.temp, self.scan) = (Some((Instant::now() + TEMP_EVERY.max(took * 400), found)), None);
        }
        if self.scan.is_none() && self.temp.as_ref().is_none_or(|(next, _)| *next <= Instant::now()) {
            let programs: Vec<(u32, String)> = processes.iter().map(|process| (process.pid, process.command.clone())).collect();
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let start = Instant::now();
                let found = temp::scan(programs.iter().map(|(pid, command)| (*pid, command.as_str())), now() - UNTOUCHED);
                send.send((found, start.elapsed())).unwrap_or_default();
            });
            self.scan = Some(receive);
        }
        self.temp.as_ref().map(|(_, found)| found.clone())
    }

    /// Waits until everything is known, for a brief without the screens.
    pub fn complete(&mut self) -> Facts {
        loop {
            self.programs = None;
            let facts = self.collect();
            if self.scan.is_none() {
                return facts;
            }
            thread::sleep(Duration::from_millis(500));
        }
    }

    /// Adds to each agent what it runs on: the account, the model and the effort. Rex doesn't know these.
    fn describe(&mut self, tabs: &mut std::collections::BTreeMap<String, Tab>, processes: &[Process]) {
        for agent in tabs.values_mut().filter_map(|tab| tab.agent.as_mut()) {
            let process = speaks_for(agent, processes);
            // Without its program, or without that program's environment, nobody knows where the agent keeps its sign-in.
            // The usual folder would be a guess, and a guess must not be shown as checked.
            agent.account = process.and_then(|process| process.homes.as_ref()).and_then(|homes| self.accounts.of(&agent.app, homes));
            (agent.model, agent.effort) = self.models.of(agent, process);
        }
    }

    /// For the screen with the tabs: rings when an agent says something new, so the screen doesn't wait for the next
    /// reading. The temporary files are left alone, and nothing goes into the history.
    pub fn ring(&mut self, bell: mpsc::Sender<()>) {
        (self.tabs.bell, self.tabs_only) = (Some(bell), true);
    }

    /// Takes in what the agents said since the last reading. The programs are not read again, so this is cheap enough
    /// to do whenever an agent speaks.
    pub fn hear(&mut self) {
        let Some((mut reading, judged)) = self.latest.0.lock().unwrap_or_else(PoisonError::into_inner).clone() else {
            self.collect();
            return;
        };
        let (rex_started, mut tabs) = self.tabs.read();
        if let Some(tabs) = &mut tabs {
            sessions::add_missing(tabs, &reading.processes);
            self.describe(tabs, &reading.processes);
        }
        (reading.now, reading.rex_started, reading.tabs) = (now(), rex_started, tabs);
        *self.latest.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((reading, judged));
    }

    /// One reading right now, without waiting for the temporary files. Enough for the tabs.
    pub fn once(&mut self) {
        let before = self.tabs_only;
        (self.programs, self.tabs_only) = (None, true);
        self.collect();
        self.tabs_only = before;
    }

    fn read(&mut self) -> Reading {
        self.programs = Some(Instant::now());
        let processes = self.processes.read();
        let (rex_started, mut tabs) = self.tabs.read();
        if let Some(tabs) = &mut tabs {
            sessions::add_missing(tabs, &processes);
            self.describe(tabs, &processes);
        }
        let temp = if self.tabs_only { None } else { self.temp(&processes) };
        let (memory, swap_kb) = self.processes.memory();
        Reading { now: now(), name: machine_name(), memory, swap_kb, processes, rex_started, tabs, temp }
    }
}

/// A look at a machine without the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// For reading.
    Text,
    /// For programs.
    Json,
    /// For an agent that cleans up.
    Brief,
    /// Every tab, for reading.
    Tabs,
    /// Every tab, for programs.
    TabsJson,
}

impl Look {
    /// How machines call it between them.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
            Self::Brief => "brief",
            Self::Tabs => "tabs",
            Self::TabsJson => "tabs-json",
        }
    }

    /// The other way around.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Text, Self::Json, Self::Brief, Self::Tabs, Self::TabsJson].into_iter().find(|look| look.word() == word)
    }
}

/// A tab in Rex, for a viewer on another machine who wants to see it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Its session.
    pub session: String,
    /// The tab itself.
    pub window: String,
}

impl Place {
    /// As it goes from one machine to another.
    #[must_use]
    pub fn send(&self) -> Value {
        json!({"session": self.session, "window": self.window})
    }

    /// The other way around.
    #[must_use]
    pub fn receive(sent: &Value) -> Option<Self> {
        let text = |key: &str| sent[key].as_str().map(str::to_owned);
        Some(Self { session: text("session")?, window: text("window")? })
    }
}

impl Latest {
    /// The last reading, if there was one, and how old it is.
    #[must_use]
    pub fn facts(&self) -> Option<Facts> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(reading, judged)| judged.facts.clone().heard(u64::try_from((now() - reading.now) / 60).unwrap_or(0)))
    }

    /// Every tab, for the screen.
    #[must_use]
    pub fn board(&self) -> Option<look::Board> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(reading, _)| tabs::board(reading))
    }

    /// What is known, once everything has been looked at.
    #[must_use]
    pub fn text(&self, look: Look) -> Option<String> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // The tabs don't wait for the temporary files, which can take a while to count.
        let about_tabs = matches!(look, Look::Tabs | Look::TabsJson);
        let (reading, judged) = latest.as_ref().filter(|(reading, _)| about_tabs || reading.temp.is_some())?;
        Some(match look {
            Look::Text => report(reading, judged),
            Look::Json => format!("{:#}", status(reading, judged)),
            Look::Brief => brief(reading, judged, &Scope::WholeMachine),
            Look::Tabs => tabs::text(reading),
            Look::TabsJson => format!("{:#}", tabs::tabs(reading)),
        })
    }

    /// The brief for these items.
    #[must_use]
    pub fn brief(&self, scope: &Scope) -> Option<String> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        latest.as_ref().map(|(reading, judged)| brief(reading, judged, scope))
    }

    fn start(&self, agent: look::Agent, scope: &Scope) -> Option<Place> {
        // A folder of its own: agents ask once whether they may trust it, and never remember that for the home folder.
        // One file each, so a second agent doesn't change the brief of the first.
        let (folder, name) = (folder(), format!("brief-{}.md", now()));
        open(&name, |options| options.write(true).truncate(true)).ok()?.write_all(self.brief(scope)?.as_bytes()).ok()?;
        let file = folder.join(name);
        let message = format!("Read {} and do what it says. Change nothing until I say yes.", file.display());
        let here = std::env::var("REX_BLOCK").unwrap_or_default();
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tabs = latest.as_ref()?.0.tabs.as_ref()?;
        let session = tabs.get(&here).or_else(|| tabs.values().next())?.session.clone();
        drop(latest);
        let made = Rex::Start(&session, &folder.display().to_string(), agent, &message).ask()?;
        Some(Place { window: made["window_id"].as_str().unwrap_or_default().to_owned(), session })
    }

    fn show(&self, id: look::Id) -> Option<Place> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (reading, judged) = latest.as_ref()?;
        let Some(Source::Tab(block)) = judged.sources.get(&id) else { return None };
        let tab = reading.tabs.as_ref()?.get(block)?.clone();
        drop(latest);
        Rex::Show(&tab.session, &tab.window).run()?;
        Some(Place { session: tab.session, window: tab.window })
    }

    fn show_tile(&self, keys: Keys, id: look::Id) -> Result<(Place, Went, look::Title), Missed> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (session, window, label) = latest.as_ref().and_then(|latest| tabs::place(&latest.0, id)).ok_or(Missed::Failed)?;
        drop(latest);
        let went = go(keys, &session, &window)?;
        Ok((Place { session, window }, went, look::Title::fit(&label)))
    }

    /// Does what the owner asked for, and says how it went. With the tab that should now be on screen.
    #[must_use]
    pub fn answer(&self, ask: &Ask) -> (Reply, Option<Place>) {
        // The owner may be looking from another machine.
        let here = look::Name::fit(&machine_name());
        let here = here.as_str();
        let say = |note| Reply { note, copy: None };
        match ask {
            Ask::Start(agent, scope) => match self.start(*agent, scope) {
                Some(place) => (say(words!(Fact, "New tab on {}. It will ask you before changing anything", here)), Some(place)),
                None => (say(words!(Fact, "Rex could not open a new tab on {}", here)), None),
            },
            // From the tiles, on this machine.
            Ask::ShowTab(id) | Ask::GoIn(id, _) => match self.show_tile(Keys::of(ask), *id) {
                // The owner is in that tab now, and reads this on the way back.
                // With its name: they may have pressed the number of another tab than they meant.
                Ok((place, Went::There, name)) => (say(words!(Fact, "You went to {}", name.as_str())), Some(place)),
                Ok((place, Went::InFront, _)) => (say(words!(Fact, "In front in Rex on {}. Inside Rex this key takes you there", here)), Some(place)),
                Ok((place, Went::Unsure, _)) => (say(words!(Fact, "In front in Rex on {}. Rex can't tell which app is yours", here)), Some(place)),
                Err(Missed::NoApp) => (say(words!(Fact, "Nothing moved. Rex can't tell which app is yours now")), None),
                Err(Missed::Slow) => (say(words!(Fact, "Rex was slow, so that key was dropped")), None),
                Err(Missed::Stale) => (say(words!(Fact, "Screen changed. Press that key again")), None),
                Err(Missed::Failed) => (say(words!(Fact, "Rex could not go to that tab on {}", here)), None),
            },
            // From the list, also for a viewer on another machine: only ever in front. Which app is theirs is for
            // their own machine to find out.
            Ask::GoToTab(id) => match self.show(*id) {
                Some(place) => (say(words!(Fact, "Rex on {} is showing that tab", here)), Some(place)),
                None => (say(words!(Fact, "Rex could not show that tab on {}", here)), None),
            },
            Ask::CopyBrief(scope) => {
                let copy = self.brief(scope);
                let note = if copy.is_some() { words!(Fact, "Brief copied. Paste it into any agent on {}", here) } else { words!(Fact, "Nothing to copy yet") };
                (Reply { note, copy }, None)
            }
            Ask::NextMachine | Ask::PreviousMachine | Ask::Quit => (say(words!(Fact, "There is only one machine")), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_moves_the_promised_app_or_nothing() {
        let quick = Duration::from_millis(40);
        let same = || Some(Promised::Same("client:7".into()));
        // The keys said "go to tab", and the one app is still here: that app goes, and no other.
        assert_eq!(route(Keys::GoIn(1), same(), true, quick), Route::App("client:7".into()));
        // The app that was promised is gone, or a second one joined. Putting the tab in front for everybody in
        // that session is not what the key said, so nothing happens.
        assert_eq!(route(Keys::GoIn(1), Some(Promised::NotHere), true, quick), Route::Nothing(Missed::NoApp));
        // The promise was taken back after the keys were drawn. They still said "go to tab", so nothing else moves.
        assert_eq!(route(Keys::GoIn(1), Some(Promised::Nothing), true, quick), Route::Nothing(Missed::NoApp));
        assert_eq!(route(Keys::GoIn(1), Some(Promised::Nothing), false, quick), Route::Nothing(Missed::NoApp));
        // Another screen made another promise since. This key moves nothing, and that is said as what it is.
        assert_eq!(route(Keys::GoIn(1), Some(Promised::Newer), true, quick), Route::Nothing(Missed::Stale));
        // Rex took too long to say which app is here. The owner may type somewhere else by now.
        assert_eq!(route(Keys::GoIn(1), same(), true, Duration::from_secs(4)), Route::Nothing(Missed::Slow));
        assert_eq!(route(Keys::GoIn(1), same(), true, Duration::from_millis(700)), Route::Nothing(Missed::Slow));
        // Also when it gave no answer at all: that is slow, not "another app is here".
        assert_eq!(route(Keys::GoIn(1), Some(Promised::NotHere), true, Duration::from_millis(700)), Route::Nothing(Missed::Slow));
        // Only the ask that the keys "go to tab" send may move an app.
        assert_eq!(Keys::of(&Ask::GoIn(look::Id(3), 7)), Keys::GoIn(7));
        for other in [Ask::ShowTab(look::Id(3)), Ask::GoToTab(look::Id(3)), Ask::NextMachine] {
            assert_eq!(Keys::of(&other), Keys::Show);
        }
        // The keys said "show in Rex", whatever was promised meanwhile.
        assert_eq!(route(Keys::Show, None, false, quick), Route::Front(Went::InFront));
        assert_eq!(route(Keys::Show, None, true, quick), Route::Front(Went::Unsure));
        assert_eq!(route(Keys::Show, same(), true, quick), Route::Front(Went::Unsure));
    }

    #[test]
    fn no_other_machine_can_ask_to_move_an_app() {
        // "Go to tab" is for the machine the key was pressed on. What arrives from elsewhere can't even be read as it.
        assert!(serde_json::from_value::<Ask>(serde_json::json!({"ShowTab": 3})).is_ok());
        assert!(serde_json::from_value::<Ask>(serde_json::json!({"GoIn": [3, 1]})).is_err());
    }
    use crate::reading::Agent;

    #[test]
    fn an_agent_without_a_readable_program_has_no_known_folders() {
        let folders = |agent: &Agent, processes: &[Process]| speaks_for(agent, processes).and_then(|process| process.homes.clone());
        let agent = Agent { pid: 7, ..Agent::default() };
        let program = |pid, homes| Process { pid, homes, ..Process::default() };
        let moved = std::collections::BTreeMap::from([("CODEX_HOME".to_owned(), "/accounts/two".to_owned())]);
        assert_eq!(folders(&agent, &[program(7, Some(moved.clone()))]), Some(moved.clone()));
        assert_eq!(folders(&agent, &[program(7, None)]), None, "its environment could not be read");
        assert_eq!(folders(&agent, &[program(8, Some(moved.clone()))]), None, "its program is gone");
        assert_eq!(folders(&Agent::default(), &[program(0, Some(moved))]), None, "Rex didn't say which program");
    }
}
