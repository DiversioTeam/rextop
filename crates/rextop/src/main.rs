//! Shows what a machine holds in memory. It only looks.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use look::{Ask, Facts, Name, Reply, words};
use rextop::collect::{Collector, Look, MEMORY_EVERY, machine_name};
use rextop::{help, sample, status};

/// Without any news, the screen still has to notice that a machine went silent.
const AGE_EVERY: Duration = Duration::from_secs(10);

/// What went wrong, and the exit status for it.
struct Failure(String, u8);

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string(), 1)
    }
}

fn wrong(text: String) -> Failure {
    Failure(text, 2)
}

/// The options after a command.
#[derive(Debug, Default)]
struct Options {
    json: bool,
    tabs: bool,
    machine: Option<String>,
    help: bool,
    /// Words that aren't options.
    rest: Vec<String>,
}

fn options(command: &str, words: &[String]) -> Result<Options, Failure> {
    let mut found = Options::default();
    // `--machine=NAME` is the same as `--machine NAME`.
    let words: Vec<String> = words
        .iter()
        .flat_map(|word| word.strip_prefix("--machine=").map_or_else(|| vec![word.clone()], |name| vec!["--machine".to_owned(), name.to_owned()]))
        .collect();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--help" | "-h" => found.help = true,
            "--json" if ["status", "machines", "tabs"].contains(&command) => found.json = true,
            "--tabs" if command == "sample" => found.tabs = true,
            "--machine" if ["status", "brief", "tabs"].contains(&command) => {
                let name = words.next().filter(|name| !name.is_empty() && !name.starts_with('-'));
                found.machine = Some(name.cloned().ok_or_else(|| wrong("--machine needs a name. `rextop machines` lists them".to_owned()))?);
            }
            _ if command == "help" && found.rest.is_empty() && !word.starts_with('-') => found.rest.push(word.clone()),
            _ => return Err(wrong(format!("{command} has no option {word}. See `rextop help {command}`"))),
        }
    }
    Ok(found)
}

fn needs_screen() -> Result<(), Failure> {
    if look::has_screen() { Ok(()) } else { Err(wrong("The screen needs a terminal. Without one, use `rextop status`, or see `rextop help`".to_owned())) }
}

/// One look at this machine.
fn here(look: Look) -> Result<String, Failure> {
    let mut collector = Collector::new()?;
    // Use of the processor needs two readings.
    std::thread::sleep(Duration::from_secs(1));
    if matches!(look, Look::Tabs | Look::TabsJson) {
        collector.once()
    } else {
        _ = collector.complete()
    }
    let text = collector.latest().text(look);
    collector.listeners().end();
    text.ok_or_else(|| Failure("This machine can't be read".to_owned(), 1))
}

/// Text from another machine, made there for somebody on that machine.
#[cfg(unix)]
fn from(name: &str, look: Look, text: &str) -> String {
    // JSON holds names of tabs and files, which stay as they are.
    let there = || text.replace("`rextop brief`", &format!("`rextop brief --machine {name}`"));
    match look {
        // And the tabs are all names and what agents say.
        Look::Json | Look::TabsJson | Look::Tabs => text.to_owned(),
        Look::Text => there(),
        Look::Brief => format!(
            "This is about {name}, which is another machine than the one you run on. Do and check everything there, for example with\n\
             `rex -S {name}`. Tabs, program numbers and paths below exist only there.\n\n{}",
            there()
        ),
    }
}

fn look_at(machine: Option<&str>, look: Look) -> Result<String, Failure> {
    match machine {
        None => here(look),
        Some(name) if name == machine_name() => here(look),
        #[cfg(unix)]
        Some(name) => {
            let text = rextop::fleet::look_at(name, look).map_err(|text| Failure(text, 1))?;
            Ok(from(name, look, &text))
        }
        #[cfg(not(unix))]
        Some(_) => Err(Failure("Other machines can't be seen from Windows".to_owned(), 1)),
    }
}

fn machines(json: bool) -> Result<String, Failure> {
    let here = (machine_name(), true, true, Some(rextop::processes::Processes::new()?.memory().0));
    #[cfg(unix)]
    let others = rextop::fleet::machines();
    #[cfg(not(unix))]
    let others = None::<Vec<_>>;
    let answered = others.is_some();
    let all: Vec<_> = std::iter::once(here).chain(others.into_iter().flatten().map(|(name, on, memory)| (name, false, on, memory))).collect();
    Ok(if json { format!("{:#}", status::machines(&all, answered)) } else { status::machines_text(&all, answered) })
}

