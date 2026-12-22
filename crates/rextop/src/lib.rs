//! Collects the facts and hands them to `look`.
//!
//! `processes`, `rex`, `sessions` and `temp` ask the machine and fill a `reading`. `judge` decides what it means and never
//! touches the machine, so it can be tested with invented ones. `collect` puts them together.

pub mod brief;
pub mod collect;
pub mod command;
pub mod history;
pub mod judge;
pub mod processes;
pub mod reading;
pub mod rex;
pub mod sample;
pub mod sessions;
pub mod temp;
