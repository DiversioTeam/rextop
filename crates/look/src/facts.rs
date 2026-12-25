//! What the app may hand over. A claim can't exist without its evidence.

use serde::{Deserialize, Serialize};

use crate::words::{Fact, Name, Why};

/// How sure we are. The list is grouped by this, never by the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Verdict {
    /// Evidence says it is over. Still not proof.
    LikelyFinished,
    /// Quiet or unclear.
    CantTell,
    /// Active, or waiting for the owner.
    InUse,
}

/// The evidence for one item, on both sides.
///
/// "Likely finished" needs a reason:
/// ```compile_fail
/// use look::{Case, words};
/// Case::likely_finished(words!(Fact, "You lose it"), words!(Fact, "Start it again"));
/// ```
/// and can't be set by hand:
/// ```compile_fail
/// fn cheat(case: &mut look::Case) { case.verdict = look::Verdict::LikelyFinished; }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Received")]
pub struct Case {
    pub(crate) verdict: Verdict,
    pub(crate) finished: Vec<Fact>,
    pub(crate) needed: Vec<Fact>,
    pub(crate) unknown: Vec<Fact>,
    pub(crate) lose: Fact,
    pub(crate) back: Fact,
}

/// A case from another machine. The rules hold for it too.
#[derive(Deserialize)]
struct Received {
    verdict: Verdict,
    finished: Vec<Fact>,
    needed: Vec<Fact>,
    unknown: Vec<Fact>,
    lose: Fact,
    back: Fact,
}

impl TryFrom<Received> for Case {
    type Error = &'static str;

    fn try_from(case: Received) -> Result<Self, Self::Error> {
        let Received { verdict, finished, needed, unknown, lose, back } = case;
        if verdict == Verdict::LikelyFinished && finished.is_empty() {
            return Err("nothing can be finished without a reason");
        }
        Ok(Self { verdict, finished, needed, unknown, lose, back })
    }
}

impl Case {
    fn new(verdict: Verdict, lose: Fact, back: Fact) -> Self {
        Self { verdict, finished: vec![], needed: vec![], unknown: vec![], lose, back }
    }

    /// Needs a reason. Being quiet is not one: use [`Case::cant_tell`].
    #[must_use]
    pub fn likely_finished(reason: Fact, lose: Fact, back: Fact) -> Self {
        Self::new(Verdict::LikelyFinished, lose, back).finished(reason)
    }

    /// Needs the thing we don't know.
    #[must_use]
    pub fn cant_tell(unknown: Fact, lose: Fact, back: Fact) -> Self {
        Self::new(Verdict::CantTell, lose, back).unknown(unknown)
    }

    /// Needs the sign of use.
    #[must_use]
    pub fn in_use(sign: Fact, lose: Fact, back: Fact) -> Self {
        Self::new(Verdict::InUse, lose, back).needed(sign)
    }

    /// Adds a sign that it is finished.
    #[must_use]
    pub fn finished(mut self, fact: Fact) -> Self {
        self.finished.push(fact);
        self
    }

    /// Adds a sign that it is still needed.
    #[must_use]
    pub fn needed(mut self, fact: Fact) -> Self {
        self.needed.push(fact);
        self
    }

    /// Adds something we don't know.
    #[must_use]
    pub fn unknown(mut self, fact: Fact) -> Self {
        self.unknown.push(fact);
        self
    }
}

/// Names one item across refreshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Id(pub u64);

/// One thing that holds memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub(crate) id: Id,
    pub(crate) name: Name,
    pub(crate) mb: u64,
    pub(crate) why: Why,
    pub(crate) what: Fact,
    pub(crate) case: Case,
    pub(crate) tab: Option<Name>,
    pub(crate) parts: Vec<Item>,
}

impl Item {
    /// A single item.
    #[must_use]
    pub fn new(id: Id, name: Name, mb: u64, why: Why, what: Fact, case: Case) -> Self {
        Self { id, name, mb, why, what, case, tab: None, parts: vec![] }
    }

