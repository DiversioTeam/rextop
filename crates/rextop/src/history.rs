//! Remembers free memory and the largest items, so the screen can say what grew and what keeps coming back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

use look::{Facts, History, Name, words};
use serde_json::{Value, json};

/// Between two notes, in seconds.
const EVERY: i64 = 600;
/// Smaller items can't have grown much.
const LARGE_MB: u64 = 100;
const KEEP: i64 = 7 * 86_400;
const SHOWN: i64 = 86_400;
const FILE: &str = "history.jsonl";
/// So many old lines may stay in the file.
const OLD_LINES: usize = 1000;
/// Points in the chart.
const POINTS: i64 = 120;

/// The home folder.
#[must_use]
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// Makes the folder for rextop's own files, which only the owner may open.
///
/// # Errors
/// When there is no place for it.
pub fn make(folder: &std::path::Path) -> io::Result<()> {
    let mut place = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut place, 0o700);
    place.recursive(true).create(folder)
}

/// Opens one of rextop's own files, which only the owner may read: names of tabs and folders are private.
///
/// # Errors
/// When there is no place for it.
pub fn open(name: &str, change: impl FnOnce(&mut fs::OpenOptions) -> &mut fs::OpenOptions) -> io::Result<fs::File> {
    let mut file = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        file.mode(0o600);
    }
    make(&folder())?;
    change(file.create(true)).open(folder().join(name))
}

/// The folder for rextop's own files.
#[must_use]
pub fn folder() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map_or_else(|| home().unwrap_or_default().join(".local/state"), PathBuf::from).join("rextop")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    time: i64,
    free: u64,
    /// The large items and their sizes.
    items: BTreeMap<String, u64>,
    /// What looked finished.
    left: BTreeSet<String>,
}

impl Note {
    fn read(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        let items = value["items"].as_object()?.iter().filter_map(|(name, mb)| Some((name.clone(), mb.as_u64()?))).collect();
        let left = value["left"].as_array()?.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect();
        Some(Self { time: value["time"].as_i64()?, free: value["free"].as_u64()?, items, left })
    }

    fn line(&self) -> String {
        json!({"time": self.time, "free": self.free, "items": self.items, "left": self.left}).to_string() + "\n"
    }
}

/// What was noted before.
#[derive(Debug, Default)]
pub struct Past {
    notes: Vec<Note>,
    /// Its name, or nothing in tests.
    file: Option<&'static str>,
    /// Made again only when there is a new note.
    shown: Option<(usize, i64, History)>,
}

impl Past {
    /// Reads the notes of the last week.
    #[must_use]
    pub fn load(now: i64) -> Self {
        let text = fs::read_to_string(folder().join(FILE)).unwrap_or_default();
        let notes: Vec<Note> = text.lines().filter_map(Note::read).filter(|note| now - note.time < KEEP && note.time <= now).collect();
        if notes.len() + OLD_LINES < text.lines().count() {
            // Drops what is too old, seldom, because another copy may be writing. When it fails, the next start tries again.
            let lines: String = notes.iter().map(Note::line).collect();
            let _ = open(FILE, |options| options.write(true).truncate(true)).and_then(|mut file| file.write_all(lines.as_bytes()));
        }
        Self { notes, file: Some(FILE), shown: None }
    }

    /// Adds a note when it is time for one.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn note(&mut self, now: i64, free: u64, facts: &Facts) -> io::Result<()> {
        if self.notes.last().is_some_and(|last| now - last.time < EVERY) {
            return Ok(());
        }
        let (mut items, mut left) = (BTreeMap::new(), BTreeSet::new());
        for item in facts.singles() {
            let name = item.name().as_str().to_owned();
            if item.is_likely_finished() {
                left.insert(name.clone());
            }
            *items.entry(name).or_insert(0) += item.size_mb();
        }
        items.retain(|_, mb| *mb >= LARGE_MB);
        self.notes.retain(|note| now - note.time < KEEP);
        let note = Note { time: now, free, items, left };
        let line = note.line();
        self.notes.push(note);
        let Some(file) = self.file else { return Ok(()) };
        open(file, |options| options.append(true))?.write_all(line.as_bytes())
    }

    /// The last day for the screen.
    pub fn shown(&mut self, now: i64) -> History {
        let last = self.notes.last().map_or(0, |note| note.time);
        if let Some((_, _, shown)) = self.shown.as_ref().filter(|(count, time, _)| (*count, *time) == (self.notes.len(), last)) {
            return shown.clone();
        }
        let shown = self.make(now);
        self.shown = Some((self.notes.len(), last, shown.clone()));
        shown
    }

    fn make(&self, now: i64) -> History {
        let day: Vec<&Note> = self.notes.iter().filter(|note| now - note.time < SHOWN).collect();
        let Some((first, last)) = day.first().zip(day.last()) else { return History::default() };
        let covered = now - first.time;
        let at = |time: i64| day.iter().rev().find(|note| note.time <= time).unwrap_or(first).free;
        let free_mb = if covered < EVERY { vec![] } else { (0..POINTS).map(|n| at(first.time + covered * n / (POINTS - 1))).collect() };
        let mut grew: Vec<(Name, u64)> = last.items.iter().filter_map(|(name, mb)| Some((Name::fit(name), mb.checked_sub(*first.items.get(name)?)?))).collect();
        grew.retain(|(_, mb)| *mb >= LARGE_MB);
        grew.sort_by_key(|(_, mb)| std::cmp::Reverse(*mb));
        grew.truncate(4);
        let mut returns = vec![];
        for name in self.notes.iter().flat_map(|note| &note.left).collect::<BTreeSet<_>>() {
            let times = self.notes.windows(2).filter(|pair| !pair[0].left.contains(name) && pair[1].left.contains(name)).count();
            if times >= 3 {
                returns.push((times, Name::fit(name)));
            }
        }
        returns.sort_by_key(|(times, _)| std::cmp::Reverse(*times));
        let returns = returns.into_iter().take(3).map(|(times, name)| (name, words!(Why, "{} times this week", times))).collect();
        // Rounded up, so a chart of ten minutes doesn't say zero hours.
        History { hours: u64::try_from((covered + 3599) / 3600).unwrap_or(0), free_mb, grew, returns }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(time: i64, free: u64, items: &[(&str, u64)], left: &[&str]) -> Note {
        let left = left.iter().map(|name| (*name).to_owned()).collect();
        Note { time, free, items: items.iter().map(|(name, mb)| ((*name).to_owned(), *mb)).collect(), left }
    }

    #[test]
    fn tells_what_grew_and_what_returns() {
        let mut notes = vec![note(0, 100, &[("App", 500)], &[])];
        for n in 1..=6 {
            let left: &[&str] = if n % 2 == 0 { &[] } else { &["Shots"] };
            notes.push(note(n * 3600, 100 - 10 * n.unsigned_abs(), &[("App", 500 + 50 * n.unsigned_abs()), ("Shots", 50)], left));
        }
        let shown = Past { notes, ..Past::default() }.shown(6 * 3600);
        assert_eq!((shown.hours, shown.free_mb.first(), shown.free_mb.last()), (6, Some(&100), Some(&40)));
        assert_eq!(shown.grew, [(Name::fit("App"), 300)]);
        assert_eq!(shown.returns, [(Name::fit("Shots"), words!(Why, "3 times this week"))]);
    }

    #[test]
    fn a_broken_line_is_skipped() {
        assert_eq!(Note::read("{\"time\": 1, \"free\""), None);
        assert_eq!(Past::default().shown(10), History::default());
    }
}
