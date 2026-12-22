//! What the app may hand over. A claim can't exist without its evidence.

use crate::words::{Fact, Name, Why};

/// How sure we are. The list is grouped by this, never by the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub(crate) verdict: Verdict,
    pub(crate) finished: Vec<Fact>,
    pub(crate) needed: Vec<Fact>,
    pub(crate) unknown: Vec<Fact>,
    pub(crate) lose: Fact,
    pub(crate) back: Fact,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

/// One thing that holds memory.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// The machine on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Its name.
    pub name: Name,
    /// Its memory.
    pub memory: Memory,
    /// One or two things worth knowing, most important first.
    pub news: Vec<Fact>,
    /// The other machines.
    pub others: Vec<(Name, Memory)>,
}

/// Memory over time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub(crate) machine: Machine,
    pub(crate) items: Vec<Item>,
    pub(crate) history: History,
}

impl Facts {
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
        Self { machine, items, history }
    }
}
