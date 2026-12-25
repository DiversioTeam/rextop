//! Every tab and what the agent in it is doing, for a program or an agent. Without the screen.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use look::{Board, Doing, Heard, Id, Name, Tile, Title, Worker};
use serde_json::{Value, json};

use crate::accounts::ANOTHER;
use crate::reading::{Agent, Reading, Tab, units};
use crate::status::{gb, memory};

/// A finished agent waits this long for the owner to read it. After that it is quiet.
pub const READ_WITHIN: i64 = 8 * 3600;
/// What an agent says is cut after this many characters.
const SAYS: usize = 120;

/// Who has the next move, in the order the owner wants to see them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// An agent asks, or stopped on an error.
    NeedsYou,
    /// An agent finished a while ago at most, and nobody answered yet.
    Finished,
    /// An agent or one of its helpers is working.
    Working,
    /// An agent rests.
    Quiet,
    /// No agent.
    Other,
}

impl Group {
    /// All of them, in order.
    pub const ALL: [Self; 5] = [Self::NeedsYou, Self::Finished, Self::Working, Self::Quiet, Self::Other];

    /// How programs call it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs_you",
            Self::Finished => "finished",
            Self::Working => "working",
            Self::Quiet => "quiet",
            Self::Other => "other",
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Finished => "Finished",
            Self::Working => "Working",
            Self::Quiet => "Quiet",
            Self::Other => "Other tabs",
        }
    }

    /// Where an agent belongs. A helper that asks makes its agent ask, and one that works makes it work.
    #[must_use]
    pub fn of(agent: &Agent, now: i64) -> Self {
        let any = |states: &[&str]| states.contains(&agent.state.as_str()) || agent.parts.values().any(|state| states.contains(&state.as_str()));
        if any(&["blocked", "error"]) {
            Self::NeedsYou
        } else if any(&["working"]) {
            Self::Working
        } else if agent.state == "done" && now - agent.since < READ_WITHIN {
            Self::Finished
        } else {
            Self::Quiet
        }
    }
}

/// One tab in Rex, with every terminal in it.
struct Window<'a> {
    session: &'a str,
    window: &'a str,
    name: &'a str,
    /// The agents in it, each with its terminal.
    agents: Vec<(&'a str, &'a Agent)>,
    kb: u64,
    cpu: f32,
    programs: usize,
}

impl Window<'_> {
    fn group(&self, now: i64) -> Group {
        self.agents.iter().map(|(_, agent)| Group::of(agent, now)).min().unwrap_or(Group::Other)
    }

    /// Where it stands in its group: whoever waits longest for the owner first, and what just finished before what
    /// finished earlier. An agent that Rex gave no time for comes after those with one.
    fn place(&self, now: i64) -> i64 {
        let group = self.group(now);
        let since = self.agents.iter().filter(|(_, agent)| Group::of(agent, now) == group).filter_map(|(_, agent)| known(agent.since));
        if matches!(group, Group::Finished | Group::Quiet) { since.max().map_or(0, |newest| -newest) } else { since.min().unwrap_or(i64::MAX) }
    }
}

/// Rex gives no time for some agents, and then it is 0. Unknown is not "since 1970".
fn known(since: i64) -> Option<i64> {
    (since > 0).then_some(since)
}

/// The tabs, most urgent first. Whoever waits longest for the owner comes first, and what just finished before what
/// finished earlier.
fn windows<'a>(reading: &'a Reading, tabs: &'a BTreeMap<String, Tab>) -> Vec<Window<'a>> {
    let mut found = BTreeMap::<(&str, &str), Window>::new();
    for (block, tab) in tabs {
        let key = (tab.session.as_str(), tab.window.as_str());
        let window = found.entry(key).or_insert_with(|| Window { session: key.0, window: key.1, name: "", agents: vec![], kb: 0, cpu: 0.0, programs: 0 });
        if window.name.is_empty() {
            window.name = &tab.label;
        }
        window.agents.extend(tab.agent.as_ref().map(|agent| (block.as_str(), agent)));
        for process in reading.processes.iter().filter(|process| process.tab.as_ref() == Some(block)) {
            (window.kb, window.cpu, window.programs) = (window.kb + process.kb, window.cpu + process.cpu, window.programs + 1);
        }
    }
    let mut found: Vec<Window> = found.into_values().collect();
    let now = reading.now;
    found.sort_by_key(|window| (window.group(now), window.place(now), window.name, window.window));
    found
}

