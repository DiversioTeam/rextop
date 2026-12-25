//! Turns a reading into claims, each with its evidence. Never touches the machine.
//!
//! Every program ends up in exactly one item, so the sizes add up and nothing is offered twice.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use look::{Case, Fact, Facts, History, Id, Item, Machine, Name, words};

use crate::reading::{Agent, Process, Reading, Tab, Temp, units};

const HOUR: i64 = 3600;
/// An agent nobody used for this long is quiet.
const QUIET: i64 = 8 * HOUR;
/// Temporary files nobody changed for this long can be finished.
pub const UNTOUCHED: i64 = 12 * HOUR;
/// Programs often outlive the one that started them for a moment.
const SETTLED: i64 = 30 * 60;
/// An idle agent and its helpers use up to about 10% of a core.
const WORKING_CPU: f32 = 25.0;
const IDLE_CPU: f32 = 1.0;
/// Smaller finished items share a row.
const TINY_MB: u64 = 50;
/// A silent program smaller than this isn't worth a question.
const TRIFLE_KB: u64 = 10_000;
/// Smaller apps count as part of the system.
const SMALL_APP_KB: u64 = 50_000;
/// Programs that detach on purpose and serve every tab.
const SHARED: [&str; 11] = ["op", "ssh-agent", "gpg-agent", "dbus-daemon", "dbus-broker", "tmux", "screen", "zellij", "rex", "tailscaled", "dev-center"];
/// Agents that may not report their state to Rex.
const AGENTS: [&str; 5] = ["claude", "codex", "agy", "pi", "opencode"];

/// What an item stands for on the machine, for whoever cleans up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// An open terminal in Rex.
    Tab(String),
    /// A program and everything it started: number and start.
    Program(u32, u64),
    /// Temporary files with this name, some of their paths, and whether these are only the old ones.
    Temp(String, Vec<String>, bool),
}

/// The facts, and what each item stands for.
#[derive(Clone, Debug)]
pub struct Judged {
    /// For the screen.
    pub facts: Facts,
    /// For the agent that cleans up.
    pub sources: BTreeMap<Id, Source>,
}

fn id(of: impl Hash) -> Id {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    Id(hasher.finish())
}

fn span(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < HOUR => format!("{}m", s / 60),
        s if s < 48 * HOUR => format!("{}h", s / HOUR),
        s => format!("{}d", s / (24 * HOUR)),
    }
}

/// `9h to 35h`, or `9h` when they are the same.
fn spans(all: impl Iterator<Item = i64> + Clone) -> String {
    let (least, most) = (span(all.clone().min().unwrap_or(0)), span(all.max().unwrap_or(0)));
    if least == most { least } else { format!("{least} to {most}") }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The program and the script it runs. Never its other words: they can hold passwords.
fn title(process: &Process) -> String {
    let script = process.command.split(' ').skip(1).find(|word| !word.starts_with('-')).map(last_part).unwrap_or_default();
    let is_script = [".js", ".mjs", ".cjs", ".ts", ".py", ".rb", ".sh"].iter().any(|end| script.ends_with(end));
    if is_script { script.to_owned() } else { process.name.clone() }
}

/// The app a program belongs to, if it is one: macOS keeps them in `.app` folders.
fn app(process: &Process) -> Option<String> {
    if let Some((before, _)) = process.command.split_once(".app/") {
        return Some(last_part(before).to_owned());
    }
    ["chrome", "chromium", "firefox", "brave"].contains(&process.name.as_str()).then(|| process.name[..1].to_uppercase() + &process.name[1..])
}

/// Only talks to the program that started it, through a pipe that closes with that program. Known programs only: the words
/// in a command prove nothing about others.
fn only_serves_its_parent(process: &Process) -> Option<&'static str> {
    if process.command.contains("playwright") && process.command.ends_with(" run-driver") {
        return Some("browser drivers");
    }
    (process.name == "esbuild" && process.command.contains(" --service=")).then_some("code helpers")
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    App(String),
    LeftBehind(u32),
    Tab(String),
    Rest,
}

/// Some programs that belong together.
struct Lot<'a> {
    all: Vec<&'a Process>,
}

impl Lot<'_> {
    fn kb(&self) -> u64 {
        self.all.iter().map(|process| process.kb).sum()
    }
    fn cpu(&self) -> f32 {
        self.all.iter().map(|process| process.cpu).sum()
    }
    fn ports(&self) -> Vec<u16> {
        self.all.iter().flat_map(|process| process.ports.iter().copied()).collect::<BTreeSet<_>>().into_iter().collect()
    }
    fn visited(&self) -> bool {
        self.all.iter().any(|process| process.visited)
    }
    fn connected(&self) -> bool {
        self.all.iter().any(|process| process.connected)
    }
    /// It does nothing now, did little before and nobody talks to it.
    fn silent(&self) -> bool {
        self.cpu() < IDLE_CPU && !self.connected() && self.ports().is_empty() && !self.all.iter().any(|process| process.busy_before)
    }
    fn agent(&self) -> Option<&Process> {
        self.all.iter().copied().find(|process| AGENTS.contains(&process.name.as_str()))
    }
}

