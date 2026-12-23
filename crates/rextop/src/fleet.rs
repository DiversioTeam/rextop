//! The owner's other machines. Rex knows them and carries the connection. Each one judges itself, see `serve`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead as _, BufReader, Lines};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use look::{Ask, Facts, Memory, Name, Reply, Rest, words};
use serde_json::{Value, json};

use crate::collect::{Collector, Latest, Look, Place};
use crate::command::{Listener, Rex};
use crate::history::folder;
use crate::rex::Listeners;
use crate::serve::{COUNTING, HEARTBEAT, VERSION, say};

/// Between two looks at Rex's list of machines, and at one that is off.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// A machine without rextop is asked less and less often.
const FIRST_RETRY: Duration = Duration::from_secs(20);
const LAST_RETRY: Duration = Duration::from_secs(3600);
/// For the program over there to start.
const START: Duration = Duration::from_secs(15);
/// For the first word, which needs no work.
const HELLO: Duration = Duration::from_secs(5);
/// For something the owner asked for.
const ANSWER: Duration = Duration::from_secs(20);

/// What came back, and the tab that should be on screen now.
type Answer = (Reply, Option<Place>);
type Conversation = Lines<BufReader<UnixStream>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Link {
    /// The last facts, and when anything was heard. By the wall clock, because other clocks stop while a laptop sleeps.
    seen: Option<(Facts, SystemTime)>,
    /// To ask for something. `None` while there is no connection.
    stream: Option<UnixStream>,
    /// Who waits for which answer.
    waiting: BTreeMap<u64, mpsc::Sender<Answer>>,
    /// Counts the questions, so a late answer isn't taken for the next one.
    asked: u64,
}

struct Host {
    /// What Rex calls it.
    label: String,
    name: Name,
    /// Its end of the connection on this machine.
    socket: std::path::PathBuf,
    link: Mutex<Link>,
}

/// Our end of the connection to a machine. The same for every rextop here, so they can share it.
fn socket(machine: &str) -> std::path::PathBuf {
    let short: String = machine.chars().filter(char::is_ascii_alphanumeric).take(12).collect();
    folder().join(format!("to-{short}.sock"))
}

impl Host {
    fn facts(&self) -> Option<Facts> {
        let (facts, heard) = lock(&self.link).seen.clone()?;
        Some(facts.heard(heard.elapsed().map_or(0, |age| age.as_secs() / 60)))
    }

    fn hear(&self, line: &str) {
        let mut message: Value = serde_json::from_str(line).unwrap_or_default();
        let mut link = lock(&self.link);
        if let Ok(facts) = serde_json::from_value::<Facts>(message["facts"].take()) {
            link.seen = Some((facts, SystemTime::now()));
        } else if let (Ok(memory), Some((facts, heard))) = (serde_json::from_value::<Memory>(message["memory"].take()), &mut link.seen) {
            facts.remember(memory);
            *heard = SystemTime::now();
        } else if let Ok(reply) = serde_json::from_value(message["reply"].take())
            && let Some(waiting) = message["id"].as_u64().and_then(|id| link.waiting.remove(&id))
        {
            waiting.send((reply, Place::receive(&message["place"]))).unwrap_or_default();
        }
    }

    /// Connects when somebody with the same version answers.
    fn greet(&self) -> Option<(UnixStream, Conversation)> {
        let stream = UnixStream::connect(&self.socket).ok()?;
        stream.set_read_timeout(Some(HELLO)).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
        let hello: Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
        stream.set_read_timeout(Some(HEARTBEAT * 3)).ok()?;
        (hello["rextop"] == VERSION).then_some((stream, lines))
    }

