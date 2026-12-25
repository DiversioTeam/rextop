//! The design language, as code. See `DESIGN.md`.
//!
//! The app hands over [`Facts`] and gets back what the owner [`Ask`]ed for. It can't choose a color, a position, a key
//! or an order, and there is no way to ask for something to be stopped or deleted.
//!
//! ```compile_fail
//! let red = look::paint::Tone::Bad;
//! ```

#[cfg(test)]
extern crate self as look;

mod board;
mod facts;
mod grid;
mod keys;
mod paint;
mod run;
mod screens;
mod words;

pub use board::{Account, Board, Doing, Tile, Turn, Worker};
pub use facts::{Case, Facts, History, Id, Item, Machine, Memory, Other, State, Verdict};
pub use grid::Grid;
pub use keys::{Agent, Ask, Key, Scope, View};
pub use paint::Picture;
pub use run::{Reply, complain, has_screen, print, run, watch};
pub use words::{Fact, Heard, JARGON, Name, Title, Why, check};

#[cfg(test)]
mod rules;
#[cfg(test)]
#[path = "../../rextop/src/sample.rs"]
mod sample_for_tests;
