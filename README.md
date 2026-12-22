<p align="center">
  <img src="assets/logo/rextop-512.png" alt="rextop logo" width="180" />
</p>

# rextop

See what your coding agents left behind in memory, and what you can let go.

![rextop with invented data](docs/demo.gif)

Agents open browsers, start servers and fill the temporary folder. On a machine that
never restarts, that adds up. rextop is for machines where agents run in
[Rex](https://www.superlogical.com/rex). It shows

- **what is likely finished**, and why we think so
- **what we can't tell**, and what is not known about it
- **what is in use**

Open an item to see what you would lose, and how to get it back.

## Cleaning up

rextop only looks. It never stops, closes or deletes anything.

Mark what could go and press `c`. rextop opens Claude, Codex or Antigravity in a new
Rex tab with a brief: what you marked, what is known about it and what must stay. The
agent checks everything again and asks you before it changes anything. You can also
copy the brief, or print it:

```sh
rextop --brief
```

## Install

```sh
brew install diversioteam/tap/rextop
rextop
```

`rextop --sample` opens it with invented data. To build it yourself you need
[Rust](https://rustup.rs) 1.96 or later: `cargo run --release`.

| Key | |
| --- | --- |
| arrows | move |
| `space` | mark |
| `enter` | open |
| `c` | clean up |
| `h` | history |
| `q` | quit |

## Leave it open

It uses less than 1% of one core. Free memory is read every 2 seconds, programs every
15 seconds and temporary files every 5 minutes or less often. Rex tells it when an
agent starts, stops or waits.

## What it keeps

Everything stays on your machine, in `~/.local/state/rextop`, readable only by you:
free memory and the largest items for 7 days, and the briefs you gave to agents. The
briefs hold names of tabs, folders and files, so an agent you start sees those too.

## Systems

| | |
| --- | --- |
| Linux, macOS | Used every day |
| Windows, FreeBSD | It compiles. Nobody has used it there yet, so expect gaps |

Temporary files only count where the temporary folder is held in memory, which is
common on Linux.

## Changing it

Run `local-ci run` before a push (`brew install diversioteam/tap/local-ci`). The look has [rules, and code that enforces
them](DESIGN.md).

[MIT](LICENSE)
