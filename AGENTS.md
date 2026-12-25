# rextop

Shows what a machine running Rex holds in memory. Written in Rust.

- `crates/look`: the design, and the only crate that draws. Read `DESIGN.md` first.
- `crates/rextop`: collects facts and hands them to `look`.

Inside `crates/rextop/src`: `processes`, `rex`, `sessions` and `temp` ask the machine,
`judge` decides what it means without touching the machine, `collect` puts them together
and `brief` writes what an agent gets, `status` the same as JSON. `fleet` shows the owner's other machines, where `serve`
answers: each machine judges itself and acts on itself. Only `command.rs` starts programs.

Rules:

- Run `local-ci run` before every push. There are no GitHub Actions. Windows and FreeBSD are
  only compiled, not run.
- Never loosen a rule in `look`, raise a text limit or run `REXTOP_APPROVE_LOOK=1`
  to get a test to pass. Change the text or the data, or ask the owner.
- rextop never stops, closes or deletes anything. An agent does, after the owner's yes.
  The only exceptions are its own helpers, connections and socket.
- Count up `VERSION` in `serve.rs` when what machines send each other changes.
- A new command or JSON field also goes into `help.rs` and `docs/manual.md`; tests compare them.
  When a field goes away or changes its meaning, count up its `version`.
- Unknown is not zero. When the machine doesn't answer, say "can't tell".
- It stays open for weeks: under 1% of one core, and nothing left behind when it ends.
- Everything people can see is shown in the README: a new screen gets a recording there, and a new
  command at least its name. `scripts/record-demo PATH [NAME...]` makes the recordings, again after
  the look changed. A test checks that each one is in `docs/` and in the README.
- This repository is public. Sample data is invented: no real names, paths or hosts.

Releasing, only when the owner asks: set the version in `Cargo.toml` and merge. On a Mac,
`scripts/release` builds a draft release from the newest main. Try its files, publish it,
then put the output of `scripts/formula X.Y.Z` into `Formula/rextop.rb` of
`DiversioTeam/homebrew-tap`.
