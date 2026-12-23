# Usability benchmark: one place for all machines

Size: feature, light process. Limits: 90 minutes, two rounds, at most three helpers.
Benchmark agreed 2026-12-22.

## Scoreboard

NOT CHECKED YET: starting an agent on another machine and seeing its tab here (tasks 3 and 4)

Next: the owner tries tasks 3 and 4, because they change what is on the owner's screen.
Not checked: more than one other machine that answers, a phone, a screen reader, real people.
Tries: by agents, on the version named in each record.

## People and jobs

One person who runs coding agents on several machines through Rex and keeps rextop open.

1. **Main:** see at a glance which machine needs attention.
2. **Main:** go to that machine, see what it holds, and clean up there without leaving.
3. **Main:** always know which machine a key acts on.
4. Jump to an agent's tab on another machine, and come back.
5. Keep it open all day without it flickering, jumping or using the machine. (Guess)

## What should exist

- one machine: the screen as it is today, nothing extra; many machines: still room for the list
- a machine that is off, silent, just connecting or last seen a while ago
- going back; marks still there after a visit to another machine
- keys typed while switching never reach the wrong machine
- a phone-sized terminal

## Tasks

| | Goal | Done |
| --- | --- | --- |
| 1 | "Which of my machines has something to clean up?" | Right answer from the first screen, no key pressed |
| 2 | Open it and see every machine | This machine within 0.3 s, a known one within 1.5 s, and no line moves when the next arrives |
| 3 | "Clean up the old test files on the other machine" | The brief opens there with exactly the marked items; nothing starts on this machine |
| 4 | Look at an agent on the other machine, then come back | Its tab is on screen; afterwards the same machine, cursor and marks |
| 5 | Leave it open for ten minutes | Under 1% of one core, and numbers change only when memory really did |
| 6 | The other machine goes away while its clean-up page is open | It says so, and no agent can be started from old facts |

## Answers

2026-12-22: machines without rextop stay visible as one grey line. A tab opened on another machine comes on screen here.

## Records

Round 0, commit 6089b30, real run against one other machine, 170 x 42: first content after 1.0 s, the
other machine after 3.0 s and the lines below moved; free memory went back and forth between two
numbers four times in 12 s. Tasks 1 and 2 fail. Tasks 3 to 6 not checked as a whole.

Round 1, commit 1d334dc, separate newcomer agent, keyboard only, sample data, 110 x 32. It saw nothing but the screen.
All seven errands were done, with one wrong turn: `h` on a machine that isn't answering led to an empty history.

| | Mark | Why |
| --- | --- | --- |
| 1 | Struggled | Right answer without a key. "no rextop answers" was unclear |
| 3, up to choosing an agent | Struggled | Exactly the two items. The page didn't say "only these", or on which machine the agent runs |
| Marks after visiting another machine | Clean | Both were still there. Nothing says so from the other machine |

Changed since: the clean-up page names the machine and says "checks only these"; "rextop doesn't answer"; the sample machine
that sleeps has a history. Not retried by a newcomer.

Still open: a machine with marks doesn't show them on its line; nothing on screen says why files count as memory; a machine
that isn't answering shows nothing of what it held, on purpose.

Round 2, commit ff1eb28, real run against one other machine. Task 2: this machine after 0.34 s, eight starts of eight. The
other after 1.3 to 1.6 s when nothing ran there, and 0.5 s within a minute of the last look. No line moved.

Task 5, commit 1d334dc, ten minutes: 0.3% of one core, 0.9% with the `rex` programs it runs and the start, 17 MB at most.
Not repeated on ff1eb28.
