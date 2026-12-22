//! What each key does. The same everywhere, and nothing here can stop or delete anything.

use std::collections::BTreeSet;

use crate::facts::{Facts, Id, Item, Verdict};
use crate::words::{Fact, Name};

/// Every key there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Move up.
    Up,
    /// Move down.
    Down,
    /// Mark.
    Space,
    /// Open.
    Enter,
    /// Back.
    Esc,
    /// Next machine.
    Tab,
    /// A letter or number.
    Char(char),
}

/// Who cleans up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Nothing was marked: look at everything and suggest.
    WholeMachine,
    /// Only these.
    Items(Vec<Id>),
}

/// What the owner asked for. There is no "stop" and no "delete".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Start an agent with a brief.
    Start(Agent, Scope),
    /// Copy the brief.
    CopyBrief(Scope),
    /// Show this Rex tab.
    GoToTab(Name),
    /// Show the next machine.
    NextMachine,
    /// Leave.
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    List,
    Detail,
    History,
    CleanUp { from_detail: bool },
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

/// Where the owner is: the page, the cursor, what is open and what is marked.
#[derive(Clone, Debug)]
pub struct View {
    pub(crate) page: Page,
    pub(crate) cursor: usize,
    pub(crate) top: usize,
    pub(crate) open: BTreeSet<Id>,
    pub(crate) in_use_open: bool,
    pub(crate) marks: BTreeSet<Id>,
    pub(crate) note: Option<Fact>,
    pub(crate) roomy: bool,
}

impl Default for View {
    fn default() -> Self {
        Self { page: Page::List, cursor: 1, top: 0, open: BTreeSet::new(), in_use_open: false, marks: BTreeSet::new(), note: None, roomy: false }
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

impl View {
    pub(crate) fn in_use_shown(&self) -> bool {
        self.in_use_open || self.roomy
    }

    pub(crate) fn rows<'a>(&self, facts: &'a Facts) -> Vec<Row<'a>> {
        let mut rows = vec![];
        for verdict in [Verdict::LikelyFinished, Verdict::CantTell, Verdict::InUse] {
            rows.push(Row::Group(verdict));
            if verdict == Verdict::InUse && !self.in_use_shown() {
                continue;
            }
            for item in of_group(facts, verdict) {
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

    pub(crate) fn chosen<'a>(&self, facts: &'a Facts) -> Vec<&'a Item> {
        let marked = self.marked(facts);
        if marked.is_empty() && self.page == (Page::CleanUp { from_detail: true }) {
            return self.current(facts).and_then(Row::item).map(|item| leaves(item).collect()).unwrap_or_default();
        }
        marked
    }

    pub(crate) fn current<'a>(&self, facts: &'a Facts) -> Option<Row<'a>> {
        let rows = self.rows(facts);
        rows.get(self.cursor.min(rows.len() - 1)).copied()
    }

    /// Shows one line of feedback until the next key.
    pub fn say(&mut self, note: Fact) {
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

    fn clean_up(&mut self, key: Key, facts: &Facts) -> Option<Ask> {
        let items = self.chosen(facts);
        let scope = if items.is_empty() { Scope::WholeMachine } else { Scope::Items(items.iter().map(|item| item.id).collect()) };
        let Key::Char(c) = key else { return None };
        let ask = match Agent::ALL.iter().find(|(digit, ..)| *digit == c) {
            Some((_, agent, _)) => Ask::Start(*agent, scope),
            None if c == 'b' => Ask::CopyBrief(scope),
            None => return None,
        };
        self.page = Page::List;
        Some(ask)
    }

    /// Handles a key.
    pub fn press(&mut self, key: Key, facts: &Facts) -> Option<Ask> {
        self.note = None;
        self.cursor = self.cursor.min(self.rows(facts).len() - 1);
        let machine_is_known = !matches!(facts.machine.health, crate::Health::LastSeen(_));
        match (self.page, key) {
            (_, Key::Char('q')) => return Some(Ask::Quit),
            (_, Key::Esc) => self.page = Page::List,
            (Page::CleanUp { .. }, _) => return self.clean_up(key, facts),
            (Page::List, Key::Up) => self.cursor = self.cursor.saturating_sub(1),
            (Page::List, Key::Down) => self.cursor = (self.cursor + 1).min(self.rows(facts).len() - 1),
            (Page::List, Key::Enter) => self.enter(facts),
            (Page::List | Page::Detail, Key::Space) => self.mark(facts),
            (Page::List | Page::Detail, Key::Char('c')) if machine_is_known => {
                self.page = Page::CleanUp { from_detail: self.page == Page::Detail };
            }
            (Page::List | Page::Detail, Key::Char('c')) => self.say(crate::words!(Fact, "This machine isn't answering, so there is nothing to clean up yet")),
            (Page::List, Key::Char('h')) => self.page = Page::History,
            (Page::List, Key::Tab) => return Some(Ask::NextMachine),
            (Page::Detail, Key::Char('g')) => match self.current(facts).and_then(Row::item).and_then(|item| item.tab.clone()) {
                Some(tab) => return Some(Ask::GoToTab(tab)),
                None => self.say(crate::words!(Fact, "This one has no tab")),
            },
            _ => {}
        }
        None
    }
}
