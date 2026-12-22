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

fn top(path: &Path) -> Option<PathBuf> {
    path.strip_prefix(FOLDER).ok()?.components().next().map(|first| Path::new(FOLDER).join(first))
}

/// Everything in the folder that one of these programs works in, has open or names in its command.
fn open_paths<'a>(programs: impl Iterator<Item = (u32, &'a str)>) -> BTreeSet<PathBuf> {
    let mut open = BTreeSet::new();
    for (pid, command) in programs {
        let base = PathBuf::from(format!("/proc/{pid}"));
        let files = fs::read_dir(base.join("fd")).into_iter().flatten().flatten().map(|entry| entry.path());
        open.extend(files.chain([base.join("cwd")]).filter_map(|link| top(&fs::read_link(link).ok()?)));
        open.extend(command.split([' ', '=', ':', ',', '"', '\'']).filter_map(|word| top(Path::new(word))));
    }
    open
}

/// What is there, alike names together. Open ones are kept apart, so one busy folder doesn't hide the finished ones.
#[must_use]
pub fn scan<'a>(programs: impl Iterator<Item = (u32, &'a str)>) -> Vec<Temp> {
    if !in_memory() {
        return vec![];
    }
    let open = open_paths(programs);
    let mut groups = BTreeMap::<(String, bool), Temp>::new();
    for entry in fs::read_dir(FOLDER).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        let (kb, changed) = kb_and_changed(&path);
        let (shared, open) = (shared_name(&name).to_owned(), open.contains(&path));
        let group = groups.entry((shared.clone(), open)).or_insert_with(|| Temp { name: shared, path: path.display().to_string(), open, ..Temp::default() });
        (group.count, group.kb, group.changed) = (group.count + 1, group.kb + kb, group.changed.max(changed));
    }
    groups.into_values().collect()
}
