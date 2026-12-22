//! Shows what a machine holds in memory. It only looks.

use std::time::Duration;

use look::{Ask, words};

fn main() -> std::io::Result<()> {
    look::run(Duration::from_secs(5), rextop::sample::facts, |ask| match ask {
        Ask::Start(..) => words!(Fact, "Sample data: an agent would open in a new tab"),
        Ask::CopyBrief(_) => words!(Fact, "Sample data: the brief would be copied"),
        Ask::GoToTab(_) => words!(Fact, "Sample data: Rex would show that tab"),
        Ask::NextMachine | Ask::Quit => words!(Fact, "Sample data: there is only one machine"),
    })
}
