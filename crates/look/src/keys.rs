//! What each key does. The same everywhere, and nothing here can stop or delete anything.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::facts::{Facts, Health, Id, Item, Other, Verdict};
use crate::words::{Fact, Name};

/// Every key there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Move up.
    Up,
    /// Move down.
    Down,
    /// Move up ten.
    PageUp,
    /// Move down ten.
    PageDown,
    /// Mark.
    Space,
    /// Open.
    Enter,
    /// Back.
    Esc,
    /// Next machine.
    Next,
    /// The one before.
    Previous,
    /// A letter or number.
    Char(char),
}

/// Who cleans up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Agent {
    /// Claude Code.
    Claude,
    /// Codex.
    Codex,
    /// Antigravity.
    Antigravity,
}

impl Agent {
    pub(crate) const ALL: [(char, Self, &str); 3] = [('1', Self::Claude, "Claude"), ('2', Self::Codex, "Codex"), ('3', Self::Antigravity, "Antigravity")];
}

/// What the brief covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    /// Nothing was marked: look at everything and suggest.
    WholeMachine,
    /// Only these.
    Items(Vec<Id>),
}

/// What the owner asked for. There is no "stop" and no "delete".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    /// Start an agent with a brief.
    Start(Agent, Scope),
    /// Copy the brief.
    CopyBrief(Scope),
    /// Show the Rex tab of this item.
    GoToTab(Id),
    /// Show the next machine.
    NextMachine,
    /// Show the one before.
    PreviousMachine,
    /// Show this machine.
    Machine(Name),
    /// Leave.
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    List,
    Detail,
    History,
    Machines,
    /// The scope is fixed when the page opens. A refresh can shrink it, never widen it.
    CleanUp(Scope),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Row<'a> {
    Group(Verdict),
    Item(&'a Item),
    Part(&'a Item),
}

impl<'a> Row<'a> {
    pub(crate) const fn item(self) -> Option<&'a Item> {
        match self {
            Self::Group(_) => None,
            Self::Item(item) | Self::Part(item) => Some(item),
        }
    }
}

/// What the cursor is on. An item, not a row number, so a refresh can't swap it for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Group(Verdict),
    Item(Id),
}

impl Row<'_> {
    pub(crate) const fn spot(self) -> Spot {
        match self {
            Self::Group(verdict) => Spot::Group(verdict),
            Self::Item(item) | Self::Part(item) => Spot::Item(item.id),
        }
    }
}

/// Where the owner is: the page, the cursor, what is open and what is marked.
#[derive(Clone, Debug)]
pub struct View {
    pub(crate) page: Page,
    pub(crate) spot: Option<Spot>,
    pub(crate) index: usize,
    pub(crate) top: usize,
    pub(crate) scroll: usize,
    pub(crate) open: BTreeSet<Id>,
    pub(crate) in_use_open: bool,
    pub(crate) marks: BTreeSet<Id>,
    pub(crate) note: Option<Fact>,
    pub(crate) roomy: bool,
    /// The machine chosen in the list of machines. The one on screen until then.
    pub(crate) machine: Option<Name>,
    /// A key was pressed. Before that there is no place to keep.
    pub(crate) touched: bool,
    order: BTreeMap<Id, usize>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            page: Page::List,
            spot: None,
            index: 1,
            top: 0,
            scroll: 0,
            open: BTreeSet::new(),
            in_use_open: false,
            marks: BTreeSet::new(),
            note: None,
            roomy: false,
            machine: None,
            touched: false,
            order: BTreeMap::new(),
        }
    }
}

/// The single items behind a row.
pub(crate) fn leaves(item: &Item) -> impl Iterator<Item = &Item> {
    let own = item.parts.is_empty().then_some(item);
    item.parts.iter().chain(own)
}

pub(crate) fn of_group(facts: &Facts, verdict: Verdict) -> impl Iterator<Item = &Item> {
    facts.items.iter().filter(move |item| item.case.verdict == verdict)
}

impl Ask {
    /// What comes next is about another machine.
    pub(crate) const fn switches(&self) -> bool {
        matches!(self, Self::NextMachine | Self::PreviousMachine | Self::Machine(_))
    }
}

impl View {
    pub(crate) fn in_use_shown(&self) -> bool {
        self.in_use_open || self.roomy
    }

