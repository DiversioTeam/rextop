//! Remembers free memory and the largest items, so the screen can say what grew and what keeps coming back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::PathBuf;

use look::{Facts, History, Name, words};
use serde_json::{Value, json};

/// Between two notes, in seconds.
const EVERY: i64 = 300;
const KEEP: i64 = 7 * 86_400;
const SHOWN: i64 = 86_400;
/// Points in the chart.
const POINTS: i64 = 120;

/// The folder for rextop's own files.
#[must_use]
pub fn folder() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    std::env::var_os("XDG_STATE_HOME").map_or_else(|| home().join(".local/state"), PathBuf::from).join("rextop")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    time: i64,
    free: u64,
    items: BTreeMap<String, u64>,
}

impl Note {
    fn read(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        let items = value["items"].as_object()?.iter().filter_map(|(name, mb)| Some((name.clone(), mb.as_u64()?))).collect();
        Some(Self { time: value["time"].as_i64()?, free: value["free"].as_u64()?, items })
    }
}

/// What was noted before.
#[derive(Debug, Default)]
pub struct Past {
    notes: Vec<Note>,
    file: Option<PathBuf>,
}

impl Past {
    /// Reads the notes of the last week.
    #[must_use]
    pub fn load(now: i64) -> Self {
        let file = folder().join("history.jsonl");
        let text = fs::read_to_string(&file).unwrap_or_default();
        Self { notes: text.lines().filter_map(Note::read).filter(|note| now - note.time < KEEP && note.time <= now).collect(), file: Some(file) }
    }

    /// Adds a note when it is time for one.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn note(&mut self, now: i64, free: u64, facts: &Facts) -> io::Result<()> {
        if self.notes.last().is_some_and(|last| now - last.time < EVERY) {
            return Ok(());
        }
        let mut items = BTreeMap::new();
        for (name, mb) in facts.named_sizes() {
            *items.entry(name).or_insert(0) += mb;
        }
        self.notes.push(Note { time: now, free, items });
        self.notes.retain(|note| now - note.time < KEEP);
        let Some(file) = &self.file else { return Ok(()) };
        fs::create_dir_all(folder())?;
        let lines = self.notes.iter().map(|note| json!({"time": note.time, "free": note.free, "items": note.items}).to_string());
        fs::write(file, lines.collect::<Vec<_>>().join("\n") + "\n")
    }

    /// The last day for the screen.
    #[must_use]
    pub fn shown(&self, now: i64) -> History {
        let day: Vec<&Note> = self.notes.iter().filter(|note| now - note.time < SHOWN).collect();
        let Some((first, last)) = day.first().zip(day.last()) else { return History::default() };
        let covered = now - first.time;
        let at = |time: i64| day.iter().rev().find(|note| note.time <= time).unwrap_or(first).free;
        let free_mb = if covered < EVERY { vec![] } else { (0..POINTS).map(|n| at(first.time + covered * n / (POINTS - 1))).collect() };
        let mut grew: Vec<(Name, u64)> = last.items.iter().filter_map(|(name, mb)| Some((Name::fit(name), mb.checked_sub(*first.items.get(name)?)?))).collect();
        grew.retain(|(_, mb)| *mb >= 100);
        grew.sort_by_key(|(_, mb)| std::cmp::Reverse(*mb));
        grew.truncate(4);
        let mut returns = vec![];
        for name in self.notes.iter().flat_map(|note| note.items.keys()).collect::<BTreeSet<_>>() {
            let times = self.notes.windows(2).filter(|pair| !pair[0].items.contains_key(name) && pair[1].items.contains_key(name)).count();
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

    fn note(time: i64, free: u64, items: &[(&str, u64)]) -> Note {
        Note { time, free, items: items.iter().map(|(name, mb)| ((*name).to_owned(), *mb)).collect() }
    }

    #[test]
    fn tells_what_grew_and_what_returns() {
        let mut notes = vec![note(0, 100, &[("App", 500)])];
        for n in 1..=6 {
            notes.push(note(n * 3600, 100 - 10 * n.unsigned_abs(), if n % 2 == 0 { &[("App", 900)] } else { &[("App", 700), ("Shots", 50)] }));
        }
        let shown = Past { notes, file: None }.shown(6 * 3600);
        assert_eq!((shown.hours, shown.free_mb.first(), shown.free_mb.last()), (6, Some(&100), Some(&40)));
        assert_eq!(shown.grew, [(Name::fit("App"), 400)]);
        assert_eq!(shown.returns, [(Name::fit("Shots"), words!(Why, "3 times this week"))]);
    }

    #[test]
    fn a_broken_line_is_skipped() {
        assert_eq!(Note::read("{\"time\": 1, \"free\""), None);
        assert_eq!(Past::default().shown(10), History::default());
    }
}