/// What an agent says, without anything that could move the cursor or fill the screen.
fn says(text: &str) -> String {
    let plain: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() > SAYS { plain.chars().take(SAYS - 1).chain(['…']).collect() } else { plain }
}

fn agent(block: &str, agent: &Agent) -> Value {
    let count = |state: &str| agent.parts.values().filter(|part| part.as_str() == state).count();
    let account = agent.account.as_ref().map(|account| json!({"label": account.label, "checked": account.checked, "set_up_as": account.set_up_as}));
    json!({
        "block": block, "app": agent.app, "state": agent.state, "since": known(agent.since), "says": says(&agent.says),
        "helpers": {"working": count("working"), "need_you": count("blocked") + count("error")},
        "model": agent.model, "effort": agent.effort, "account": account, "folder": agent.folder,
    })
}

/// Percent of one core, to one decimal.
fn percent(cpu: f32) -> f64 {
    (f64::from(cpu) * 10.0).round() / 10.0
}

/// Every tab of this machine. `docs/manual.md` explains it.
#[must_use]
pub fn tabs(reading: &Reading) -> Value {
    let all = reading.tabs.as_ref().map(|tabs| windows(reading, tabs));
    let count = |group: Group| all.as_ref().map(|all| all.iter().filter(|window| window.group(reading.now) == group).count());
    let summary: serde_json::Map<String, Value> = Group::ALL.into_iter().map(|group| (group.word().to_owned(), json!(count(group)))).collect();
    let one = |window: &Window| {
        json!({
            "name": window.name, "group": window.group(reading.now).word(), "session": window.session, "window": window.window,
            "memory_gb": gb(units(window.kb)), "cpu_percent": percent(window.cpu), "programs": window.programs,
            "agents": window.agents.iter().map(|(block, one)| agent(block, one)).collect::<Vec<_>>(),
        })
    };
    json!({
        "schema": "rextop.tabs", "version": 1, "taken_at": reading.now, "machine": reading.name, "system": std::env::consts::OS,
        "memory": memory(&reading.memory), "rex_answered": reading.tabs.is_some(), "summary": summary,
        "tabs": all.map(|all| all.iter().map(one).collect::<Vec<_>>()),
    })
}

fn ago(seconds: i64) -> String {
    match seconds.max(0) / 60 {
        minutes @ 0..60 => format!("{minutes}m"),
        minutes @ 60..2880 => format!("{}h", minutes / 60),
        minutes => format!("{}d", minutes / 1440),
    }
}

/// How an agent is called in a sentence.
fn called(app: &str) -> &str {
    match app {
        "claude-code" | "claude" => "Claude",
        "codex" => "Codex",
        "antigravity" | "agy" => "Antigravity",
        "pi" => "Pi",
        "" => "An agent",
        other => other,
    }
}

fn line(window: &Window, now: i64) -> String {
    let mb = units(window.kb);
    let size = if mb >= 1000 { format!("{:.1} GB", gb(mb)) } else { format!("{mb} MB") };
    let size = format!("{size}, {:.0}% CPU", window.cpu);
    let mut lines = vec![];
    for (_, agent) in &window.agents {
        let (name, time) = (called(&agent.app), known(agent.since).map(|since| ago(now - since)));
        let state = match (Group::of(agent, now), time) {
            (Group::NeedsYou, Some(time)) if agent.state == "error" => format!("{name} stopped on an error {time} ago"),
            (Group::NeedsYou, None) if agent.state == "error" => format!("{name} stopped on an error"),
            (Group::NeedsYou, Some(time)) => format!("{name} has needed you for {time}"),
            (Group::NeedsYou, None) => format!("{name} needs you"),
            (Group::Working, Some(time)) => format!("{name} has worked for {time}"),
            (Group::Working, None) => format!("{name} is working"),
            (Group::Finished, Some(time)) => format!("{name} finished {time} ago"),
            (_, Some(time)) => format!("{name} has been quiet for {time}"),
            (_, None) => format!("{name} is quiet"),
        };
        let said = says(&agent.says);
        let mut about = vec![state];
        about.extend((!said.is_empty()).then(|| format!("says: {said}")));
        about.extend(agent.account.as_ref().map(|account| match &account.set_up_as {
            Some(set_up) if account.label == ANOTHER => format!("not on {set_up}: somebody else is signed in there"),
            Some(set_up) => format!("on {}, but set up as {set_up}", account.label),
            None if account.checked => format!("on {}", account.label),
            None => format!("on {}, not checked", account.label),
        }));
        about.extend(agent.model.as_ref().map(|model| [model.as_str(), agent.effort.as_deref().unwrap_or_default()].join(" ").trim().to_owned()));
        lines.push(about.join(". "));
    }
    if lines.is_empty() {
        lines.push(match window.programs {
            1 => "1 program".to_owned(),
            count => format!("{count} programs"),
        });
    }
    // A program can name its tab anything, so the name is cleaned like what an agent says.
    let name = says(window.name);
    format!("  {}: {}. {size}", if name.is_empty() { "A tab without a name" } else { &name }, lines.join("; "))
}

