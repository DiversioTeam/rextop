//! Shows what a machine holds in memory. It only looks.

use std::time::Duration;

use look::{Reply, Scope, words};
use rextop::collect::Collector;
use rextop::sample;

const HELP: &str = "rextop shows what your coding agents left behind in memory, and what you can let go.

    rextop             open it
    rextop --brief     print the brief for an agent that cleans up with you
    rextop --sample    open it with invented data
    rextop --version   print the version

It only looks: it never stops, closes or deletes anything.";

fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => {
            let mut collector = Collector::new()?;
            let latest = collector.latest();
            look::run(Duration::from_secs(15), move || collector.collect(), move |ask| latest.answer(&ask))
        }
        Some("--sample") => {
            let reply = |_| Reply { note: words!(Fact, "This is sample data, so nothing happens"), copy: None };
            look::run(Duration::from_secs(3600), sample::facts, reply)
        }
        Some("--brief") => {
            let mut collector = Collector::new()?;
            std::thread::sleep(Duration::from_secs(1));
            collector.collect();
            look::print(&collector.latest().brief(&Scope::WholeMachine).unwrap_or_default())
        }
        Some("--version" | "-V") => look::print(env!("CARGO_PKG_VERSION")),
        Some(_) => look::print(HELP),
    }
}