/// Finds who each program belongs to by going up to the first one that nobody of ours started.
fn owners(reading: &Reading) -> BTreeMap<Owner, Lot<'_>> {
    let by_pid: BTreeMap<u32, &Process> = reading.processes.iter().map(|process| (process.pid, process)).collect();
    let mut lots = BTreeMap::<Owner, Lot>::new();
    for process in &reading.processes {
        let mut root = process;
        let mut steps = 0;
        let adopted = loop {
            match by_pid.get(&root.parent) {
                _ if root.parent <= 1 => break true,
                // Windows keeps the number of a parent that is gone.
                None if cfg!(windows) => break true,
                Some(parent) if parent.name == "systemd" => break true,
                Some(parent) if parent.name == "rex" => break false,
                // The steps guard against a loop, when numbers are used again while we read.
                Some(parent) if steps < 100 => (root, steps) = (parent, steps + 1),
                _ => break false,
            }
        };
        let closed = |tab: &String| reading.tabs.as_ref().is_some_and(|tabs| !tabs.contains_key(tab));
        let settled = reading.now - i64::try_from(root.started).unwrap_or(0) >= SETTLED;
        let owner = match (&root.tab, app(root)) {
            // Our own, for a viewer on another machine. It has no tab and ends by itself.
            _ if root.name == "rextop" && root.command.ends_with(" --serve") => Owner::Rest,
            (_, Some(app)) if adopted => Owner::App(app),
            _ if adopted && SHARED.contains(&root.name.as_str()) => Owner::Rest,
            (Some(tab), _) if settled && (adopted || closed(tab)) => Owner::LeftBehind(root.pid),
            (Some(tab), _) => Owner::Tab(tab.clone()),
            _ => Owner::Rest,
        };
        lots.entry(owner).or_insert_with(|| Lot { all: vec![] }).all.push(process);
    }
    lots
}

fn agent_name(app: &str) -> &str {
    match app {
        "claude-code" | "claude" => "Claude",
        "codex" => "Codex",
        "antigravity" | "agy" => "Antigravity",
        "" => "An agent",
        other => other,
    }
}

fn agent_item(block: &str, tab: &Tab, agent: &Agent, lot: &Lot, reading: &Reading) -> (Item, i64) {
    let quiet = reading.now - agent.since;
    // Rex forgets when it restarts, so then the time is "at least".
    let sure = agent.since >= reading.rex_started + 120;
    let name = if tab.label.is_empty() { agent_name(&agent.app) } else { &tab.label };
    let what = words!(Fact, "{} in the tab '{}'", agent_name(&agent.app), name);
    let lose =
        if agent.resume.is_empty() { words!(Fact, "Maybe the conversation: its session was not found") } else { words!(Fact, "Anything typed but not sent") };
    let back = if agent.resume.is_empty() { words!(Fact, "Not known. Look at the tab first") } else { words!(Fact, "Resume the session in a new tab") };
    let busy_now = lot.cpu() >= WORKING_CPU;
    let (why, mut case) = if agent.state == "blocked" {
        (words!(Why, "needs your answer"), Case::in_use(words!(Fact, "It asked you something {} ago", span(quiet)), lose, back))
    } else if agent.state == "working" || busy_now {
        let sign = if busy_now { words!(Fact, "It is using {:.0}% CPU", lot.cpu()) } else { words!(Fact, "It says it is working") };
        (words!(Why, "working"), Case::in_use(sign, words!(Fact, "The work it is doing right now"), back))
    } else if agent.since == 0 {
        (words!(Why, "last use unknown"), Case::cant_tell(words!(Fact, "When you last used it"), lose, back))
    } else if quiet < QUIET {
        (words!(Why, "used {} ago", span(quiet)), Case::in_use(words!(Fact, "It was used {} ago", span(quiet)), lose, back))
    } else {
        let case = Case::cant_tell(words!(Fact, "Whether you still want to continue it"), lose, back).finished(words!(
            Fact,
            "Nothing has happened for {}{}",
            if sure { "" } else { "at least " },
            span(quiet)
        ));
        (
            words!(Why, "quiet for {}{}", span(quiet), if sure { "" } else { "+" }),
            if agent.state == "error" { case.needed(words!(Fact, "It stopped on an error")) } else { case },
        )
    };
    if let Some(port) = lot.ports().first() {
        case = case.needed(words!(Fact, "It runs a server on port {}", port));
    }
    (Item::new(id(block), Name::fit(name), units(lot.kb()), why, what, case).in_tab(Name::fit(name)), quiet)
}