/// The same for reading.
#[must_use]
pub fn text(reading: &Reading) -> String {
    let Some(tabs) = &reading.tabs else {
        return format!("{}: Rex doesn't answer, so the tabs are not known", reading.name);
    };
    let all = windows(reading, tabs);
    let mut out = vec![format!("{}: {} tabs", reading.name, all.len())];
    for group in Group::ALL {
        let mut of_group = all.iter().filter(|window| window.group(reading.now) == group).peekable();
        if of_group.peek().is_some() {
            out.extend([String::new(), group.title().to_owned()]);
            out.extend(of_group.map(|window| line(window, reading.now)));
        }
    }
    out.join("\n")
}

/// Names a tab on the screen. The same for as long as the tab is open. Sessions number their tabs on their own.
fn id(session: &str, window: &str) -> Id {
    let mut hasher = DefaultHasher::new();
    (session, window).hash(&mut hasher);
    Id(hasher.finish())
}

fn worker(agent: &Agent, now: i64) -> Worker {
    let doing = match Group::of(agent, now) {
        Group::NeedsYou if agent.state == "error" => Doing::Failed,
        Group::NeedsYou => Doing::Asks,
        Group::Finished => Doing::Finished,
        Group::Working => Doing::Working,
        Group::Quiet | Group::Other => Doing::Quiet,
    };
    // Every model of one maker starts with the same word, which says nothing beside the agent's name.
    let short = |model: &String| Name::fit(model.strip_prefix("claude-").unwrap_or(model));
    Worker {
        app: Name::fit(called(&agent.app)),
        doing,
        // Minutes of the clock, not sixty seconds from each agent's own start. Two agents that changed twenty seconds
        // apart are then a minute apart for good or never, so they can't trade places, and numbers, once a minute.
        minutes: known(agent.since).map(|since| u64::try_from(now.div_euclid(60) - since.div_euclid(60)).unwrap_or(0)),
        says: Heard::fit(&agent.says),
        helpers: u32::try_from(agent.parts.values().filter(|part| part.as_str() == "working").count()).unwrap_or(u32::MAX),
        model: agent.model.as_ref().map(short),
        effort: agent.effort.as_deref().map(Name::fit),
        account: agent.account.as_ref().map(|account| look::Account {
            label: Name::fit(&account.label),
            checked: account.checked,
            set_up_as: account.set_up_as.as_deref().map(Name::fit),
        }),
        folder: Heard::fit(&agent.folder),
    }
}

/// Every tab of this machine, for the screen.
#[must_use]
pub fn board(reading: &Reading) -> Board {
    let tile = |window: &Window| Tile {
        id: id(window.session, window.window),
        name: Title::fit(window.name),
        workers: window.agents.iter().map(|(_, agent)| worker(agent, reading.now)).collect(),
        mb: units(window.kb),
        cpu: format!("{:.0}", window.cpu.max(0.0)).parse().unwrap_or(0),
        programs: u32::try_from(window.programs).unwrap_or(u32::MAX),
    };
    let tiles = reading.tabs.as_ref().map(|tabs| windows(reading, tabs).iter().map(tile).collect());
    // A tab's use of the processor is said as a part of the machine's cores. Only this machine's are known here.
    let here = reading.name == crate::collect::machine_name();
    let cores = std::thread::available_parallelism().ok().filter(|_| here).and_then(|count| u32::try_from(count.get()).ok());
    Board::new(Name::fit(&reading.name), reading.memory, tiles).cores(cores.unwrap_or(0))
}

