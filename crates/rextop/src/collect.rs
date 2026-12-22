//! Puts one reading together, and answers what the owner asks for.

use std::fs;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use look::{Ask, Facts, Reply, Scope, words};

use crate::brief::brief;
use crate::command::Rex;
use crate::history::{Past, folder};
use crate::judge::{Judged, Source, judge};
use crate::processes::Processes;
use crate::reading::{Reading, Temp};
use crate::{rex, temp};

/// Reading thousands of files is the slowest part, and they change little.
const TEMP_EVERY: Duration = Duration::from_secs(300);

/// Reads the machine again and again.
pub struct Collector {
    processes: Processes,
    past: Past,
    temp: Option<(Instant, Vec<Temp>)>,
    latest: Latest,
}

/// The last reading, shared with whoever answers the keys.
#[derive(Clone, Default)]
pub struct Latest(Arc<Mutex<Option<(Reading, Judged)>>>);

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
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
        Ok(Self { processes, past: Past::load(now()), temp: None, latest: Latest::default() })
    }

    /// Where the last reading is kept.
    #[must_use]
    pub fn latest(&self) -> Latest {
        self.latest.clone()
    }

    /// One reading.
    pub fn collect(&mut self) -> Facts {
        let tabs = rex::tabs();
        let processes = self.processes.read();
        if self.temp.as_ref().is_none_or(|(when, _)| when.elapsed() >= TEMP_EVERY) {
            self.temp = Some((Instant::now(), temp::scan(processes.iter().map(|process| (process.pid, process.command.as_str())))));
        }
        let temp = self.temp.as_ref().map(|(_, temp)| temp.clone()).unwrap_or_default();
        let (memory, swap_kb) = self.processes.memory();
        let name = sysinfo::System::host_name().unwrap_or_default();
        let name = name.split('.').next().unwrap_or_default().to_owned();
        let reading = Reading { now: now(), name, memory, swap_kb, processes, rex_started: rex::started(), tabs, temp };
        let judged = judge(&reading, self.past.shown(reading.now));
        // Without a place to save it, the history still works until rextop closes.
        let _ = self.past.note(reading.now, memory.free_mb, &judged.facts);
        let facts = judged.facts.clone();
        *self.latest.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((reading, judged));
        facts
    }
}

impl Latest {
    /// The brief for these items.
    #[must_use]
    pub fn brief(&self, scope: &Scope) -> Option<String> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        latest.as_ref().map(|(reading, judged)| brief(reading, judged, scope))
    }

    fn start(&self, agent: look::Agent, scope: &Scope) -> Option<()> {
        // A folder of its own: agents ask once whether they may trust it, and never remember that for the home folder.
        let folder = folder();
        let file = folder.join("brief.md");
        fs::create_dir_all(&folder).ok()?;
        fs::write(&file, self.brief(scope)?).ok()?;
        let message = format!("Read {} and do what it says. Change nothing until I say yes.", file.display());
        let here = std::env::var("REX_BLOCK").unwrap_or_default();
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tabs = latest.as_ref()?.0.tabs.as_ref()?;
        let session = tabs.get(&here).or_else(|| tabs.values().next())?.session.clone();
        drop(latest);
        Rex::Start(&session, &folder.display().to_string(), agent, &message).run().map(|_| ())
    }

    fn show(&self, id: look::Id) -> Option<()> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (reading, judged) = latest.as_ref()?;
        let Some(Source::Tab(block)) = judged.sources.get(&id) else { return None };
        let tab = reading.tabs.as_ref()?.get(block)?.clone();
        drop(latest);
        Rex::Show(&tab.session, &tab.window).run().map(|_| ())
    }

    /// Does what the owner asked for, and says how it went.
    #[must_use]
    pub fn answer(&self, ask: &Ask) -> Reply {
        let say = |note| Reply { note, copy: None };
        match ask {
            Ask::Start(agent, scope) => say(match self.start(*agent, scope) {
                Some(()) => words!(Fact, "Opened in a new tab. It will ask you before changing anything"),
                None => words!(Fact, "Rex could not open a new tab"),
            }),
            Ask::CopyBrief(scope) => {
                let copy = self.brief(scope);
                Reply {
                    note: if copy.is_some() {
                        words!(Fact, "Brief copied. Paste it into any agent on this machine")
                    } else {
                        words!(Fact, "Nothing to copy yet")
                    },
                    copy,
                }
            }
            Ask::GoToTab(id) => say(match self.show(*id) {
                Some(()) => words!(Fact, "Rex is showing that tab"),
                None => words!(Fact, "Rex could not show that tab"),
            }),
            Ask::NextMachine | Ask::Quit => say(words!(Fact, "There is only one machine")),
        }
    }
}
