//! What every tab is doing. The app hands these over. Where they go, and in which order, is decided here and in `grid.rs`.

use serde::{Deserialize, Serialize};

use crate::facts::{Id, Memory};
use crate::words::{Heard, Name, Title};

/// Who has the next move. In the order the owner wants to see them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Turn {
    /// An agent waits for the owner.
    NeedsYou,
    /// An agent finished, and nobody answered yet.
    Finished,
    /// An agent works.
    Working,
    /// An agent rests.
    Quiet,
    /// No agent.
    Other,
}

impl Turn {
    pub(crate) const ALL: [Self; 5] = [Self::NeedsYou, Self::Finished, Self::Working, Self::Quiet, Self::Other];
}

/// What an agent is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doing {
    /// It asks, or one of its helpers does.
    Asks,
    /// It stopped on an error.
    Failed,
    /// It finished a while ago at most.
    Finished,
    /// It works, or one of its helpers does.
    Working,
    /// It rests.
    Quiet,
}

impl Doing {
    pub(crate) const fn turn(self) -> Turn {
        match self {
            Self::Asks | Self::Failed => Turn::NeedsYou,
            Self::Finished => Turn::Finished,
            Self::Working => Turn::Working,
            Self::Quiet => Turn::Quiet,
        }
    }
}

/// The account an agent runs on, by the name the owner gave it. Never an address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Whoever is signed in now.
    pub label: Name,
    /// The sign-in itself was read. Otherwise only the folder is known.
    pub checked: bool,
    /// The account the folder was set up for, when somebody else is signed in there.
    pub set_up_as: Option<Name>,
}

/// An agent in a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    /// What it is called, such as Claude.
    pub app: Name,
    /// What it is doing.
    pub doing: Doing,
    /// For how many minutes. `None` when Rex gave no time.
    pub minutes: Option<u64>,
    /// Its own words for what it is doing. Can be empty.
    pub says: Heard,
    /// How many of its helpers work.
    pub helpers: u32,
    /// The model it last answered with.
    pub model: Option<Name>,
    /// How hard it thinks.
    pub effort: Option<Name>,
    /// The account, once the owner named the accounts.
    pub account: Option<Account>,
    /// Where it works. Can be empty.
    pub folder: Heard,
}

/// One tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    /// Names it across refreshes.
    pub id: Id,
    /// What the owner called it.
    pub name: Title,
    /// The agents in it.
    pub workers: Vec<Worker>,
    /// The memory of everything it started.
    pub mb: u64,
    /// Their use of the processor, in percent of one core.
    pub cpu: u32,
    /// How many programs that is.
    pub programs: u32,
}

impl Worker {
    pub(crate) fn wrong(&self) -> bool {
        self.account.as_ref().is_some_and(|account| account.set_up_as.is_some())
    }
}

impl Tile {
    /// The agent that decides where the tile goes.
    pub(crate) fn lead(&self) -> Option<&Worker> {
        self.workers.first()
    }

    pub(crate) fn turn(&self) -> Turn {
        self.lead().map_or(Turn::Other, |worker| worker.doing.turn())
    }

    /// Whether an agent here runs on another account than the one its folder was set up for.
    pub(crate) fn wrong(&self) -> bool {
        self.workers.iter().any(Worker::wrong)
    }
}

/// Every tab of a machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub(crate) name: Name,
    pub(crate) memory: Memory,
    /// `None` when Rex didn't answer. That is not the same as no tabs.
    pub(crate) tiles: Option<Vec<Tile>>,
    /// Whether the Rex app the owner is looking at can go to a tab. Otherwise Rex can only be told to show it.
    #[serde(default)]
    pub(crate) reach: bool,
    /// Which promise that is. It counts up whenever another app is meant, or none.
    #[serde(skip)]
    pub(crate) promise: u64,
    /// How many processor cores the machine has, so a tab's use can be said as a part of them. 0 when not known.
    #[serde(default)]
    pub(crate) cores: u32,
}

impl Board {
    /// Sorts by who has the next move: whoever waits longest for the owner first, and what just finished before what
    /// finished earlier. The app has no say in the order.
    #[must_use]
    pub fn new(name: Name, memory: Memory, tiles: Option<Vec<Tile>>) -> Self {
        let mut board = Self { name, memory, tiles, reach: false, promise: 0, cores: 0 };
        board.sort();
        board
    }

