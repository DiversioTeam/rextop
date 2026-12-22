//! Finds temporary files that are held in memory. On a disk they cost no memory, so then there is nothing to find.

use std::collections::BTreeSet;
use std::collections::btree_map::{BTreeMap, Entry};
use std::fs;
use std::path::{Path, PathBuf};

use crate::reading::Temp;

const FOLDER: &str = "/tmp";

/// `/tmp` is a memory file system.
#[must_use]
pub fn in_memory() -> bool {
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    mounts.lines().any(|line| {
        let mut words = line.split(' ').skip(1);
        words.next() == Some(FOLDER) && words.next() == Some("tmpfs")
    })
}

/// The part of a name that tools share between runs: `shots-8KxQ2a` becomes `shots`.
#[must_use]
pub fn shared_name(name: &str) -> &str {
    let mut short = name;
    while let Some(at) = short.rfind(['-', '_', '.']) {
        let end = &short[at + 1..];
        let random = end.len() >= 5 && end.chars().all(char::is_alphanumeric) && end.chars().any(|c| c.is_ascii_digit() || c.is_uppercase());
        if at == 0 || !(random || !end.is_empty() && end.chars().all(|c| c.is_ascii_digit())) {
            break;
        }
        short = &short[..at];
    }
    short
}

/// What one entry holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    kb: u64,
    changed: i64,
    /// There is a Git repository in it.
    work: bool,
}

#[cfg(unix)]
fn held(path: &Path, disk: u64, seen: &mut BTreeSet<u64>) -> Held {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(info) = fs::symlink_metadata(path) else { return Held::default() };
    // Another disk can be mounted inside, and one file can have several names.
    if info.dev() != disk || (info.nlink() > 1 && !info.is_dir() && !seen.insert(info.ino())) {
        return Held::default();
    }
    // A copy can keep its old date. The second one is when it was put here.
    let mut total = Held { kb: info.blocks() / 2, changed: info.mtime().max(info.ctime()), work: path.ends_with(".git") };
    if info.is_dir() {
        for path in inside(path) {
            let part = held(&path, disk, seen);
            total = Held { kb: total.kb + part.kb, changed: total.changed.max(part.changed), work: total.work || part.work };
        }
    }
    total
}

#[cfg(unix)]
fn disk(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    fs::metadata(path).map_or(0, |info| info.dev())
}

#[cfg(not(unix))]
const fn held(_: &Path, _: u64, _: &mut BTreeSet<u64>) -> Held {
    Held { kb: 0, changed: 0, work: false }
}

#[cfg(not(unix))]
const fn disk(_: &Path) -> u64 {
    0
}

/// Every path in the folder that one of these programs works in, has open, has loaded or names in its command.
fn open_paths<'a>(folder: &Path, programs: impl Iterator<Item = (u32, &'a str)>) -> BTreeSet<PathBuf> {
    let mut open = BTreeSet::new();
    let mut add = |path: &Path| {
        if path.starts_with(folder) {
            // With the folders above it, so asking about a folder is one look.
            open.extend(path.ancestors().map(Path::to_path_buf));
        }
    };
    let named = |text: &str, add: &mut dyn FnMut(&Path)| {
        text.split([' ', '=', ':', ',', '"', '\'', '\n']).filter(|word| word.starts_with('/')).for_each(|word| add(Path::new(word)))
    };
    for (pid, command) in programs {
        let base = PathBuf::from(format!("/proc/{pid}"));
        inside(&base.join("fd")).chain([base.join("cwd")]).filter_map(|link| fs::read_link(link).ok()).for_each(|path| add(&path));
        named(&fs::read_to_string(base.join("maps")).unwrap_or_default(), &mut add);
        named(command, &mut add);
    }
    named(&fs::read_to_string("/proc/net/unix").unwrap_or_default(), &mut add);
    open
}