    /// Starts rextop over there and a way to it.
    fn open(&self, tunnels: &Listeners) -> Option<(UnixStream, Conversation)> {
        let sessions = Rex::Sessions.ask_on(&self.label)?;
        let session = sessions["sessions"][0]["session_id"].as_str()?;
        Rex::Serve(session).ask_on(&self.label)?;
        let tunnel = Listener::forward(&self.label, session, &self.socket)?;
        tunnels.change(|all| _ = all.insert(self.label.clone(), tunnel))?;
        let start = Instant::now();
        while start.elapsed() < START {
            thread::sleep(Duration::from_millis(500));
            if let Some(connected) = self.greet() {
                return Some(connected);
            }
        }
        None
    }

    /// Connects for one question only.
    fn once<T>(&self, question: &Value, patience: Duration, pick: impl Fn(&Value) -> Option<Option<T>>) -> Option<T> {
        let tunnels = Listeners::default();
        let (stream, lines) = self.greet().or_else(|| self.open(&tunnels))?;
        say(&stream, question).ok()?;
        read_until(&stream, lines, patience, pick)
        // The way there ends with `tunnels`.
    }

    fn follow(&self, stream: UnixStream, lines: Conversation) {
        lock(&self.link).stream = Some(stream);
        for line in lines.map_while(Result::ok) {
            self.hear(&line);
        }
        let mut link = lock(&self.link);
        link.stream = None;
        link.waiting.clear();
    }

    /// Keeps the connection for as long as rextop runs.
    fn stay(&self, tunnels: &Listeners) {
        let mut wait = FIRST_RETRY;
        loop {
            // Another rextop on this machine may have a way there already.
            if let Some((stream, lines)) = self.greet().or_else(|| self.open(tunnels)) {
                self.follow(stream, lines);
                wait = FIRST_RETRY;
            }
            if tunnels.change(|all| _ = all.remove(&self.label)).is_none() {
                return;
            }
            if Rex::Server.ask_on(&self.label).is_none() {
                thread::sleep(LOOK_AGAIN);
            } else {
                thread::sleep(wait);
                wait = (wait * 2).min(LAST_RETRY);
            }
        }
    }

    /// Shows a tab of that machine in the Rex app the owner is looking at now. Only when there is no doubt which app that is.
    fn bring(&self, place: &Place) -> Option<()> {
        let block = std::env::var("REX_BLOCK").ok()?;
        let app = same_app(&Rex::ClientsOf(&block).ask()?, &Rex::Clients.ask_on(&self.label)?)?;
        Rex::ShowIn(&app, &place.session, &place.window).run_on(&self.label).map(|_| ())
    }

    /// Does it over there, and shows it here.
    fn act(&self, ask: &Ask) -> Option<Reply> {
        let (mut reply, place) = self.ask(ask)?;
        if place.is_some_and(|place| self.bring(&place).is_none()) {
            reply.note = match ask {
                Ask::Start(..) => words!(Fact, "New tab on {}. Rex can't show it here, so go there to answer it", self.name.as_str()),
                _ => words!(Fact, "Chosen on {}, but Rex can't show it here", self.name.as_str()),
            };
        }
        Some(reply)
    }

    fn ask(&self, ask: &Ask) -> Option<Answer> {
        let (send, receive) = mpsc::channel();
        let mut link = lock(&self.link);
        link.asked += 1;
        let id = link.asked;
        say(link.stream.as_ref()?, &json!({"ask": ask, "id": id})).ok()?;
        link.waiting.insert(id, send);
        drop(link);
        receive.recv_timeout(ANSWER).ok()
    }
}