/// Reads this machine on the side and rings when there is something new, so a slow reading never holds up the others.
/// Returns how to get the last one.
fn read(mut collector: Collector, bell: Sender<()>) -> impl FnMut() -> Facts + Send + 'static {
    let latest = collector.latest();
    std::thread::spawn(move || {
        loop {
            collector.collect();
            if bell.send(()).is_err() {
                return;
            }
            std::thread::sleep(MEMORY_EVERY);
        }
    });
    move || {
        loop {
            if let Some(facts) = latest.facts() {
                return facts;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn open() -> Result<(), Failure> {
    needs_screen()?;
    let collector = Collector::new()?;
    let (listeners, bell) = (collector.listeners(), std::sync::mpsc::channel());
    #[cfg(unix)]
    let result = {
        let fleet = rextop::fleet::Fleet::new(&collector, bell.0.clone());
        let mut here = read(collector, bell.0.clone());
        let (tunnels, screen) = (fleet.tunnels(), fleet.clone());
        let result = look::run(AGE_EVERY, bell, move || screen.facts(here()), move |ask, machine| fleet.answer(&ask, &machine));
        tunnels.end();
        result
    };
    // Rex can't carry a socket to Windows.
    #[cfg(not(unix))]
    let result = {
        let latest = collector.latest();
        let here = read(collector, bell.0.clone());
        look::run(AGE_EVERY, bell, here, move |ask, _| Some(latest.answer(&ask).0))
    };
    listeners.end();
    Ok(result?)
}

/// How often to ask Rex which app is looking. One short question, and the keys promise what is true now.
const REACH_EVERY: Duration = Duration::from_secs(15);

/// How long to wait for more news before showing it. Agents often say several things at once.
const GATHER: Duration = Duration::from_millis(150);

/// The tabs of this machine, following what the agents say as they say it.
fn watch() -> Result<(), Failure> {
    needs_screen()?;
    let mut collector = Collector::new()?;
    let (listeners, latest, bell) = (collector.listeners(), collector.latest(), std::sync::mpsc::channel());
    let (heard, news) = std::sync::mpsc::channel();
    collector.ring(heard);
    let ring = bell.0.clone();
    std::thread::spawn(move || {
        loop {
            collector.collect();
            if ring.send(()).is_err() {
                return;
            }
            // Until memory is due again, only what the agents say is taken in.
            let due = std::time::Instant::now() + MEMORY_EVERY;
            loop {
                let left = due.saturating_duration_since(std::time::Instant::now());
                match news.recv_timeout(left) {
                    Ok(()) => {
                        std::thread::sleep(GATHER.min(left));
                        news.try_iter().for_each(drop);
                        collector.hear();
                        if ring.send(()).is_err() {
                            return;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        std::thread::sleep(left);
                        break;
                    }
                }
            }
        }
    });
    let shown = latest.clone();
    // Whether the app the owner looks at can go to a tab. It can change: an app connects, a second one joins.
    // Asked beside the screen, because Rex can be slow to answer and the screen must not wait for it.
    let reach = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let asked = Arc::clone(&reach);
    let (known, first) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        loop {
            asked.store(rextop::command::promise(), Ordering::Relaxed);
            known.send(()).unwrap_or_default();
            std::thread::sleep(REACH_EVERY);
        }
    });
    // Rex usually answers at once, and then the first screen already has the right keys. A slow Rex is not waited for.
    first.recv_timeout(Duration::from_millis(300)).unwrap_or_default();
    let board = move || {
        loop {
            if let Some(board) = shown.board() {
                return board.reach(reach.load(Ordering::Relaxed));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let result = look::watch(AGE_EVERY, bell, board, move |ask, _| Some(latest.answer(&ask).0));
    listeners.end();
    Ok(result?)
}

fn run(words: &[String]) -> Result<(), Failure> {
    let Some((first, rest)) = words.split_first() else { return open() };
    let command = match first.as_str() {
        "--brief" => "brief",
        "--sample" => "sample",
        "--version" | "-V" => "version",
        "--help" | "-h" => "help",
        #[cfg(unix)]
        "--serve" => return Ok(rextop::serve::serve()?),
        other => other,
    };
    let Some(about) = help::help(Some(command)) else {
        return Err(wrong(format!("There is no command {command}. See `rextop help`")));
    };
    let options = options(command, rest)?;
    if options.help {
        return Ok(look::print(&about)?);
    }
    let text = match command {
        "status" => look_at(options.machine.as_deref(), if options.json { Look::Json } else { Look::Text })?,
        "brief" => look_at(options.machine.as_deref(), Look::Brief)?,
        "tabs" if !options.json && options.machine.is_none() && look::has_screen() => return watch(),
        "tabs" => look_at(options.machine.as_deref(), if options.json { Look::TabsJson } else { Look::Tabs })?,
        "machines" if !options.json && look::has_screen() => return open(),
        "machines" => machines(options.json)?,
        "sample" if options.tabs => {
            needs_screen()?;
            let began = std::time::Instant::now();
            // Invented tabs can't be gone to. Naming the tab shows that the key meant the right one.
            let answer = move |ask: Ask, _: Name| {
                let board = sample::board_after(began.elapsed().as_secs());
                let note = match ask {
                    Ask::ShowTab(id) | Ask::GoIn(id) => match board.name_of(id) {
                        // The name first: it is what must be left when a narrow screen cuts the line.
                        Some(name) => words!(Fact, "Rex would go to {}", name),
                        None => words!(Fact, "That tab is gone"),
                    },
                    _ => words!(Fact, "This is sample data, so nothing happens"),
                };
                Some(Reply { note, copy: None })
            };
            return Ok(look::watch(
                Duration::from_secs(1),
                std::sync::mpsc::channel(),
                move || sample::board_after(began.elapsed().as_secs()).reach(true),
                answer,
            )?);
        }
        "sample" => {
            needs_screen()?;
            let at = Arc::new(AtomicUsize::new(0));
            let shown = Arc::clone(&at);
            let answer = move |ask: Ask, _: Name| {
                let step = match ask {
                    Ask::NextMachine => 1,
                    Ask::PreviousMachine => sample::MACHINES - 1,
                    _ => return Some(Reply { note: words!(Fact, "This is sample data, so nothing happens"), copy: None }),
                };
                at.fetch_add(step, Ordering::Relaxed);
                None
            };
            let collect = move || sample::machine(shown.load(Ordering::Relaxed));
            return Ok(look::run(Duration::from_secs(3600), std::sync::mpsc::channel(), collect, answer)?);
        }
        "manual" => help::manual(),
        "skill" => help::skill(),
        "version" => env!("CARGO_PKG_VERSION").to_owned(),
        _ => {
            let topic = options.rest.first().map(String::as_str);
            help::help(topic).ok_or_else(|| wrong(format!("There is no command {}. See `rextop help`", topic.unwrap_or_default())))?
        }
    };
    Ok(look::print(&text)?)
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let Err(Failure(text, status)) = run(&words) else { return ExitCode::SUCCESS };
    let text =
        if words.iter().any(|word| word == "--json") { serde_json::json!({"error": text, "exit_code": status}).to_string() } else { format!("rextop: {text}") };
    // Nobody is left to tell when this fails too.
    let _ = look::complain(&text);
    ExitCode::from(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, u8> {
        let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
        options(&words[0], &words[1..]).map_err(|Failure(_, status)| status)
    }

    #[test]
    fn options_are_understood_or_refused() {
        for line in ["status --machine studio --json", "status --json --machine=studio", "tabs --json --machine studio"] {
            let found = parse(line).expect(line);
            assert_eq!((found.machine.as_deref(), found.json), (Some("studio"), true), "{line}");
        }
        for line in [
            "status --machine",
            "status --machine --json",
            "status --machine=",
            "brief --json",
            "machines --machine x",
            "status extra",
            "version x",
            "tabs --tabs",
        ] {
            assert_eq!(parse(line).err(), Some(2), "{line}");
        }
        assert!(parse("help status").is_ok_and(|found| found.rest == ["status"]));
        assert!(parse("sample --tabs").is_ok_and(|found| found.tabs));
    }

    #[cfg(unix)]
    #[test]
    fn text_from_another_machine_points_back_to_it() {
        for look in [Look::Text, Look::Brief] {
            assert!(from("studio", look, "Run `rextop brief`").contains("Run `rextop brief --machine studio`"));
        }
        for look in [Look::Json, Look::TabsJson, Look::Tabs] {
            assert_eq!(from("studio", look, "a tab called `rextop brief`"), "a tab called `rextop brief`");
        }
    }
}