    /// Several alike items on one row. The size is their sum, and one part in use makes the whole row in use.
    #[must_use]
    pub fn group(id: Id, name: Name, why: Why, what: Fact, mut case: Case, mut parts: Vec<Self>) -> Self {
        case.verdict = parts.iter().map(|part| part.case.verdict).fold(case.verdict, Ord::max);
        parts.sort_by_key(|part| std::cmp::Reverse(part.mb));
        let mb = parts.iter().map(|part| part.mb).sum();
        Self { id, name, mb, why, what, case, tab: None, parts }
    }

    /// Its name.
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    /// Its ID.
    #[must_use]
    pub const fn id(&self) -> Id {
        self.id
    }

    /// The items inside a group.
    #[must_use]
    pub fn parts(&self) -> &[Self] {
        &self.parts
    }

    /// Everything we say about it as plain text, for a brief.
    #[must_use]
    pub fn outline(&self) -> String {
        let (verdict, case) = (["Likely finished", "Can't tell", "In use"][self.case.verdict as usize], &self.case);
        let mut text = format!("{} ({} MB, {}). {verdict}: {}", self.name.as_str(), self.mb, self.what.as_str(), self.why.as_str());
        for (title, facts) in [("May be finished", &case.finished), ("May be needed", &case.needed), ("Not known", &case.unknown)] {
            for fact in facts {
                text = text + "\n  - " + title + ": " + fact.as_str();
            }
        }
        text + "\n  - Lost with it: " + case.lose.as_str() + "\n  - Get it back: " + case.back.as_str()
    }

    /// Its size.
    #[must_use]
    pub const fn size_mb(&self) -> u64 {
        self.mb
    }

    /// What the evidence says.
    #[must_use]
    pub const fn verdict(&self) -> Verdict {
        self.case.verdict
    }

    /// The evidence says it is in use.
    #[must_use]
    pub fn is_in_use(&self) -> bool {
        self.case.verdict == Verdict::InUse
    }

    /// The evidence says it is over.
    #[must_use]
    pub fn is_likely_finished(&self) -> bool {
        self.case.verdict == Verdict::LikelyFinished
    }

    /// The Rex tab it belongs to.
    #[must_use]
    pub fn in_tab(mut self, tab: Name) -> Self {
        self.tab = Some(tab);
        self
    }
}

/// The state of a machine. Worked out here, so the app can't raise a false alarm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Health {
    Fine,
    Tight,
    Low,
    /// Not heard from for this many minutes. Nothing else is claimed then.
    LastSeen(u64),
}

/// One reading of a machine's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// All of it.
    pub total_mb: u64,
    /// What programs can still get.
    pub free_mb: u64,
    /// Programs are waiting for memory right now.
    pub waiting: bool,
    /// How old this reading is.
    pub minutes_old: u64,
}

impl Memory {
    pub(crate) fn calm(&mut self, last: Self) {
        let slack = if last.free_mb >= 10_000 { 750 } else { last.free_mb / 20 };
        if self.health() == last.health() && self.total_mb == last.total_mb && self.free_mb.abs_diff(last.free_mb) <= slack {
            self.free_mb = last.free_mb;
        }
    }

    pub(crate) const fn health(&self) -> Health {
        if self.minutes_old >= 2 {
            Health::LastSeen(self.minutes_old)
        } else if self.waiting || self.free_mb * 100 < self.total_mb * 5 {
            Health::Low
        } else if self.free_mb * 100 < self.total_mb * 15 {
            Health::Tight
        } else {
            Health::Fine
        }
    }
}

/// Another machine, as much of it as fits on its line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Other {
    /// Its name.
    pub name: Name,
    /// How it is.
    pub state: State,
}

/// How another machine is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// It answers, or did a while ago.
    Seen {
        /// Its memory.
        memory: Memory,
        /// What is likely finished there.
        finished_mb: u64,
    },
    /// On its way.
    Connecting,
    /// Rex is there, but rextop doesn't answer.
    Silent,
    /// Rex doesn't answer either.
    Off,
}

/// The machine on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// Its name.
    pub name: Name,
    /// Its memory.
    pub memory: Memory,
    /// One or two things worth knowing, most important first.
    pub news: Vec<Fact>,
    /// The other machines.
    pub others: Vec<Other>,
}

/// Memory over time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// How many hours `free_mb` covers.
    pub hours: u64,
    /// Free memory, oldest first.
    pub free_mb: Vec<u64>,
    /// What grew most today.
    pub grew: Vec<(Name, u64)>,
    /// What keeps coming back.
    pub returns: Vec<(Name, Why)>,
}

