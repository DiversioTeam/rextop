<p align="center">
  <img src="assets/logo/rextop-512.png" alt="rextop logo" width="180" />
</p>

# rextop

Your agent can clean up after agents, if it knows what it is looking at. rextop tells it.

![rextop going through three machines, with invented data](docs/demo.gif)

Coding agents open browsers, start servers and fill the temporary folder, on every machine
you give them. A process list says "Chrome, 9 GB". That leaves you two bad choices: kill it
and hope, or leave it and run out of memory.

rextop is for machines where agents run in [Rex](https://www.superlogical.com/rex). For
everything that holds memory, it shows

- **what is likely finished**, and why we think so
- **what we can't tell**, and what is not known about it
- **what is in use**

and for each one, what you would lose and how to get it back.

## What that is worth

A shared browser held 14 GB. rextop said "can't tell", so its owner pressed `c` and let
Claude find out. Three minutes later:

![An agent sorts the pages of a browser into finished, ask me and keep](docs/clean-up.gif)

> I've changed nothing. **Closing the finished pages would free about 5.6 GB. Don't close the
> whole browser: other agents are using it right now.**
>
> | Finished | Frees | Why it looks finished | What you'd lose |
> | --- | --- | --- | --- |
> | Notebook forecast-1 | 1.6 GB | Results are saved on this machine | Only the open page |
> | Notebook forecast-3 | 0.7 GB | Stopped early, replaced by forecast-4 | Partial output, if any |
> | A sign-in page | 0.7 GB | Open for 22 hours | Anything half-typed |
> | *and four more* | 2.6 GB | | |
>
> | Ask me | Frees | What to know |
> | --- | --- | --- |
> | Notebook train | 0.3 GB | **Its trained model was lost before it was downloaded.** Another agent is working on the fix and may want this page |
>
> **Why it fills up:** the training script opens a new page for each run and never closes it.

This is a real answer, shortened, with every name changed. Killing the browser would have
freed more memory. It would also have interrupted the agents using it, and closed a page that
one of them may need to fix a failed run.

| | Killing the largest process | rextop and your agent |
| --- | --- | --- |
| What you know | a name and a size | what it belongs to, who uses it, what would be lost |
| What goes | everything in it | only what you said yes to |
| What stays | luck | work in progress, sign-ins, anything unclear |
| Next week | it is full again | you know what keeps filling it |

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

## How a clean-up works

1. **Mark** what could go with `space`, or nothing to mean the whole machine.
2. **Press `c`**, then choose Claude, Codex or Antigravity. It opens in a new Rex tab with a brief.
3. **It checks.** Is the work saved? Is a question waiting for you? Does anything still use it?
4. **It asks.** You get a short list: finished, ask me, keep. Nothing changes until you say yes.

rextop itself only looks. It never stops, closes or deletes anything. The brief is plain text,
so any agent can use it. `rextop brief` prints it, and part of one looks like this:

```text
- Chrome (13982 MB, A browser that agents can use). Can't tell: largest page 1.4 GB
  - May be needed: Agents can use this browser and its sign-ins
  - Not known: Which pages are still needed
  - Lost with it: What is open in it
  - Get it back: Open it again
```

It also says what never to do: no `pkill`, no wildcard deletes, no cleared cookies, and
nothing closed that can't be resumed.

## Every tab and its agent

`rextop tabs` answers another question: which of my agents needs me, and what are the others doing?

![rextop tabs following agents as they ask, finish and go on, with invented data](docs/tabs.gif)

- **Who has the next move comes first:** tabs that need you, then finished, working and quiet
  ones. Tabs without an agent are small tiles at the end.
- **It follows the agents as they speak.** A tab moves up within a moment of its agent asking,
  and the cursor stays on the tab you were looking at.
- **A tile says** what the agent asks or does, for how long, its account, model and effort, and
  the memory of everything the tab started.
- **The wrong account stands out.** "Personal, not Company" means somebody else is signed in
  there than the folder was set up for. **`w`** puts the cursor on that tab, wherever it is.
  Accounts show once you named them with `rex-agents account`.
- **One key takes you there.** Nine tabs carry a number: press it and the Rex app goes to that
  tab. **`g`** does the same for the tab under the cursor, **`enter`** opens everything about
  it. From a terminal outside Rex, the keys say "show in Rex" instead.
- **Never the wrong tab.** A tab keeps its number for as long as it is open, wherever its tile
  moves and whatever you scroll to. A key that could mean another tab than the one you read
  first says which tab it means now.

What holds the memory is on the same screen. The first line says what all tabs hold together
and names the tab that holds the most, with the key that goes to it. Every group says what its
tabs hold. **`m`** lists every tab, the one that holds the most first, with what its agent is
doing, and says what the tabs take of the processor ("2.9 of 16 cores"):

![rextop tabs saying what each tab holds, and the list by memory, with invented data](docs/tabs-memory.gif)

It fits the screen it gets, from a wide monitor down to 38 columns, the width of a phone. What
is above or below the screen is said in words, so nobody who waits is missed:

<p align="center">
  <img src="docs/tabs-phone.gif" alt="rextop tabs on a screen as narrow as a phone, with invented data" width="360" />
</p>

`rextop sample --tabs` plays this with invented data. For an agent or a script,
`rextop tabs --json` prints the same facts once.

## For agents

What holds memory, and all the evidence, is also there as text and JSON, for this machine and the others:

```sh
rextop status --json
rextop status --machine NAME
rextop machines --json
rextop tabs --json
```

`rextop help` is short. `rextop manual` is the full reference with every JSON field, exit
status and limit. It is inside the program, so an agent needs nothing else.

## All your machines

```text
▌ atlas    ● 30 GB free of 62.5        4.6 GB likely finished
  studio   ● 21 GB free of 48.0        1.2 GB likely finished
  harbor   ● Last seen 3h ago
  attic    rextop doesn't answer
```

`rextop` shows every machine in `rex hosts` at the top. `tab` goes to the next one, and
everything below follows. All of it works there as it does here: evidence, marks, history and
the clean-up. An agent you start opens on that machine, and Rex shows you its tab here.

- **Set-up:** install the same version of rextop on each machine. It starts itself there
  through Rex while you look, and ends a minute after you stop.
- **To see tabs from other machines here,** turn on Remote Control in the Rex app. Without it,
  rextop tells you where the tab is.
- **A machine that stops answering** shows when it was last seen, and nothing else. You can't
  start a clean-up from old facts.

## Install

```sh
brew install diversioteam/tap/rextop
rextop
```

`rextop sample` opens it with invented data, and `rextop sample --tabs` the tabs. To build it yourself you need
[Rust](https://rustup.rs) 1.96 or later: `cargo run --release`.

| Key | |
| --- | --- |
| arrows | move |
| `space` | mark |
| `enter` | open |
| `c` | clean up |
| `h` | history |
| `tab`, or left and right | another machine |
| `q` | quit |

## Leave it open

It uses less than 1% of one core. Free memory is read every 2 seconds, programs every
15 seconds and temporary files every 5 minutes or less often. Rex tells it when an
agent starts, stops or waits.

## What it keeps

Each machine keeps its own in `~/.local/state/rextop`, readable only by you:
free memory and the largest items for 7 days, the names of your other machines, and the briefs you gave to agents. The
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
