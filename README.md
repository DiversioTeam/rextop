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

## Let your agent set it up

Paste this into any coding agent on the machine:

```text
Set up rextop on this machine for me: https://github.com/DiversioTeam/rextop
It shows what coding agents left behind in memory.

1. Check that `rex` and `brew` are here. If one is missing, tell me and stop.
2. Run `brew install diversioteam/tap/rextop`, or `brew upgrade diversioteam/tap/rextop` if it is
   here already. Then read `rextop manual`.
3. Teach every coding agent on this machine about it:
   mkdir -p ~/.agents/skills/rextop ~/.claude/skills/rextop
   rextop skill > ~/.agents/skills/rextop/SKILL.md
   rextop skill > ~/.claude/skills/rextop/SKILL.md
   Codex, Antigravity, OpenCode and Pi read the first, Claude Code the second. If I use another
   agent, look up where it reads skills or instructions, and ask me before you change that file.
4. Run `rextop status` and `rextop machines --json`. Tell me in a few lines what you installed, which
   agents know about it now, and how my memory looks.

Don't stop, close or delete anything. Agents that are already open need a new session to see it.
```

## Cleaning up

rextop only looks. It never stops, closes or deletes anything.

Mark what could go and press `c`. rextop opens Claude, Codex or Antigravity in a new
Rex tab with a brief: what you marked, what is known about it and what must stay. The
agent checks everything again and asks you before it changes anything. You can also
copy the brief, or print it:

```sh
rextop brief
```

## For agents

Everything on screen is also there as text and JSON, for this machine and the others:

```sh
rextop status --json
rextop status --machine NAME
rextop machines --json
```

`rextop help` is short. `rextop manual` is the full reference with every JSON field, exit
status and limit. It is inside the program, so an agent needs nothing else.

## All your machines

`rextop machines` shows every machine in `rex hosts` on one live screen, and `enter` opens
one. In `rextop`, `m` opens the same list, and `tab` or the arrows go from one machine to
the next. Everything works there as it does here: marks, evidence, history and the clean-up.
The agent opens in a tab on that machine, and Rex shows you that tab here. For this, turn
on Remote Control in the Rex app. Without it, rextop tells you where the tab is.

Install the same version of rextop on each machine. There is nothing else to set up. It
starts itself there through Rex while you look and ends a minute after you stop. A
machine that stops answering shows when it was last seen, and nothing else.

## Install

```sh
brew install diversioteam/tap/rextop
rextop
```

`rextop sample` opens it with invented data. To build it yourself you need
[Rust](https://rustup.rs) 1.96 or later: `cargo run --release`.

| Key | |
| --- | --- |
| arrows | move |
| `space` | mark |
| `enter` | open |
| `c` | clean up |
| `m` | all machines |
| `h` | history |
| `tab` | next machine |
| `q` | quit |

## Leave it open

It uses less than 1% of one core. Free memory is read every 2 seconds, programs every
15 seconds and temporary files every 5 minutes or less often. Rex tells it when an
agent starts, stops or waits.

## What it keeps

Each machine keeps its own in `~/.local/state/rextop`, readable only by you:
free memory and the largest items for 7 days, and the briefs you gave to agents. The
briefs hold names of tabs, folders and files, so an agent you start sees those too.
When you look at another machine, Rex carries what is on screen between the two. It is
not saved where you look.

## Systems

| | |
| --- | --- |
| Linux, macOS | Used every day |
| Windows, FreeBSD | It compiles. Nobody has used it there yet, so expect gaps. Windows shows only itself |

Temporary files only count where the temporary folder is held in memory, which is
common on Linux.

## Changing it

Run `local-ci run` before a push (`brew install diversioteam/tap/local-ci`). The look has [rules, and code that enforces
them](DESIGN.md).

[MIT](LICENSE)