/// The session and the tab behind a tile, and what the tab is called.
#[must_use]
pub fn place(reading: &Reading, tile: Id) -> Option<(String, String, String)> {
    let mut panes = reading.tabs.as_ref()?.values().filter(|tab| id(&tab.session, &tab.window) == tile).peekable();
    let tab = *panes.peek()?;
    // The name the tile shows: the first pane that has one.
    let label = panes.map(|pane| &pane.label).find(|label| !label.is_empty()).unwrap_or(&tab.label);
    Some((tab.session.clone(), tab.window.clone(), label.clone()))
}

/// A machine with every kind of tab, invented.
#[cfg(test)]
pub(crate) fn sample() -> Reading {
    use crate::reading::{Account, Process};
    let mut reading = crate::status::sample().0;
    let agent = |app: &str, state: &str, minutes: i64| Agent { app: app.into(), state: state.into(), since: 100_000 - minutes * 60, ..Agent::default() };
    let tab = |window: &str, label: &str, agent: Option<Agent>| Tab { session: "session:1".into(), window: window.into(), label: label.into(), agent };
    let asks = Agent {
        says: "Allow git push".into(),
        parts: [("helper".to_owned(), "working".to_owned())].into(),
        model: Some("opus-9".into()),
        effort: Some("high".into()),
        account: Some(Account { label: "Company".into(), checked: true, set_up_as: Some("Personal".into()) }),
        folder: "/work/shop".into(),
        ..agent("claude-code", "blocked", 12)
    };
    reading.now = 100_000;
    reading.tabs = Some(
        [
            ("block:a".to_owned(), tab("window:1", "Review checkout", Some(asks))),
            ("block:b".to_owned(), tab("window:1", "Review checkout", Some(agent("codex", "working", 3)))),
            ("block:c".to_owned(), tab("window:2", "Repair sync", Some(agent("pi", "working", 40)))),
            ("block:d".to_owned(), tab("window:3", "Check invoices", Some(agent("codex", "done", 7)))),
            ("block:e".to_owned(), tab("window:4", "Notes", Some(agent("claude-code", "done", 600)))),
            ("block:f".to_owned(), tab("window:5", "Old notes", Some(agent("claude-code", "idle", 5)))),
            ("block:g".to_owned(), tab("window:6", "Development server", None)),
        ]
        .into(),
    );
    let program = |tab: &str, kb: u64, cpu: f32| Process { tab: Some(tab.to_owned()), kb, cpu, ..Process::default() };
    reading.processes =
        vec![program("block:a", 1_048_576, 10.0), program("block:b", 524_288, 2.26), program("block:g", 2_097_152, 0.0), program("block:gone", 9, 9.0)];
    reading
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_the_next_move_comes_first() {
        let found = tabs(&sample());
        let order: Vec<(&str, &str)> =
            found["tabs"].as_array().expect("tabs").iter().map(|tab| (tab["name"].as_str().expect("name"), tab["group"].as_str().expect("group"))).collect();
        assert_eq!(
            order,
            [
                ("Review checkout", "needs_you"),
                ("Check invoices", "finished"),
                ("Repair sync", "working"),
                ("Old notes", "quiet"),
                ("Notes", "quiet"),
                ("Development server", "other")
            ]
        );
        assert_eq!(found["summary"], json!({"needs_you": 1, "finished": 1, "working": 1, "quiet": 2, "other": 1}));
    }

    #[test]
    fn a_tab_is_the_sum_of_its_terminals() {
        let found = tabs(&sample());
        let first = &found["tabs"][0];
        assert_eq!((first["memory_gb"].as_f64(), first["cpu_percent"].as_f64(), first["programs"].as_u64()), (Some(1.5), Some(12.3), Some(2)));
        assert_eq!(first["agents"].as_array().map(Vec::len), Some(2));
        assert_eq!(first["agents"][0]["helpers"], json!({"working": 1, "need_you": 0}));
        assert_eq!(first["agents"][0]["account"], json!({"label": "Company", "checked": true, "set_up_as": "Personal"}));
        assert_eq!(first["agents"][1]["account"], Value::Null, "an account nobody named is not known, not empty");
        assert_eq!(first["agents"][1]["model"], Value::Null);
    }

    #[test]
    fn the_screen_gets_the_same_tabs_in_the_same_order() {
        let reading = sample();
        let board = board(&reading);
        assert_eq!(board.counts(), Some([1, 1, 1, 2, 1]));
        let (session, window, _) = place(&reading, id("session:1", "window:3")).expect("a tab");
        assert_eq!((session.as_str(), window.as_str()), ("session:1", "window:3"));
        assert_eq!(place(&reading, id("session:1", "window:gone")), None);
        // Two sessions may number their tabs alike. They are still two tabs.
        let mut two = sample();
        let other = Tab { session: "session:2".into(), window: "window:3".into(), label: "Elsewhere".into(), agent: None };
        two.tabs.as_mut().expect("tabs").insert("block:z".to_owned(), other);
        assert_ne!(id("session:1", "window:3"), id("session:2", "window:3"));
        let found = |session: &str| place(&two, id(session, "window:3")).map(|(session, window, _)| (session, window));
        assert_eq!(found("session:1"), Some(("session:1".to_owned(), "window:3".to_owned())));
        assert_eq!(found("session:2"), Some(("session:2".to_owned(), "window:3".to_owned())));
        // With the name of the tab, for the answer after a key.
        assert_eq!(place(&two, id("session:2", "window:3")).map(|(.., name)| name).as_deref(), Some("Elsewhere"));
        // A shell pane without a name can come before the agent's pane. The answer still names the tab as its tile does.
        let shell = Tab { session: "session:2".into(), window: "window:3".into(), label: String::new(), agent: None };
        two.tabs.as_mut().expect("tabs").insert("block:a".to_owned(), shell);
        assert_eq!(place(&two, id("session:2", "window:3")).map(|(.., name)| name).as_deref(), Some("Elsewhere"));
        let mut silent = sample();
        silent.tabs = None;
        assert_eq!(super::board(&silent).counts(), None, "unknown tabs are not no tabs");
    }

    #[test]
    fn a_time_rex_did_not_give_is_not_known() {
        let mut reading = sample();
        let tabs = reading.tabs.as_mut().expect("tabs");
        for block in ["block:a", "block:c", "block:f"] {
            tabs.get_mut(block).and_then(|tab| tab.agent.as_mut()).expect("an agent").since = 0;
        }
        let found = super::tabs(&reading);
        assert_eq!(found["tabs"][0]["agents"][0]["since"], Value::Null);
        assert_eq!(found["tabs"][0]["agents"][1]["since"], json!(100_000 - 3 * 60));
        let text = text(&reading);
        assert!(!text.contains("d ago") && !text.contains("for 1d") && !text.contains("57d"), "{text}");
        assert!(text.contains("Review checkout: Claude needs you. says: Allow git push"), "{text}");
        assert!(text.contains("Repair sync: Pi is working. ") && text.contains("Old notes: Claude is quiet. "), "{text}");
        // Without a time it comes after the ones that have one.
        let quiet: Vec<&str> =
            found["tabs"].as_array().expect("tabs").iter().filter(|tab| tab["group"] == "quiet").map(|tab| tab["name"].as_str().expect("name")).collect();
        assert_eq!(quiet, ["Notes", "Old notes"]);
    }

    #[test]
    fn a_tab_with_two_finished_agents_stands_where_the_newer_one_does() {
        let mut reading = sample();
        let tabs = reading.tabs.as_mut().expect("tabs");
        let agent = |minutes: i64| Agent { app: "codex".into(), state: "done".into(), since: 100_000 - minutes * 60, ..Agent::default() };
        let tab = |window: &str, label: &str, agent| Tab { session: "session:1".into(), window: window.into(), label: label.into(), agent: Some(agent) };
        tabs.insert("block:x".to_owned(), tab("window:9", "Two agents", agent(2)));
        tabs.insert("block:y".to_owned(), tab("window:9", "Two agents", agent(90)));
        let found = super::tabs(&reading);
        let finished: Vec<&str> =
            found["tabs"].as_array().expect("tabs").iter().filter(|tab| tab["group"] == "finished").map(|tab| tab["name"].as_str().expect("name")).collect();
        assert_eq!(finished, ["Two agents", "Check invoices"]);
    }

    #[test]
    fn a_helper_that_asks_makes_its_agent_ask() {
        let agent = |state: &str, part: &str| Agent { state: state.into(), since: 0, parts: [("one".to_owned(), part.to_owned())].into(), ..Agent::default() };
        assert_eq!(Group::of(&agent("idle", "blocked"), 60), Group::NeedsYou);
        assert_eq!(Group::of(&agent("done", "working"), 60), Group::Working);
        assert_eq!(Group::of(&agent("done", "done"), 60), Group::Finished);
        assert_eq!(Group::of(&agent("done", "done"), READ_WITHIN), Group::Quiet);
        assert_eq!(Group::of(&agent("idle", "done"), 60), Group::Quiet);
        assert_eq!(Group::of(&agent("error", "working"), 60), Group::NeedsYou);
    }

    #[test]
    fn unknown_tabs_are_not_no_tabs() {
        let mut reading = sample();
        reading.tabs = None;
        let found = tabs(&reading);
        assert_eq!((&found["tabs"], &found["rex_answered"], &found["summary"]["working"]), (&Value::Null, &json!(false), &Value::Null));
        assert!(text(&reading).contains("not known"));
        reading.tabs = Some(BTreeMap::new());
        assert_eq!(tabs(&reading)["tabs"], json!([]));
        assert!(text(&reading).ends_with("0 tabs"));
    }

    #[test]
    fn what_an_agent_says_cannot_take_over_the_screen() {
        let mut reading = sample();
        reading.tabs.as_mut().and_then(|tabs| tabs.get_mut("block:g")).expect("a tab").label = "Server\u{1b}[2J\u{7}".to_owned();
        assert!(text(&reading).contains("\n  Server [2J: 1 program"), "{}", text(&reading));
        assert_eq!(says("Running\ttests\u{1b}[2J\nnow"), "Running tests [2J now");
        let long = says(&"word ".repeat(100));
        assert_eq!((long.chars().count(), long.ends_with('…')), (SAYS, true));
    }

    #[test]
    fn the_text_names_the_account_and_says_when_it_is_not_the_one_set_up() {
        let text = text(&sample());
        assert!(text.starts_with("studio: 6 tabs\n\nNeeds you\n  Review checkout: Claude has needed you for 12m. says: Allow git push. on Company, but set up as Personal. opus-9 high; Codex has worked for 3m. 1.5 GB, 12% CPU"), "{text}");
        let mut other = sample();
        let first = other.tabs.as_mut().and_then(|tabs| tabs.get_mut("block:a")).and_then(|tab| tab.agent.as_mut()).expect("an agent");
        first.account = Some(crate::reading::Account { label: ANOTHER.into(), checked: true, set_up_as: Some("Company".into()) });
        assert!(super::text(&other).contains("Allow git push. not on Company: somebody else is signed in there. opus-9"));
        assert!(text.contains("\nFinished\n  Check invoices: Codex finished 7m ago. 0 MB, 0% CPU\n"), "{text}");
        assert!(text.contains("\nOther tabs\n  Development server: 1 program. 2.0 GB, 0% CPU"), "{text}");
    }
    #[test]
    fn two_agents_never_trade_places_as_time_passes() {
        // They began to work twenty seconds apart. Counted from each one's own start, they would be a minute apart
        // for twenty seconds of every minute and level for forty, and trade places, and numbers, each time.
        let begun = |since: i64| Agent { app: "codex".into(), state: "working".into(), since, ..Agent::default() };
        let (early, late) = (begun(100_000), begun(100_020));
        let apart: Vec<u64> = (100_030..100_400).map(|now| worker(&early, now).minutes.expect("known") - worker(&late, now).minutes.expect("known")).collect();
        assert!(apart.iter().all(|minutes| *minutes == apart[0]), "{apart:?}");
    }
}