/// One row for one, one row that opens for several.
fn one_or_group(key: &str, mut items: Vec<Item>, group: impl FnOnce(Vec<Item>) -> Item) -> Option<Item> {
    debug_assert!(!key.is_empty());
    match items.len() {
        0 => None,
        1 => items.pop(),
        _ => Some(group(items)),
    }
}

struct Judge<'a> {
    reading: &'a Reading,
    items: Vec<Item>,
    sources: BTreeMap<Id, Source>,
}

impl Judge<'_> {
    fn tabs(&mut self, lots: &BTreeMap<Owner, Lot>) {
        let (mut quiet, mut used, mut others) = (vec![], vec![], vec![]);
        let (mut quiet_for, mut working, mut asking) = (vec![], 0, 0);
        let unknown = Tab::default();
        for (owner, lot) in lots {
            let Owner::Tab(block) = owner else { continue };
            let tab = self.reading.tabs.as_ref().and_then(|tabs| tabs.get(block)).unwrap_or(&unknown);
            self.sources.insert(id(block), Source::Tab(block.clone()));
            let silent = || {
                let program = lot.agent()?;
                Some(Agent { app: program.name.clone(), ..Agent::default() })
            };
            if let Some(agent) = tab.agent.clone().or_else(silent) {
                let (item, seconds) = agent_item(block, tab, &agent, lot, self.reading);
                if item.is_in_use() {
                    working += usize::from(agent.state == "working" || lot.cpu() >= WORKING_CPU);
                    asking += usize::from(agent.state == "blocked");
                    used.push(item);
                } else {
                    if agent.since > 0 {
                        quiet_for.push(seconds);
                    }
                    quiet.push(item);
                }
            } else {
                let name = if tab.label.is_empty() { "A tab" } else { &tab.label };
                let case = Case::in_use(words!(Fact, "The tab is open"), words!(Fact, "What is running in it"), words!(Fact, "Open a tab and start it again"));
                let item = Item::new(id(block), Name::fit(name), units(lot.kb()), words!(Why, "open in Rex"), words!(Fact, "A tab without an agent"), case);
                others.push(item.in_tab(Name::fit(name)));
            }
        }
        let (lose, back) = (|| words!(Fact, "Anything typed but not sent"), || words!(Fact, "Each session can be resumed in a new tab"));
        let quiet_why = if quiet_for.is_empty() { words!(Why, "last use unknown") } else { words!(Why, "quiet for {}", spans(quiet_for.iter().copied())) };
        self.items.extend(one_or_group("quiet", quiet, |parts| {
            let case = Case::cant_tell(words!(Fact, "Whether you still want to continue them"), lose(), back());
            Item::group(
                id("quiet"),
                Name::fit(&format!("{} quiet agents", parts.len())),
                quiet_why,
                words!(Fact, "Agents nobody has used for a while"),
                case,
                parts,
            )
        }));
        let used_why = match (working, asking) {
            (0, 0) => words!(Why, "used today"),
            (working, 0) => words!(Why, "{} working", working),
            (working, asking) => words!(Why, "{} working, {} need you", working, asking),
        };
        self.items.extend(one_or_group("used", used, |parts| {
            let case = Case::in_use(words!(Fact, "They are working, waiting for you or used today"), words!(Fact, "Their current work"), back());
            Item::group(id("used"), Name::fit(&format!("{} agents", parts.len())), used_why, words!(Fact, "Agents you are using"), case, parts)
        }));
        self.items.extend(one_or_group("tabs", others, |parts| {
            let case = Case::in_use(words!(Fact, "The tabs are open"), words!(Fact, "What is running in them"), words!(Fact, "Open a tab and start it again"));
            Item::group(
                id("tabs"),
                Name::fit(&format!("{} other tabs", parts.len())),
                words!(Why, "open in Rex"),
                words!(Fact, "Tabs without an agent"),
                case,
                parts,
            )
        }));
    }

    fn left_behind(&mut self, lots: &BTreeMap<Owner, Lot>) {
        let mut groups = BTreeMap::<&'static str, Vec<(Item, i64)>>::new();
        for (owner, lot) in lots {
            let Owner::LeftBehind(pid) = owner else { continue };
            let Some(root) = lot.all.iter().find(|process| process.pid == *pid) else { continue };
            let age = self.reading.now - i64::try_from(root.started).unwrap_or(0);
            let tab = root.tab.as_ref().and_then(|tab| self.reading.tabs.as_ref()?.get(tab));
            let closed = self.reading.tabs.is_some() && tab.is_none();
            let (busy, ports) = (lot.cpu() >= IDLE_CPU, lot.ports());
            if lot.kb() < TRIFLE_KB && !busy && ports.is_empty() {
                continue;
            }
            let back = || words!(Fact, "Start it again");
            let ended = || words!(Fact, "The program that started it has ended");
            let (kind, why, case) = if lot.visited() {
                (
                    "servers in use",
                    words!(Why, "someone is connected"),
                    Case::in_use(words!(Fact, "Someone is connected to it now"), words!(Fact, "A server in use"), back()),
                )
            } else if lot.agent().is_some() {
                let case = Case::cant_tell(words!(Fact, "Whether the agent in it is done"), words!(Fact, "Maybe a conversation"), words!(Fact, "Not known"));
                ("agents without a tab", words!(Why, "an agent runs in it"), case.finished(ended()))
            } else if let (Some(kind), true) = (only_serves_its_parent(root), lot.silent()) {
                let case = Case::likely_finished(
                    words!(Fact, "It only works for the program that started it, which has ended"),
                    words!(Fact, "Nothing we know of"),
                    back(),
                );
                (kind, words!(Why, "its app is gone"), case)
            } else if closed && lot.silent() {
                let case = Case::likely_finished(
                    words!(Fact, "Its tab is closed, and it is doing nothing"),
                    words!(Fact, "What it was started for, if that isn't done"),
                    back(),
                );
                ("programs", words!(Why, "its tab is closed"), case.finished(ended()))
            } else if !ports.is_empty() {
                let case = Case::cant_tell(words!(Fact, "Whether you still use it"), words!(Fact, "A running server"), back());
                ("servers", words!(Why, "nobody connected now"), case.finished(ended()).finished(words!(Fact, "Nobody is connected to it now")))
            } else {
                let case = Case::cant_tell(words!(Fact, "Whether its job is done"), words!(Fact, "The job, if it isn't done"), back()).finished(ended());
                let case = if busy { case.needed(words!(Fact, "It is using {:.0}% CPU", lot.cpu())) } else { case };
                let case = if lot.connected() { case.needed(words!(Fact, "It may be connected to something")) } else { case };
                ("background jobs", words!(Why, "started {} ago", span(age)), case)
            };
            let from = tab.map(|tab| tab.label.as_str()).filter(|label| !label.is_empty()).map(|label| format!(", from the tab '{label}'")).unwrap_or_default();
            let port = ports.first().map(|port| format!(" on port {port}")).unwrap_or_default();
            let what = words!(Fact, "Started {} ago in '{}'{}{}", span(age), last_part(&root.folder), port, from);
            let item = Item::new(id((root.pid, root.started)), Name::fit(&title(root)), units(lot.kb()), why, what, case);
            self.sources.insert(id((root.pid, root.started)), Source::Program(root.pid, root.started));
            groups.entry(kind).or_default().push((item, age));
        }
        for (kind, found) in groups {
            let (items, ages): (Vec<_>, Vec<_>) = found.into_iter().unzip();
            let ages = spans(ages.into_iter());
            self.items.extend(one_or_group(kind, items, |parts| {
                let name = Name::fit(&format!("{} {kind}", parts.len()));
                let (lose, back) = (words!(Fact, "What they are doing, if anything"), words!(Fact, "Start them again"));
                let ended = words!(Fact, "The programs that started them have ended");
                let (why, case) = match kind {
                    "browser drivers" | "code helpers" => (words!(Why, "their apps are gone"), Case::likely_finished(ended, lose, back)),
                    "programs" => (
                        words!(Why, "their tabs are closed"),
                        Case::likely_finished(words!(Fact, "Their tabs are closed, and they are doing nothing"), lose, back),
                    ),
                    "agents without a tab" => {
                        (words!(Why, "agents run in them"), Case::cant_tell(words!(Fact, "Whether the agents in them are done"), lose, back).finished(ended))
                    }
                    "servers in use" => (words!(Why, "someone is connected"), Case::in_use(words!(Fact, "Someone is connected to them now"), lose, back)),
                    "servers" => (
                        words!(Why, "nobody connected now"),
                        Case::cant_tell(words!(Fact, "Whether you still open them in a browser"), lose, back).finished(ended),
                    ),
                    _ => (words!(Why, "started {} ago", ages), Case::cant_tell(words!(Fact, "Whether their jobs are done"), lose, back).finished(ended)),
                };
                Item::group(id(kind), name, why, words!(Fact, "Still running after the program that started them ended"), case, parts)
            }));
        }
    }

    fn apps(&mut self, lots: &BTreeMap<Owner, Lot>) {
        let mut open = vec![];
        for (owner, lot) in lots {
            let Owner::App(name) = owner else { continue };
            if lot.kb() < SMALL_APP_KB {
                continue;
            }
            let shared = lot.all.iter().any(|process| process.command.contains("--remote-debugging-port"));
            let lose = words!(Fact, "What is open in it");
            let back = words!(Fact, "Open it again");
            if shared {
                // One page can have several of these processes, and extensions have some too. So they say how large a page is,
                // but not how many there are.
                let page = |process: &&&Process| process.command.contains("--type=renderer") && !process.command.contains("--extension-process");
                let largest = units(lot.all.iter().filter(page).map(|process| process.kb).max().unwrap_or(0));
                let largest = if largest >= 1000 { format!("{}.{} GB", largest / 1000, largest % 1000 / 100) } else { format!("{largest} MB") };
                let why = words!(Why, "largest page {}", largest);
                let case = Case::cant_tell(words!(Fact, "Which pages are still needed"), lose, back)
                    .needed(words!(Fact, "Agents can use this browser and its sign-ins"));
                self.items.push(Item::new(id(("app", name)), Name::fit(name), units(lot.kb()), why, words!(Fact, "A browser that agents can use"), case));
            } else {
                let case = Case::in_use(words!(Fact, "It is open"), lose, back);
                open.push(Item::new(id(("app", name)), Name::fit(name), units(lot.kb()), words!(Why, "open"), words!(Fact, "An app"), case));
            }
            // The one that started the others. Many start in the same second, so the time alone doesn't tell.
            let started_by_another = |process: &Process| lot.all.iter().any(|other| other.pid == process.parent);
            if let Some(root) = lot.all.iter().min_by_key(|process| (started_by_another(process), process.started)) {
                self.sources.insert(id(("app", name)), Source::Program(root.pid, root.started));
            }
        }
        self.items.extend(one_or_group("apps", open, |parts| {
            let case = Case::in_use(words!(Fact, "They are open"), words!(Fact, "What is open in them"), words!(Fact, "Open them again"));
            Item::group(id("apps"), Name::fit(&format!("{} apps", parts.len())), words!(Why, "open"), words!(Fact, "Apps outside Rex"), case, parts)
        }));
    }

    fn temp_item(&mut self, temp: &Temp) -> Item {
        let (quiet, key) = (self.reading.now - temp.changed, id(("temp", &temp.name, temp.open, temp.old)));
        self.sources.insert(key, Source::Temp(temp.name.clone(), temp.paths.clone(), temp.old && !temp.open));
        let what = words!(Fact, "{} in the temporary folder, kept in memory", plural(temp.count.try_into().unwrap_or(usize::MAX), "item", "items"));
        let (lose, back) = (|| words!(Fact, "The files, for good"), || words!(Fact, "Only by running what made them again"));
        let (why, case) = if temp.open {
            (words!(Why, "open now"), Case::in_use(words!(Fact, "A running program uses them"), lose(), back()))
        } else if temp.name.starts_with("claude") {
            // Sessions that can be resumed still need these.
            (words!(Why, "of agent sessions"), Case::cant_tell(words!(Fact, "Which sessions you will resume"), lose(), back()))
        } else if temp.work {
            let case = Case::cant_tell(words!(Fact, "Whether the work in it is saved elsewhere"), lose(), back());
            (words!(Why, "has a Git repository"), case.needed(words!(Fact, "It holds a Git repository")))
        } else if temp.old && temp.count >= 3 {
            let case = Case::likely_finished(words!(Fact, "Nothing has changed for {}", span(quiet)), lose(), back())
                .finished(words!(Fact, "None of your programs use them"));
            (words!(Why, "untouched for {}", span(quiet)), case.unknown(words!(Fact, "Whether you want to look at them again")))
        } else {
            let case =
                Case::cant_tell(words!(Fact, "Whether someone still needs them"), lose(), back()).finished(words!(Fact, "None of your programs use them"));
            (words!(Why, "changed {} ago", span(quiet)), case)
        };
        Item::new(key, Name::fit(&temp.name), units(temp.kb), why, what, case)
    }

    fn temp(&mut self) {
        let found = self.reading.temp.as_deref().unwrap_or_default();
        let (mut finished, mut unsure, mut used) = (vec![], vec![], vec![]);
        for temp in found {
            let item = self.temp_item(temp);
            if item.is_in_use() {
                used.push(item);
            } else if item.is_likely_finished() {
                finished.push(item);
            } else {
                unsure.push(item);
            }
        }
        let (tiny, large): (Vec<_>, Vec<_>) = finished.into_iter().partition(|item| item.size_mb() < TINY_MB);
        self.items.extend(large);
        self.items.extend(one_or_group("tiny", tiny, |parts| {
            let hours = span(UNTOUCHED);
            let case = Case::likely_finished(
                words!(Fact, "Nothing has changed for {} or more", hours),
                words!(Fact, "The files, for good"),
                words!(Fact, "Only by running what made them again"),
            );
            let name = Name::fit(&format!("{} small leftovers", parts.len()));
            Item::group(id("tiny"), name, words!(Why, "untouched for {}+", hours), words!(Fact, "Small groups of old temporary files"), case, parts)
        }));
        let (lose, back) = (|| words!(Fact, "The files, for good"), || words!(Fact, "Only by running what made them again"));
        let what = || words!(Fact, "Files in the temporary folder, kept in memory until deleted");
        self.items.extend(one_or_group("temp", unsure, |parts| {
            let case = Case::cant_tell(words!(Fact, "Whether someone still needs them"), lose(), back());
            Item::group(id("temp"), words!(Name, "Temp files"), words!(Why, "maybe still needed"), what(), case, parts)
        }));
        self.items.extend(one_or_group("temp used", used, |parts| {
            let case = Case::in_use(words!(Fact, "Running programs use them"), lose(), back());
            Item::group(id("temp used"), words!(Name, "Temp files in use"), words!(Why, "open now"), what(), case, parts)
        }));
    }

    fn rest(&mut self) {
        let memory = self.reading.memory;
        let known: u64 = self.items.iter().map(Item::size_mb).sum();
        let rest = (memory.total_mb.saturating_sub(memory.free_mb)).saturating_sub(known);
        if rest > 0 {
            let case = Case::in_use(words!(Fact, "The system and its services need it"), words!(Fact, "Parts of the system"), words!(Fact, "Not known"));
            let what = words!(Fact, "The system, its services and what we can't see");
            self.items.push(Item::new(id("rest"), words!(Name, "System and others"), rest, words!(Why, "not ours to judge"), what, case));
        }
    }

    fn news(&self, lots: &BTreeMap<Owner, Lot>) -> Vec<Fact> {
        let (total, used) = self.reading.swap_kb;
        let mut news = vec![];
        if self.reading.memory.waiting {
            news.push(words!(Fact, "Programs are waiting for memory"));
        } else if total > 0 && used * 10 >= total * 9 {
            // Only Linux tells us whether programs wait.
            news.push(if cfg!(target_os = "macos") { words!(Fact, "Swap is full") } else { words!(Fact, "Swap is full, no pressure") });
        }
        let tabs = lots.iter().filter_map(|(owner, lot)| if let Owner::Tab(block) = owner { Some((block, lot.cpu())) } else { None });
        if let Some((block, cpu)) = tabs.max_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, cpu)| *cpu >= 100.0) {
            let label = self.reading.tabs.as_ref().and_then(|tabs| tabs.get(block)).map_or("", |tab| &tab.label);
            news.push(words!(Fact, "{} is using {:.0}% CPU", Name::fit(if label.is_empty() { "A tab" } else { label }).as_str(), cpu));
        }
        if self.reading.temp.is_none() {
            news.insert(0, words!(Fact, "Still counting temporary files"));
        }
        if self.reading.tabs.is_none() {
            news.insert(0, words!(Fact, "Rex didn't answer, so tabs have no names"));
        }
        news
    }
}