/// The ID over there of the one Rex app that shows this session here. `None` when in doubt: names of apps can repeat, and
/// a tab must never open in front of somebody else.
fn same_app(here: &Value, there: &Value) -> Option<String> {
    let of = |clients: &Value, kind: &str| -> Vec<Value> {
        let connected = |client: &&Value| client["info"]["kind"] == kind && client["connection_state"] == "connected";
        clients["clients"].as_array().into_iter().flatten().filter(connected).cloned().collect()
    };
    let apps = of(here, "app");
    let [app] = apps.as_slice() else { return None };
    // An app on this machine comes from where our own question came from. It is in the list too.
    let own: Vec<Value> = of(there, "cli").iter().map(|client| client["principal"]["node"].clone()).collect();
    let node = &app["principal"]["node"];
    let same = |other: &&Value| {
        let its = &other["principal"]["node"];
        other["info"]["label"] == app["info"]["label"] && its.is_string() && if node.is_string() { its == node } else { own.contains(its) }
    };
    let apps = of(there, "app");
    let mut found = apps.iter().filter(same);
    let id = found.next()?["client_id"].as_str()?.to_owned();
    found.next().is_none().then_some(id)
}

/// The machines Rex knows, without this one, and each only once however many names it has.
struct Finder {
    hosts: Arc<Mutex<Vec<Arc<Host>>>>,
    tunnels: Listeners,
    here: Name,
    labels: BTreeSet<String>,
    machines: BTreeSet<String>,
}

impl Finder {
    /// A machine to connect to, unless we know it under another name.
    fn new_one(&mut self, label: &str, machine: &str) -> Option<Arc<Host>> {
        self.labels.insert(label.to_owned());
        if !self.machines.insert(machine.to_owned()) {
            return None;
        }
        // Two machines with one name would look like the same one.
        let taken = |name: &Name| *name == self.here || lock(&self.hosts).iter().any(|host| host.name == *name);
        let name = Some(Name::fit(label)).filter(|name| !taken(name)).unwrap_or_else(|| Name::fit(&format!("{} {label}", machine.get(..4).unwrap_or("Rex"))));
        let host = Host { label: label.to_owned(), name, socket: socket(machine), link: Mutex::default() };
        Some(Arc::new(host))
    }

    fn look(&mut self) -> Option<()> {
        let id = |status: &Value| status["host_id"].as_str().map(str::to_owned);
        // Without Rex on this machine, the others can still be seen.
        self.machines.extend(Rex::Server.ask().as_ref().and_then(id));
        let answer = Rex::Hosts.ask()?;
        for label in answer["hosts"].as_array()?.iter().filter_map(|host| host["host"]["label"].as_str()) {
            if self.labels.contains(label) {
                continue;
            }
            // One that is off is asked again next time.
            let Some(machine) = Rex::Server.ask_on(label).as_ref().and_then(id) else { continue };
            if let Some(host) = self.new_one(label, &machine) {
                lock(&self.hosts).push(Arc::clone(&host));
                let tunnels = self.tunnels.clone();
                thread::spawn(move || host.stay(&tunnels));
            }
        }
        Some(())
    }
}

/// A machine Rex knows by this name, for one question. Without its ID when it is off.
fn find(label: &str) -> Option<Host> {
    let status = Rex::Server.ask_on(label)?;
    let machine = status["host_id"].as_str()?;
    Some(Host { label: label.to_owned(), name: Name::fit(label), socket: socket(machine), link: Mutex::default() })
}

/// What Rex calls the others. `None` when it can't be asked, which is not the same as none.
fn labels() -> Option<Vec<String>> {
    let answer = Rex::Hosts.ask()?;
    Some(answer["hosts"].as_array()?.iter().filter_map(|host| host["host"]["label"].as_str().map(str::to_owned)).collect())
}

/// One look at another machine.
///
/// # Errors
/// What went wrong, for the owner.
pub fn look_at(label: &str, look: Look) -> Result<String, String> {
    let known = labels().ok_or_else(|| crate::status::NO_REX.to_owned())?;
    if !known.iter().any(|known| known == label) {
        return Err(format!("Rex knows no machine called {label}. `rextop machines` lists them"));
    }
    let host = find(label).ok_or_else(|| format!("Rex doesn't answer on {label}"))?;
    // A null text means that it could not be found out in time, so that ends the wait too.
    let text = host.once(&json!({"want": look.word()}), COUNTING + ANSWER, |message| Some(message.get("text")?.as_str().map(str::to_owned)));
    text.ok_or_else(|| format!("rextop doesn't answer on {label}. It needs this version of rextop and an open Rex session there"))
}

