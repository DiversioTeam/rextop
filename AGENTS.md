# rextop

Shows what a machine running Rex holds in memory. Written in Rust.

- `crates/look`: the design, and the only crate that draws. Read `DESIGN.md` first.
- `crates/rextop`: collects facts and hands them to `look`.

Rules:

- Run `./check` before every commit.
- Never loosen a rule in `look`, raise a text limit or run `REXTOP_APPROVE_LOOK=1`
  to get a test to pass. Change the text or the data, or ask the owner.
- rextop never stops, closes or deletes anything. An agent does, after the owner's yes.
- This repository is public. Sample data is invented: no real names, paths or hosts.
