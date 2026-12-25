//! Reads the owner's programs, and which Rex tab each one came from.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use look::Memory;
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind, get_current_pid};

use crate::command;
use crate::reading::{Process, units};

/// On Linux this looks at every open file of every program.
const NETWORK_EVERY: Duration = Duration::from_secs(60);

/// Who uses the network. `None` when the system doesn't say: then nobody may be called unconnected.
type Network = Option<Sockets>;

#[derive(Clone, Default)]
struct Sockets {
    listening: BTreeMap<u32, BTreeSet<u16>>,
    /// Has someone connected to a port of its own.
    visited: BTreeSet<u32>,
    /// Has any connection.
    connected: BTreeSet<u32>,
}

/// Keeps what is needed between two readings.
pub struct Processes {
    system: System,
    /// The tab and the agent folders of each program, by number and start. A program can't change where it came from.
    tabs: BTreeMap<(u32, u64), Inherited>,
    /// Who listens on what, and who has someone connected.
    network: Option<(Instant, Network)>,
}

impl Processes {
    /// Gets ready.
    ///
    /// # Errors
    /// When this system can't be read at all.
    pub fn new() -> std::io::Result<Self> {
        let system = System::new_with_specifics(RefreshKind::nothing().with_memory(MemoryRefreshKind::everything())).map_err(std::io::Error::other)?;
        Ok(Self { system, tabs: BTreeMap::new(), network: None })
    }
}

/// On Linux, what this program made itself and is in memory now. Exact shares of shared memory exist too, but asking for
/// them takes seconds with a large browser open. macOS keeps this number itself.
#[cfg(target_os = "linux")]
fn own_kb(pid: u32, kb: u64) -> u64 {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let of = |key| text.lines().find_map(|line| line.strip_prefix(key)?.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok());
    of("RssAnon:").unwrap_or(kb)
}

#[cfg(target_os = "macos")]
fn own_kb(pid: u32, kb: u64) -> u64 {
    let usage = i32::try_from(pid).ok().and_then(|pid| libproc::pid_rusage::pidrusage::<libproc::pid_rusage::RUsageInfoV2>(pid).ok());
    usage.map_or(kb, |usage| usage.ri_phys_footprint / 1024)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const fn own_kb(_: u32, kb: u64) -> u64 {
    kb
}

/// On Linux, Rex gives each terminal its own group, which programs can't leave by accident.
#[cfg(target_os = "linux")]
fn group_tab(pid: u32) -> Option<String> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let id = text.split("/terminal-").nth(1)?.get(..36)?;
    Some(format!("block:{id}"))
}

#[cfg(not(target_os = "linux"))]
const fn group_tab(_: u32) -> Option<String> {
    None
}

/// The variables that tell an agent where to keep its settings and its sign-in. Whoever is signed in there pays.
pub const HOMES: [&str; 3] = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "PI_CODING_AGENT_DIR"];

/// What a new program was given by whoever started it: its tab, and where its agent keeps its sign-in.
type Inherited = (Option<String>, Option<BTreeMap<String, String>>);

/// One line of an environment, if it is one we keep.
fn kept(entry: &str) -> Option<(&str, &str)> {
    let (name, value) = entry.split_once('=')?;
    (name == "REX_BLOCK" || HOMES.contains(&name)).then_some((name, value)).filter(|(_, value)| !value.is_empty())
}

/// What leaves an environment: the tab, and the agent folders. A program that runs always has an environment, so an
/// empty one was not readable, and then the folders are not known. That is not the same as none being set.
fn leave<'a>(environment: impl Iterator<Item = &'a str>) -> Inherited {
    let mut entries = environment.peekable();
    let readable = entries.peek().is_some();
    let mut found: BTreeMap<String, String> = entries.filter_map(kept).map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
    (found.remove("REX_BLOCK"), readable.then_some(found))
}

