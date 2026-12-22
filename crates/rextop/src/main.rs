//! Shows what a machine holds in memory. It only looks.

use look::{Ask, View, words};

fn main() -> std::io::Result<()> {
    look::run(rextop::sample::facts, |ask, view: &mut View| {
        view.say(match ask {
            Ask::Start(..) => words!(Fact, "Sample data: an agent would open in a new tab"),
            Ask::CopyBrief(_) => words!(Fact, "Sample data: the brief would be copied"),
            Ask::GoToTab(_) => words!(Fact, "Sample data: Rex would show that tab"),
            Ask::NextMachine | Ask::Quit => words!(Fact, "Sample data: there is only one machine"),
        });
    })
}
