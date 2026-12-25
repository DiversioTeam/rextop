//! Answers rextop on the owner's other machines: hands over the facts, and does here what is asked for there.
//!
//! Rex starts this when somebody looks, and it ends by itself when nobody does. The socket is in a folder only the owner
//! may open, and Rex carries it to the other machine.

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use look::Facts;
use serde_json::{Value, json};

use crate::collect::{Collector, Latest, Look, MEMORY_EVERY};
use crate::command::{self, Door, Rex};

/// What both sides must agree on. Counts up when anything they send each other changes.
pub const VERSION: u64 = 4;
/// Something is said at least this often, so silence means the connection is gone.
pub const HEARTBEAT: Duration = Duration::from_secs(20);
/// After the last viewer left.
const LINGER: Duration = Duration::from_secs(60);

/// Reading very many temporary files takes this long at most.
pub const COUNTING: Duration = Duration::from_secs(45);

struct Viewer {
    stream: Arc<Mutex<UnixStream>>,
    /// Has not seen any facts yet.
    new: bool,
    gone: bool,
}

#[derive(Clone, Default)]
struct Viewers(Arc<Mutex<Vec<Viewer>>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One message on one line.
///
/// # Errors
/// When the other side is gone.
pub fn say(mut stream: &UnixStream, message: &Value) -> io::Result<()> {
    stream.write_all(format!("{message}\n").as_bytes())
}

impl Viewers {
    /// Greets a viewer and does what it asks for, until it leaves.
    fn welcome(&self, stream: UnixStream, latest: &Latest) -> io::Result<()> {
        // A viewer that stopped reading must not hold up the others.
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        say(&stream, &json!({"rextop": VERSION}))?;
        // What is known already, so nobody waits for the next reading. That one follows in any case.
        if let Some(facts) = latest.facts() {
            say(&stream, &json!({"facts": facts}))?;
        }
        let lines = BufReader::new(stream.try_clone()?).lines();
        let stream = Arc::new(Mutex::new(stream));
        lock(&self.0).push(Viewer { stream: Arc::clone(&stream), new: true, gone: false });
        for line in lines.map_while(Result::ok) {
            let mut message: Value = serde_json::from_str(&line).unwrap_or_default();
            if let Some(look) = message["want"].as_str().and_then(Look::from_word) {
                let start = Instant::now();
                let mut text = latest.text(look);
                while text.is_none() && start.elapsed() < COUNTING {
                    thread::sleep(Duration::from_millis(200));
                    text = latest.text(look);
                }
                say(&lock(&stream), &json!({"text": text}))?;
                continue;
            }
            let Ok(ask) = serde_json::from_value(message["ask"].take()) else { continue };
            let (reply, place) = latest.answer(&ask);
            say(&lock(&stream), &json!({"reply": reply, "place": place.map(|place| place.send()), "id": message["id"]}))?;
        }
        for viewer in lock(&self.0).iter_mut().filter(|viewer| Arc::ptr_eq(&viewer.stream, &stream)) {
            viewer.gone = true;
        }
        Ok(())
    }

    /// Hands out what is new. Returns whether anybody is there.
    fn tell(&self, facts: &Facts, changed: bool, news: bool) -> bool {
        let mut viewers = lock(&self.0);
        for viewer in viewers.iter_mut() {
            let message = if viewer.new || changed {
                json!({"facts": facts})
            } else if news {
                json!({"memory": facts.memory()})
            } else {
                continue;
            };
            viewer.new = false;
            let stream = lock(&viewer.stream);
            if say(&stream, &message).is_err() {
                viewer.gone = true;
                // Wakes the thread that waits for its questions, so it ends too.
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
        viewers.retain(|viewer| !viewer.gone);
        !viewers.is_empty()
    }
}

/// Closes the connections through Rex that led here. Viewers end their own, so these are from ones that crashed.
fn close_forwards() {
    let sessions = Rex::Sessions.ask().unwrap_or_default();
    for session in sessions["sessions"].as_array().into_iter().flatten().filter_map(|session| session["session_id"].as_str()) {
        let forwards = Rex::Forwards(session).ask().unwrap_or_default();
        let ours = |forward: &&Value| forward["connect"].as_str().is_some_and(|end| end.ends_with(command::SOCKET));
        for block in forwards["forwards"].as_array().into_iter().flatten().filter(ours).filter_map(|forward| forward["block_id"].as_str()) {
            let _ = Rex::EndForward(session, block).run();
        }
    }
}

/// Serves until nobody has looked for a minute.
///
/// # Errors
/// When there is no place for the socket, or this system can't be read.
pub fn serve() -> io::Result<()> {
    // Another one is already doing this.
    let Some(door) = Door::open(command::socket().ok_or(io::ErrorKind::NotFound)?)? else { return Ok(()) };
    let listener = door.listener.try_clone()?;
    let mut collector = Collector::new()?;
    let (latest, listeners, viewers) = (collector.latest(), collector.listeners(), Viewers::default());
    let hall = viewers.clone();
    thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let (hall, latest) = (hall.clone(), latest.clone());
            thread::spawn(move || hall.welcome(stream, &latest));
        }
    });
    // The first answer may be the only one, and use of the processor needs two readings this far apart.
    thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    let (mut watched, mut said, mut last) = (Instant::now(), Instant::now(), None::<Facts>);
    while watched.elapsed() < LINGER {
        let facts = collector.collect();
        let changed = !last.as_ref().is_some_and(|last| last.same_items(&facts));
        let news = last.as_ref().is_none_or(|last| last.memory() != facts.memory()) || said.elapsed() >= HEARTBEAT;
        if viewers.tell(&facts, changed, news) {
            watched = Instant::now();
        }
        if changed || news {
            said = Instant::now();
        }
        last = Some(facts);
        thread::sleep(MEMORY_EVERY);
    }
    // First, so that whoever comes now waits for a new rextop instead of this one.
    door.close();
    listeners.end();
    close_forwards();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn only_one_answers_and_the_next_can_follow() {
        let path = std::env::temp_dir().join(format!("rextop-door-{}", std::process::id())).join("serve.sock");
        let open = |path: &Path| Door::open(path.to_path_buf()).expect("a place");
        let doors: Vec<Option<Door>> = thread::scope(|scope| {
            let all: Vec<_> = (0..8).map(|_| scope.spawn(|| open(&path))).collect();
            all.into_iter().map(|one| one.join().expect("opened")).collect()
        });
        assert_eq!(doors.iter().flatten().count(), 1, "several opened it at once");
        assert!(UnixStream::connect(&path).is_ok(), "the one that has it can't be reached");
        doors.iter().flatten().for_each(Door::close);
        let next = thread::spawn({
            let path = path.clone();
            move || open(&path).is_some()
        });
        thread::sleep(Duration::from_millis(250));
        assert!(!next.is_finished(), "it must wait for the one that is ending");
        drop(doors);
        assert!(next.join().expect("opened"));
    }

    #[test]
    fn a_viewer_gets_everything_once_and_then_only_what_is_new() {
        let (here, there) = UnixStream::pair().expect("pair");
        let viewers = Viewers::default();
        let door = viewers.clone();
        thread::spawn(move || door.welcome(here, &Latest::default()));
        let lines = BufReader::new(there.try_clone().expect("clone")).lines().map_while(Result::ok);
        let (send, heard) = std::sync::mpsc::channel();
        thread::spawn(move || lines.for_each(|line| send.send(line).unwrap_or_default()));
        let next = || serde_json::from_str::<Value>(&heard.recv_timeout(Duration::from_secs(5)).expect("line")).expect("json");
        assert_eq!(next()["rextop"], VERSION);
        let facts = crate::sample::facts();
        let start = Instant::now();
        while !viewers.tell(&facts, false, false) {
            assert!(start.elapsed() < Duration::from_secs(5), "nobody was welcomed");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(serde_json::from_value::<Facts>(next()["facts"].take()).expect("facts"), facts);
        viewers.tell(&facts, false, false);
        viewers.tell(&facts, false, true);
        assert_eq!(serde_json::from_value::<look::Memory>(next()["memory"].take()).expect("memory"), facts.memory());

        say(&there, &json!({"ask": look::Ask::CopyBrief(look::Scope::WholeMachine)})).expect("asked");
        assert_eq!(next()["reply"]["note"], "Nothing to copy yet");
        there.shutdown(std::net::Shutdown::Both).expect("left");
        let start = Instant::now();
        while viewers.tell(&facts, false, false) {
            assert!(start.elapsed() < Duration::from_secs(5), "a viewer that left is still counted");
            thread::sleep(Duration::from_millis(5));
        }
    }
}
