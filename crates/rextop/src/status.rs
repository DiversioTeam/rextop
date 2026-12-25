//! One look at a machine for a program or an agent, without the screen.

use look::{Item, Memory, Verdict};
use serde_json::{Value, json};

use crate::judge::{Judged, Source};
use crate::reading::{Reading, units};

/// Thousandths of a GB as GB.
pub(crate) fn gb(mb: u64) -> f64 {
    f64::from(u32::try_from(mb).unwrap_or(u32::MAX)) / 1000.0
}

pub(crate) fn memory(memory: &Memory) -> Value {
    json!({"free_gb": gb(memory.free_mb), "total_gb": gb(memory.total_mb), "waiting": memory.waiting})
}

fn place(source: Option<&Source>, reading: &Reading) -> Value {
    match source {
        Some(Source::Tab(block)) => {
            let tab = reading.tabs.as_ref().and_then(|tabs| tabs.get(block));
            let agent = tab.and_then(|tab| tab.agent.as_ref()).filter(|agent| !agent.resume.is_empty());
            json!({"kind": "tab", "block": block, "label": tab.map(|tab| &tab.label), "resume": agent.map(|agent| json!({"folder": agent.folder, "command": agent.resume}))})
        }
        Some(Source::Program(pid, started)) => json!({"kind": "program", "pid": pid, "started_at": started}),
        Some(Source::Temp(name, paths, old)) => json!({"kind": "files", "name": name, "paths": paths, "only_untouched": old}),
        None => Value::Null,
    }
}

fn item(one: &Item, reading: &Reading, judged: &Judged) -> Value {
    let verdict = match one.verdict() {
        Verdict::LikelyFinished => "likely_finished",
        Verdict::CantTell => "cant_tell",
        Verdict::InUse => "in_use",
    };
    let mut raw = json!(one);
    let mut take = |key: &str| raw[key].take();
    let (why, what, mut case) = (take("why"), take("what"), take("case"));
    let mut case = |key: &str| case[key].take();
    json!({
        "name": one.name().as_str(), "verdict": verdict, "gb": gb(one.size_mb()), "why": why, "what": what,
        "may_be_finished": case("finished"), "may_be_needed": case("needed"), "not_known": case("unknown"),
        "lose": case("lose"), "get_back": case("back"),
        "where": if one.parts().is_empty() { place(judged.sources.get(&one.id()), reading) } else { Value::Null },
        "parts": one.parts().iter().map(|part| item(part, reading, judged)).collect::<Vec<_>>(),
    })
}

/// Everything known about this machine. `docs/manual.md` explains it.
#[must_use]
pub fn status(reading: &Reading, judged: &Judged) -> Value {
    let (total, used) = reading.swap_kb;
    let sum = |verdict| gb(judged.facts.items().iter().filter(|item| item.verdict() == verdict).map(Item::size_mb).sum());
    json!({
        "schema": "rextop.status", "version": 1, "taken_at": reading.now, "machine": reading.name, "system": std::env::consts::OS,
        "memory": memory(&reading.memory), "swap": {"used_gb": gb(units(used)), "total_gb": gb(units(total))},
        "news": judged.facts.news(), "rex_answered": reading.tabs.is_some(),
        "totals_gb": {"likely_finished": sum(Verdict::LikelyFinished), "cant_tell": sum(Verdict::CantTell), "in_use": sum(Verdict::InUse)},
        "items": judged.facts.items().iter().map(|one| item(one, reading, judged)).collect::<Vec<_>>(),
    })
}

/// Why the other machines are unknown. Agents often run where they may not reach Rex.
pub const NO_REX: &str = "Rex can't be asked, so the other machines are not known. Either `rex` isn't installed, or this program runs where it may not reach Rex, such as a sandbox. Check with `rex hosts`";

/// The machines: name, whether it is this one, whether it is on, and its memory if rextop answered.
#[must_use]
pub fn machines(all: &[(String, bool, bool, Option<Memory>)], rex_answered: bool) -> Value {
    let all: Vec<Value> = all
        .iter()
        .map(|(name, here, on, found)| json!({"name": name, "here": here, "on": on, "rextop": found.is_some(), "memory": found.as_ref().map(memory)}))
        .collect();
    json!({"schema": "rextop.machines", "version": 1, "rex_answered": rex_answered, "machines": all})
}

/// The same for reading.
#[must_use]
pub fn machines_text(all: &[(String, bool, bool, Option<Memory>)], rex_answered: bool) -> String {
    let line = |(name, here, on, found): &(String, bool, bool, Option<Memory>)| {
        let state = match found {
            Some(memory) => format!("{:.1} GB free of {:.1}", gb(memory.free_mb), gb(memory.total_mb)),
            None if *on => "on, but no answer from rextop. It is missing there, has another version, or no Rex session is open".to_owned(),
            None => "Rex doesn't answer there".to_owned(),
        };
        format!("{name}: {state}{}", if *here { " (this machine)" } else { "" })
    };
    let unknown = (!rex_answered).then(|| NO_REX.to_owned());
    all.iter().map(line).chain(unknown).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
pub(crate) fn sample() -> (Reading, Judged) {
    let facts = crate::sample::facts();
    let reading =
        Reading { now: 1, name: "studio".into(), memory: facts.memory(), swap_kb: (0, 0), processes: vec![], rex_started: 0, tabs: None, temp: Some(vec![]) };
    (reading, Judged { facts, sources: std::collections::BTreeMap::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::{Agent, Tab};

    #[test]
    fn every_kind_of_place_is_as_the_manual_says() {
        let mut reading = sample().0;
        let agent = Agent { resume: vec!["claude".into(), "--resume".into()], folder: "/work".into(), ..Agent::default() };
        let tab = |agent| Tab { label: "A long name that isn't cut".into(), agent, ..Tab::default() };
        reading.tabs = Some([("a".to_owned(), tab(Some(agent))), ("b".to_owned(), tab(None))].into());
        let manual = include_str!("../../../docs/manual.md");
        let sources = [Source::Tab("a".into()), Source::Program(4242, 7), Source::Temp("shots".into(), vec!["/tmp/shots-1".into()], true)];
        for source in &sources {
            let place = place(Some(source), &reading);
            let line = manual.lines().find(|line| line.contains(&format!("`{{\"kind\": {},", place["kind"]))).expect("in the manual");
            assert!(place.as_object().expect("object").keys().all(|key| line.contains(&format!("\"{key}\""))), "{line}");
        }
        assert_eq!(place(Some(&sources[0]), &reading)["resume"]["folder"], "/work");
        assert_eq!(place(Some(&Source::Tab("b".into())), &reading)["resume"], Value::Null);
        assert_eq!(place(None, &reading), Value::Null);
    }

    #[test]
    fn unknown_machines_are_not_no_machines() {
        let here = [("studio".to_owned(), true, true, None)];
        assert_eq!(super::machines(&here, false)["rex_answered"], false);
        assert!(super::machines_text(&here, false).contains("not known"));
        assert!(!super::machines_text(&here, true).contains("not known"));
    }
}
