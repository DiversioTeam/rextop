//! Collects the facts and hands them to `look`.
//!
//! `reading` is what the machine says, `judge` is what we make of it. Only `reading` touches the machine, so `judge` can
//! be tested with invented machines.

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
