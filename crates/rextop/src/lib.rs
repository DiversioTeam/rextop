//! Collects the facts and hands them to `look`.
//!
//! `processes`, `rex`, `sessions` and `temp` ask the machine and fill a `reading`. `judge` decides what it means and never
//! touches the machine, so it can be tested with invented ones. `collect` puts them together.
//! `fleet` shows the owner's other machines, where `serve` answers.

pub mod accounts;
pub mod brief;
pub mod collect;
pub mod command;
#[cfg(unix)]
pub mod fleet;
pub mod help;
pub mod history;
pub mod judge;
pub mod models;
pub mod processes;
pub mod reading;
pub mod rex;
pub mod sample;
#[cfg(unix)]
pub mod serve;
pub mod sessions;
pub mod status;
pub mod tabs;
pub mod temp;
