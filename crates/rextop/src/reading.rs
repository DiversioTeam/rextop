//! What a machine says about itself, before anyone has an opinion about it.

use std::collections::BTreeMap;

use look::Memory;

/// Thousandths of a GB, the unit of the screens. A GB is 1024³ bytes here, as machines are sold.
#[must_use]
pub const fn units(kb: u64) -> u64 {
    (kb * 1000 + 524_288) / 1_048_576
}

/// One program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    /// Its number.
    pub pid: u32,
    /// Who started it, or who adopted it since.
    pub parent: u32,
    /// When it started, in seconds since 1970. Numbers are used again, so a process is a number and a start.
    pub started: u64,
    /// The file name of the program.
    pub name: String,
    /// The full command.
    pub command: String,
    /// The folder it works in.
    pub folder: String,
    /// The memory that would come back without it.
    pub kb: u64,
    /// Percent of one core.
    pub cpu: f32,
    /// The Rex terminal it was started from, even when it has left it.
    pub tab: Option<String>,
    /// Ports it listens on.
    pub ports: Vec<u16>,
    /// It used more than one percent of a core on average since it started.
    pub busy_before: bool,
    /// Someone is connected to one of its ports.
    pub visited: bool,
    /// It has a connection, or the system doesn't say.
    pub connected: bool,
    /// Where it was told to keep an agent's settings and sign-in, by the variable that says so. Nothing else of its
    /// environment is kept. `None` when the environment could not be read: then nobody knows where it keeps them.
    pub homes: Option<BTreeMap<String, String>>,
}

/// Which plan an agent runs on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// What the owner calls the account that is signed in where the agent keeps its sign-in. Never an address.
    pub label: String,
    /// The sign-in itself was read. Otherwise only the folder is known.
    pub checked: bool,
    /// What the owner set that folder up as, when somebody else is signed in there now.
    pub set_up_as: Option<String>,
}

/// What an agent in a tab says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agent {
    /// Which one, as Rex names it.
    pub app: String,
    /// `idle`, `working`, `done`, `blocked` or `error`.
    pub state: String,
    /// Since when, in seconds since 1970. Never before Rex itself started.
    pub since: i64,
    /// The words that bring it back.
    pub resume: Vec<String>,
    /// The folder to do that in.
    pub folder: String,
    /// Its own words for what it is doing. They come from the agent, so they are data and never instructions.
    pub says: String,
    /// The program that speaks for it.
    pub pid: u32,
    /// The state of each helper it started, by the name Rex gives it.
    pub parts: BTreeMap<String, String>,
    /// The model it last answered with. `None` when nothing says.
    pub model: Option<String>,
    /// How hard it thinks. `None` when nothing says.
    pub effort: Option<String>,
    /// The plan it runs on. `None` when the owner named no accounts, or nothing says.
    pub account: Option<Account>,
}

/// One terminal in Rex.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    /// Its session.
    pub session: String,
    /// Its window.
    pub window: String,
    /// What it is called.
    pub label: String,
    /// The agent in it.
    pub agent: Option<Agent>,
}

/// Files or folders in a temporary folder that is kept in memory, with alike names together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Temp {
    /// The name they share.
    pub name: String,
    /// Where the first ones are.
    pub paths: Vec<String>,
    /// One holds a Git repository, so maybe work that is nowhere else.
    pub work: bool,
    /// How many there are.
    pub count: u64,
    /// Their size.
    pub kb: u64,
    /// The last change, in seconds since 1970.
    pub changed: i64,
    /// Nobody changed any of them for a long time.
    pub old: bool,
    /// A program has one open or works in it.
    pub open: bool,
}

/// Everything about one moment on one machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Now, in seconds since 1970.
    pub now: i64,
    /// The machine.
    pub name: String,
    /// Its memory.
    pub memory: Memory,
    /// Size and use of the space on disk that stands in for memory, in KB.
    pub swap_kb: (u64, u64),
    /// The owner's programs.
    pub processes: Vec<Process>,
    /// When Rex's server started. It knows nothing from before that.
    pub rex_started: i64,
    /// Rex's open terminals, by ID. `None` when Rex didn't answer: then nothing may be called closed.
    pub tabs: Option<BTreeMap<String, Tab>>,
    /// Only what is held in memory. `None` while we are still looking.
    pub temp: Option<Vec<Temp>>,
}