/// Reads until `pick` finds what it needs, or until there is no time left. News alone never keeps it waiting.
fn read_until<T>(stream: &UnixStream, lines: Conversation, patience: Duration, pick: impl Fn(&Value) -> Option<Option<T>>) -> Option<T> {
    let start = Instant::now();
    stream.set_read_timeout(Some(patience)).ok()?;
    for line in lines.map_while(Result::ok) {
        if let Some(found) = pick(&serde_json::from_str(&line).unwrap_or_default()) {
            return found;
        }
        let left = patience.checked_sub(start.elapsed()).filter(|left| !left.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
    }
    None
}

/// Every machine once: name, whether it is on, and its memory if rextop answers there. `None` when Rex can't be asked.
#[must_use]
pub fn machines() -> Option<Vec<(String, bool, Option<Memory>)>> {
    let labels = labels()?;
    let here = Rex::Server.ask().and_then(|status| status["host_id"].as_str().map(socket));
    let found: Vec<(String, Option<Host>)> = thread::scope(|scope| {
        let asked: Vec<_> = labels.into_iter().map(|label| scope.spawn(move || (find(&label), label))).collect();
        asked.into_iter().filter_map(|one| one.join().ok()).map(|(host, label)| (label, host)).collect()
    });
    let mut known: BTreeSet<_> = here.into_iter().collect();
    let once: Vec<_> = found.into_iter().filter(|(_, host)| host.as_ref().is_none_or(|host| known.insert(host.socket.clone()))).collect();
    // The first facts have the memory already, long before all temporary files are counted.
    let memory = |host: &Host| {
        host.once(&Value::Null, ANSWER, |message| {
            let facts: Facts = serde_json::from_value(message.get("facts")?.clone()).ok()?;
            Some(Some(facts.memory()))
        })
    };
    Some(thread::scope(|scope| {
        let asked: Vec<_> = once.iter().map(|(label, host)| scope.spawn(move || (label.clone(), host.is_some(), host.as_ref().and_then(memory)))).collect();
        asked.into_iter().filter_map(|one| one.join().ok()).collect()
    }))
}

/// This machine and the others, one of them on screen.
#[derive(Clone)]
pub struct Fleet {
    here: Name,
    latest: Latest,
    hosts: Arc<Mutex<Vec<Arc<Host>>>>,
    /// `None` is this machine.
    shown: Arc<Mutex<Option<Name>>>,
    /// Whether Rex could be asked for the others. `None` before the first try is over.
    asked: Arc<Mutex<Option<bool>>>,
    tunnels: Listeners,
}

impl Fleet {
    /// Starts to look for the other machines.
    #[must_use]
    pub fn new(collector: &Collector) -> Self {
        let fleet = Self {
            here: Name::fit(&crate::collect::machine_name()),
            latest: collector.latest(),
            hosts: Arc::default(),
            shown: Arc::default(),
            asked: Arc::default(),
            tunnels: Listeners::default(),
        };
        let (hosts, tunnels, here, asked) = (Arc::clone(&fleet.hosts), fleet.tunnels.clone(), fleet.here.clone(), Arc::clone(&fleet.asked));
        thread::spawn(move || {
            let mut finder = Finder { hosts, tunnels, here, labels: BTreeSet::new(), machines: BTreeSet::new() };
            loop {
                let answered = finder.look().is_some();
                *lock(&asked) = Some(answered);
                thread::sleep(LOOK_AGAIN);
            }
        });
        fleet
    }

    /// The ways to the other machines, to end them.
    #[must_use]
    pub fn tunnels(&self) -> Listeners {
        self.tunnels.clone()
    }

    /// Every machine that ever answered, this one first.
    fn all(&self, here: Facts) -> Vec<(Name, Facts)> {
        let hosts = lock(&self.hosts).clone();
        let others = hosts.iter().filter_map(|host| Some((host.name.clone(), host.facts()?)));
        std::iter::once((self.here.clone(), here)).chain(others).collect()
    }

    /// The facts of the machine on screen, and how the others are.
    #[must_use]
    pub fn facts(&self, here: Facts) -> Facts {
        let mut all = self.all(here);
        let shown = lock(&self.shown).clone();
        let at = shown.and_then(|shown| all.iter().position(|(name, _)| *name == shown)).unwrap_or(0);
        let silent: Vec<Name> = lock(&self.hosts).iter().map(|host| host.name.clone()).filter(|name| all.iter().all(|(known, _)| known != name)).collect();
        let rest = match *lock(&self.asked) {
            None => Rest::Looking,
            Some(false) if silent.is_empty() && all.len() == 1 => Rest::Unknown,
            Some(_) => Rest::Silent(silent),
        };
        let (name, facts) = all.remove(at);
        facts.among(name, at, all.into_iter().map(|(name, facts)| facts.as_other(name)).collect(), rest)
    }

    /// Does what the owner asked for while looking at this machine. Nothing to say means there is something else to see.
    #[must_use]
    pub fn answer(&self, ask: &Ask, machine: &Name) -> Option<Reply> {
        let say = |note| Some(Reply { note, copy: None });
        let hosts = lock(&self.hosts).clone();
        if let Ask::Machine(name) = ask {
            *lock(&self.shown) = Some(name.clone());
            return None;
        }
        if matches!(ask, Ask::NextMachine | Ask::PreviousMachine) {
            let names: Vec<&Name> = std::iter::once(&self.here).chain(hosts.iter().filter(|host| host.facts().is_some()).map(|host| &host.name)).collect();
            if names.len() < 2 {
                return say(if hosts.is_empty() {
                    words!(Fact, "Rex knows no other machine that is on")
                } else {
                    words!(Fact, "No other machine has answered yet. Each needs this version of rextop")
                });
            }
            // From the one chosen last, which may not be on screen yet.
            let mut shown = lock(&self.shown);
            let at = names.iter().position(|name| *name == shown.as_ref().unwrap_or(machine)).unwrap_or(0);
            let step = if *ask == Ask::NextMachine { 1 } else { names.len() - 1 };
            *shown = Some(names[(at + step) % names.len()].clone());
            return None;
        }
        match hosts.iter().find(|host| host.name == *machine) {
            None => Some(self.latest.answer(ask).0),
            Some(host) => host.act(ask).or_else(|| say(words!(Fact, "{} didn't answer. Look there before you try again", machine.as_str()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    fn host(label: &str) -> Arc<Host> {
        Arc::new(Host { label: label.into(), name: Name::fit(label), socket: "".into(), link: Mutex::default() })
    }

    fn fleet(hosts: Vec<Arc<Host>>) -> Fleet {
        Fleet {
            here: Name::fit("desk"),
            latest: Latest::default(),
            hosts: Arc::new(Mutex::new(hosts)),
            shown: Arc::default(),
            asked: Arc::default(),
            tunnels: Listeners::default(),
        }
    }

    fn line(facts: &Facts) -> String {
        json!({"facts": facts}).to_string()
    }

    #[test]
    fn tab_goes_around_the_machines_that_answered() {
        let (near, far, off) = (host("near"), host("far"), host("off"));
        let fleet = fleet(vec![Arc::clone(&near), Arc::clone(&far), off]);
        let name = |facts: &Facts| facts.name().as_str().to_owned();
        assert!(fleet.answer(&Ask::NextMachine, &Name::fit("desk")).is_some(), "nobody answered, so say so");
        near.hear(&line(&sample::facts()));
        far.hear(&line(&sample::facts()));
        let mut seen = vec![];
        for _ in 0..4 {
            let facts = fleet.facts(sample::facts());
            seen.push(name(&facts));
            assert_eq!(fleet.answer(&Ask::NextMachine, facts.name()), None);
        }
        assert_eq!(seen, ["desk", "near", "far", "desk"]);

        // Now "near" is chosen. Two quick presses, before the screen has caught up.
        for _ in 0..2 {
            let _ = fleet.answer(&Ask::NextMachine, &Name::fit("desk"));
        }
        assert_eq!(name(&fleet.facts(sample::facts())), "desk");
    }

    #[test]
    fn a_chosen_machine_is_shown_and_silent_ones_are_counted() {
        let (near, far, off) = (host("near"), host("far"), host("off"));
        let fleet = fleet(vec![Arc::clone(&near), Arc::clone(&far), off]);
        let name = |facts: &Facts| facts.name().as_str().to_owned();
        near.hear(&line(&sample::facts()));
        far.hear(&line(&sample::facts()));
        assert_eq!(fleet.answer(&Ask::Machine(Name::fit("far")), &Name::fit("desk")), None);
        assert_eq!(name(&fleet.facts(sample::facts())), "far");
        assert_eq!(fleet.answer(&Ask::Machine(Name::fit("desk")), &Name::fit("far")), None);
        assert_eq!(name(&fleet.facts(sample::facts())), "desk");
        let screen = || {
            let mut view = look::View::default();
            let facts = fleet.facts(sample::facts());
            view.press(look::Key::Char('m'), &facts);
            view.draw(&facts, 80, 24).text()
        };
        assert!(screen().contains("Looking for your other machines"));
        *lock(&fleet.asked) = Some(true);
        assert!(screen().contains("No answer from rextop on off"), "{}", screen());
    }

    #[test]
    fn a_tab_is_only_shown_in_an_app_we_are_sure_about() {
        let client = |kind: &str, label: &str, id: &str, node: Value| json!({"client_id": id, "info": {"kind": kind, "label": label}, "principal": {"node": node}, "connection_state": "connected"});
        let list = |clients: &[Value]| json!({"clients": clients});
        let here = list(&[client("app", "laptop", "1", Value::Null), client("cli", "", "2", Value::Null)]);
        let (mine, asking) = (client("app", "laptop", "a", "home".into()), client("cli", "", "c", "home".into()));
        let phone = client("app", "phone", "p", "phone".into());
        assert_eq!(same_app(&here, &list(&[mine.clone(), asking.clone(), phone])).as_deref(), Some("a"));
        assert_eq!(same_app(&here, &list(&[client("app", "laptop", "b", "work".into()), asking.clone()])), None, "a namesake on another machine");
        assert_eq!(same_app(&here, &list(&[mine.clone(), mine.clone(), asking.clone()])), None, "two of them");
        let far = list(&[client("app", "laptop", "1", "home".into())]);
        assert_eq!(same_app(&far, &list(std::slice::from_ref(&mine))).as_deref(), Some("a"), "the app is on a third machine");
        assert_eq!(same_app(&list(&[mine.clone(), mine.clone()]), &list(&[mine, asking])), None, "two apps look at this session");
        let place = Place { session: "s".into(), window: "w".into() };
        assert_eq!(Place::receive(&place.send()), Some(place));
        assert_eq!(Place::receive(&Value::Null), None, "an older rextop doesn't say");
    }

    #[test]
    fn a_machine_that_went_silent_is_last_seen_and_nothing_more() {
        let far = host("far");
        far.hear(&line(&sample::facts()));
        let ago = SystemTime::now() - Duration::from_secs(600);
        if let Some((_, heard)) = &mut lock(&far.link).seen {
            *heard = ago;
        }
        assert_eq!(far.facts().expect("facts").memory().minutes_old, 10);
        far.hear(&json!({"memory": Memory { total_mb: 100, free_mb: 7, waiting: false, minutes_old: 0 }}).to_string());
        let memory = far.facts().expect("facts").memory();
        assert_eq!((memory.free_mb, memory.minutes_old), (7, 0));
    }

    #[test]
    fn what_is_asked_goes_to_the_machine_on_screen() {
        let far = host("far");
        far.hear(&line(&sample::facts()));
        let fleet = fleet(vec![Arc::clone(&far)]);
        let copy = Ask::CopyBrief(look::Scope::WholeMachine);
        let here = fleet.answer(&copy, &Name::fit("desk")).expect("reply");
        assert_eq!(here.note.as_str(), "Nothing to copy yet");
        assert!(fleet.answer(&copy, &Name::fit("far")).expect("reply").note.as_str().contains("far didn't answer"));

        let (near_end, far_end) = UnixStream::pair().expect("pair");
        lock(&far.link).stream = Some(near_end);
        let listening = Arc::clone(&far);
        thread::spawn(move || {
            let asked = BufReader::new(far_end).lines().next().expect("line").expect("text");
            assert!(asked.contains("CopyBrief"), "{asked}");
            listening.hear(r#"{"reply":{"note":"An older answer","copy":"wrong"},"id":0}"#);
            // Something else is asked before the first answer is here.
            let (send, _other) = mpsc::channel();
            lock(&listening.link).waiting.insert(99, send);
            let id = &serde_json::from_str::<Value>(&asked).expect("json")["id"];
            listening.hear(&json!({"reply": {"note": "Copied over there", "copy": "text"}, "id": id}).to_string());
        });
        assert_eq!(fleet.answer(&copy, &Name::fit("far")).expect("reply").copy.as_deref(), Some("text"));
    }

    #[test]
    fn one_question_never_waits_forever() {
        let ask = |answers: &'static str, patience: u64| {
            let (here, there) = UnixStream::pair().expect("pair");
            let lines = BufReader::new(here.try_clone().expect("clone")).lines();
            thread::spawn(move || {
                say(&there, &json!({"memory": 1})).expect("said");
                if !answers.is_empty() {
                    say(&there, &serde_json::from_str(answers).expect("json")).expect("said");
                }
                // Like a helper that stays connected and has other news.
                while say(&there, &json!({"memory": 2})).is_ok() {
                    thread::sleep(Duration::from_millis(20));
                }
            });
            let start = Instant::now();
            let found = read_until(&here, lines, Duration::from_millis(patience), |message| Some(message.get("text")?.as_str().map(str::to_owned)));
            assert!(start.elapsed() < Duration::from_secs(5));
            found
        };
        assert_eq!(ask(r#"{"text": "all fine"}"#, 60_000).as_deref(), Some("all fine"));
        assert_eq!(ask(r#"{"text": null}"#, 60_000), None, "null is an answer");
        assert_eq!(ask("", 100), None, "an older rextop never answers");

        let (here, _silent) = UnixStream::pair().expect("pair");
        let lines = BufReader::new(here.try_clone().expect("clone")).lines();
        here.set_read_timeout(Some(Duration::from_secs(60))).expect("set");
        let start = Instant::now();
        assert_eq!(read_until(&here, lines, Duration::from_millis(100), |_| Some(Some(()))), None);
        assert!(start.elapsed() < Duration::from_secs(5), "one that says nothing at all");
    }

    #[test]
    fn one_machine_with_two_names_is_there_once() {
        let mut finder = Finder {
            hosts: Arc::default(),
            tunnels: Listeners::default(),
            here: Name::fit("desk"),
            labels: BTreeSet::new(),
            machines: BTreeSet::from(["me".to_owned()]),
        };
        assert!(finder.new_one("my own name", "me").is_none());
        assert!(finder.new_one("far", "aaaa-1").is_some());
        assert!(finder.new_one("far too", "aaaa-1").is_none());
        assert_eq!(finder.new_one("desk", "bbbb-2").expect("another").name.as_str(), "bbbb desk");
    }
}