fn inside(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What to look at one by one. Claude keeps the files of all its sessions in one folder: there, each session counts.
fn entries(folder: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    inside(folder).flat_map(|path| {
        let name = name_of(&path);
        let shared = shared_name(&name).to_owned();
        if shared == "claude" && path.is_dir() {
            let sessions = inside(&path).flat_map(|project| if project.is_dir() { inside(&project).collect() } else { vec![project] });
            sessions.map(|session| (shared.clone(), session)).collect()
        } else {
            vec![(shared, path)]
        }
    })
}

/// So many paths are kept as examples.
const EXAMPLES: usize = 5;
/// Smaller groups are shown together.
const SMALL_KB: u64 = 10_000;
/// The name for them.
pub const SMALL: &str = "Small files";

fn add(group: &mut Temp, other: Temp) {
    group.count += other.count;
    group.kb += other.kb;
    group.changed = group.changed.max(other.changed);
    group.work |= other.work;
    group.paths.extend(other.paths);
    group.paths.truncate(EXAMPLES);
}

/// What is there, alike names together. Open ones and old ones are kept apart, so a busy folder doesn't hide the finished ones.
#[must_use]
pub fn scan<'a>(programs: impl Iterator<Item = (u32, &'a str)>, old_before: i64) -> Vec<Temp> {
    if in_memory() { scan_folder(Path::new(FOLDER), programs, old_before) } else { vec![] }
}

fn scan_folder<'a>(folder: &Path, programs: impl Iterator<Item = (u32, &'a str)>, old_before: i64) -> Vec<Temp> {
    let (open, disk, mut seen) = (open_paths(folder, programs), disk(folder), BTreeSet::new());
    let mut groups = BTreeMap::<(String, bool, bool), Temp>::new();
    for (name, path) in entries(folder) {
        let found = held(&path, disk, &mut seen);
        let (open, old) = (open.contains(&path), found.changed < old_before);
        let one =
            Temp { name: name.clone(), paths: vec![path.display().to_string()], count: 1, kb: found.kb, changed: found.changed, old, work: found.work, open };
        match groups.entry((name, open, old)) {
            Entry::Vacant(place) => _ = place.insert(one),
            Entry::Occupied(mut group) => add(group.get_mut(), one),
        }
    }
    let (mut large, mut small) = (vec![], BTreeMap::<bool, Temp>::new());
    for group in groups.into_values() {
        if group.kb >= SMALL_KB || group.name == "claude" {
            large.push(group);
        } else {
            let open = group.open;
            // Without examples: they would say nothing about the others.
            let one = Temp { name: SMALL.to_owned(), old: false, paths: vec![], ..group };
            match small.entry(open) {
                Entry::Vacant(place) => _ = place.insert(one),
                Entry::Occupied(mut group) => add(group.get_mut(), one),
            }
        }
    }
    large.extend(small.into_values());
    large
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alike_names_are_shared() {
        for (name, shared) in [
            ("shots-8KxQ2a", "shots"),
            ("api-tests-5Ts73g", "api-tests"),
            ("claude-1000", "claude"),
            ("node-compile-cache", "node-compile-cache"),
            (".X11-unix", ".X11-unix"),
            ("run.2026.12", "run"),
            ("-", "-"),
            ("", ""),
        ] {
            assert_eq!(shared_name(name), shared);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_real_folder_is_read_right() {
        let folder = std::env::temp_dir().join(format!("rextop-scan-{}", std::process::id()));
        let make = |path: &str, kb: usize| {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().expect("inside")).expect("folder");
            fs::write(path, vec![1; kb * 1024]).expect("file");
        };
        make("shots-Ab12cd/a.png", 12_000);
        make("shots-Ef34gh/b.png", 12_000);
        make("clone-Ab12cd/.git/HEAD", 12_000);
        make("busy-Ab12cd/log", 12_000);
        make("claude-501/project/session/notes", 1);
        make("tiny", 1);
        fs::hard_link(folder.join("shots-Ab12cd/a.png"), folder.join("shots-Ef34gh/same.png")).expect("link");
        let command = format!("tail -f {}/busy-Ab12cd/log", folder.display());
        let found = scan_folder(&folder, [(0, command.as_str())].into_iter(), 0);
        let of = |name: &str| found.iter().find(|temp| temp.name == name).unwrap_or_else(|| panic!("no {name} in {found:?}"));
        assert_eq!(of("shots").count, 2);
        assert!((24_000..24_200).contains(&of("shots").kb), "a second name is no second file: {}", of("shots").kb);
        assert!(!of("shots").open && !of("shots").old && !of("shots").work);
        assert!(of("clone").work && of("busy").open);
        assert!(of("claude").paths[0].ends_with("project/session"));
        assert!(of(SMALL).paths.is_empty());
        assert!(scan_folder(&folder, std::iter::empty(), i64::MAX).iter().any(|temp| temp.name == "shots" && temp.old));
    }
}