/// Everything we can say about a reading.
#[must_use]
pub fn judge(reading: &Reading, history: History) -> Judged {
    let lots = owners(reading);
    let mut judge = Judge { reading, items: vec![], sources: BTreeMap::new() };
    judge.tabs(&lots);
    judge.left_behind(&lots);
    judge.apps(&lots);
    judge.temp();
    judge.rest();
    let machine = Machine { name: Name::fit(&reading.name), memory: reading.memory, news: judge.news(&lots), others: vec![] };
    Judged { facts: Facts::new(machine, judge.items, history), sources: judge.sources }
}

#[cfg(test)]
mod tests {
    use look::{Memory, Verdict};

    use super::*;

    const NOW: i64 = 1_000_000;

    fn program(pid: u32, parent: u32, name: &str, command: &str, tab: Option<&str>) -> Process {
        Process {
            pid,
            parent,
            started: 100_000,
            name: name.into(),
            command: command.into(),
            folder: "/home/someone/site".into(),
            kb: 1_048_576,
            tab: tab.map(str::to_owned),
            ..Process::default()
        }
    }

    fn tab(label: &str, state: &str, hours_ago: i64) -> Tab {
        let agent = Agent {
            app: "claude-code".into(),
            state: state.into(),
            since: NOW - hours_ago * HOUR,
            resume: vec!["claude".into()],
            folder: "/x".into(),
            ..Agent::default()
        };
        Tab { session: "s".into(), window: "w".into(), label: label.into(), agent: (!state.is_empty()).then_some(agent) }
    }