    fn sort(&mut self) {
        let tiles = &mut self.tiles;
        // Within a group: an agent on the wrong account first, because every minute there spends the wrong plan. Then the
        // longest wait, or the newest news. Without a time, after those with one.
        let place = |worker: &Worker| {
            let turn = worker.doing.turn();
            let longest_first = matches!(turn, Turn::NeedsYou | Turn::Working);
            let when =
                worker.minutes.map_or(u64::MAX, |minutes| if longest_first { u64::MAX - 1 - minutes.min(u64::MAX - 1) } else { minutes.min(u64::MAX - 1) });
            (turn, !worker.wrong(), when)
        };
        for tile in tiles.iter_mut().flatten() {
            tile.workers.sort_by_key(place);
        }
        if let Some(tiles) = tiles {
            tiles.sort_by(|a, b| {
                // Tabs without an agent have no news, so the biggest comes first.
                let key = |tile: &Tile| tile.lead().map_or((Turn::Other, true, u64::MAX - tile.mb), |lead| (place(lead).0, !tile.wrong(), place(lead).2));
                key(a).cmp(&key(b)).then_with(|| a.name.as_str().cmp(b.name.as_str())).then_with(|| a.id.cmp(&b.id))
            });
        }
    }

    /// The machine they are on.
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    /// How many tabs of each kind, most urgent first.
    #[must_use]
    pub fn counts(&self) -> Option<[usize; 5]> {
        let tiles = self.tiles.as_ref()?;
        Some(Turn::ALL.map(|turn| tiles.iter().filter(|tile| tile.turn() == turn).count()))
    }

    /// Says that the Rex app the owner is looking at can go to a tab, so the keys can promise that.
    #[must_use]
    pub const fn reach(mut self, yes: bool) -> Self {
        self.reach = yes;
        self
    }

    /// Says how many processor cores the machine has.
    #[must_use]
    pub const fn cores(mut self, cores: u32) -> Self {
        self.cores = cores;
        self
    }

    /// The same, with the number of the promise. `None` when no app can be promised.
    #[must_use]
    pub const fn promise(mut self, promise: Option<u64>) -> Self {
        (self.reach, self.promise) = match promise {
            Some(number) => (true, number),
            None => (false, 0),
        };
        self
    }

    pub(crate) fn of(&self, turn: Turn) -> impl Iterator<Item = &Tile> {
        self.tiles.iter().flatten().filter(move |tile| tile.turn() == turn)
    }

    /// What a tab is called, for an answer that names it.
    #[must_use]
    pub fn name_of(&self, id: Id) -> Option<&str> {
        self.tile(id).map(|tile| tile.name.as_str())
    }

    pub(crate) fn tile(&self, id: Id) -> Option<&Tile> {
        self.tiles.iter().flatten().find(|tile| tile.id == id)
    }

    /// Keeps the numbers of the last reading where they only trembled, so the screen is still until something happens.
    pub(crate) fn calm(&mut self, last: &Self) {
        self.memory.calm(last.memory);
        for tile in self.tiles.iter_mut().flatten() {
            let Some(old) = last.tile(tile.id) else { continue };
            // A fifth more or less is the same amount to whoever looks at it.
            if tile.mb.abs_diff(old.mb) * 5 <= old.mb {
                tile.mb = old.mb;
            }
            if tile.cpu.abs_diff(old.cpu) <= 5.max(old.cpu / 5) && (tile.cpu == 0) == (old.cpu == 0) {
                tile.cpu = old.cpu;
            }
        }
        self.sort();
        self.keep_order(last);
    }

    /// Keeps tabs without an agent in the order they had, also when the sizes are taken as they are. One of them
    /// moves ahead of its neighbour only when it is clearly the bigger one, by more than a fifth. So two tabs never
    /// trade places over a few megabytes, and no size on screen has to stay wrong to keep them still.
    pub(crate) fn keep_order(&mut self, last: &Self) {
        let Some(tiles) = &mut self.tiles else { return };
        let start = tiles.iter().position(|tile| tile.lead().is_none()).unwrap_or(tiles.len());
        let rest = &mut tiles[start..];
        // They come last. If that ever changes, the plain order by size is still a right one.
        if rest.iter().any(|tile| tile.lead().is_some()) {
            return;
        }
        let was = |tile: &Tile| last.tiles.iter().flatten().filter(|old| old.lead().is_none()).position(|old| old.id == tile.id).unwrap_or(usize::MAX);
        // New ones come after those that were there, biggest first as they were sorted.
        rest.sort_by_cached_key(was);
        // Is any tab clearly bigger than one that stands before it? Then the order by size is the true one. A
        // neighbour is not enough to ask: five tabs that each grew a little more than the one before would never move.
        let mut smallest = u64::MAX;
        let mut clear = false;
        for tile in rest.iter() {
            clear |= smallest != u64::MAX && tile.mb.saturating_mul(5) > smallest.saturating_mul(6);
            smallest = smallest.min(tile.mb);
        }
        if clear {
            rest.sort_by_key(|tile| std::cmp::Reverse(tile.mb));
        }
    }
}
