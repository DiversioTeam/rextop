//! Finds temporary files that are held in memory. On a disk they cost no memory, so then there is nothing to find.

use std::collections::{BTreeMap, BTreeSet};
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

#[cfg(unix)]
fn kb_and_changed(path: &Path) -> (u64, i64) {
    use std::os::unix::fs::MetadataExt;
    let Ok(info) = fs::symlink_metadata(path) else { return (0, 0) };
    let mut total = (info.blocks() / 2, info.mtime());
    if info.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            let (kb, changed) = kb_and_changed(&entry.path());
            total = (total.0 + kb, total.1.max(changed));
        }
    }
    total
}

#[cfg(not(unix))]
const fn kb_and_changed(_: &Path) -> (u64, i64) {
    (0, 0)
}

/// Every path in the folder that one of these programs works in, has open or names in its command.
fn open_paths<'a>(programs: impl Iterator<Item = (u32, &'a str)>) -> BTreeSet<PathBuf> {
    let mut open = BTreeSet::new();
    let mut add = |path: &Path| {
        if path.starts_with(FOLDER) {
            // With the folders above it, so asking about a folder is one look.
            open.extend(path.ancestors().map(Path::to_path_buf));
        }
    };
    for (pid, command) in programs {
        let base = PathBuf::from(format!("/proc/{pid}"));
        let files = fs::read_dir(base.join("fd")).into_iter().flatten().flatten().map(|entry| entry.path());
        files.chain([base.join("cwd")]).filter_map(|link| fs::read_link(link).ok()).for_each(|path| add(&path));
        command.split([' ', '=', ':', ',', '"', '\'']).for_each(|word| add(Path::new(word)));
    }
    open
}

fn inside(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What to look at one by one. Claude keeps the files of all its sessions in one folder: there, each session counts.
fn entries() -> impl Iterator<Item = (String, PathBuf)> {
    inside(Path::new(FOLDER)).flat_map(|path| {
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

/// What is there, alike names together. Open ones and old ones are kept apart, so a busy folder doesn't hide the finished ones.
#[must_use]
pub fn scan<'a>(programs: impl Iterator<Item = (u32, &'a str)>, old_before: i64) -> Vec<Temp> {
    if !in_memory() {
        return vec![];
    }
    let open = open_paths(programs);
    let mut groups = BTreeMap::<(String, bool, bool), Temp>::new();
    for (name, path) in entries() {
        let (kb, changed) = kb_and_changed(&path);
        let (open, old) = (open.contains(&path), changed < old_before);
        let group = groups.entry((name.clone(), open, old)).or_insert_with(|| Temp { name, path: path.display().to_string(), open, old, ..Temp::default() });
        (group.count, group.kb, group.changed) = (group.count + 1, group.kb + kb, group.changed.max(changed));
    }
    groups.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::shared_name;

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
}