    fn reading(processes: Vec<Process>, tabs: Vec<(&str, Tab)>) -> Reading {
        Reading {
            now: NOW,
            name: "atlas".into(),
            memory: Memory { total_mb: 64_000, free_mb: 20_000, waiting: false, minutes_old: 0 },
            swap_kb: (0, 0),
            processes,
            rex_started: 0,
            tabs: Some(tabs.into_iter().map(|(id, tab)| (id.to_owned(), tab)).collect()),
            temp: Some(vec![]),
        }
    }

    /// Name, size and verdict of every row, parts included.
    fn rows(reading: &Reading) -> Vec<(String, u64, Verdict)> {
        let judged = judge(reading, History::default());
        let mut rows = vec![];
        for item in judged.facts.items() {
            for item in std::iter::once(item).chain(item.parts()) {
                rows.push((item.name().as_str().to_owned(), item.size_mb(), item.verdict()));
            }
        }
        rows
    }

    fn verdict(reading: &Reading, name: &str) -> Verdict {
        let rows = rows(reading);
        rows.iter().find(|row| row.0 == name).unwrap_or_else(|| panic!("no {name} in {rows:?}")).2
    }

    #[test]
    fn every_program_is_counted_once() {
        let mut programs = vec![program(10, 1, "systemd", "systemd --user", None), program(11, 10, "rex", "rex server", None)];
        programs.extend((0..20).map(|n| program(100 + n, 11, "claude", "claude", Some("a"))));
        programs.extend((0..5).map(|n| program(200 + n, 100, "node", "node helper.js", Some("a"))));
        programs.push(program(300, 1, "node", "node server.js", Some("a")));
        programs.push(program(301, 300, "node", "node worker.js", Some("a")));
        programs.push(program(400, 10, "chrome", "chrome --remote-debugging-port=1", Some("a")));
        programs.push(program(500, 1, "node", "node old.js", Some("gone")));
        let reading = reading(programs, vec![("a", tab("Site", "working", 1))]);
        let judged = judge(&reading, History::default());
        let sizes = |rest: bool| judged.facts.items().iter().filter(|item| rest || item.name().as_str() != "System and others").map(Item::size_mb).sum::<u64>();
        assert_eq!(sizes(true), 44_000, "the items add up to the memory in use");
        // 20 agents and 5 helpers, a server with its worker, a browser and a leftover. The first two are the system's.
        assert_eq!(sizes(false), 29_000, "and none is counted twice or lost");
        assert_eq!(rows(&reading).iter().find(|row| row.0 == "Site").map(|row| row.1), Some(25_000));
        assert_eq!(rows(&reading).iter().find(|row| row.0 == "server.js").map(|row| row.1), Some(2_000));
    }