/// The tabs and agent folders in the environment of new programs. Environments hold secrets: they are read into a list
/// that is dropped here, and only these names leave this function.
fn inherited(new: &[Pid]) -> BTreeMap<u32, Inherited> {
    let Ok(mut short_lived) = System::new() else { return BTreeMap::new() };
    let kind = ProcessRefreshKind::nothing().without_tasks().with_environ(UpdateKind::Always);
    short_lived.refresh_processes_specifics(ProcessesToUpdate::Some(new), true, kind);
    let read = |process: &sysinfo::Process| leave(process.environ().iter().filter_map(|entry| entry.to_str()));
    short_lived.processes().iter().map(|(pid, process)| (pid.as_u32(), read(process))).collect()
}

/// What is left after apps, the system and squeezed memory, as Activity Monitor counts it. The number other tools call
/// "available" includes memory that apps still use.
fn mac_free_kb(text: &str, total: u64) -> Option<u64> {
    let page = text.split("page size of ").nth(1)?.split(' ').next()?.parse::<u64>().ok()? / 1024;
    let of = |key: &str| {
        Some(
            text.lines()
                .find_map(|line| line.trim_start_matches('"').strip_prefix(key))?
                .trim_start_matches(['"', ':'])
                .trim()
                .trim_end_matches('.')
                .parse::<u64>()
                .ok()?
                * page,
        )
    };
    let used = (of("Anonymous pages")? + of("Pages wired down")? + of("Pages occupied by compressor")?).saturating_sub(of("Pages purgeable")?);
    Some(total.saturating_sub(used))
}

#[cfg(target_os = "linux")]
fn waiting() -> bool {
    let text = std::fs::read_to_string("/proc/pressure/memory").unwrap_or_default();
    let average = text.split_whitespace().find_map(|word| word.strip_prefix("avg60=")?.parse::<f32>().ok());
    average.is_some_and(|percent| percent >= 10.0)
}

#[cfg(not(target_os = "linux"))]
const fn waiting() -> bool {
    false
}

#[cfg(not(target_os = "freebsd"))]
fn network() -> Network {
    use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
    let sockets = get_sockets_info(AddressFamilyFlags::all(), ProtocolFlags::TCP).ok()?;
    let (mut found, mut visits) = (Sockets::default(), vec![]);
    let mut ports = BTreeSet::new();
    for socket in &sockets {
        let ProtocolSocketInfo::Tcp(tcp) = &socket.protocol_socket_info else { continue };
        for pid in &socket.associated_pids {
            if tcp.state == TcpState::Listen {
                ports.insert(tcp.local_port);
                found.listening.entry(*pid).or_default().insert(tcp.local_port);
            } else if tcp.state == TcpState::Established {
                found.connected.insert(*pid);
                visits.push((*pid, tcp.local_port));
            }
        }
    }
    // Often one program listens and another one of the same server answers.
    found.visited = visits.into_iter().filter(|(_, port)| ports.contains(port)).map(|(pid, _)| pid).collect();
    Some(found)
}

#[cfg(target_os = "freebsd")]
const fn network() -> Network {
    None
}

impl Processes {
    /// The machine's memory, and the size and use of its swap in KB.
    pub fn memory(&mut self) -> (Memory, (u64, u64)) {
        self.system.refresh_memory();
        let (total, free) = (self.system.total_memory() / 1024, self.system.available_memory() / 1024);
        let free = if cfg!(target_os = "macos") { command::mac_memory().and_then(|text| mac_free_kb(&text, total)).unwrap_or(free) } else { free };
        let memory = Memory { total_mb: units(total), free_mb: units(free), waiting: waiting(), minutes_old: 0 };
        (memory, (self.system.total_swap() / 1024, self.system.used_swap() / 1024))
    }