    pub(crate) fn rows<'a>(&self, facts: &'a Facts) -> Vec<Row<'a>> {
        let mut rows = vec![];
        for verdict in [Verdict::LikelyFinished, Verdict::CantTell, Verdict::InUse] {
            if verdict != Verdict::InUse && of_group(facts, verdict).next().is_none() {
                continue;
            }
            rows.push(Row::Group(verdict));
            if verdict == Verdict::InUse && !self.in_use_shown() {
                continue;
            }
            let mut items: Vec<_> = of_group(facts, verdict).collect();
            items.sort_by_key(|item| self.order.get(&item.id).copied().unwrap_or(usize::MAX));
            for item in items {
                rows.push(Row::Item(item));
                if self.open.contains(&item.id) {
                    rows.extend(item.parts.iter().map(Row::Part));
                }
            }
        }
        rows
    }

    pub(crate) fn marked<'a>(&self, facts: &'a Facts) -> Vec<&'a Item> {
        facts.items.iter().flat_map(leaves).filter(|item| self.marks.contains(&item.id)).collect()
    }

    /// The items a clean-up would cover. Empty means the whole machine, and only on purpose.
    pub(crate) fn chosen<'a>(&self, facts: &'a Facts) -> Vec<&'a Item> {
        let Page::CleanUp(Scope::Items(ids)) = &self.page else { return vec![] };
        facts.items.iter().flat_map(leaves).filter(|item| ids.contains(&item.id)).collect()
    }

    pub(crate) fn current<'a>(&self, facts: &'a Facts) -> Option<Row<'a>> {
        self.rows(facts).get(self.index).copied()
    }

    pub(crate) fn go_to_list(&mut self) {
        self.page = Page::List;
        self.scroll = 0;
    }

    /// Where the chosen machine is in the list.
    pub(crate) fn machine_at(&self, all: &[Other], place: usize) -> usize {
        self.machine.as_ref().and_then(|name| all.iter().position(|one| one.name == *name)).unwrap_or(place).min(all.len() - 1)
    }

    fn press_in_machines(&mut self, key: Key, facts: &Facts) -> Option<Ask> {
        let all = facts.machines();
        let at = self.machine_at(&all, facts.place);
        let to = match key {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::PageUp => 0,
            Key::PageDown => all.len(),
            // The page stays until the other machine is there, so nobody sees or uses the old one in between.
            Key::Enter if at != facts.place => return Some(Ask::Machine(all[at].name.clone())),
            Key::Enter => {
                self.go_to_list();
                return None;
            }
            _ => at,
        };
        self.machine = Some(all[to.min(all.len() - 1)].name.clone());
        None
    }

    fn move_to(&mut self, index: usize, facts: &Facts) {
        let rows = self.rows(facts);
        self.index = index.min(rows.len() - 1);
        self.spot = Some(rows[self.index].spot());
    }

    /// Catches up with new facts, and keeps the owner where they were.
    pub(crate) fn sync(&mut self, facts: &Facts) {
        if !self.touched {
            self.order.clear();
            self.spot = None;
            self.index = 1;
        }
        for item in &facts.items {
            let last = self.order.len();
            self.order.entry(item.id).or_insert(last);
        }
        let here: BTreeSet<Id> = facts.items.iter().flat_map(|item| leaves(item).chain([item])).map(|item| item.id).collect();
        self.marks.retain(|id| here.contains(id));
        let old = matches!(facts.machine.memory.health(), Health::LastSeen(_));
        if old && matches!(self.page, Page::Detail | Page::CleanUp(_)) {
            self.go_to_list();
        }
        if let Page::CleanUp(Scope::Items(ids)) = &mut self.page {
            ids.retain(|id| here.contains(id));
            if ids.is_empty() {
                self.go_to_list();
                self.say(crate::words!(Fact, "What you picked is already gone"));
            }
        }
        let rows = self.rows(facts);
        match rows.iter().position(|row| Some(row.spot()) == self.spot) {
            Some(index) => self.index = index,
            None => {
                let had_one = self.spot.is_some();
                self.move_to(self.index, facts);
                if had_one && self.page == Page::Detail {
                    self.go_to_list();
                    self.say(crate::words!(Fact, "That one is already gone"));
                }
            }
        }
    }

    /// Sorts by size again. Only while nobody is using the keys, so rows never move under the cursor.
    pub(crate) fn settle(&mut self) {
        self.order.clear();
    }

    /// Shows one line of feedback until the next key.
    pub(crate) fn say(&mut self, note: Fact) {
        self.note = Some(note);
    }

    fn mark(&mut self, facts: &Facts) {
        let ids: BTreeSet<Id> = match self.current(facts) {
            Some(Row::Group(Verdict::InUse)) | None => {
                self.say(crate::words!(Fact, "These are in use. Open the list to mark one"));
                return;
            }
            Some(Row::Group(verdict)) => of_group(facts, verdict).flat_map(leaves).map(|item| item.id).collect(),
            Some(Row::Item(item) | Row::Part(item)) => leaves(item).map(|item| item.id).collect(),
        };
        if ids.is_subset(&self.marks) {
            self.marks.retain(|id| !ids.contains(id));
        } else {
            self.marks.extend(ids);
        }
    }

    fn enter(&mut self, facts: &Facts) {
        match self.current(facts) {
            Some(Row::Group(Verdict::InUse)) => self.in_use_open = !self.in_use_open,
            Some(Row::Item(item)) if !item.parts.is_empty() => {
                if !self.open.remove(&item.id) {
                    self.open.insert(item.id);
                }
            }
            Some(Row::Item(_) | Row::Part(_)) => self.page = Page::Detail,
            _ => {}
        }
    }

    fn ask_for_clean_up(&mut self, facts: &Facts) {
        let mut ids: Vec<Id> = self.marked(facts).iter().map(|item| item.id).collect();
        // What is open is always included. Everything else that is marked is listed on the next page too.
        if let (Page::Detail, Some(item)) = (&self.page, self.current(facts).and_then(Row::item)) {
            ids.extend(leaves(item).map(|leaf| leaf.id).filter(|id| !self.marks.contains(id)));
        }
        self.scroll = 0;
        self.page = Page::CleanUp(if ids.is_empty() { Scope::WholeMachine } else { Scope::Items(ids) });
    }

    /// Handles a key.
    pub fn press(&mut self, key: Key, facts: &Facts) -> Option<Ask> {
        self.note = None;
        self.sync(facts);
        self.touched = true;
        if key == Key::Char('q') {
            return Some(Ask::Quit);
        }
        if key == Key::Esc {
            self.go_to_list();
            return None;
        }
        let old = matches!(facts.machine.memory.health(), Health::LastSeen(_));
        match (self.page.clone(), key) {
            (Page::List | Page::Machines, Key::Next) => return Some(Ask::NextMachine),
            (Page::List | Page::Machines, Key::Previous) => return Some(Ask::PreviousMachine),
            (Page::Machines, _) => return self.press_in_machines(key, facts),
            (Page::List, Key::Char('m')) => (self.page, self.machine) = (Page::Machines, None),
            (Page::List, Key::Char('h')) => self.page = Page::History,
            (Page::List, _) if old => self.say(crate::words!(Fact, "This machine isn't answering, so there is nothing to choose")),
            (Page::List, _) if facts.items.is_empty() => self.say(crate::words!(Fact, "There is nothing to choose")),
            (Page::List, Key::PageUp) => self.move_to(self.index.saturating_sub(10), facts),
            (Page::List, Key::PageDown) => self.move_to(self.index + 10, facts),
            (_, Key::PageUp) => self.scroll = self.scroll.saturating_sub(10),
            (_, Key::PageDown) => self.scroll += 10,
            (Page::List, Key::Up) => self.move_to(self.index.saturating_sub(1), facts),
            (Page::List, Key::Down) => self.move_to(self.index + 1, facts),
            (Page::List, Key::Enter) => self.enter(facts),
            (_, Key::Up) => self.scroll = self.scroll.saturating_sub(1),
            (_, Key::Down) => self.scroll += 1,
            (Page::List | Page::Detail, Key::Space) => self.mark(facts),
            (Page::List | Page::Detail, Key::Char('c')) => self.ask_for_clean_up(facts),
            (Page::Detail, Key::Char('g')) => match self.current(facts).and_then(Row::item).filter(|item| item.tab.is_some()) {
                Some(item) => return Some(Ask::GoToTab(item.id)),
                None => self.say(crate::words!(Fact, "This one has no tab")),
            },
            (Page::CleanUp(scope), Key::Char(c)) => {
                let agent = Agent::ALL.iter().find(|(digit, ..)| *digit == c).map(|(_, agent, _)| *agent);
                if agent.is_some() || c == 'b' {
                    self.go_to_list();
                    return Some(agent.map_or(Ask::CopyBrief(scope.clone()), |agent| Ask::Start(agent, scope)));
                }
            }
            _ => {}
        }
        None
    }
}