    #[test]
    fn a_browser_is_the_program_itself_and_not_one_of_its_helpers() {
        let chrome = |pid, kb, options: &str| {
            let mut one = program(pid, if pid == 400 { 10 } else { 400 }, "chrome", &format!("chrome --remote-debugging-port=1 {options}"), Some("a"));
            one.kb = kb;
            one
        };
        let programs = vec![
            program(10, 1, "systemd", "systemd --user", None),
            chrome(390, 700_000, "--type=gpu-process"),
            program(395, 400, "cat", "cat", Some("a")),
            chrome(400, 500_000, ""),
            chrome(401, 1_500_000, "--type=renderer"),
            chrome(402, 9_000_000, "--type=renderer --extension-process"),
        ];
        let judged = judge(&reading(programs, vec![]), History::default());
        let item = judged.facts.items().iter().find(|item| item.name().as_str() == "Chrome").expect("Chrome");
        assert!(serde_json::to_string(item).expect("json").contains("\"largest page 1.4 GB\""));
        assert!(matches!(judged.sources[&item.id()], Source::Program(400, _)), "ending a helper breaks every page");
    }

    #[test]
    fn an_agent_is_never_called_finished() {
        let rex = || program(11, 1, "rex", "rex server", None);
        for (state, hours, cpu, expected) in [
            ("working", 1, 0.0, Verdict::InUse),
            ("working", 200, 0.0, Verdict::InUse),
            ("blocked", 200, 0.0, Verdict::InUse),
            ("done", 1, 0.0, Verdict::InUse),
            ("done", 200, 0.0, Verdict::CantTell),
            ("idle", 200, 90.0, Verdict::InUse),
            ("error", 200, 0.0, Verdict::CantTell),
            ("something new", 200, 0.0, Verdict::CantTell),
        ] {
            let mut one = program(100, 11, "claude", "claude", Some("a"));
            one.cpu = cpu;
            assert_eq!(verdict(&reading(vec![rex(), one], vec![("a", tab("Site", state, hours))]), "Site"), expected, "{state} {hours} {cpu}");
        }
        let silent = reading(vec![rex(), program(100, 11, "codex", "codex", Some("a"))], vec![("a", tab("Quiet one", "", 0))]);
        assert_eq!(verdict(&silent, "Quiet one"), Verdict::CantTell, "an agent that reports nothing");
    }