    /// The owner's programs. The first reading knows no CPU use yet.
    pub fn read(&mut self) -> Vec<Process> {
        let kind = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_memory()
            .with_cpu()
            .with_user(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet);
        self.system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let me = get_current_pid().ok().and_then(|pid| self.system.process(pid)).and_then(sysinfo::Process::user_id);
        let mine: Vec<_> = self.system.processes().values().filter(|process| process.user_id() == me && process.thread_kind().is_none()).collect();
        let key = |process: &sysinfo::Process| (process.pid().as_u32(), process.start_time());
        let new: Vec<Pid> = mine.iter().filter(|process| !self.tabs.contains_key(&key(process))).map(|process| process.pid()).collect();
        if !new.is_empty() {
            let mut inherited = inherited(&new);
            for process in mine.iter().filter(|process| new.contains(&process.pid())) {
                let pid = process.pid().as_u32();
                let (tab, homes) = inherited.remove(&pid).unwrap_or_default();
                self.tabs.insert(key(process), (group_tab(pid).or(tab), homes));
            }
        }
        let alive: BTreeSet<_> = mine.iter().map(|process| key(process)).collect();
        self.tabs.retain(|key, _| alive.contains(key));
        if self.network.as_ref().is_none_or(|(when, _)| when.elapsed() >= NETWORK_EVERY) {
            self.network = Some((Instant::now(), network()));
        }
        let sockets = self.network.as_ref().and_then(|(_, network)| network.as_ref());
        let read = |process: &&sysinfo::Process| {
            let pid = process.pid().as_u32();
            let words: Vec<_> = process.cmd().iter().map(|word| word.to_string_lossy()).collect();
            Process {
                pid,
                parent: process.parent().map_or(0, Pid::as_u32),
                started: process.start_time(),
                name: process.exe().and_then(|path| path.file_name()).unwrap_or_else(|| process.name()).to_string_lossy().into_owned(),
                command: words.join(" "),
                folder: process.cwd().map(|path| path.display().to_string()).unwrap_or_default(),
                kb: own_kb(pid, process.memory() / 1024),
                cpu: process.cpu_usage(),
                tab: self.tabs.get(&key(process)).and_then(|(tab, _)| tab.clone()),
                homes: self.tabs.get(&key(process)).and_then(|(_, homes)| homes.clone()),
                // Hundredths of a second for every second: more than one percent.
                busy_before: process.accumulated_cpu_time() / 10 > process.run_time(),
                ports: sockets.and_then(|sockets| sockets.listening.get(&pid)).into_iter().flatten().copied().collect(),
                visited: sockets.is_some_and(|sockets| sockets.visited.contains(&pid)),
                connected: sockets.is_none_or(|sockets| sockets.connected.contains(&pid)),
            }
        };
        let mut read: Vec<Process> = mine.iter().map(read).collect();
        for process in &mut read {
            if let Some(name) = process.name.strip_suffix(".exe") {
                process.name = name.to_owned();
            }
        }
        read
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_tab_and_the_agent_folders_leave_an_environment() {
        let kept = |entry| super::kept(entry);
        assert_eq!(kept("REX_BLOCK=block:1"), Some(("REX_BLOCK", "block:1")));
        assert_eq!(kept("CODEX_HOME=/work/accounts/codex=two"), Some(("CODEX_HOME", "/work/accounts/codex=two")));
        for entry in ["API_TOKEN=secret", "CLAUDE_CONFIG_DIR=", "MY_CODEX_HOME=/x", "CODEX_HOME", "codex_home=/x"] {
            assert_eq!(kept(entry), None, "{entry}");
        }
    }

    #[test]
    fn an_environment_that_could_not_be_read_says_nothing_about_folders() {
        use std::collections::BTreeMap;
        let leave = |entries: &[&str]| super::leave(entries.iter().copied());
        assert_eq!(leave(&[]), (None, None), "not readable is not the same as nothing set");
        assert_eq!(leave(&["PATH=/bin", "API_TOKEN=secret"]), (None, Some(BTreeMap::new())));
        let moved = BTreeMap::from([("CODEX_HOME".to_owned(), "/accounts/two".to_owned())]);
        assert_eq!(leave(&["PATH=/bin", "REX_BLOCK=block:1", "CODEX_HOME=/accounts/two"]), (Some("block:1".to_owned()), Some(moved)));
    }

    #[test]
    fn free_memory_on_a_mac_leaves_out_what_apps_still_use() {
        let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 10.\nPages inactive: 9000.\n\
            Pages wired down:   100.\nPages purgeable:  50.\nAnonymous pages:   300.\nPages occupied by compressor:  150.\n";
        assert_eq!(super::mac_free_kb(text, 16 * 1000), Some(16 * 500));
        assert_eq!(super::mac_free_kb("something else", 1), None);
    }
}