/// Everything the screens need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub(crate) machine: Machine,
    pub(crate) items: Vec<Item>,
    pub(crate) history: History,
    /// Where this machine stands among the others. Only the rextop with the screen knows, so it isn't sent.
    #[serde(skip)]
    pub(crate) place: usize,
}

impl Facts {
    /// The machine they are about.
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.machine.name
    }

    /// Its memory.
    #[must_use]
    pub const fn memory(&self) -> Memory {
        self.machine.memory
    }

    /// One or two things worth knowing.
    #[must_use]
    pub fn news(&self) -> &[Fact] {
        &self.machine.news
    }

    /// Everything but the memory is the same.
    #[must_use]
    pub fn same_items(&self, other: &Self) -> bool {
        self.items == other.items && self.history == other.history && self.machine.news == other.machine.news
    }

    /// A newer reading of the memory.
    pub const fn remember(&mut self, memory: Memory) {
        self.machine.memory = memory;
    }

    /// The same facts, last heard so many minutes ago.
    #[must_use]
    pub const fn heard(mut self, minutes: u64) -> Self {
        self.machine.memory.minutes_old = minutes;
        self
    }

    /// The same facts as one of several machines, with the name the owner knows it by.
    #[must_use]
    pub fn among(mut self, name: Name, place: usize, others: Vec<Other>) -> Self {
        (self.machine.name, self.machine.others, self.place) = (name, others, place);
        self
    }

    /// The short form, for its line among the machines.
    #[must_use]
    pub fn as_other(&self, name: Name) -> Other {
        Other { name, state: State::Seen { memory: self.machine.memory, finished_mb: self.sum(Verdict::LikelyFinished) } }
    }

    pub(crate) fn sum(&self, verdict: Verdict) -> u64 {
        self.items.iter().filter(|item| item.case.verdict == verdict).map(|item| item.mb).sum()
    }

    /// Every machine, in an order that doesn't depend on which one is on screen.
    pub(crate) fn machines(&self) -> Vec<Other> {
        let mut all = self.machine.others.clone();
        all.insert(self.place.min(all.len()), self.as_other(self.machine.name.clone()));
        all
    }

    /// Keeps the numbers of the last reading where memory only trembled, so the screen is still until something happens.
    pub(crate) fn calm(&mut self, last: &Self) {
        for old in last.machines() {
            let State::Seen { memory: old_memory, .. } = old.state else { continue };
            let new = if old.name == self.machine.name {
                Some(&mut self.machine.memory)
            } else {
                self.machine.others.iter_mut().find(|other| other.name == old.name).and_then(|other| match &mut other.state {
                    State::Seen { memory, .. } => Some(memory),
                    _ => None,
                })
            };
            if let Some(new) = new {
                new.calm(old_memory);
            }
        }
    }

    /// Everything that isn't a group.
    pub fn singles(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().flat_map(|item| if item.parts.is_empty() { std::slice::from_ref(item) } else { &item.parts })
    }

    /// The items, in the order they are shown.
    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Groups by evidence, then size. The app has no say in the order.
    #[must_use]
    pub fn new(machine: Machine, mut items: Vec<Item>, history: History) -> Self {
        items.sort_by_key(|item| (item.case.verdict, std::cmp::Reverse(item.mb)));
        Self { machine, items, history, place: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_from_another_machine_follow_the_same_rules() {
        let facts = crate::sample_for_tests::facts();
        let sent = serde_json::to_string(&facts).expect("sent");
        assert_eq!(serde_json::from_str::<Facts>(&sent).expect("received"), facts);

        let no_reason = r#"{"verdict":"LikelyFinished","finished":[],"needed":[],"unknown":[],"lose":"a","back":"b"}"#;
        assert!(serde_json::from_str::<Case>(no_reason).is_err());
        let name: Name = serde_json::from_str(r#""\u001b[31mred \u2588 and far too long for a name""#).expect("name");
        assert!(!name.as_str().contains(['\u{1b}', '[', '\u{2588}']) && name.as_str().chars().count() <= Name::LIMIT, "{name:?}");
    }
}