    #[test]
    fn what_was_left_behind_needs_evidence() {
        let open = || vec![("a", tab("Site", "working", 1))];
        let judge_one = |change: &dyn Fn(&mut Process)| {
            let mut one = program(300, 1, "node", "node old.js", Some("gone"));
            change(&mut one);
            rows(&reading(vec![one], open())).into_iter().find(|row| row.0 != "System and others").map(|row| row.2)
        };
        assert_eq!(judge_one(&|_| ()), Some(Verdict::LikelyFinished), "closed tab, silent");
        assert_eq!(judge_one(&|one| one.kb = 900), None, "not worth a question");
        assert_eq!(judge_one(&|one| one.tab = Some("a".into())), Some(Verdict::CantTell), "its tab is open");
        assert_eq!(judge_one(&|one| one.busy_before = true), Some(Verdict::CantTell), "it worked before");
        assert_eq!(judge_one(&|one| one.connected = true), Some(Verdict::CantTell), "it waits for something elsewhere");
        assert_eq!(judge_one(&|one| one.name = "codex".into()), Some(Verdict::CantTell), "an agent runs in it");
        assert_eq!(judge_one(&|one| one.name = "zellij".into()), None, "it holds other terminals");
        assert_eq!(judge_one(&|one| one.command = "worker --service=billing".into()), Some(Verdict::LikelyFinished), "closed tab");
        assert_eq!(
            judge_one(&|one| (one.command, one.tab) = ("worker --service=billing".into(), Some("a".into()))),
            Some(Verdict::CantTell),
            "words prove nothing"
        );
        assert_eq!(judge_one(&|one| one.cpu = 5.0), Some(Verdict::CantTell), "it is doing something");
        assert_eq!(judge_one(&|one| one.ports = vec![80]), Some(Verdict::CantTell), "a server");
        assert_eq!(judge_one(&|one| (one.ports, one.visited) = (vec![80], true)), Some(Verdict::InUse), "someone is connected");
        assert_ne!(judge_one(&|one| one.started = NOW.unsigned_abs() - 60), Some(Verdict::LikelyFinished), "it just started");
        let driver = |one: &mut Process| (one.command, one.tab) = ("node /x/playwright/cli.js run-driver".into(), Some("a".into()));
        assert_eq!(judge_one(&driver), Some(Verdict::LikelyFinished), "a driver without its app");
        let mut no_answer = reading(vec![program(300, 1, "node", "node old.js", Some("gone"))], vec![]);
        no_answer.tabs = None;
        assert_eq!(verdict(&no_answer, "old.js"), Verdict::CantTell, "without Rex we can't say that a tab is closed");
    }

    #[test]
    fn temporary_files_need_age_and_nobody_using_them() {
        let temp = |name: &str, count, hours, open| Temp {
            name: name.into(),
            paths: vec![],
            work: name == "clone",
            count,
            kb: 1_048_576,
            changed: NOW - hours * HOUR,
            old: hours * HOUR >= UNTOUCHED,
            open,
        };
        let mut reading = reading(vec![], vec![]);
        reading.temp = Some(vec![
            temp("shots", 9, 13, false),
            temp("fresh", 9, 2, false),
            temp("alone", 1, 99, false),
            temp("busy", 9, 99, true),
            temp("claude", 9, 99, false),
            temp("clone", 9, 99, false),
        ]);
        assert_eq!(verdict(&reading, "shots"), Verdict::LikelyFinished);
        for name in ["fresh", "alone", "claude", "clone"] {
            assert_eq!(verdict(&reading, name), Verdict::CantTell, "{name}");
        }
        assert_eq!(verdict(&reading, "busy"), Verdict::InUse);
    }

    #[test]
    fn our_own_helper_is_not_left_behind() {
        let helper = |command: &str| judge(&reading(vec![program(300, 1, "rextop", command, Some("gone"))], vec![]), History::default());
        assert_eq!(helper("rextop --serve").facts.items().iter().filter(|item| item.verdict() != Verdict::InUse).count(), 0);
        assert_ne!(helper("rextop").facts.items().iter().filter(|item| item.verdict() != Verdict::InUse).count(), 0);
    }

    #[test]
    fn passwords_in_a_command_are_never_shown() {
        let secret = program(300, 1, "psql", "psql --password=hunter2 postgres://me:hunter2@host", Some("gone"));
        let script = program(301, 1, "node", "node --token hunter2 server.js hunter2", Some("gone"));
        let reading = reading(vec![secret, script], vec![]);
        let judged = judge(&reading, History::default());
        assert!(!format!("{judged:?}").contains("hunter2"));
        assert!(!crate::brief::brief(&reading, &judged, &look::Scope::WholeMachine).contains("hunter2"));
    }
}
